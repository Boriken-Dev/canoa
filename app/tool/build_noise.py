#!/usr/bin/env python3
"""Build the web app's Noise method (coqui-peer-noise's `bindings/wasm`) to WebAssembly and its loader.

Writes canoa_noise.js and canoa_noise_bg.wasm to app/web/noise/ (generated, never committed), which `flutter build web`
copies into the page. With --test-peer it builds a variant with a responder into app/test/noise/, for the browser tests.
Needs cargo with the wasm32-unknown-unknown target and a wasm-bindgen command line of exactly the version
app/tool/noise_wasm.lock names.

The binding is a package of coqui-peer-noise's repository, which this tree names by git revision only in that lock: the build
writes a small crate beside its output that depends on the binding at the lock's revision and re-exports it (the binding's own
`test-peer` feature is reached through the crate's, which a build of a dependency could not name), and builds it with that lock.
`--pin REV` moves the revision and rewrites the lock; it reads GitHub, as --online does.

Nothing comes from crates.io or GitHub otherwise: the crates are DEPS/crates-web_noise, DEPS being --deps, CANOA_DEPS or the deps
branch's worktree beside the repository, and --install-bindgen builds the command line from DEPS/crates-wasm-bindgen-cli with
`cargo install --offline --locked`, into CARGO_HOME's bin (or ~/.cargo/bin), as the shared tools/build.py's `sdk install`
does. Without a deps checkout the build stops; only --online, for refreshing the mirror, reads crates.io and GitHub.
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

LOCK = APP / "tool" / "noise_wasm.lock"
BINDGEN = "wasm-bindgen-cli"
PACKAGE = "coqui-peer-noise-wasm"
NAME = "canoa_noise_wasm_holder"
REPOSITORY = "https://github.com/Boriken-Dev/coqui-peer-noise"

MANIFEST = """[package]
name = "canoa-noise-wasm-holder"
version = "0.0.0"
edition = "2024"
publish = false

# Its own workspace: it builds only for wasm32-unknown-unknown.
[workspace]

[lib]
path = "src/lib.rs"
crate-type = ["cdylib"]

[features]
test-peer = ["coqui-peer-noise-wasm/test-peer"]

[dependencies]
coqui-peer-noise-wasm = {{ git = "{url}", rev = "{rev}" }}

[profile.release]
opt-level = "z"
lto = true
codegen-units = 1
panic = "abort"
strip = true
"""
SOURCE = "pub use coqui_peer_noise_wasm::*;\n"


def lock_text() -> str:
    return LOCK.read_text(encoding="utf-8")


def pinned_source() -> tuple[str, str]:
    """The repository and revision of the binding, as the lock names them."""
    match = re.search(rf'^name = "{PACKAGE}"\nversion = "[^"]+"\nsource = "git\+([^?"]+)\?rev=([0-9a-f]{{40}})#', lock_text(), re.M)
    if match is None:
        raise RuntimeError(f"{LOCK.name} does not name {PACKAGE} at a git revision")
    return match.group(1), match.group(2)


def pinned_bindgen() -> str:
    match = re.search(r'^name = "wasm-bindgen"\nversion = "([^"]+)"', lock_text(), re.M)
    if match is None:
        raise RuntimeError(f"{LOCK.name} does not name wasm-bindgen")
    return match.group(1)


def write_holder(folder: Path, url: str, rev: str) -> Path:
    """The crate that carries the binding, with the committed lock beside it; returns its manifest."""
    (folder / "src").mkdir(parents=True, exist_ok=True)
    (folder / "Cargo.toml").write_text(MANIFEST.format(url=url, rev=rev), encoding="utf-8", newline="\n")
    (folder / "src" / "lib.rs").write_text(SOURCE, encoding="utf-8", newline="\n")
    shutil.copyfile(LOCK, folder / "Cargo.lock")
    return folder / "Cargo.toml"


def target_dir() -> Path:
    return Path(os.environ.get("CARGO_TARGET_DIR", shared_build.ROOT / "target" / "noise-wasm"))


def pin(rev: str) -> None:
    """Moves the binding to `rev` and rewrites the lock: the one step that reads GitHub."""
    if not re.fullmatch(r"[0-9a-f]{40}", rev):
        raise RuntimeError("--pin takes the full 40-digit revision")
    url, _ = pinned_source()
    holder = target_dir() / "holder"
    manifest = write_holder(holder, url, rev)
    subprocess.run(["cargo", "metadata", "--format-version", "1", "--manifest-path", str(manifest)], check=True, stdout=subprocess.DEVNULL)
    shutil.copyfile(holder / "Cargo.lock", LOCK)


def install_bindgen(bindgen: str, deps: Path) -> None:
    config = shared_build.vendor_config(deps, "crates-wasm-bindgen-cli")
    subprocess.run(["cargo", "--config", str(config), "install", "--offline", "--locked", BINDGEN, "--version", bindgen], check=True)


def require_wasm_target() -> None:
    """The wasm32 standard library is rustup's, installed once with the toolchain; a build never adds it."""
    sysroot = Path(subprocess.run(["rustc", "--print", "sysroot"], check=True, capture_output=True, text=True).stdout.strip())
    if not (sysroot / "lib" / "rustlib" / "wasm32-unknown-unknown").is_dir():
        raise RuntimeError("the wasm32-unknown-unknown target is not installed (rustup target add wasm32-unknown-unknown)")


def require_tools(bindgen: str, deps: Path | None) -> str:
    if shutil.which("cargo") is None:
        raise RuntimeError("cargo is not on PATH")
    require_wasm_target()
    how = (f"python app/tool/build_noise.py --deps {deps} --install-bindgen" if deps
           else f"cargo install {BINDGEN} --version {bindgen} --locked")
    if shutil.which("wasm-bindgen") is None:
        raise RuntimeError(f"wasm-bindgen is not on PATH ({how})")
    found = subprocess.run(["wasm-bindgen", "--version"], check=True, capture_output=True, text=True).stdout.split()[-1]
    if found != bindgen:
        raise RuntimeError(f"wasm-bindgen {found} is installed and the crate pins {bindgen}: {how} --force")
    return found


def build(out: Path, test_peer: bool, deps: Path | None = None) -> Path:
    require_tools(pinned_bindgen(), deps)
    target = target_dir()
    manifest = write_holder(target / "holder", *pinned_source())
    command = ["cargo", "build", "--release", "--locked", "--target", "wasm32-unknown-unknown", "--manifest-path", str(manifest),
               "--target-dir", str(target)]
    if deps is not None:
        command = shared_build.offline_command(deps, "crates-web_noise", [*command, "--offline"])
    if test_peer:
        command += ["--features", "test-peer"]
    subprocess.run(command, check=True)
    wasm = target / "wasm32-unknown-unknown" / "release" / f"{NAME}.wasm"
    if out.exists():
        shutil.rmtree(out)
    subprocess.run(["wasm-bindgen", "--target", "web", "--no-typescript", "--out-dir", str(out), str(wasm)], check=True)
    # The loader is named for the app, whatever the crate is called.
    for suffix in (".js", "_bg.wasm"):
        (out / f"{NAME}{suffix}").rename(out / f"canoa_noise{suffix}")
    glue = out / "canoa_noise.js"
    glue.write_text(glue.read_text(encoding="utf-8").replace(f"{NAME}_bg.wasm", "canoa_noise_bg.wasm"), encoding="utf-8", newline="\n")
    return out / "canoa_noise_bg.wasm"


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, help="where the loader and the wasm go (default web/noise, or test/noise with --test-peer)")
    parser.add_argument("--test-peer", action="store_true", help="also build the responder the browser tests use, into test/noise only")
    parser.add_argument("--deps", type=Path,
                        help="a checkout of the deps branch: build from its crates, with the network off (default: CANOA_DEPS, "
                             "else the deps branch's worktree beside the repository)")
    parser.add_argument("--online", action="store_true",
                        help="build from crates.io and GitHub instead of the deps branch, to refresh the mirror")
    parser.add_argument("--install-bindgen", action="store_true",
                        help="install the wasm-bindgen command line from --deps, offline, and stop")
    parser.add_argument("--pin", metavar="REV",
                        help="move the binding to this coqui-peer-noise revision (40 digits) and rewrite app/tool/noise_wasm.lock, "
                             "reading GitHub; then stop")
    opts = parser.parse_args()
    if opts.pin:
        if opts.deps or opts.install_bindgen or opts.test_peer:
            parser.error("--pin reads GitHub and changes the lock: not with --deps, --install-bindgen or --test-peer")
        try:
            pin(opts.pin)
        except (RuntimeError, subprocess.CalledProcessError) as error:
            sys.exit(f"build_noise.py: {error}")
        return
    if opts.online and (opts.deps or opts.install_bindgen):
        parser.error("--online reads no deps branch: not with --deps or --install-bindgen")
    if not opts.online and opts.deps is None:
        # CANOA_DEPS is a default, read only when the build reads the deps branch: it never refuses --online.
        env = os.environ.get("CANOA_DEPS")
        opts.deps = Path(env) if env else shared_build.deps_checkout()
        if opts.deps is None:
            sys.exit("build_noise.py: no deps checkout (set CANOA_DEPS or --deps, or fetch the deps branch; "
                     "--online builds from crates.io and GitHub to refresh the mirror)")
    if opts.install_bindgen:
        try:
            install_bindgen(pinned_bindgen(), opts.deps)
        except (RuntimeError, subprocess.CalledProcessError) as error:
            sys.exit(f"build_noise.py: {error}")
        return
    out = opts.out or (APP / ("test" if opts.test_peer else "web") / "noise")
    # The responder is for tests: a page that ships it would carry code no user of the app needs.
    if opts.test_peer and (APP / "web").resolve() in (out.resolve(), *out.resolve().parents):
        parser.error("--test-peer builds into test/noise, never into web/")
    try:
        wasm = build(out, opts.test_peer, opts.deps)
    except (RuntimeError, subprocess.CalledProcessError) as error:
        sys.exit(f"build_noise.py: {error}")
    print(f"{wasm} {wasm.stat().st_size} bytes")


if __name__ == "__main__":
    main()
