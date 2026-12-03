"""Writes `src/canoa_sdk/kinds.py` from every `canoa.*.kinds.json` of `crates/canoa/include`, or with `--check` says whether it
is current (exit 1 if not). A kind two documents both describe (the spawner a speech provider and a store both name) is
written once. Needs Guatiao's Python binding on `PYTHONPATH`.
"""

from __future__ import annotations

import pathlib
import sys

from guatiao.kinds import generate

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))

from kinds_tools import PACKAGE, document, own_kinds  # noqa: E402

MODULE = PACKAGE / "src" / "canoa_sdk" / "kinds.py"


def written() -> str:
    return generate(
        document(own_kinds()),
        source="crates/canoa/include/canoa.*.kinds.json",
        command="python tools/write_kinds.py",
    )


def main() -> int:
    text = written()
    if "--check" in sys.argv[1:]:
        if not MODULE.is_file() or MODULE.read_bytes().decode("utf-8") != text:
            print(f"{MODULE.name} is not what the descriptions write: regenerate it", file=sys.stderr)
            return 1
        return 0
    MODULE.write_bytes(text.encode("utf-8"))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
