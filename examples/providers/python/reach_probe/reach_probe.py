"""Two catalog generators that use what the host lends a slot, so a test can run a provider author's calls against the real host.

Each reads its entry's fields (a program to run, a folder, an address) and answers a catalog whose skills are the results of four
steps: run the program, write and list a file in the folder, GET the address, and ask for an environment that does not exist. The
description of each skill is the step's result as JSON.

`ReachProbe` makes the calls with the SDK's `host()`, `env()` and `http` and needs the extras (`canoa-sdk[host,http]`). `RawProbe`
makes the same calls on the `host_reach` handle its slot is handed and needs nothing beyond the SDK.
"""

from __future__ import annotations

import json
from dataclasses import dataclass
from typing import Any, Callable, Dict

from canoa_sdk import CatalogGenerator, fields_json

__version__ = "1.0.0"
__all__ = ["RawProbe", "ReachProbe"]

#: What the program prints: a line on each stream, and a status the caller reads back.
PROGRAM = "import sys; print('out line'); print('err line', file=sys.stderr); sys.exit(3)"
NOTE = "kept by the host"


@dataclass
class ProbeValues:
    program: str
    folder: str
    url: str


def catalog(steps: Dict[str, Callable[[], Any]]) -> str:
    """The catalog of the steps' results; a step that raises is its exception's class and text."""
    skills = []
    for name, step in steps.items():
        try:
            result = step()
        except Exception as error:  # the test reads what each step ended in
            result = {"raised": type(error).__name__, "text": str(error)}
        skills.append({"name": name, "description": json.dumps(result), "source": "owner/repo"})
    return json.dumps({"skills": skills})


class ReachProbe(CatalogGenerator):
    """The four steps through `host()`, `env()` and `canoa_sdk.http`."""

    generator = "reach_probe"
    title = "Reach probe"
    types = ["skills"]
    reads = "absent"
    values = ProbeValues

    def generate(self, request, spawner, content):  # type: ignore[no-untyped-def]
        from hostctl import Exec

        from canoa_sdk import UnknownPlaceError, env, host, http

        spawner.destroy()
        content.destroy()
        fields = fields_json(request)

        def run() -> Any:
            done = host().run(Exec(fields["program"], "-I", "-c", PROGRAM), check=False, text=True)
            return {"stdout": done.stdout.splitlines(), "stderr": done.stderr.splitlines(), "code": done.returncode}

        def files() -> Any:
            folder = host().path(fields["folder"])
            note = folder / "note.txt"
            note.write_text(NOTE, encoding="utf-8")
            return {"text": note.read_text(encoding="utf-8"), "names": sorted(entry.name for entry in folder.iterdir())}

        def web() -> Any:
            with http.client() as client:
                reply = client.request("GET", fields["url"])
                return {"status": reply.status, "header": reply.headers["x-probe"], "body": reply.read().decode("utf-8")}

        def unknown() -> Any:
            try:
                env("no-such-environment")
            except UnknownPlaceError as error:
                return {"lookup": isinstance(error, LookupError), "text": str(error)}
            return {"lookup": False, "text": "no error"}

        return catalog({"run": run, "files": files, "web": web, "unknown": unknown})


class RawProbe(CatalogGenerator):
    """The same steps on the `host_reach` the slot is handed, as the host's own calls: no extra package, no `host()`."""

    generator = "reach_raw"
    title = "Raw reach probe"
    types = ["skills"]
    reads = "absent"
    values = ProbeValues

    def generate(self, request, spawner, content, reach):  # type: ignore[no-untyped-def]
        spawner.destroy()
        content.destroy()
        fields = fields_json(request)

        def plain(answer: Any) -> Any:
            to_python = getattr(answer, "to_python", None)
            return to_python() if callable(to_python) else answer

        def run() -> Any:
            process = reach.spawn("here", {"argv": [fields["program"], "-I", "-c", PROGRAM], "stdin": False})
            output: Dict[int, bytes] = {1: b"", 2: b""}
            for stream in (1, 2):
                while True:
                    buffer = bytearray(4096)
                    count = int(process.read(stream, buffer, 2000))
                    if count < 0:
                        break
                    output[stream] += bytes(buffer[:count])
            exit = plain(process.wait(10000))
            return {
                "stdout": output[1].decode("utf-8").splitlines(),
                "stderr": output[2].decode("utf-8").splitlines(),
                "code": exit["code"],
            }

        def files() -> Any:
            folder = fields["folder"]
            path = folder.rstrip("/\\") + ("\\" if "\\" in folder else "/") + "note.txt"
            reach.write_file("here", path, NOTE.encode("utf-8"), {"atomic": True, "parents": False})
            page = plain(reach.list("here", folder, "", 100))
            return {
                "text": bytes(plain(reach.read_file("here", path, 1 << 20))).decode("utf-8"),
                "names": sorted(entry["name"] for entry in page["entries"]),
            }

        def web() -> Any:
            reply = plain(
                reach.fetch({"method": "GET", "url": fields["url"], "headers": [], "max_redirects": 0, "decode": False, "max_reply_bytes": 1 << 20})
            )
            head = reply["head"]
            header = next(item["value"] for item in head["headers"] if item["name"].lower() == "x-probe")
            return {"status": head["status"], "header": header, "body": bytes(reply["body"]).decode("utf-8")}

        def unknown() -> Any:
            try:
                reach.stat("no-such-environment", "/", True)
            except Exception as error:  # a GuatiaoError that says `not_found`
                return {"text": str(getattr(error, "message", "") or error)}
            return {"text": "no error"}

        return catalog({"run": run, "files": files, "web": web, "unknown": unknown})
