"""`tools/write_extension_sdk.py`: what it reads, what it writes for an extension, and that what canoa-mail commits is current.

Needs Guatiao's Python binding on `PYTHONPATH` (the generator imports it) and, for the package it writes to load, a build of
Guatiao's C surface (`GUATIAO_LIBRARY`).
"""

from __future__ import annotations

import importlib
import pathlib
import shutil
import subprocess
import sys
from typing import Iterator

import pytest

ROOT = pathlib.Path(__file__).resolve().parents[1]
REPOSITORY = ROOT.parents[2]
TOOL = ROOT / "tools" / "write_extension_sdk.py"
MAIL = REPOSITORY / "extensions" / "canoa-mail"

sys.path.insert(0, str(ROOT / "tools"))
import write_extension_sdk as tool  # noqa: E402


def run(folder: pathlib.Path, *flags: str) -> "subprocess.CompletedProcess[str]":
    return subprocess.run([sys.executable, str(TOOL), str(folder), *flags], capture_output=True, text=True, check=False)


def test_what_canoa_mail_commits_is_what_its_descriptions_write() -> None:
    done = run(MAIL, "--check")
    assert done.returncode == 0, done.stderr


@pytest.fixture
def demo(tmp_path: pathlib.Path) -> pathlib.Path:
    """An extension called `canoa-demo` with canoa-mail's kinds and models, in a folder of its own."""
    folder = tmp_path / "canoa-demo"
    include = folder / "include"
    include.mkdir(parents=True)
    shutil.copy(MAIL / "include" / "canoa-mail.kinds.json", include / "canoa-demo.kinds.json")
    shutil.copy(MAIL / "include" / "canoa-mail.schemas.json", include / "canoa-demo.schemas.json")
    return folder


def test_it_writes_the_package_of_an_extension_and_check_says_when_it_is_stale(demo: pathlib.Path) -> None:
    assert run(demo).returncode == 0
    package = demo / "bindings" / "python" / "canoa-demo-sdk" / "src" / "canoa_demo_sdk"
    names = sorted(path.name for path in package.iterdir())
    assert names == ["__init__.py", "consumers.py", "kinds.py", "models.py", "providers.py", "py.typed"]
    assert (demo / "bindings" / "python" / "canoa-demo-sdk" / "pyproject.toml").is_file()
    assert run(demo, "--check").returncode == 0
    (package / "providers.py").write_text("# edited\n", encoding="utf-8")
    stale = run(demo, "--check")
    assert stale.returncode == 1 and "providers.py is not what" in stale.stderr
    # what is the extension's own is not checked, and not written over
    (package / "__init__.py").write_text("# mine\n", encoding="utf-8")
    assert run(demo).returncode == 0
    assert (package / "__init__.py").read_text(encoding="utf-8") == "# mine\n"


def test_the_written_package_loads_and_its_classes_are_the_kinds_providers_and_clients(demo: pathlib.Path) -> None:
    run(demo)
    src = str(demo / "bindings" / "python" / "canoa-demo-sdk" / "src")
    sys.path.insert(0, src)
    from canoa_sdk import services

    kinds_before, clients_before = dict(services._KINDS), dict(services._CLIENTS)
    try:
        sdk = importlib.import_module("canoa_demo_sdk")
        from guatiao import provide

        class Backend(sdk.MailBackend):
            def describe(self):  # type: ignore[no-untyped-def]
                return {}

            def validate(self, request, reach):  # type: ignore[no-untyped-def]
                return {}

            def open(self, request, reach):  # type: ignore[no-untyped-def]
                return sdk.Mailbox()

        assert provide.library("demo", "1", providers=[Backend]).kinds == ("mail_backend",)
        with pytest.raises(TypeError, match="does not implement"):

            class Incomplete(sdk.MailBackend):
                pass

        assert sdk.MailBackendClient.kind is sdk.kinds.MailBackend
        assert issubclass(sdk.MailboxClient, sdk.Client) if hasattr(sdk, "Client") else True
    finally:
        # the package registered its kinds and clients by name: leave the registry as it was found
        services._KINDS.clear(), services._CLIENTS.clear()
        services._KINDS.update(kinds_before), services._CLIENTS.update(clients_before)
        sys.path.remove(src)
        for name in [n for n in sys.modules if n.startswith("canoa_demo_sdk")]:
            del sys.modules[name]


def test_a_kind_canoa_sdk_has_is_imported_not_written_again(demo: pathlib.Path) -> None:
    run(demo)
    text = (demo / "bindings" / "python" / "canoa-demo-sdk" / "src" / "canoa_demo_sdk" / "kinds.py").read_text(encoding="utf-8")
    assert "class HostReach" not in text and "from canoa_sdk.kinds import HostReach" in text
    assert "class MailBackend(" in text and "class Mailbox(" in text


def test_a_document_that_names_a_kind_canoa_sdk_has_differently_is_refused(demo: pathlib.Path) -> None:
    path = demo / "include" / "canoa-demo.kinds.json"
    text = path.read_text(encoding="utf-8").replace('"name": "host_reach"', '"name": "host_reach", "doc": "other"', 1)
    path.write_text(text, encoding="utf-8")
    refused = run(demo)
    assert refused.returncode != 0 and "differs from canoa_sdk's" in refused.stderr


def test_the_names_of_kinds_and_packages() -> None:
    assert tool.class_name("mail_backend") == "MailBackend"
    assert tool.package_of("canoa-mail") == "canoa_mail_sdk"


def test_a_schema_becomes_an_annotation_and_a_nested_model_keeps_its_name() -> None:
    person = {"type": "object", "properties": {"name": {"type": "string"}}, "required": ["name"]}
    named = {tool.json.dumps(tool.strip(person), sort_keys=True): "Person"}
    annotate = lambda schema: tool.python_annotation(schema, named)  # noqa: E731
    assert annotate({"type": "string"}) == "str"
    assert annotate({"type": ["string", "null"]}) == "Optional[str]"
    assert annotate({"type": "array", "items": {"type": "integer"}}) == "List[int]"
    assert annotate({"anyOf": [{"enum": ["a", "b"], "type": "string"}, {"type": "null"}]}) == "Optional[str]"
    assert annotate({"type": ["object", "null"], "properties": person["properties"], "required": ["name"]}) == "Optional[Person]"
    assert annotate({"type": "object", "properties": {"x": {"type": "number"}}}) == "Dict[str, Any]"
    assert annotate({}) == "Any"


def test_every_model_canoa_mail_describes_is_written() -> None:
    models = (MAIL / "bindings" / "python" / "canoa-mail-sdk" / "src" / "canoa_mail_sdk" / "models.py").read_text(encoding="utf-8")
    for name in ("Summary", "Message", "Folder", "Query", "Page", "Draft", "Change", "BackendInfo"):
        assert f"\n{name} = TypedDict(" in models
    # a model is written after the one it holds
    assert models.index("\nPerson = TypedDict(") < models.index("\nSummary = TypedDict(")


def iter_sources() -> Iterator[pathlib.Path]:
    yield from (MAIL / "bindings" / "python" / "canoa-mail-sdk" / "src" / "canoa_mail_sdk").glob("*.py")


def test_every_written_file_compiles_and_has_lf_endings() -> None:
    for path in iter_sources():
        data = path.read_bytes()
        assert b"\r" not in data, path
        compile(data.decode("utf-8"), str(path), "exec")
