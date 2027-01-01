#!/usr/bin/env python3
"""Write assets/native_notices.txt, the licences the About page lists beside the Dart packages': the crates linked into the
host's library on every desktop target, and the fonts the app carries.

    python app/tool/native_notices.py           # write it, after a change to Cargo.lock or to a font
    python app/tool/native_notices.py --check   # exit 1 when the file is not what the sources give

Needs the pinned Flutter and the app's packages (`flutter pub get`), and cargo with the workspace's crates fetched.
"""
from __future__ import annotations

import argparse
import subprocess
import sys
from pathlib import Path

APP = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(Path(__file__).resolve().parent))
import build  # noqa: E402

OUT = "assets/native_notices.txt"
TARGETS = tuple(f"{cpu}-{system}" for system in ("pc-windows-msvc", "unknown-linux-gnu", "apple-darwin") for cpu in ("x86_64", "aarch64"))


def command(check: bool) -> list[str]:
    args = [build.dart_program(), "run", "caney:notices", "--manifest", "../Cargo.toml", "--package", "canoa-ffi"]
    for target in TARGETS:
        args += ["--target", target]
    args += ["--texts", "assets/fonts", "--to", OUT]
    return args + ["--check"] if check else args


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--check", action="store_true", help="compare the file with what the sources give, and write nothing")
    return subprocess.run(command(parser.parse_args(argv).check), cwd=APP, check=False).returncode


if __name__ == "__main__":
    sys.exit(main())
