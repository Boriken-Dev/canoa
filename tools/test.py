#!/usr/bin/env python3
"""Runs the checks a change needs, and not the rest.

    python tools/test.py [--base REF] [--all] [--slow] [--only rust|flutter|js|py|docs] [--jobs N] [--hang-minutes N] [--list]

With no option it looks at what changed against `--base` (default origin/main, the committed, uncommitted and
untracked files) and runs:

  rust     fmt, clippy, clippy again with each package's own declared `rust-version` toolchain (skipped with a line when
           that toolchain is not installed), the host's examples (when canoa-host is in the set), `cargo test` and
           `cargo doc` with warnings denied, on the workspace packages whose files changed and every package that
           depends on them;
  flutter  analyze, and the test files under app/test that import (even through other files) a changed Dart file, of the app
           or of a package under clients/dart; for a changed package there, its own `dart analyze` and `dart test`;
  js       the JavaScript SDK (`npm test`, `write_kinds.mjs --check`), the Chromium extension and the Office add-in,
           for what changed;
  py       the Python SDK's `write_kinds.py --check` and the unit tests of the Python tools that changed;
  docs     `mkdocs build --strict` and the docs tests, when docs/, mkdocs.yml or the brand changed.

The Python SDK's check imports Guatiao's Python package: it is read from GUATIAO_PYTHON_SRC (the folder holding `guatiao/`,
`bindings/python/guatiao/src` of a checkout) when set, else from the revision Cargo.toml pins (cargo's own checkout of it, or a
`git archive` of it from cargo's database, extracted under target/guatiao-python/); the plan says which. The docs steps are
skipped, with a line, when `mkdocs` cannot be imported, unless `--only docs` was given: then they fail.

`--all` runs every package and test. The slow and timing-bound tests of tools/slow_tests.txt are skipped unless `--slow`.
`--list` prints the plan and why each package or file is in it, and runs nothing. Each step's whole output is kept
under target/test-logs/<time>/ and only its failing lines are printed. A step that prints nothing for `--hang-minutes` (default 20,
0 turns it off) is killed and reported as hung. The exit status is 1 when a step fails.
The steps have a temporary folder of the run's own (TMP, TEMP, TMPDIR). At the end the run names what is left in it, and
the files it added to the tree that git does not ignore, then removes the folder and names what could not be removed. What
was left does not change the exit status.
A step whose program is missing (Flutter, Node, mkdocs, cargo) is skipped with a line saying so, unless its group was
named with `--only`, where it fails. Flutter is the one tools/flutter.pin names (FLUTTER_ROOT, else the install `tools/dev.py
setup` makes, else PATH, by the engine in bin/cache/engine.stamp), used for analyze and every shard; when only another is found
the Flutter steps fail naming the mismatch.

Environment: CANOA_WEB_DIST is set to crates/canoa-host/tests/site when unset, and CANOA_TEST_DART to the Flutter SDK's own
dart (bin/cache/dart-sdk/bin/dart) for the Flutter tests when unset, so they never take another `dart` from PATH; CANOA_DEPS,
FLUTTER_ROOT, GUATIAO_PYTHON_SRC and CARGO_TARGET_DIR are honoured. No step is told who the session running it is (the
AGENTS_*, AOS_* and overlay variables, and what a run sets), and every one keeps credentials in memory. Standard library
only, Python 3.9 or newer.
"""
from __future__ import annotations

import argparse
import importlib.util
import io
import json
import os
import re
import shutil
import stat
import subprocess
import sys
import tarfile
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
WINDOWS = sys.platform == "win32"
GROUPS = ("rust", "flutter", "js", "py", "docs")
SLOW_FILE = "tools/slow_tests.txt"
# A change to one of these can alter any package's build or lints.
ALL_RUST_FILES = ("Cargo.toml", "Cargo.lock", "rust-toolchain", "rust-toolchain.toml", "rustfmt.toml", ".rustfmt.toml",
                  "clippy.toml", ".clippy.toml")
# Files the host's tests load although they are in no package.
HOST_INPUTS = ("examples/providers/", "bindings/")
# The Flutter app's folders that its tests do not exercise.
APP_IGNORED = ("app/native/", "app/build/")
# The Dart packages the app depends on by path, which need no Flutter.
DART_PACKAGES = "clients/dart/"
BATCH = 60  # Windows refuses a command line past 32 767 characters, which a few hundred test paths reach.
KINDS_JSON = re.compile(r"^crates/canoa/include/canoa\..*kinds\.json$")
DART_STMT = re.compile(r"^\s*(?:import|export|part)\s+([^;]+);", re.M)
DART_LIT = re.compile(r"""['"]([^'"]+)['"]""")
FAILING = re.compile(r"(?i)(\berror\b|\bFAILED\b|\bFAIL\b|panicked|failures:|\[E\]|Some tests failed|timed out)")


class Step:
    """One command of the plan. `skip` is why it cannot run here, or None."""

    def __init__(self, name, argv, cwd, group, env=None, skip=None, soft=False, hard=False):
        self.name = name
        self.hard = hard  # a skip that is a failure whatever was asked for: the tool is there but is the wrong one
        self.soft = soft  # a skip that stays a skip even when its group was named with --only
        self.argv = [str(a) for a in argv]
        self.cwd = Path(cwd)
        self.group = group
        self.env = dict(env or {})
        self.skip = skip


class Slow:
    """tools/slow_tests.txt: Rust names for `cargo test --skip`, and Flutter files and test names left out."""

    def __init__(self, rust=(), flutter_files=(), flutter_names=()):
        self.rust = list(rust)
        self.flutter_files = list(flutter_files)
        self.flutter_names = list(flutter_names)


def parse_slow(text):
    """One entry per line, `# why` after it; `flutter: x_test.dart` names a file, `flutter: <name>` a test name."""
    slow = Slow()
    for line in text.splitlines():
        entry = line.split("#", 1)[0].strip()
        if not entry:
            continue
        if entry.startswith("flutter:"):
            entry = entry[len("flutter:"):].strip()
            (slow.flutter_files if entry.endswith(".dart") else slow.flutter_names).append(entry)
        else:
            slow.rust.append(entry)
    return slow


# --- Guatiao's Python package ------------------------------------------------------------------------------------------

GUATIAO_REV = re.compile(r'^guatiao\s*=\s*\{[^}]*\brev\s*=\s*"([0-9a-f]{7,40})"', re.M)
GUATIAO_SRC = "bindings/python/guatiao/src"


def pinned_guatiao_rev(root):
    """The revision of Guatiao that the root Cargo.toml pins, or None."""
    manifest = Path(root) / "Cargo.toml"
    found = GUATIAO_REV.search(manifest.read_text(encoding="utf-8")) if manifest.exists() else None
    return found.group(1) if found else None


def cargo_home(environ):
    return Path(environ.get("CARGO_HOME") or Path.home() / ".cargo")


def real_guatiao_python(root, environ):
    """(the folder to put on PYTHONPATH, how it was found), or (None, why not). `GUATIAO_PYTHON_SRC` wins; else the pinned revision
    from cargo's checkout of it, or a `git archive` of it from cargo's database, kept under target/guatiao-python/<rev>."""
    named = environ.get("GUATIAO_PYTHON_SRC")
    if named:
        if (Path(named) / "guatiao").is_dir():
            return named, "GUATIAO_PYTHON_SRC=%s" % named
        return None, "GUATIAO_PYTHON_SRC is set to %s, which has no guatiao/ package" % named
    rev = pinned_guatiao_rev(root)
    if not rev:
        return None, "Cargo.toml pins no guatiao revision (set GUATIAO_PYTHON_SRC to <guatiao>/%s)" % GUATIAO_SRC
    git = cargo_home(environ) / "git"
    for checkout in sorted((git / "checkouts").glob("guatiao-*/%s" % rev[:7])):
        if (checkout / GUATIAO_SRC / "guatiao").is_dir():
            return str(checkout / GUATIAO_SRC), "the pinned guatiao %s, cargo's checkout" % rev[:8]
    kept = Path(environ.get("CARGO_TARGET_DIR") or Path(root) / "target") / "guatiao-python" / rev
    if (kept / "guatiao").is_dir():
        return str(kept), "the pinned guatiao %s, a git archive kept in %s" % (rev[:8], kept)
    for db in sorted((git / "db").glob("guatiao-*")):
        if archive_into(db, rev, kept):
            return str(kept), "the pinned guatiao %s, a git archive from %s" % (rev[:8], db)
    return None, ("guatiao %s is in no cargo checkout or database here: build once so cargo fetches it, or set "
                  "GUATIAO_PYTHON_SRC to <guatiao>/%s" % (rev[:8], GUATIAO_SRC))


def archive_into(db, rev, kept):
    """Extracts bindings/python/guatiao/src of `rev` from the bare repository `db` into `kept`; whether it is there after."""
    done = subprocess.run(["git", "--git-dir", str(db), "archive", "--format=tar", "%s:%s" % (rev, GUATIAO_SRC)],
                          capture_output=True)
    if done.returncode != 0:
        return False
    kept.mkdir(parents=True, exist_ok=True)
    with tarfile.open(fileobj=io.BytesIO(done.stdout)) as tar:
        for member in tar.getmembers():
            target = (kept / member.name).resolve()
            if member.isfile() and kept.resolve() in target.parents:
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(tar.extractfile(member).read())
    return (kept / "guatiao").is_dir()


def real_guatiao_node(root, environ):
    """(Guatiao's Node binding folder, how it was found), or (None, why not). The JavaScript SDK reads its built `dist/`:
    `GUATIAO_NODE` names the folder, else the pinned revision's own in cargo's checkout is taken when it has been built."""
    named = environ.get("GUATIAO_NODE")
    if named:
        if (Path(named) / "dist").is_dir():
            return named, "GUATIAO_NODE=%s" % named
        return None, "GUATIAO_NODE is set to %s, which has no dist/ (build it: npm ci && npx tsc -p tsconfig.build.json there)" % named
    rev = pinned_guatiao_rev(root)
    if rev:
        for checkout in sorted((cargo_home(environ) / "git" / "checkouts").glob("guatiao-*/%s" % rev[:7])):
            folder = checkout / "bindings" / "node" / "guatiao"
            if (folder / "dist").is_dir():
                return str(folder), "the pinned guatiao %s, cargo's checkout" % rev[:8]
    return None, ("Guatiao's Node binding is not built here: set GUATIAO_NODE to <guatiao>/bindings/node/guatiao after "
                  "`npm ci && npx tsc -p tsconfig.build.json` there")


def real_can_import(module):
    """Whether this Python can import `module`."""
    try:
        return importlib.util.find_spec(module) is not None
    except (ImportError, ValueError):
        return False


# --- What changed ---------------------------------------------------------------------------------------------------

def changed_files(git, base):
    """The files that differ from the merge base with `base`: committed, uncommitted and untracked, sorted."""
    merge_base = git(["merge-base", base, "HEAD"]).strip()
    names = set(git(["diff", "--name-only", "-z", merge_base]).split("\0"))
    names |= set(git(["ls-files", "-o", "--exclude-standard", "-z"]).split("\0"))
    return sorted(n for n in names if n)


def real_git(args):
    done = subprocess.run(["git", *args], cwd=str(ROOT), capture_output=True, text=True, encoding="utf-8", errors="replace")
    if done.returncode != 0:
        raise SystemExit("test.py: git %s failed: %s\n(name another base with --base REF)" % (" ".join(args), done.stderr.strip()[:400]))
    return done.stdout


def real_metadata():
    done = subprocess.run(["cargo", "metadata", "--no-deps", "--format-version", "1"], cwd=str(ROOT), capture_output=True,
                          text=True, encoding="utf-8", errors="replace")
    if done.returncode != 0:
        raise SystemExit("test.py: cargo metadata failed: " + done.stderr.strip()[:400])
    return json.loads(done.stdout)


# --- Rust -----------------------------------------------------------------------------------------------------------

def workspace_packages(meta, root):
    """{name: (folder relative to the root with a trailing slash, the workspace packages it depends on)}."""
    base = Path(root).resolve().as_posix().rstrip("/") + "/"
    names = {p["name"] for p in meta["packages"]}
    out = {}
    for p in meta["packages"]:
        folder = Path(p["manifest_path"]).resolve().parent.as_posix().rstrip("/") + "/"
        rel = folder[len(base):] if folder.startswith(base) else folder
        out[p["name"]] = (rel, sorted({d["name"] for d in p["dependencies"] if d["name"] in names}))
    return out


def package_versions(meta):
    """{name: the `rust-version` the package declares, or None}."""
    return {p["name"]: p.get("rust_version") for p in meta["packages"]}


def real_toolchain(version):
    """Whether `cargo +<version>` runs here, that is whether rustup has that toolchain installed."""
    try:
        done = subprocess.run(["cargo", "+" + version, "--version"], capture_output=True, text=True, stdin=subprocess.DEVNULL)
    except OSError:
        return False
    return done.returncode == 0


def select_packages(files, packages, why):
    """The packages that own a changed file and every package that depends on one of them, transitively."""
    if any(f in ALL_RUST_FILES or f.startswith(".cargo/") for f in files):
        why.append("rust: a root manifest, the lockfile or a toolchain file changed: every package")
        return sorted(packages)
    hit = set()
    for f in files:
        owner = None
        for name, (folder, _deps) in packages.items():
            if folder and f.startswith(folder) and (owner is None or len(folder) > len(packages[owner][0])):
                owner = name
        if owner:
            hit.add(owner)
            why.append("rust: %s is in %s" % (f, owner))
        elif "canoa-host" in packages and f.startswith(HOST_INPUTS):
            hit.add("canoa-host")
            why.append("rust: %s is loaded by canoa-host's tests" % f)
    users = {n: set() for n in packages}
    for name, (_folder, deps) in packages.items():
        for d in deps:
            users[d].add(name)
    seen, todo = set(hit), sorted(hit)
    while todo:
        for user in sorted(users[todo.pop()]):
            if user not in seen:
                seen.add(user)
                todo.append(user)
                why.append("rust: %s depends on a changed package" % user)
    return sorted(seen)


# --- Flutter --------------------------------------------------------------------------------------------------------

def normal(path):
    parts = []
    for seg in path.split("/"):
        if seg == "..":
            if parts:
                parts.pop()
        elif seg and seg != ".":
            parts.append(seg)
    return "/".join(parts)


def dart_graph(app):
    """{file under lib/ or test/ (relative to app/): the files it imports, exports or includes}. The files of the packages under
    clients/dart are in it too, as `../clients/dart/<name>/lib/...`."""
    def name_of(folder):
        return re.search(r"^name:\s*(\S+)", (folder / "pubspec.yaml").read_text(encoding="utf-8"), re.M).group(1)

    libs = {name_of(app): "lib/"}
    folders = [(app, "lib"), (app, "test")]
    for folder in dart_packages(app.parent):
        libs[name_of(app.parent / folder)] = "../%s/lib/" % folder
        folders.append((app.parent / folder, "lib"))
    edges = {}
    for root, sub in folders:
        for path in sorted((root / sub).rglob("*.dart")) if (root / sub).is_dir() else []:
            rel = path.relative_to(app).as_posix() if root == app else "../" + path.relative_to(app.parent).as_posix()
            found = set()
            for stmt in DART_STMT.findall(path.read_text(encoding="utf-8", errors="replace")):
                for lit in DART_LIT.findall(stmt):
                    package = lit[len("package:"):].split("/", 1)[0] if lit.startswith("package:") else None
                    if package in libs:
                        found.add(libs[package] + lit.split("/", 1)[1])
                    elif lit.endswith(".dart") and not lit.startswith(("dart:", "package:")):
                        inside = "../" if rel.startswith("../") else ""
                        found.add(inside + normal(str(Path(rel[len(inside):]).parent.as_posix()) + "/" + lit))
            edges[rel] = found
    return edges


def dart_packages(root):
    """The folders (relative to the repository, `/`-separated) of the Dart packages under clients/dart."""
    return sorted(p.parent.relative_to(root).as_posix() for p in (root / DART_PACKAGES).glob("*/pubspec.yaml"))


def select_flutter_tests(app, files, why):
    """The test files affected by the changed files under app/; all of them when the packages or strings changed."""
    appfiles = [f[len("app/"):] for f in files if f.startswith("app/")]
    appfiles += ["../" + f for f in files if f.startswith(DART_PACKAGES) and "/test/" not in f]
    edges = dart_graph(app)
    tests = sorted(k for k in edges if k.startswith("test/") and k.endswith("_test.dart"))
    if any(f in ("pubspec.yaml", "pubspec.lock", "l10n.yaml") or f.endswith(("/pubspec.yaml", "/pubspec.lock")) and f.startswith("../") or "l10n" in f.split("/") or f.endswith(".arb") for f in appfiles):
        why.append("flutter: pubspec or l10n changed: every test")
        return tests
    changed = {f for f in appfiles if f.endswith(".dart")}
    users = {}  # file -> the files that import it
    for src, targets in edges.items():
        for t in targets:
            users.setdefault(t, set()).add(src)
    reached, todo = set(changed), sorted(changed)
    while todo:
        cur = todo.pop()
        for user in sorted(users.get(cur, ())):
            if user not in reached:
                reached.add(user)
                todo.append(user)
    chosen = set()
    for t in tests:
        if t in changed:
            chosen.add(t)
            why.append("flutter: %s changed" % t)
        elif t in reached:
            chosen.add(t)
            direct = sorted(edges[t] & reached)
            why.append("flutter: %s imports %s, a changed file or one that imports it" % (t, direct[0] if direct else "?"))
    # A fixture, asset or golden is read by name from the tests that mention it.
    texts = {}

    def text_of(t):
        if t not in texts:
            texts[t] = (app / t).read_text(encoding="utf-8", errors="replace")
        return texts[t]

    for f in appfiles:
        if f.endswith(".dart") or not f.startswith(("test/", "assets/", "lib/")):
            continue
        golden = f.endswith(".png") and f.startswith("test/")
        named = [t for t in tests if Path(f).name in text_of(t) or (golden and Path(f).stem in text_of(t))]
        for t in named:
            chosen.add(t)
            why.append("flutter: %s names %s" % (t, f))
        if golden and not named:
            for t in tests:
                if "matchesGoldenFile" in text_of(t) or "olden" in text_of(t):
                    chosen.add(t)
            why.append("flutter: the golden %s is named by no test: every golden test" % f)
    return sorted(chosen)


# --- The plan -------------------------------------------------------------------------------------------------------

class Context:
    """What planning reads: the tree, the changed files (None means everything) and what is installed."""

    def __init__(self, root, files, packages, slow, which=shutil.which, environ=None, windows=WINDOWS,
                 versions=None, has_toolchain=real_toolchain, guatiao_python=real_guatiao_python, can_import=real_can_import,
                 pin_engine=None, pinned_sdk=None, guatiao_node=real_guatiao_node):
        self.guatiao_node = guatiao_node
        self.pin_engine = pin_engine
        self.pinned_sdk = pinned_sdk
        self.guatiao_python = guatiao_python
        self.can_import = can_import
        self.versions = dict(versions or {})
        self.has_toolchain = has_toolchain
        self.root = Path(root)
        self.files = files
        self.packages = packages
        self.slow = slow
        self.which = which
        self.environ = dict(os.environ if environ is None else environ)
        self.windows = windows

    def under(self, *prefixes):
        return [f for f in self.files if f.startswith(prefixes)]


def missing(ctx, program, advice):
    return None if ctx.which(program) else "%s not found (%s)" % (program, advice)


def engine_of(sdk):
    """The engine a Flutter SDK has been run with (bin/cache/engine.stamp), or None when it has not been yet."""
    try:
        return (Path(sdk) / "bin" / "cache" / "engine.stamp").read_text(encoding="utf-8").strip() or None
    except OSError:
        return None


def flutter_program(ctx):
    """(the flutter script, why there is none, whether that is a failure). The Flutter the repository pins: FLUTTER_ROOT (the
    environment or .env), else the pinned install `tools/dev.py setup` makes, else the one on PATH, each taken only when its engine is
    the one tools/flutter.pin names (an SDK that has never run has no engine stamp and is taken as it is). When every one found is
    another, that is a failure naming each."""
    root = ctx.environ.get("FLUTTER_ROOT")
    found = []  # (what it is called, the SDK folder, the script)
    if root:
        script = Path(root) / "bin" / ("flutter.bat" if ctx.windows else "flutter")
        if not script.exists():
            return None, "FLUTTER_ROOT is set to %s, which has no bin/flutter" % root, False
        found.append(("FLUTTER_ROOT " + root, Path(root), str(script)))
    if ctx.pinned_sdk:
        script = Path(ctx.pinned_sdk) / "bin" / ("flutter.bat" if ctx.windows else "flutter")
        if script.exists():
            found.append(("the pinned install " + str(ctx.pinned_sdk), Path(ctx.pinned_sdk), str(script)))
    on_path = ctx.which("flutter")
    if on_path:
        found.append(("flutter on PATH (%s)" % on_path, Path(on_path).resolve().parent.parent, on_path))
    if not found:
        return None, "Flutter not found (set FLUTTER_ROOT or put flutter on PATH)", False
    wrong = []
    for label, sdk, script in found:
        engine = engine_of(sdk)
        if not ctx.pin_engine or engine is None or engine == ctx.pin_engine:
            return script, None, False
        wrong.append("%s has engine %s" % (label, engine[:12]))
    return None, ("no Flutter matches tools/flutter.pin (engine %s): %s; set FLUTTER_ROOT to the pinned SDK "
                  "(python tools/dev.py setup installs it)" % (ctx.pin_engine[:12], "; ".join(wrong))), True


def flutter_dart(ctx, program):
    """The `dart` inside the Flutter SDK that `program` (its bin/flutter) belongs to, or None when it is not there."""
    root = Path(ctx.environ["FLUTTER_ROOT"]) if ctx.environ.get("FLUTTER_ROOT") else Path(program).resolve().parent.parent
    dart = root / "bin" / "cache" / "dart-sdk" / "bin" / ("dart.exe" if ctx.windows else "dart")
    return str(dart) if dart.exists() else None


def target_dir(ctx):
    return Path(ctx.environ.get("CARGO_TARGET_DIR") or ctx.root / "target")


def plan_rust(ctx, opts, why):
    steps = []
    if ctx.files is None:
        selection, names = ["--workspace"], None
        why.append("rust: --all: every package")
    else:
        names = select_packages(ctx.files, ctx.packages, why)
        if not names:
            why.append("rust: no package is touched")
            return steps, names
        selection = [a for n in names for a in ("-p", n)]
    absent = missing(ctx, "cargo", "install Rust")
    if (names is None or "canoa-host" in names) and office_js_unset(ctx.environ):
        why.append("rust: CANOA_DEPS is not set, so canoa-host builds with CANOA_OFFICE_JS=cdn (Office.js named by Microsoft's address, "
                   "none carried); set CANOA_DEPS to a checkout of the deps branch to carry it "
                   "(python tools/dev.py setup writes it to .env; python tools/build.py deps path adds one)")
    jobs = ["--jobs", str(opts.jobs)] if opts.jobs else []
    skip = ([] if opts.slow else ["--skip=%s" % s for s in ctx.slow.rust])
    steps.append(Step("fmt", ["cargo", "fmt", "--all", "--check"], ctx.root, "rust", skip=absent))
    steps.append(Step("clippy", ["cargo", "clippy", *selection, "--all-targets", "--all-features", *jobs, "--", "-D", "warnings"],
                      ctx.root, "rust", skip=absent))
    steps += msrv_steps(ctx, names, jobs, absent, why)
    if names is None or "canoa-host" in names:
        steps.append(examples_step(ctx, jobs, absent))
    # The host's script-provider tests are ignored unless CANOA_TEST_JS says a C compiler can build QuickJS; CANOA_TEST_PYTHON (a Python
    # with its shared library) cannot be told from here, so it stays the person's to set.
    scripts = {}
    if (names is None or "canoa-host" in names) and not ctx.environ.get("CANOA_TEST_JS")             and any(ctx.which(compiler) for compiler in ("cc", "gcc", "clang", "cl")):
        scripts["CANOA_TEST_JS"] = "1"
        why.append("rust: a C compiler is on PATH, so canoa-host's JavaScript provider tests run (CANOA_TEST_JS=1)")
    steps.append(Step("test", ["cargo", "test", *selection, "--all-features", "--no-fail-fast", *jobs, "--", *skip],
                      ctx.root, "rust", env=scripts, skip=absent))
    steps.append(Step("doc", ["cargo", "doc", "--no-deps", *selection, "--all-features", *jobs], ctx.root, "rust",
                      env={"RUSTDOCFLAGS": "-D warnings"}, skip=absent))
    return steps, names


def msrv_steps(ctx, names, jobs, absent, why):
    """Clippy with the toolchain each selected package declares as its `rust-version`: one step per version."""
    chosen = sorted(ctx.versions) if names is None else [n for n in names if n in ctx.versions]
    by_version = {}
    for name in chosen:
        if ctx.versions[name]:
            by_version.setdefault(ctx.versions[name], []).append(name)
    steps = []
    for version in sorted(by_version, key=lambda v: [int(x) if x.isdigit() else 0 for x in v.split(".")]):
        selection = [a for n in by_version[version] for a in ("-p", n)]
        skip = absent
        if not skip and not ctx.has_toolchain(version):
            skip = "the %s toolchain is not installed (rustup toolchain install %s)" % (version, version)
        why.append("rust: clippy with %s for %s" % (version, ", ".join(by_version[version])))
        steps.append(Step("clippy_msrv_" + version, ["cargo", "+" + version, "clippy", *selection, "--all-targets", "--all-features",
                                                     *jobs, "--", "-D", "warnings"], ctx.root, "rust", skip=skip, soft=True))
    return steps


def examples_step(ctx, jobs, absent):
    # The host's tests start the stand-in programs of other crates' examples too (the Foundry one), so every example is built.
    return Step("examples", ["cargo", "build", "--workspace", "--bin", "canoa", "--examples", *jobs], ctx.root, "rust", skip=absent)


def needs_library(app, tests):
    """Whether a selected test draws a form: it says so with `testForm(` or by naming the fixture that gives it the host's library."""
    for test in tests:
        text = (app / test).read_text(encoding="utf-8", errors="replace")
        if "testForm(" in text or "guatiao_fixture" in text:
            return True
    return False


def plan_flutter(ctx, opts, why, rust_has_examples):
    app = ctx.root / "app"
    if ctx.files is not None:
        trigger = [f for f in ctx.files if f.startswith(("app/", DART_PACKAGES)) and not f.startswith(APP_IGNORED)
                   and not (f.startswith("app/tool/") and f.endswith(".py"))]
        if not trigger:
            why.append("flutter: nothing under app/ or clients/dart changed")
            return []
    flutter, skip, hard = flutter_program(ctx)
    if ctx.files is None:
        tests = sorted(p.relative_to(app).as_posix() for p in (app / "test").rglob("*_test.dart"))
        why.append("flutter: --all: every test file (%d)" % len(tests))
    else:
        tests = select_flutter_tests(app, ctx.files, why)
        why.append("flutter: %d changed files under app/ and clients/dart, %d test files selected" % (len(trigger), len(tests)))
    if not opts.slow:
        left = set(ctx.slow.flutter_files)
        dropped = [t for t in tests if Path(t).name in left]
        tests = [t for t in tests if Path(t).name not in left]
        if dropped:
            why.append("flutter: slow test files left out (use --slow): %s" % ", ".join(sorted(Path(t).name for t in dropped)))
    prog = flutter or "flutter"
    dart = flutter_dart(ctx, prog)
    steps = []
    if not (app / ".dart_tool" / "package_config.json").exists():
        steps.append(Step("flutter_pub", [prog, "pub", "get", "--enforce-lockfile"], app, "flutter", skip=skip, hard=hard))
    steps.append(Step("flutter_analyze", [prog, "analyze", "--no-pub"], app, "flutter", skip=skip, hard=hard))
    env = {}
    if dart and not ctx.environ.get("CANOA_TEST_DART"):
        env["CANOA_TEST_DART"] = dart
        why.append("flutter: CANOA_TEST_DART is the SDK's own dart, %s" % dart)
    if any("host" in Path(t).name for t in tests):
        exe = target_dir(ctx) / "debug" / ("canoa.exe" if ctx.windows else "canoa")
        env["CANOA_TEST_HOST"] = str(exe)
        if not rust_has_examples:
            steps.append(examples_step(ctx, ["--jobs", str(opts.jobs)] if opts.jobs else [], missing(ctx, "cargo", "install Rust")))
    if needs_library(app, tests):
        # A form is drawn by guatiao's widgets over its C functions, which the host's library (canoa-ffi) carries; a test finds it by this.
        lib = "canoa_ffi.dll" if ctx.windows else ("libcanoa_ffi.dylib" if sys.platform == "darwin" else "libcanoa_ffi.so")
        env["CANOA_TEST_LIBRARY"] = str(target_dir(ctx) / "debug" / lib)
        steps.append(Step("canoa_ffi", ["cargo", "build", "-p", "canoa-ffi", "--lib", *(["--jobs", str(opts.jobs)] if opts.jobs else [])],
                          ctx.root, "rust", skip=missing(ctx, "cargo", "install Rust")))
        why.append("flutter: a selected test draws a form, so canoa-ffi is built and CANOA_TEST_LIBRARY names it")
    conc = ["--concurrency", str(opts.jobs)] if opts.jobs else []
    name_re = []
    if not opts.slow and ctx.slow.flutter_names:
        name_re = ["--name", "^(?!.*(?:" + "|".join(re.escape(n) for n in ctx.slow.flutter_names) + ")).*"]
    for i in range(0, len(tests), BATCH):
        steps.append(Step("flutter_test_%d" % (i // BATCH + 1), [prog, "test", "--no-pub", *conc, *name_re, *tests[i:i + BATCH]],
                          app, "flutter", env=env, skip=skip, hard=hard))
    if not tests:
        why.append("flutter: no test imports a changed file")
    for folder in dart_packages(ctx.root):
        if ctx.files is None or ctx.under(folder + "/"):
            package = ctx.root / folder
            program = dart or "dart"
            label = Path(folder).name
            why.append("flutter: %s changed, so its own analyze and tests run" % folder)
            if not (package / ".dart_tool" / "package_config.json").exists():
                steps.append(Step("dart_pub_" + label, [program, "pub", "get", "--enforce-lockfile"], package, "flutter", skip=skip, hard=hard))
            steps.append(Step("dart_analyze_" + label, [program, "analyze"], package, "flutter", skip=skip, hard=hard))
            steps.append(Step("dart_test_" + label, [program, "test"], package, "flutter", skip=skip, hard=hard))
    return steps


def plan_js(ctx, why):
    steps = []
    everything = ctx.files is None
    parts = []  # (label, folder, commands)
    if everything or ctx.under("bindings/js/") or any(KINDS_JSON.match(f) for f in ctx.files):
        parts.append(("js_sdk", "bindings/js/canoa-sdk", [["npm", "test"], ["node", "tools/write_kinds.mjs", "--check"]]))
    if everything or ctx.under("clients/browser/chromium/"):
        parts.append(("chromium", "clients/browser/chromium", [["npm", "test"]]))
    if everything or ctx.under("clients/office/"):
        parts.append(("office", "clients/office", [["npm", "test"]]))
    if not parts:
        why.append("js: nothing under bindings/js, clients/ or the kinds files changed")
    for label, folder, commands in parts:
        why.append("js: %s" % label)
        skip = missing(ctx, "node", "install Node 22 or later")
        env, check_skip = {}, skip
        if label == "js_sdk":
            node, how = ctx.guatiao_node(ctx.root, ctx.environ)
            why.append("js: the JavaScript SDK reads Guatiao's Node binding from %s" % (how if node else "nowhere: " + how))
            if node:
                env["GUATIAO_NODE"] = node
            else:
                check_skip = skip or how
        if not (ctx.root / folder / "node_modules").exists():
            steps.append(Step(label + "_install", ["npm", "ci", "--no-audit", "--no-fund"], ctx.root / folder, "js", skip=skip))
        for i, argv in enumerate(commands):
            steps.append(Step(label if len(commands) == 1 else "%s_%d_%s" % (label, i + 1, argv[0] if argv[0] != "node" else "kinds"),
                              argv, ctx.root / folder, "js", env=env, skip=check_skip))
    return steps


def python_tests(ctx, why):
    """Test modules (folder, module) of the Python tools that changed; every one when a non-Python file of tools/ did."""
    found = []
    for folder in ("tools", "app/tool"):
        d = ctx.root / folder
        if not d.is_dir():
            continue
        modules = sorted(p.stem for p in d.glob("test_*.py"))
        if ctx.files is None:
            pick = modules
        else:
            pick = set()
            for f in ctx.files:
                if not f.startswith(folder + "/") or "/" in f[len(folder) + 1:]:
                    continue
                name = f[len(folder) + 1:]
                if not name.endswith(".py") and folder == "tools":
                    pick.update(modules)  # data the tools read: slow_tests.txt, sdk.lock, flutter.pin ...
                    why.append("py: %s is data the tools read: every tools test" % f)
                    continue
                stem = name[:-3] if name.endswith(".py") else name
                module = stem if stem.startswith("test_") else "test_" + stem
                if module in modules:
                    pick.add(module)
                    why.append("py: %s changed: %s" % (f, module))
        found.extend((folder, m) for m in sorted(pick))
    return found


def plan_py(ctx, why):
    steps = []
    if ctx.files is None or ctx.under("bindings/python/") or any(KINDS_JSON.match(f) for f in ctx.files):
        src, how = ctx.guatiao_python(ctx.root, ctx.environ)
        why.append("py: the Python SDK's kinds check, with Guatiao's Python package from %s" % (how if src else "nowhere: " + how))
        env = {}
        if src:
            env["PYTHONPATH"] = os.pathsep.join([src] + ([ctx.environ["PYTHONPATH"]] if ctx.environ.get("PYTHONPATH") else []))
        steps.append(Step("py_sdk_kinds", [sys.executable, "tools/write_kinds.py", "--check"], ctx.root / "bindings/python/canoa-sdk",
                          "py", env=env, skip=None if src else "Guatiao's Python package not found: " + how))
    for folder, module in python_tests(ctx, why):
        if module == "test_docs_brand":
            continue  # a docs test: it needs mkdocs
        steps.append(Step("py_" + module, [sys.executable, "-m", "unittest", module], ctx.root / folder, "py"))
    return steps


def plan_docs(ctx, opts, why, logdir):
    docs = ctx.files is None or ctx.under("docs/", "overrides/", "tools/docs_brand", "tools/test_docs_brand", "tools/docs_download") \
        or "mkdocs.yml" in ctx.files
    if not docs:
        why.append("docs: docs/, mkdocs.yml and the brand did not change")
        return []
    why.append("docs: mkdocs build --strict and tools/test_docs_brand.py")
    install = "pip install mkdocs-material==9.6.22, which .github/workflows/docs.yml installs"
    skip = missing(ctx, "mkdocs", install)
    if not skip and not ctx.can_import("mkdocs"):
        skip = "mkdocs cannot be imported by %s (%s)" % (sys.executable, install)
    # The brand test imports mkdocs, which lives in the Python that installed the mkdocs on PATH.
    return [Step("mkdocs", ["mkdocs", "build", "--strict", "-d", logdir / "site"], ctx.root, "docs", skip=skip),
            Step("docs_brand", [sys.executable, "-m", "unittest", "test_docs_brand"], ctx.root / "tools", "docs", skip=skip)]


def make_plan(ctx, opts, logdir):
    """(steps, reasons) for the context and options."""
    only = set(opts.only or GROUPS)
    why = []
    if ctx.files is None:
        why.append("--all: every package and test")
    else:
        why.append("changed files vs %s: %d" % (opts.base, len(ctx.files)))
    steps = []
    rust, names = plan_rust(ctx, opts, why) if "rust" in only else ([], None)
    steps += rust
    if "flutter" in only:
        steps += plan_flutter(ctx, opts, why, any(s.name == "examples" for s in rust))
    if "js" in only:
        steps += plan_js(ctx, why)
    if "py" in only:
        steps += plan_py(ctx, why)
    if "docs" in only:
        steps += plan_docs(ctx, opts, why, logdir)
    if not steps:
        why.append("nothing to run")
    return steps, why


def office_js_unset(environ):
    """Whether nothing says where canoa-host's build finds Office.js: its build script stops with no deps checkout and no choice."""
    return not (environ.get("CANOA_DEPS") or environ.get("CANOA_OFFICE_JS_DIR") or environ.get("CANOA_OFFICE_JS"))


# What an agent's shell or a run of the host sets, which says who a session is: the lists of canoa-host's test_isolation.rs.
OF_A_RUN = ("CANOA_CONFIG", "CANOA_AGENT_STARTED", "CANOA_RUN_DEPTH", "CANOA_TASK_URL", "CANOA_TASK_TOKEN",
            "CANOA_DELEGATE_URL", "CANOA_DELEGATE_TOKEN")


def says_a_session(name):
    upper = name.upper()
    return (upper == "AGENT" or upper.startswith(("AGENTS_", "AOS_")) or upper.endswith(("_OVERLAY_ROOT", "_OVERLAY_STATE"))
            or upper in OF_A_RUN)


def step_env(ctx, step):
    env = {name: value for name, value in ctx.environ.items() if not says_a_session(name)}
    # Dart hands a program it starts the environment it was itself started with, which no test can change from inside.
    env["CANOA_CREDENTIAL_STORE"] = "memory"
    env["PYTHONUTF8"] = "1"  # a child that prints a non-ASCII character must not die on the console's code page
    env["PYTHONIOENCODING"] = "utf-8"
    if office_js_unset(env):
        env["CANOA_OFFICE_JS"] = "cdn"
    if not env.get("CANOA_WEB_DIST"):
        env["CANOA_WEB_DIST"] = str(ctx.root / "crates" / "canoa-host" / "tests" / "site")
    env.update(step.env)
    return env


# --- Running --------------------------------------------------------------------------------------------------------

def outcome(step, only):
    """'run', 'skip' (the program is missing) or 'fail' (missing, and the group was named with --only)."""
    if not step.skip:
        return "run"
    if step.hard:
        return "fail"
    return "fail" if step.group in (only or ()) and not step.soft else "skip"


def failing_lines(text, limit=30):
    lines = text.splitlines()
    hits = [l for l in lines if FAILING.search(l)]
    return hits[-limit:] if hits else lines[-10:]


def resolve(argv, env=None):
    exe = shutil.which(argv[0], path=(env or os.environ).get("PATH"))
    return [exe or argv[0], *argv[1:]]


HUNG = "HUNG"


def kill_tree(proc):
    """Ends the process and the programs it started (cargo's test binaries)."""
    if WINDOWS:
        subprocess.run(["taskkill", "/F", "/T", "/PID", str(proc.pid)], capture_output=True)
    else:
        try:
            os.killpg(proc.pid, 9)
        except OSError:
            pass
    proc.kill()


def start(argv, **kw):
    if not WINDOWS:
        kw["start_new_session"] = True
    return subprocess.Popen(argv, **kw)


def run_step(ctx, step, logfile, hang_seconds=None, popen=start, clock=time.monotonic, sleep=time.sleep, kill=kill_tree,
             poll=1.0):
    """Runs the step with its output in `logfile`; returns the exit status, or HUNG when the log did not grow for `hang_seconds`."""
    with open(str(logfile), "wb") as log:
        log.write(("$ %s\n(in %s)\n\n" % (" ".join(step.argv), step.cwd)).encode("utf-8"))
        log.flush()
        try:
            env = step_env(ctx, step)
            proc = popen(resolve(step.argv, env), cwd=str(step.cwd), env=env, stdout=log, stderr=subprocess.STDOUT,
                         stdin=subprocess.DEVNULL)
        except OSError as err:
            log.write(("could not start: %s\n" % err).encode("utf-8"))
            return 127
        size, quiet_since = -1, clock()
        while proc.poll() is None:
            sleep(poll)
            log.flush()
            now = os.path.getsize(str(logfile))
            if now != size:
                size, quiet_since = now, clock()
            elif hang_seconds and clock() - quiet_since >= hang_seconds:
                kill(proc)
                log.write(("\nHUNG: no output for %g minutes; the step was killed\n" % (hang_seconds / 60)).encode("utf-8"))
                return HUNG
        return proc.returncode


def shown_reasons(why, per_group=6):
    """The reasons with a long run of one kind (a test file each) cut to `per_group` lines and a count."""
    out, counts = [], {}
    for line in why:
        key = line.split(" ", 2)[0] + (" test" if " test/" in line[:20] else "")
        counts[key] = counts.get(key, 0) + 1
        if counts[key] <= per_group or not key.endswith(" test"):
            out.append(line)
    for key, n in counts.items():
        if key.endswith(" test") and n > per_group:
            out.append("%s ... and %d more test files (see the steps)" % (key.split(" ")[0], n - per_group))
    return out


def print_plan(steps, why, ctx):
    print("plan:")
    for line in shown_reasons(why):
        print("  " + line)
    print("steps:")
    for s in steps:
        note = "   [skipped: %s]" % s.skip if s.skip else ""
        shown = " ".join(s.argv)
        if len(shown) > 220:
            shown = shown[:217] + "..."
        print("  %-18s %s  (in %s)%s" % (s.name, shown, s.cwd.relative_to(ctx.root).as_posix() or ".", note))
        for k, v in sorted(s.env.items()):
            print("  %-18s env %s=%s" % ("", k, v))


def execute(ctx, steps, opts, logdir, echo=print):
    logdir.mkdir(parents=True, exist_ok=True)
    results = []
    for n, step in enumerate(steps, 1):
        what = outcome(step, opts.only)
        if what != "run":
            line = "%s %s: %s" % (step.name, "skipped" if what == "skip" else "FAIL", step.skip)
            echo(line)
            results.append((step.name, "skipped" if what == "skip" else "FAIL", 0, line))
            continue
        echo("running %s ..." % step.name)
        logfile = logdir / ("%02d_%s.log" % (n, step.name))
        began = time.time()
        minutes = getattr(opts, "hang_minutes", 20)
        code = run_step(ctx, step, logfile, hang_seconds=minutes * 60 if minutes else None)
        took = int(time.time() - began)
        ok = code == 0
        state = "ok" if ok else HUNG if code == HUNG else "FAIL"
        results.append((step.name, state, took, str(logfile)))
        echo("%s %s (%ds)" % (step.name, state, took))
        if not ok:
            text = logfile.read_text(encoding="utf-8", errors="replace")
            for line in failing_lines(text):
                echo("    " + line)
            echo("    full log: %s" % logfile)
    return results


def summary(results, logdir, total):
    out = ["", "summary (logs in %s):" % logdir]
    for name, state, took, _ in results:
        out.append("  %-24s %s%s" % (name, state, " (%ds)" % took if state != "skipped" else ""))
    failed = [r[0] for r in results if r[1] in ("FAIL", HUNG)]
    out.append("FAIL: " + " ".join(failed) + " (%ds)" % total if failed else "ok (%ds)" % total)
    return out


# --- What a run leaves ----------------------------------------------------------------------------------------------

# The folder of a canoa-host test process (crates/canoa-host/src/test_isolation.rs): it cannot remove its own, so what a
# test left is what is in its temporary folder, `t`.
TEST_PROCESS = "ct-isolated-"
# A part of a name that is a number or a time written in hexadecimal.
HEX_NUMBER = re.compile(r"[0-9a-f]*[0-9][0-9a-f]*")


def untracked(git):
    """The files of the tree that git neither tracks nor ignores."""
    return set(git(["ls-files", "-o", "--exclude-standard", "-z"]).split("\0")) - {""}


def left_in(folder):
    """The names of what tests left in the temporary folder `folder`."""
    names = []
    for entry in sorted(Path(folder).iterdir()):
        if not entry.name.startswith(TEST_PROCESS):
            names.append(entry.name)
        elif (entry / "t").is_dir():
            names.extend(left_in(entry / "t"))
    return names


def grouped(names, limit=20):
    """`names` counted by what they are called apart from their numbers, the most frequent first."""
    counts = {}
    for name in names:
        kind = "".join("N" if HEX_NUMBER.fullmatch(part) else re.sub(r"[0-9]+", "N", part) for part in re.split(r"([-._])", name))
        counts[kind] = counts.get(kind, 0) + 1
    ordered = sorted(counts.items(), key=lambda pair: (-pair[1], pair[0]))
    lines = ["%d %s" % (count, kind) for kind, count in ordered[:limit]]
    if len(ordered) > limit:
        lines.append("and %d other kinds" % (len(ordered) - limit))
    return lines


def remove_tree(folder):
    """Removes `folder`, read-only files too; returns the paths that would not go."""
    def writable(function, path, _why):
        try:
            os.chmod(path, stat.S_IWRITE | stat.S_IREAD | stat.S_IEXEC)
            function(path)
        except OSError:
            pass

    shutil.rmtree(str(folder), **{"onexc" if sys.version_info >= (3, 12) else "onerror": writable})
    if not os.path.exists(str(folder)):
        return []
    held = [os.path.join(base, name) for base, _, files in os.walk(str(folder)) for name in files]
    return held or [str(folder)]


def left_behind(folder, before, after):
    """The lines that say what a run left: in its temporary folder `folder`, which is removed, and in the tree."""
    out = []
    names = left_in(folder)
    if names:
        out.append("  in the run's temporary folder: %d" % len(names))
        out.extend("    " + line for line in grouped(names))
    held = remove_tree(folder)
    if held:
        out.append("  could not be removed (a program may still hold it):")
        out.extend("    " + path for path in held[:20])
    added = sorted(after - before)
    if added:
        out.append("  added to the tree:")
        out.extend("    " + path for path in added[:20])
    return ["left behind:", *out] if out else ["left behind: nothing"]


def run_folder():
    """A new temporary folder for a run, with a short name: tests make sockets under it, whose paths are short."""
    return tempfile.mkdtemp(prefix="ctr-", dir="/tmp" if sys.platform == "darwin" else None)


def parse_args(argv):
    p = argparse.ArgumentParser(prog="test.py", description="Run the checks a change needs, and not the rest.")
    p.add_argument("--base", default="origin/main", help="the ref changes are measured against (default origin/main)")
    p.add_argument("--all", action="store_true", help="every package and test, whatever changed")
    p.add_argument("--slow", action="store_true", help="include the tests of %s" % SLOW_FILE)
    p.add_argument("--only", action="append", choices=GROUPS, help="run only this group (repeatable)")
    p.add_argument("--list", action="store_true", help="print the plan and run nothing")
    p.add_argument("--jobs", type=int, metavar="N", help="cargo's --jobs (and Flutter's --concurrency)")
    p.add_argument("--hang-minutes", type=float, default=20, metavar="N",
                   help="kill a step that prints nothing for N minutes and report it as hung (default 20, 0 turns it off)")
    return p.parse_args(argv)


def repo_environment():
    """The process environment with the repository's .env under it (tools/dev.py writes it: FLUTTER_ROOT, CANOA_DEPS ...)."""
    environ = dict(os.environ)
    if (ROOT / ".env").exists():
        spec = importlib.util.spec_from_file_location("canoa_envfile", ROOT / "app" / "tool" / "envfile.py")
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        module.apply_settings(module.load_settings(ROOT, environ), environ)
    return environ


def pinned_install(environ):
    """The Flutter `tools/dev.py setup` installs for tools/flutter.pin, or None when it is not there."""
    try:
        spec = importlib.util.spec_from_file_location("canoa_dev_tool", ROOT / "tools" / "dev.py")
        module = importlib.util.module_from_spec(spec)
        sys.modules["canoa_dev_tool"] = module
        spec.loader.exec_module(module)
        sdk = module.pinned_flutter(ROOT, module.default_prefix(environ))
    except Exception:  # noqa: BLE001 - a pin that cannot be read only means there is no install to name
        return None
    return str(sdk) if sdk.exists() else None


def utf8_output():
    """This program's own output in UTF-8 whatever the console's code page: a character it cannot show becomes `?`."""
    for stream in (sys.stdout, sys.stderr):
        try:
            stream.reconfigure(encoding="utf-8", errors="replace")
        except (AttributeError, ValueError, OSError):
            pass


def main(argv=None, git=real_git, metadata=real_metadata):
    utf8_output()
    opts = parse_args(sys.argv[1:] if argv is None else argv)
    slow_path = ROOT / SLOW_FILE
    slow = parse_slow(slow_path.read_text(encoding="utf-8")) if slow_path.exists() else Slow()
    files = None if opts.all else changed_files(git, opts.base)
    only = set(opts.only or GROUPS)
    meta = metadata() if "rust" in only else {"packages": []}
    packages = workspace_packages(meta, ROOT)
    environ = repo_environment()
    pin = re.search(r"^FLUTTER_ENGINE=([0-9a-f]{40})", (ROOT / "tools" / "flutter.pin").read_text(encoding="utf-8"), re.M) \
        if (ROOT / "tools" / "flutter.pin").exists() else None
    ctx_extra = {"pin_engine": pin.group(1) if pin else None, "pinned_sdk": pinned_install(environ)}
    ctx = Context(ROOT, files, packages, slow, which=lambda p: shutil.which(p, path=environ.get("PATH")), environ=environ,
                  versions=package_versions(meta), **ctx_extra)
    logdir = target_dir(ctx) / "test-logs" / time.strftime("%Y%m%d-%H%M%S")
    steps, why = make_plan(ctx, opts, logdir)
    if opts.list:
        print_plan(steps, why, ctx)
        return 0
    print("plan:")
    for line in shown_reasons(why):
        print("  " + line)
    start = time.time()
    before = untracked(git)
    temp = run_folder()
    ctx.environ.update({"TMPDIR": temp, "TMP": temp, "TEMP": temp})
    try:
        results = execute(ctx, steps, opts, logdir)
    finally:
        left = left_behind(temp, before, untracked(git))
    for line in left + summary(results, logdir, int(time.time() - start)):
        print(line)
    return 1 if any(r[1] in ("FAIL", HUNG) for r in results) else 0


if __name__ == "__main__":
    sys.exit(main())
