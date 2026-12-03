"""Writes the Python SDK of one extension from the description of the kinds it defines, or with `--check` says whether what is written
is current (exit 1 if not).

    python bindings/python/canoa-sdk/tools/write_extension_sdk.py extensions/canoa-mail [--check]

The extension commits `include/<crate>.kinds.json` (the kinds, with the kinds their slots are lent: the reach's) and optionally
`include/<crate>.schemas.json` (its models as JSON Schema), both written by a test of the crate. The SDK is the package
`<crate>_sdk` under `<extension>/bindings/python/<crate>-sdk/`, on top of `canoa_sdk`:

    kinds.py       the kinds as typed `Protocol` classes (Guatiao's writer; the kinds `canoa_sdk.kinds` already has are imported)
    providers.py   a base class to subclass for each kind: its required slots are abstract (a provider kind) or refuse (an object kind)
    consumers.py   a client class for each kind: the slots' signatures over `canoa_sdk.Client`, which calls a provider the host loaded
    models.py      the models as `TypedDict`s

Written once and then the extension's own (`--check` leaves them alone): `pyproject.toml`, `src/<package>/__init__.py` and `py.typed`.
Everything else goes in modules of its own that `__init__.py` imports. Needs Guatiao's Python binding on `PYTHONPATH`.
"""

from __future__ import annotations

import argparse
import ast
import json
import pathlib
import re
import sys
from typing import Any, Dict, List, Mapping, Optional, Sequence, Set, Tuple

from guatiao.kinds import generate

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))

from kinds_tools import own_kinds  # noqa: E402

COMMAND = "python bindings/python/canoa-sdk/tools/write_extension_sdk.py"

_INTEGERS = {"i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "isize", "usize"}


def class_name(kind: str) -> str:
    """Guatiao's name for a kind's class: `mail_backend` is `MailBackend`."""
    return "".join(part[:1].upper() + part[1:] for part in kind.split("_") if part)


def package_of(crate: str) -> str:
    return crate.replace("-", "_") + "_sdk"


class Extension:
    """What the generator reads of an extension: its kinds, its models and where its SDK is."""

    def __init__(self, folder: pathlib.Path) -> None:
        self.folder = folder.resolve()
        self.crate = self.folder.name
        documents = sorted((self.folder / "include").glob("*.kinds.json"))
        if len(documents) != 1 or not documents[0].name.startswith(self.crate + "."):
            raise SystemExit(f"{self.folder}/include must hold one {self.crate}.kinds.json")
        self.kinds_path = documents[0]
        self.kinds_relative = self.kinds_path.relative_to(self.folder).as_posix()
        document = json.loads(self.kinds_path.read_text(encoding="utf-8"))
        self.kinds: List[dict] = document["kinds"]
        schemas = self.folder / "include" / f"{self.crate}.schemas.json"
        self.schemas: Dict[str, dict] = json.loads(schemas.read_text(encoding="utf-8")) if schemas.is_file() else {}
        self.package = package_of(self.crate)
        self.root = self.folder / "bindings" / "python" / f"{self.crate}-sdk"
        self.module_dir = self.root / "src" / self.package
        known = own_kinds()
        #: The kinds this extension defines, and the ones `canoa_sdk` already has.
        self.own = [k for k in self.kinds if k["name"] not in known]
        self.known = [k for k in self.kinds if k["name"] in known]
        for kind in self.known:
            if kind != known[kind["name"]]:
                raise SystemExit(f"{self.kinds_relative}: the kind {kind['name']} differs from canoa_sdk's: write the document again")

    def source(self) -> str:
        return f"{self.folder.name}/{self.kinds_relative}"


# ---- kinds.py ------------------------------------------------------------------------------------------------------------------------


def kinds_module(ext: Extension) -> str:
    """Guatiao's module of the whole document, with the classes `canoa_sdk.kinds` has taken out and imported instead."""
    command = f"{COMMAND} extensions/{ext.crate}"
    text = generate(json.dumps({"kinds": ext.kinds}), source=ext.source(), command=command)
    known = {class_name(k["name"]) for k in ext.known}
    blocks = re.split(r"\n\n\n(?=class |__all__ = )", text)
    head, body, tail = blocks[0], blocks[1:-1], blocks[-1]
    kept = [block for block in body if re.match(r"class (\w+)\(", block).group(1) not in known]  # type: ignore[union-attr]
    own_names = [class_name(k["name"]) for k in ext.own]
    imported = [name for name in sorted(known) if any(re.search(rf"\b{name}\b", block) for block in kept)]
    if imported:
        head += f"\nfrom canoa_sdk.kinds import {', '.join(imported)}"
    tail = "__all__ = [" + ", ".join(f'"{name}"' for name in own_names) + "]\n"
    return "\n\n\n".join([head, *kept, tail])


# ---- the signatures, read back from that module ---------------------------------------------------------------------------------------


class Signature:
    """One slot as `kinds.py` writes it."""

    def __init__(self, node: ast.FunctionDef, kind_classes: Set[str]) -> None:
        self.name = node.name
        self.required = any(isinstance(d, ast.Name) and d.id == "required" for d in node.decorator_list)
        self.params: List[Tuple[str, ast.expr]] = [(a.arg, a.annotation) for a in node.args.args[1:] if a.annotation is not None]
        self.answer: ast.expr = node.returns if node.returns is not None else ast.Constant(None)
        self.doc = ast.get_docstring(node) or ""
        self.kind_classes = kind_classes

    def reach_last(self) -> bool:
        """Whether the last argument is the lent `host_reach`, which the SDK supplies."""
        if not self.params:
            return False
        last = self.params[-1][1]
        return isinstance(last, ast.Subscript) and ast.unparse(last).replace(" ", "") == "Lent[HostReach]"

    def text(self, annotation: ast.expr, qualify: bool) -> str:
        """An annotation as source: a kind's class qualified with `kinds.` in the modules that import `kinds`."""

        class Qualify(ast.NodeTransformer):
            def __init__(self, classes: Set[str]) -> None:
                self.classes = classes

            def visit_Name(self, node: ast.Name) -> ast.AST:  # noqa: N802
                if node.id in self.classes:
                    return ast.copy_location(ast.Attribute(ast.Name("kinds", ast.Load()), node.id, ast.Load()), node)
                return node

        tree = Qualify(self.kind_classes if qualify else set()).visit(ast.parse(ast.unparse(annotation), mode="eval"))
        return ast.unparse(tree)

    def names(self, annotation: ast.expr) -> Set[str]:
        return {n.id for n in ast.walk(annotation) if isinstance(n, ast.Name)}


def signatures(module_text: str) -> Tuple[Dict[str, List[Signature]], Dict[str, str], Set[str]]:
    """The slots of each kind class of a generated module, which module each imported name comes from, and the classes defined."""
    tree = ast.parse(module_text)
    imports: Dict[str, str] = {}
    classes: Set[str] = set()
    for node in tree.body:
        if isinstance(node, ast.ImportFrom) and node.module and node.module != "__future__":
            for alias in node.names:
                imports[alias.asname or alias.name] = node.module
        if isinstance(node, ast.ClassDef):
            classes.add(node.name)
    kind_classes = classes | {n for n, m in imports.items() if m == "canoa_sdk.kinds"}
    slots: Dict[str, List[Signature]] = {}
    for node in tree.body:
        if isinstance(node, ast.ClassDef):
            slots[node.name] = [Signature(f, kind_classes) for f in node.body if isinstance(f, ast.FunctionDef)]
    return slots, imports, kind_classes


def docstring(text: str, indent: str) -> List[str]:
    """A docstring of the lines `text` holds, indented."""
    lines = [line.rstrip() for line in text.replace('"""', "'''").splitlines()] or [""]
    if len(lines) == 1:
        return [f'{indent}"""{lines[0]}"""']
    return [f'{indent}"""{lines[0]}', *[(indent + line) if line else "" for line in lines[1:]], f'{indent}"""']


# ---- providers.py ---------------------------------------------------------------------------------------------------------------------


def header(ext: Extension, what: str) -> List[str]:
    return [
        f"# GENERATED by {COMMAND} from {ext.source()}. DO NOT EDIT.",
        f"# Regenerate: {COMMAND} extensions/{ext.crate}",
        "",
        f'"""{what}"""',
        "",
        "from __future__ import annotations",
        "",
    ]


def providers_module(ext: Extension, slots: Dict[str, List[Signature]], imports: Mapping[str, str]) -> str:
    used: Set[str] = set()
    body: List[str] = []
    exported: List[str] = []
    for kind in ext.own:
        name = class_name(kind["name"])
        exported.append(name)
        provider = not kind.get("object")
        if provider:
            body += ["", "", f"class {name}(WithForm, provide.Provider, kinds.{name}, abstract=True):"]
            body += docstring(
                (kind.get("doc") or f"The `{kind['name']}` kind.")
                + "\n\nSubclass it and implement the abstract slots; the others are left unfilled, so the host runs the kind's default.",
                "    ",
            )
        else:
            body += ["", "", f"class {name}(kinds.{name}):"]
            body += docstring(
                (kind.get("doc") or f"The `{kind['name']}` kind.")
                + "\n\nAn object a provider answers with: subclass it and implement the slots; a slot left unimplemented refuses with"
                " `Unsupported`.",
                "    ",
            )
        wrote = False
        for sig in slots[name]:
            if not sig.required:
                continue
            wrote = True
            params = "".join(f", {n}: {sig.text(a, True)}" for n, a in sig.params)
            for _, annotation in sig.params:
                used |= sig.names(annotation)
            used |= sig.names(sig.answer)
            body.append("")
            if provider:
                body.append("    @abstract")
            body.append(f"    def {sig.name}(self{params}) -> {sig.text(sig.answer, True)}:")
            if sig.doc:
                body += docstring(sig.doc, "        ")
            body.append(f'        raise Unsupported("{sig.name} is not implemented")')
        if not wrote:
            body.append("    pass" if not kind.get("doc") else "")
    from_guatiao = sorted(n for n in used if imports.get(n) == "guatiao")
    from_kinds = sorted((n for n in used if imports.get(n) == "guatiao.kinds"), key=lambda n: (0 if n.isupper() else 1 if n[:1].isupper() else 2, n))
    head = header(ext, f"The base classes of the kinds `{ext.crate}` defines: subclass one to write a provider (or the object it answers with).")
    head += ["from guatiao import " + ", ".join(["provide", *from_guatiao]) if from_guatiao else "from guatiao import provide"]
    head += ["from guatiao.errors import Unsupported"]
    if from_kinds:
        head += ["from guatiao.kinds import " + ", ".join(from_kinds)]
    head += ["", "from canoa_sdk._provider import WithForm, abstract", "", "from . import kinds"]
    tail = ["", "", "__all__ = [" + ", ".join(f'"{n}"' for n in exported) + "]", ""]
    return "\n".join(head + body + tail)


# ---- consumers.py ---------------------------------------------------------------------------------------------------------------------


def plain_type(shape: Mapping[str, Any], client: Mapping[str, str]) -> str:
    """The annotation of an argument or an answer as plain Python: data stays `Any` (the models name its shape)."""
    kind = shape.get("type")
    if kind == "bool":
        return "bool"
    if kind in _INTEGERS:
        return "int"
    if kind in ("f32", "f64"):
        return "float"
    if kind in ("str", "text"):
        return "str"
    if kind == "bytes":
        return "bytes"
    if kind == "bytes_mut":
        return "bytearray"
    if kind == "object":
        made = client.get(str(shape.get("kind")))
        return f'"{made}"' if made else "Any"
    return "Any"


def consumers_module(ext: Extension) -> str:
    clients = {k["name"]: class_name(k["name"]) + "Client" for k in ext.own}
    body: List[str] = []
    for kind in ext.own:
        name = clients[kind["name"]]
        body += ["", "", f"class {name}(Client, kind=kinds.{class_name(kind['name'])}):"]
        found = (
            f"A provider of `{kind['name']}` the host has loaded, called: `providers_of({name})` lists them, `service(NAME, {name})` finds"
            " one an extension declares."
            if not kind.get("object")
            else f"An object of `{kind['name']}` a provider handed over, called through the kind's slots; it is given back when the slot returns."
        )
        body += docstring(
            (kind.get("doc") or f"The `{kind['name']}` kind.")
            + f"\n\n{found} The host reach a slot is lent is the one of the slot running, so it is not an argument here.",
            "    ",
        )
        for slot in kind.get("slots", []):
            args = [a for a in slot.get("args", [])]
            if args and args[-1].get("kind") == "host_reach" and args[-1].get("pass") == "lent":
                args = args[:-1]
            params = "".join(f", {a['name']}: {plain_type(a, clients)}" for a in args)
            answer = plain_type(slot["answer"], clients) if slot.get("answer") else "None"
            call = "".join(f", {a['name']}" for a in args)
            body.append("")
            body.append(f"    def {slot['name']}(self{params}) -> {answer}:")
            body += docstring(slot.get("doc") or f"Calls `{slot['name']}`.", "        ")
            body.append(f'        return self._invoke("{slot["name"]}"{call})')
            if not slot.get("required"):
                body += [
                    "",
                    f"    def _default_{slot['name']}(self{params}) -> {answer}:",
                    f'        """What the kind does when the provider leaves `{slot["name"]}` unfilled."""',
                    f'        raise Unsupported("this provider has no `{slot["name"]}`")',
                ]
    head = header(ext, f"A client for each kind `{ext.crate}` defines: calls a provider the host has loaded, through `canoa_sdk.Client`.")
    head += ["from typing import Any", "", "from guatiao.errors import Unsupported", "", "from canoa_sdk import Client", "", "from . import kinds"]
    tail = ["", "", "__all__ = [" + ", ".join(f'"{clients[k["name"]]}"' for k in ext.own) + "]", ""]
    return "\n".join(head + body + tail)


# ---- models.py ------------------------------------------------------------------------------------------------------------------------


def strip(schema: Any) -> Any:
    """A schema without what does not change its shape (words, defaults), to tell a nested model from a named one."""
    if isinstance(schema, dict):
        return {k: strip(v) for k, v in schema.items() if k not in ("description", "default", "$schema", "title", "x-enum-labels")}
    if isinstance(schema, list):
        return [strip(v) for v in schema]
    return schema


def python_annotation(schema: Mapping[str, Any], named: Mapping[str, str]) -> str:
    """The annotation of a JSON Schema: a model the document names stays that model's name."""
    shape = json.dumps(strip(schema), sort_keys=True)
    if shape in named:
        return named[shape]
    if "enum" in schema:
        return "str" if all(isinstance(v, str) for v in schema["enum"]) else "Any"
    options = schema.get("anyOf") or schema.get("oneOf")
    if options:
        live = [o for o in options if o.get("type") != "null"]
        nullable = len(live) != len(options)
        if len(live) != 1:
            return "Any"
        inner = python_annotation(live[0], named)
        return f"Optional[{inner}]" if nullable else inner
    kind = schema.get("type")
    if isinstance(kind, list):
        live = [k for k in kind if k != "null"]
        if len(live) != 1:
            return "Any"
        inner = python_annotation({**schema, "type": live[0]}, named)
        return f"Optional[{inner}]" if "null" in kind else inner
    if kind == "string":
        return "str"
    if kind == "integer":
        return "int"
    if kind == "number":
        return "float"
    if kind == "boolean":
        return "bool"
    if kind == "array":
        return f"List[{python_annotation(schema.get('items', {}), named)}]"
    if kind == "object":
        return "Dict[str, Any]"
    return "Any"


def models_module(ext: Extension) -> str:
    named = {json.dumps(strip(schema), sort_keys=True): name for name, schema in ext.schemas.items()}
    # A model that holds another is written after it.
    order: List[str] = []

    def visit(name: str) -> None:
        if name in order:
            return
        for field in ext.schemas[name].get("properties", {}).values():
            for inner in _walk(field):
                other = named.get(json.dumps(strip(inner), sort_keys=True))
                if other and other != name:
                    visit(other)
        order.append(name)

    for name in sorted(ext.schemas):
        visit(name)
    body: List[str] = []
    for name in order:
        schema = ext.schemas[name]
        required = set(schema.get("required", []))
        # A model whose own shape names itself is not nested in itself: the nested field is looked up without it.
        others = {k: v for k, v in named.items() if v != name}
        fields = []
        for field, shape in sorted(schema.get("properties", {}).items()):
            fields.append(f'        "{field}": {python_annotation(shape, others)},')
        always = f"  # always present: {', '.join(sorted(required))}" if required else ""
        body += ["", "", f"{name} = TypedDict({always}", f'    "{name}",', "    {", *fields, "    },", "    total=False,", ")"]
        doc = schema.get("description")
        if doc:
            body += ['"""' + " ".join(doc.split()) + '"""']
    head = header(ext, f"The models of `{ext.crate}`'s kinds as `TypedDict`s: plain data, as a slot takes and answers it.")
    head += ["from typing import Any, Dict, List, Optional, TypedDict"]
    tail = ["", "", "__all__ = [" + ", ".join(f'"{n}"' for n in order) + "]", ""]
    return "\n".join(head + body + tail)


def _walk(schema: Any) -> List[Any]:
    found = [schema]
    if isinstance(schema, dict):
        for key in ("items",):
            if key in schema:
                found += _walk(schema[key])
        for key in ("anyOf", "oneOf"):
            for option in schema.get(key, []):
                found += _walk(option)
        for value in schema.get("properties", {}).values():
            found += _walk(value)
    return found


# ---- what is written once -------------------------------------------------------------------------------------------------------------

PYPROJECT = """[build-system]
requires = ["hatchling"]
build-backend = "hatchling.build"

[project]
name = "{crate}-sdk"
version = "0.0.0a1"
authors = [{{ name = "jose-pr" }}]
description = "Write or call a provider of the kinds {crate} defines, in Python"
requires-python = ">=3.9"
license = "MPL-2.0"
classifiers = [
    "Development Status :: 3 - Alpha",
    "Programming Language :: Python :: 3",
    "Typing :: Typed",
]
dependencies = ["canoa-sdk", "guatiao"]

[tool.hatch.build.targets.wheel]
packages = ["src/{package}"]

[tool.pytest.ini_options]
pythonpath = ["src"]
testpaths = ["tests"]
"""

INIT = '''"""Write or call a provider of the kinds `{crate}` defines, on top of `canoa_sdk`.

The base classes (`providers.py`), the clients (`consumers.py`), the models (`models.py`) and the kinds themselves (`kinds.py`) are
written from `{kinds}`; add what is the extension's own in modules beside them and import it here.
"""

from __future__ import annotations

import canoa_sdk

from . import consumers, kinds, models, providers
from .consumers import *  # noqa: F401,F403
from .providers import *  # noqa: F401,F403

# `service` and `providers_of` find the kinds this extension defines, by name, once they are registered.
canoa_sdk.services.register(kinds, consumers)

__all__ = [*providers.__all__, *consumers.__all__, "kinds", "models"]
'''


def scaffolding(ext: Extension) -> Dict[pathlib.Path, str]:
    return {
        ext.root / "pyproject.toml": PYPROJECT.format(crate=ext.crate, package=ext.package),
        ext.module_dir / "__init__.py": INIT.format(crate=ext.crate, kinds=ext.kinds_relative),
        ext.module_dir / "py.typed": "",
    }


def generated(ext: Extension) -> Dict[pathlib.Path, str]:
    kinds_text = kinds_module(ext)
    slots, imports, _ = signatures(kinds_text)
    return {
        ext.module_dir / "kinds.py": kinds_text,
        ext.module_dir / "providers.py": providers_module(ext, slots, imports),
        ext.module_dir / "consumers.py": consumers_module(ext),
        ext.module_dir / "models.py": models_module(ext),
    }


def main(argv: Optional[Sequence[str]] = None) -> int:
    parser = argparse.ArgumentParser(description="Write the Python SDK of an extension from its kinds description.")
    parser.add_argument("extension", help="the extension's folder (extensions/canoa-mail)")
    parser.add_argument("--check", action="store_true", help="say whether what is written is current instead of writing it")
    given = parser.parse_args(argv)
    ext = Extension(pathlib.Path(given.extension))
    current = True
    for path, text in generated(ext).items():
        if given.check:
            held = path.read_bytes().decode("utf-8") if path.is_file() else None
            if held != text:
                print(f"{ext.crate}/{path.relative_to(ext.folder).as_posix()} is not what {ext.kinds_relative} writes: regenerate it", file=sys.stderr)
                current = False
        else:
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(text.encode("utf-8"))
    if not given.check:
        for path, text in scaffolding(ext).items():
            if not path.exists():
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(text.encode("utf-8"))
    return 0 if current else 1


if __name__ == "__main__":
    raise SystemExit(main())
