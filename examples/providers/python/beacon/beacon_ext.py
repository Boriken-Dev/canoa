"""What an extension gives the host, written in Python: a variable every program the host starts is given, a value other providers read,
and a daemon, a process the host keeps for as long as it runs. The person's `[ext.beacon]` names the greeting, the program to keep (any
program that says `listening on 127.0.0.1:PORT` and ends when its standard input does) and a folder it keeps its state in.
"""

from __future__ import annotations

import os
from typing import List

from canoa_sdk import (
    ContributeRequest,
    DaemonDecl,
    DaemonRequest,
    EnvOp,
    ExtensionContribution,
    HostDaemon,
    Ready,
    Restart,
    Contribution,
)

__version__ = "1.0.0"
__all__ = ["Beacon", "Relay"]


class Beacon(ExtensionContribution):
    extension = "beacon"
    title = "Beacon"

    def env(self, request: ContributeRequest) -> List[EnvOp]:
        return [
            EnvOp.set("BEACON_GREETING", str(request.settings.get("greeting", "hello"))),
            EnvOp.prepend("BEACON_PATH", "one"),
            EnvOp.append("BEACON_PATH", "two"),
        ]

    def shared(self, request: ContributeRequest) -> dict:
        return {"label": "Beacon"}

    def daemons(self, request: ContributeRequest) -> List[DaemonDecl]:
        # The host waits for it to be ready before it serves.
        return [DaemonDecl("relay", "beacon_relay", title="The relay", required=True)]


class Relay(HostDaemon, id="beacon_relay"):
    def program(self, request: DaemonRequest) -> str:
        return str(request.settings["program"])

    def args(self, request: DaemonRequest) -> List[str]:
        state = os.path.join(str(request.settings["state"]), "relay")
        return ["--state", state, "--record", "BEACON_GREETING", "--record", "BEACON_PATH", "--record", "BEACON_CREDENTIAL"]

    def env(self, request: DaemonRequest) -> List[EnvOp]:
        return [EnvOp.from_secret("BEACON_CREDENTIAL", "beacon_credential")]

    def generate(self, request: DaemonRequest) -> List[str]:
        return ["beacon_credential"]

    def ready(self, request: DaemonRequest) -> Ready:
        return Ready.on_line("listening on 127.0.0.1:{port}")

    def restart(self, request: DaemonRequest) -> Restart:
        return Restart.by([200, 1000], max=3)

    def publishes(self, request: DaemonRequest) -> Contribution:
        return Contribution(
            env=[EnvOp.from_template("BEACON_RELAY", "127.0.0.1:{port}")],
            shared={"endpoint": "127.0.0.1:{port}"},
        )
