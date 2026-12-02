"""What a web build gets so that a page served over a network starts quickly: names that carry the contents, and a smaller copy of each large file.

Both run on the build's output folder after Flutter and write nothing but there; no network, no fetch.

- `version_files` renames what a release build leaves under a fixed name and the host would have to ask about at every start:
  `main.dart.js` becomes `main.dart.<digest>.js` and `canvaskit/` a folder named by the digest of its WebAssembly, and the
  bootstrap is told. The host sends a file whose name or folder holds such a digest with `Cache-Control: ... immutable`, so a
  returning browser reads them from its cache with no request, and a new build is a new name.
- `precompress` writes `NAME.gz` (and `NAME.br` when the `brotli` module is installed) beside each large file the page loads;
  the host sends it, by `Accept-Encoding`, instead of the original.
"""
from __future__ import annotations

import gzip
import hashlib
import re
import shutil
from pathlib import Path

# What the bootstrap names today, and the line of app/web/flutter_bootstrap.js that says where the engine's files are.
MAIN_NAME = "main.dart.js"
BUILD_CONFIG_MAIN = '"mainJsPath":"main.dart.js"'
CANVASKIT_SETTING = 'canvasKitBaseUrl: "canvaskit"'

# The files worth sending in a smaller form, by extension, and the smallest worth it.
COMPRESSIBLE = {".js", ".wasm", ".json", ".css", ".svg", ".ttf", ".otf", ".html"}
MIN_BYTES = 1024
# Fetched one at a time, only when a glyph needs one: not worth doubling what the host carries.
SKIPPED_FOLDERS = ("assets/fonts/fallback/",)
# `index.html` is read whole by a server that moves the page below a prefix.
SKIPPED_NAMES = {"index.html"}


def digest(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()[:16]


def version_files(dist: Path) -> dict[str, str]:
    """Names `main.dart.js` and the engine's `canvaskit/` after their contents, and tells `flutter_bootstrap.js`.

    Raises when the bootstrap does not say what this expects: a Flutter that wrote it another way must be looked at, not
    served under names no request matches.
    """
    bootstrap = dist / "flutter_bootstrap.js"
    main = dist / MAIN_NAME
    engine = dist / "canvaskit"
    wasm = engine / "canvaskit.wasm"
    for needed in (bootstrap, main, wasm):
        if not needed.is_file():
            raise RuntimeError(f"{needed.name} is not in the web build: its files cannot be named for their contents")
    text = bootstrap.read_text(encoding="utf-8")
    for line in (BUILD_CONFIG_MAIN, CANVASKIT_SETTING):
        if text.count(line) != 1:
            raise RuntimeError(f"flutter_bootstrap.js has no single {line}: Flutter's bootstrap changed, or app/web/flutter_bootstrap.js lost its setting")
    script = f"main.dart.{digest(main)}.js"
    folder = digest(wasm)
    forget_earlier(dist)
    main.rename(dist / script)
    engine.rename(dist / folder)
    text = text.replace(BUILD_CONFIG_MAIN, f'"mainJsPath":"{script}"').replace(CANVASKIT_SETTING, f'canvasKitBaseUrl: "{folder}"')
    bootstrap.write_text(text, encoding="utf-8", newline="")
    return {MAIN_NAME: script, "canvaskit": folder}


def forget_earlier(dist: Path) -> None:
    """Flutter leaves what an earlier build wrote in its output folder: the names this module gave then must not stay."""
    for path in dist.iterdir():
        if re.fullmatch(r"main\.dart\.[0-9a-f]{16}\.js(\.gz|\.br)?", path.name):
            path.unlink()
        elif path.is_dir() and re.fullmatch(r"[0-9a-f]{16}", path.name) and (path / "canvaskit.wasm").is_file():
            shutil.rmtree(path)


def wanted(dist: Path, path: Path) -> bool:
    relative = path.relative_to(dist).as_posix()
    return (
        path.is_file()
        and path.suffix in COMPRESSIBLE
        and path.name not in SKIPPED_NAMES
        and not relative.startswith(SKIPPED_FOLDERS)
        and path.stat().st_size >= MIN_BYTES
    )


def brotli_module():
    try:
        import brotli  # type: ignore[import-not-found]
    except ImportError:
        return None
    return brotli


def precompress(dist: Path) -> tuple[int, int, int]:
    """Writes `NAME.gz` (and `NAME.br`, with the `brotli` module) beside each large file, when it comes out smaller.

    The bytes are the same for the same file (no name or time in a gzip header). Answers how many files were coded, their
    size and the size of their gzip form.
    """
    brotli = brotli_module()
    count = raw = coded = 0
    # A form whose file is gone (an earlier build's) is never served: the host would send it for nothing.
    for path in dist.rglob("*"):
        if path.suffix in (".gz", ".br") and path.is_file() and not path.with_suffix("").exists():
            path.unlink()
    for path in sorted(dist.rglob("*")):
        if not wanted(dist, path):
            continue
        data = path.read_bytes()
        forms = {".gz": gzip.compress(data, 9, mtime=0)}
        if brotli is not None:
            forms[".br"] = brotli.compress(data, quality=11)
        written = False
        for suffix, smaller in forms.items():
            beside = path.with_name(path.name + suffix)
            if len(smaller) < len(data):
                beside.write_bytes(smaller)
                written = True
            else:
                beside.unlink(missing_ok=True)
        if written:
            count += 1
            raw += len(data)
            coded += len(forms[".gz"])
    return count, raw, coded

