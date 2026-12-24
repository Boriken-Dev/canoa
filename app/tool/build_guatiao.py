#!/usr/bin/env python3
"""Build guatiao's WebAssembly module for the web app: the value model and forms (`guatiao-intake`) in one file.

Writes guatiao_intake.wasm to app/web/guatiao/ (generated, never committed), which `flutter build web` copies into the page. The app's
Dart packages call that one module for every surface they use (`package:guatiao`'s `loadModule`); a desktop build calls the host's own
library instead (crates/canoa-ffi).

The module is a small crate written beside the output, as guatiao's own page on an application's library describes: it links `guatiao`
and `guatiao-intake` at the revision app/tool/guatiao_wasm.lock names (the revision of Cargo.lock's guatiao, which a test holds it to),
with no feature beyond the defaults. Not `regex`, which would add about 1.2 MB for the check of a schema's `pattern` that a page does not
need (the host checks what it saves), and not `load`, which a browser has no files for. It is built with that lock for
wasm32-unknown-unknown, and needs no wasm-bindgen: the module imports nothing and exports its functions and its memory as they are.

Nothing comes from crates.io or GitHub otherwise: the crates are DEPS/crates-web_guatiao, DEPS being --deps, CANOA_DEPS or the deps
branch's worktree beside the repository, and without a deps checkout the build stops. `--online` builds from the network to refresh the
mirror, and `--pin REV` moves the revision and rewrites the lock, reading GitHub as --online does.
"""
from __future__ import annotations

import argparse
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

APP = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(Path(__file__).resolve().parent))
import shared_build  # noqa: E402

LOCK = APP / "tool" / "guatiao_wasm.lock"
REPOSITORY = "https://github.com/Boriken-Dev/guatiao"
NAME = "canoa_guatiao_wasm_holder"
ARTIFACT = "guatiao_intake.wasm"

MANIFEST = """[package]
name = "canoa-guatiao-wasm-holder"
version = "0.0.0"
edition = "2024"
publish = false

# Its own workspace: it builds only for wasm32-unknown-unknown.
[workspace]

[lib]
path = "src/lib.rs"
crate-type = ["cdylib"]

[dependencies]
guatiao = {{ git = "{url}", rev = "{rev}" }}
guatiao-intake = {{ git = "{url}", rev = "{rev}" }}

[profile.release]
opt-level = "z"
lto = true
codegen-units = 1
panic = "abort"
strip = true
"""
SOURCE = "use guatiao as _;\nuse guatiao_intake as _;\n"


def lock_text() -> str:
    return LOCK.read_text(encoding="utf-8")


def pinned_source() -> tuple[str, str]:
    """The repository and revision of guatiao-intake, as the lock names them; the default repository and no revision without a lock."""
    if not LOCK.is_file():
        return REPOSITORY, ""
    match = re.search(r'^name = "guatiao-intake"\nversion = "[^"]+"\nsource = "git\+([^?"]+)\?rev=([0-9a-f]{40})#', lock_text(), re.M)
    if match is None:
        raise RuntimeError(f"{LOCK.name} does not name guatiao-intake at a git revision")
    return match.group(1), match.group(2)


def write_holder(folder: Path, url: str, rev: str) -> Path:
    """The crate that carries both surfaces, with the committed lock beside it; returns its manifest."""
    (folder / "src").mkdir(parents=True, exist_ok=True)
    (folder / "Cargo.toml").write_text(MANIFEST.format(url=url, rev=rev), encoding="utf-8", newline="\n")
    (folder / "src" / "lib.rs").write_text(SOURCE, encoding="utf-8", newline="\n")
    if LOCK.is_file():
        shutil.copyfile(LOCK, folder / "Cargo.lock")
    return folder / "Cargo.toml"


def target_dir() -> Path:
    return Path(os.environ.get("CARGO_TARGET_DIR", shared_build.ROOT / "target" / "guatiao-wasm"))


def pin(rev: str) -> None:
    """Moves guatiao to `rev` and rewrites the lock: the one step that reads GitHub."""
    if not re.fullmatch(r"[0-9a-f]{40}", rev):
        raise RuntimeError("--pin takes the full 40-digit revision")
    url, _ = pinned_source()
    holder = target_dir() / "holder"
    manifest = write_holder(holder, url, rev)
    subprocess.run(["cargo", "metadata", "--format-version", "1", "--manifest-path", str(manifest)], check=True, stdout=subprocess.DEVNULL)
    shutil.copyfile(holder / "Cargo.lock", LOCK)


def require_wasm_target() -> None:
    """The wasm32 standard library is rustup's, installed once with the toolchain; a build never adds it."""
    sysroot = Path(subprocess.run(["rustc", "--print", "sysroot"], check=True, capture_output=True, text=True).stdout.strip())
    if not (sysroot / "lib" / "rustlib" / "wasm32-unknown-unknown").is_dir():
        raise RuntimeError("the wasm32-unknown-unknown target is not installed (rustup target add wasm32-unknown-unknown)")


def build(out: Path, deps: Path | None = None) -> Path:
    if shutil.which("cargo") is None:
        raise RuntimeError("cargo is not on PATH")
    require_wasm_target()
    url, rev = pinned_source()
    if not rev:
        raise RuntimeError(f"{LOCK.name} is missing: python app/tool/build_guatiao.py --pin REV writes it")
    target = target_dir()
    manifest = write_holder(target / "holder", url, rev)
    command = ["cargo", "build", "--release", "--locked", "--target", "wasm32-unknown-unknown", "--manifest-path", str(manifest),
               "--target-dir", str(target)]
    if deps is not None:
        command = shared_build.offline_command(deps, "crates-web_guatiao", [*command, "--offline"])
    subprocess.run(command, check=True)
    built = target / "wasm32-unknown-unknown" / "release" / f"{NAME}.wasm"
    out.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(built, out / ARTIFACT)
    return out / ARTIFACT


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, help="where the module goes (default web/guatiao)")
    parser.add_argument("--deps", type=Path,
                        help="a checkout of the deps branch: build from its crates, with the network off (default: CANOA_DEPS, "
                             "else the deps branch's worktree beside the repository)")
    parser.add_argument("--online", action="store_true",
                        help="build from crates.io and GitHub instead of the deps branch, to refresh the mirror")
    parser.add_argument("--pin", metavar="REV",
                        help="move guatiao to this revision (40 digits) and rewrite app/tool/guatiao_wasm.lock, reading GitHub; then stop")
    opts = parser.parse_args()
    if opts.pin:
        if opts.deps:
            parser.error("--pin reads GitHub and changes the lock: not with --deps")
        try:
            pin(opts.pin)
        except (RuntimeError, subprocess.CalledProcessError) as error:
            sys.exit(f"build_guatiao.py: {error}")
        return
    if opts.online and opts.deps:
        parser.error("--online reads no deps branch: not with --deps")
    if not opts.online and opts.deps is None:
        # CANOA_DEPS is a default, read only when the build reads the deps branch: it never refuses --online.
        env = os.environ.get("CANOA_DEPS")
        opts.deps = Path(env) if env else shared_build.deps_checkout()
        if opts.deps is None:
            sys.exit("build_guatiao.py: no deps checkout (set CANOA_DEPS or --deps, or fetch the deps branch; "
                     "--online builds from crates.io and GitHub to refresh the mirror)")
    try:
        wasm = build(opts.out or (APP / "web" / "guatiao"), opts.deps)
    except (RuntimeError, subprocess.CalledProcessError) as error:
        sys.exit(f"build_guatiao.py: {error}")
    print(f"{wasm} {wasm.stat().st_size} bytes")


if __name__ == "__main__":
    main()
