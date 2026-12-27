"""Puts a built extension in a folder of its own, for a browser that loads it unpacked, and says which build it is.

    python app/tool/install_extension.py [--from build/chromium-debug] [--to DIR]

The folder is `.canoa/browser-extension` in the person's folder unless `--to` names another. A browser loads it once (Load unpacked);
from then on this command is an update: the extension sees the new files and loads itself again, keeping its key, its pairing and
what the person chose.

A build is known by its stamp: `build-id.js`, which the running code imports, and `build.json`, which holds the same id and the
SHA-256 digest of every file. The extension reloads only when each file in the folder is the one `build.json` names, so a copy under
way, by this command or by any other means (`scp -r build/chromium-debug/. laptop:.canoa/browser-extension/`), is never loaded half done.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import shutil
import sys
import time
from pathlib import Path

import brand as brand_file

ROOT = Path(__file__).resolve().parents[2]
STAMP = "build.json"
CODE = "build-id.js"
#: How long a file the browser has open is tried again, in seconds.
PATIENCE = 10.0


class InstallError(Exception):
    """The folder cannot be made what was asked; the message says why."""


def default_folder(brand: brand_file.Brand | None = None) -> Path:
    """In the brand's folder of the person's home, beside the host's own files."""
    return Path.home() / (brand or brand_file.load()).home_dir / "browser-extension"


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def files_of(folder: Path) -> dict[str, str]:
    """Each file's digest by its path with slashes, without the stamp's own two."""
    return {
        path.relative_to(folder).as_posix(): digest(path.read_bytes())
        for path in sorted(folder.rglob("*"))
        if path.is_file() and path.relative_to(folder).as_posix() not in (STAMP, CODE)
    }


def code_of(build: str) -> bytes:
    return ("// Which build this is, written when the extension is packaged; null in a checkout.\n"
            f"export const BUILD = {json.dumps(build)};\n").encode()


def stamp(folder: Path) -> str:
    """Writes the build's id into `folder`, and answers it: the digest of its files' names and contents."""
    files = files_of(folder)
    build = digest(json.dumps(files, sort_keys=True).encode())[:32]
    code = code_of(build)
    (folder / CODE).write_bytes(code)
    files[CODE] = digest(code)
    (folder / STAMP).write_bytes((json.dumps({"build": build, "files": files}, indent=1, sort_keys=True) + "\n").encode())
    return build


def stamped(folder: Path) -> dict[str, str] | None:
    """The files the stamp of `folder` names, or None when it has none."""
    try:
        files = json.loads((folder / STAMP).read_text(encoding="utf-8"))["files"]
    except (OSError, ValueError, KeyError, TypeError):
        return None
    return files if isinstance(files, dict) else None


def replace(source: Path, target: Path) -> None:
    """Puts `source` at `target` whole: written beside it and renamed over it, once the browser lets go of it."""
    target.parent.mkdir(parents=True, exist_ok=True)
    beside = target.with_name(target.name + ".new")
    shutil.copyfile(source, beside)
    until = time.monotonic() + PATIENCE
    while True:
        try:
            os.replace(beside, target)
            return
        except PermissionError as error:
            if time.monotonic() >= until:
                beside.unlink(missing_ok=True)
                raise InstallError(f"{target} is in use: {error}") from error
            time.sleep(0.1)


def install(source: Path, target: Path) -> tuple[str, int]:
    """Makes `target` the build in `source`; its id, and how many files changed. The stamp goes last.

    A folder that holds anything but an earlier build is refused, and only files an earlier stamp names are deleted.
    """
    source, target = source.resolve(), target.expanduser().resolve()
    if not (source / "manifest.json").is_file():
        raise InstallError(f"{source} is not a built extension: run `python app/tool/build.py chromium --debug` first")
    new = stamped(source)
    if new is None:
        raise InstallError(f"{source} has no {STAMP}: it is a checkout, not a build")
    if target == source or source in target.parents or target in source.parents:
        raise InstallError("the build and its folder are apart")
    old = stamped(target)
    if old is None and target.exists() and (not target.is_dir() or any(target.iterdir())):
        raise InstallError(f"{target} holds something other than an earlier build of the extension: name another folder")
    changed = 0
    for name, wanted in new.items():
        held = target / name
        if held.is_file() and digest(held.read_bytes()) == wanted:
            continue
        replace(source / name, held)
        changed += 1
    replace(source / STAMP, target / STAMP)
    for name in set(old or {}) - set(new):
        path = (target / name).resolve()
        if target in path.parents:
            path.unlink(missing_ok=True)
            changed += 1
    return json.loads((source / STAMP).read_text(encoding="utf-8"))["build"], changed


def say(target: Path, build: str, changed: int, first: bool) -> str:
    if first:
        return (f"The extension is in {target} (build {build[:8]}).\n"
                "Once in each browser, by hand: open chrome://extensions or edge://extensions, turn on Developer mode, press "
                "Load unpacked and choose that folder.")
    if changed == 0:
        return f"{target} already is build {build[:8]}."
    return (f"{target} is now build {build[:8]} ({changed} files). A browser that has it loads the new one within a minute, once no "
            "agent is at work in it and none of the extension's pages is open.")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--from", dest="source", type=Path, default=ROOT / "build" / "chromium-debug", metavar="DIR",
                        help="the build (default: build/chromium-debug, which `build.py chromium --debug` makes)")
    parser.add_argument("--to", type=Path, default=None, metavar="DIR", help="the folder (default: browser-extension in ~/.canoa, or in the folder the brand names)")
    opts = parser.parse_args()
    target = opts.to or default_folder()
    first = stamped(target.expanduser()) is None
    try:
        build, changed = install(opts.source, target)
    except (InstallError, OSError) as error:
        print(f"install_extension.py: {error}", file=sys.stderr)
        return 1
    print(say(target.expanduser().resolve(), build, changed, first))
    return 0


if __name__ == "__main__":
    sys.exit(main())
