"""What `write_kinds.py` and `write_extension_sdk.py` share: Canoa's own kind descriptions, merged, and the rules for writing a module
from a document. Needs Guatiao's Python binding on `PYTHONPATH`."""

from __future__ import annotations

import json
import pathlib
from typing import Dict, Iterable

HERE = pathlib.Path(__file__).resolve().parent
PACKAGE = HERE.parent
REPOSITORY = PACKAGE.parents[2]
INCLUDE = REPOSITORY / "crates" / "canoa" / "include"
# Guatiao's Python binding cannot load a kind that refers to itself through its slots (`host_directory` opens `host_directory`s),
# so the environment kind, which is built on it, is not offered to a Python library.
NOT_LOADABLE = {"canoa.environment.kinds.json"}


def merge(paths: Iterable[pathlib.Path]) -> Dict[str, dict]:
    """The kinds of the documents by name; a kind two documents both describe (the spawner a speech provider and a store both name) is
    kept once, and one they describe differently is refused."""
    kinds: Dict[str, dict] = {}
    for path in paths:
        for kind in json.loads(path.read_text(encoding="utf-8"))["kinds"]:
            if kinds.setdefault(kind["name"], kind) != kind:
                raise SystemExit(f"{path.name}: the kind {kind['name']} differs from another document's")
    return kinds


def own_kinds() -> Dict[str, dict]:
    """The kinds `canoa_sdk.kinds` carries, which an extension's SDK imports instead of writing again."""
    return merge(path for path in sorted(INCLUDE.glob("canoa.*.kinds.json")) if path.name not in NOT_LOADABLE)


def document(kinds: Dict[str, dict]) -> str:
    return json.dumps({"kinds": list(kinds.values())})
