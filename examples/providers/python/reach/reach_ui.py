"""Providers that reach files, programs and the network through the host: a catalog generator that reads a folder of the session's
environment and falls back to an address, and a tab of the bottom panel that shows what a program on this machine prints.

`env()` is the environment the call runs in and `host()` this machine; each is a `hostctl` host, so `path()` is a `pathapi` path and
`run()` is `subprocess.run`'s shape. `http.client()` sends through the host's configured network (its route, proxy and client
certificates). They need `pip install "canoa-sdk[host]"` in the Python the source runs; the module loads without them and says which
extra is missing when a slot needs it.
"""

from __future__ import annotations

from dataclasses import dataclass
from typing import List

from canoa_sdk import CatalogGenerator, LogPanelTab, env, fields_json, host, http

__version__ = "1.0.0"
__all__ = ["FolderCatalog", "GitLogTab"]


@dataclass
class FolderValues:
    path: str
    mirror: str = ""


class FolderCatalog(CatalogGenerator):
    """A catalog kept in a file of the session's environment (a folder on that machine, or on the one the session runs on), with an
    address to read when the file is not there. The slot names neither the host's spawner nor its content host: it destroys what it is handed
    and reaches the world by `env()` and `http`."""

    generator = "folder_catalog"
    title = "A catalog in a folder"
    types = ["skills"]
    reads = "absent"
    values = FolderValues

    def generate(self, request, spawner, content):  # type: ignore[no-untyped-def]
        spawner.destroy()
        content.destroy()
        fields = fields_json(request)
        file = env().path(fields["path"])
        if file.is_file():
            return file.read_text(encoding="utf-8")
        mirror = fields.get("mirror")
        if not mirror:
            raise FileNotFoundError(f"{file} is not there and no mirror is named")
        with http.client() as client:
            reply = client.request("GET", mirror)
            if reply.status != 200:
                raise OSError(f"the mirror answered {reply.status}")
            return reply.read().decode("utf-8")


class GitLogTab(LogPanelTab):
    """The last commits of the repository the host runs in, read by running `git` on this machine through the host."""

    tab = "git_log"
    title = "Recent commits"

    def lines(self) -> List[str]:
        try:
            done = host().run(["git", "log", "--oneline", "-n", "20"], check=False, text=True)
        except OSError as error:  # no git on this machine
            return [f"git: {error}"]
        return done.stdout.splitlines() if done.returncode == 0 else [f"git: {done.stderr.strip()}"]
