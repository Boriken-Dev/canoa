"""The `extension_contribution` and `host_daemon` base classes: what they answer from the small methods an author overrides, and the
models' shape on the wire (`crates/canoa/include/canoa.contribution.schemas.json`, `canoa.host_daemon.schemas.json`)."""

from __future__ import annotations

import json
import pathlib
from typing import Any, Dict, List

import pytest

import canoa_sdk as sdk
from canoa_sdk import (
    ContributeRequest,
    Contribution,
    DaemonDecl,
    DaemonRequest,
    EnvOp,
    ExtensionContribution,
    HostDaemon,
    Need,
    Ready,
    Restart,
    ServiceDecl,
    nested,
)
from guatiao.errors import BadValue

INCLUDE = pathlib.Path(__file__).resolve().parents[4] / "crates/canoa/include"


def schema(file: str, name: str) -> Dict[str, Any]:
    document: Dict[str, Any] = json.loads((INCLUDE / file).read_text(encoding="utf-8"))
    found: Dict[str, Any] = document[name]
    return found


def keys_fit(data: Dict[str, Any], file: str, name: str) -> None:
    """Every key `data` has is one the schema names, and every required one is there."""
    described = schema(file, name)
    assert set(data) <= set(described["properties"]), (name, set(data) - set(described["properties"]))
    assert set(described.get("required", [])) <= set(data), (name, set(described["required"]) - set(data))


class Beacon(ExtensionContribution):
    extension = "beacon"
    title = "Beacon"

    def env(self, request: ContributeRequest) -> List[EnvOp]:
        return [
            EnvOp.set("BEACON_REGION", request.settings.get("region", "home")),
            EnvOp.set_default("BEACON_MODE", "quiet"),
            EnvOp.prepend("PATH", "/opt/beacon/bin", scope=["agents"]),
            EnvOp.append("PATH", "/opt/beacon/extra", places=["*"]),
            EnvOp.remove("BEACON_OLD"),
            EnvOp.from_secret("BEACON_TOKEN", "beacon_token"),
            EnvOp.from_template("BEACON_URL", "http://127.0.0.1:{port}/{secret:beacon_token}"),
        ]

    def defaults(self, request: ContributeRequest) -> Dict[str, Any]:
        return nested("network.routes.beacon", {"provider": "manual"})

    def enforced(self, request: ContributeRequest) -> Dict[str, Any]:
        return nested("host.web.office", True)

    def shared(self, request: ContributeRequest) -> Dict[str, Any]:
        return {"endpoint": "127.0.0.1:1"}

    def services(self, request: ContributeRequest) -> List[ServiceDecl]:
        return [ServiceDecl("beacon.relay", "notifier", "beacon_notifier", title="Beacon relay")]

    def daemons(self, request: ContributeRequest) -> List[DaemonDecl]:
        return [
            DaemonDecl(
                "relay",
                "beacon_relay",
                title="The relay",
                required=True,
                needs=[Need.secret("token", "The relay's token", "beacon_token", blocks=["daemon:beacon/relay"], required=True)],
            )
        ]

    def needs(self, request: ContributeRequest) -> List[Need]:
        return [Need.setting("region", "A region", "ext.beacon.region")]


def asked(**settings: Any) -> Dict[str, Any]:
    return {"os": "linux", "arch": "x86_64", "settings": settings}


def test_a_contribution_answers_each_part_the_methods_give() -> None:
    answer = Beacon().contribute(asked(region="north"), None)  # type: ignore[arg-type]
    keys_fit(answer, "canoa.contribution.schemas.json", "Contribution")
    assert answer["env"][0] == {"name": "BEACON_REGION", "action": "set", "value": "north", "scope": [], "places": []}
    actions = [op["action"] for op in answer["env"]]
    assert actions == ["set", "set_default", "prepend", "append", "remove", "set", "set"]
    assert answer["env"][2]["scope"] == ["agents"] and answer["env"][3]["places"] == ["*"]
    assert answer["env"][4] == {"name": "BEACON_OLD", "action": "remove", "scope": [], "places": []}
    assert answer["env"][5]["secret"] == "beacon_token" and "value" not in answer["env"][5]
    assert answer["env"][6]["template"].endswith("{secret:beacon_token}")
    assert answer["defaults"] == {"network": {"routes": {"beacon": {"provider": "manual"}}}}
    assert answer["enforced"] == {"host": {"web": {"office": True}}}
    assert answer["shared"] == {"endpoint": "127.0.0.1:1"}
    assert answer["services"] == [{"name": "beacon.relay", "kind": "notifier", "provider": "beacon_notifier", "title": "Beacon relay"}]
    daemon = answer["daemons"][0]
    assert daemon["name"] == "relay" and daemon["required"] is True
    assert daemon["needs"][0] == {
        "id": "token",
        "title": "The relay's token",
        "kind": "secret",
        "target": "beacon_token",
        "blocks": ["daemon:beacon/relay"],
        "required": True,
    }
    assert answer["needs"][0]["kind"] == "setting" and answer["needs"][0]["target"] == "ext.beacon.region"
    for op in answer["env"]:
        keys_fit(op, "canoa.contribution.schemas.json", "EnvOp")
    for each in answer["daemons"]:
        keys_fit(each, "canoa.contribution.schemas.json", "DaemonDecl")
        for need in each["needs"]:
            keys_fit(need, "canoa.contribution.schemas.json", "Need")


def test_an_extension_describes_itself_from_its_class_attributes() -> None:
    assert Beacon().describe() == {"id": "beacon", "title": "Beacon"}
    keys_fit(Beacon().describe(), "canoa.contribution.schemas.json", "ContributionInfo")


def test_a_contribution_that_gives_nothing_is_empty_tables_and_lists() -> None:
    class Nothing(ExtensionContribution):
        extension = "nothing"
        title = "Nothing"

    assert Nothing().contribute(asked(), None) == {  # type: ignore[arg-type]
        "env": [],
        "defaults": {},
        "enforced": {},
        "shared": {},
        "services": [],
        "daemons": [],
        "needs": [],
    }


def test_the_whole_contribution_can_be_answered_at_once() -> None:
    class Whole(ExtensionContribution):
        extension = "whole"
        title = "Whole"

        def contribution(self, request: ContributeRequest) -> Contribution:
            return Contribution(env=[EnvOp.set("WHOLE_OS", request.os)])

    assert Whole().contribute(asked(), None)["env"][0]["value"] == "linux"  # type: ignore[arg-type]


def test_a_request_that_is_not_an_object_is_refused() -> None:
    with pytest.raises(BadValue):
        Beacon().contribute([], None)  # type: ignore[arg-type]


def test_the_models_read_back_what_they_wrote() -> None:
    contribution = Beacon().contribution(ContributeRequest("linux", "x86_64", {}))
    assert Contribution.from_data(contribution.to_data()) == contribution
    plan = Relay().build(DaemonRequest("relay", "linux", "x86_64", {}))
    assert sdk.DaemonPlan.from_data(plan.to_data()) == plan


def test_an_environment_value_is_never_printed() -> None:
    assert "hunter2" not in repr(EnvOp.from_template("X", "{secret:hunter2}"))


class Relay(HostDaemon, id="beacon_relay"):
    def program(self, request: DaemonRequest) -> str:
        return request.settings.get("program", "beacon-relay")

    def args(self, request: DaemonRequest) -> List[str]:
        return ["--listen", "127.0.0.1:0", "--name", request.name]

    def env(self, request: DaemonRequest) -> List[EnvOp]:
        return [EnvOp.from_secret("BEACON_CREDENTIAL", "beacon_credential")]

    def working_dir(self, request: DaemonRequest) -> str:
        return "/var/beacon"

    def ready(self, request: DaemonRequest) -> Ready:
        return Ready.on_line("listening on 127.0.0.1:{port}", timeout_seconds=5)

    def restart(self, request: DaemonRequest) -> Restart:
        return Restart.by([100, 200], max=3)

    def stop_seconds(self, request: DaemonRequest) -> int:
        return 7

    def generate(self, request: DaemonRequest) -> List[str]:
        return ["beacon_credential"]

    def publishes(self, request: DaemonRequest) -> Contribution:
        return Contribution(
            env=[EnvOp.from_template("BEACON_RELAY", "127.0.0.1:{port}")],
            shared={"endpoint": "127.0.0.1:{port}", "credential": {"secret": "beacon_credential"}},
        )


def asked_plan(**settings: Any) -> Dict[str, Any]:
    return {"name": "relay", "os": "linux", "arch": "x86_64", "settings": settings}


def test_a_daemon_plans_each_part_the_methods_give() -> None:
    plan = Relay().plan(asked_plan(program="relay-bin"), None)  # type: ignore[arg-type]
    keys_fit(plan, "canoa.host_daemon.schemas.json", "DaemonPlan")
    assert plan["program"] == "relay-bin"
    assert plan["args"] == ["--listen", "127.0.0.1:0", "--name", "relay"]
    assert plan["env"][0]["secret"] == "beacon_credential"
    assert plan["working_dir"] == "/var/beacon"
    assert plan["ready"] == {"probe": "line", "line": "listening on 127.0.0.1:{port}", "timeout_seconds": 5}
    assert plan["restart"] == {"on_failure": True, "backoff_ms": [100, 200], "max": 3}
    assert plan["stop_seconds"] == 7
    assert plan["generate"] == ["beacon_credential"]
    assert plan["publishes"]["env"][0]["template"] == "127.0.0.1:{port}"
    assert plan["publishes"]["shared"]["credential"] == {"secret": "beacon_credential"}
    keys_fit(plan["ready"], "canoa.host_daemon.schemas.json", "Ready")
    keys_fit(plan["restart"], "canoa.host_daemon.schemas.json", "Restart")


def test_a_daemon_that_overrides_only_its_program_runs_it_at_once_and_restarts_it() -> None:
    class Plain(HostDaemon):
        def program(self, request: DaemonRequest) -> str:
            return "plain"

    assert Plain().plan(asked_plan(), None) == {  # type: ignore[arg-type]
        "program": "plain",
        "args": [],
        "env": [],
        "ready": {"probe": "immediately", "timeout_seconds": 0},
        "restart": {"on_failure": True, "backoff_ms": []},
        "stop_seconds": 0,
        "generate": [],
        "publishes": Contribution().to_data(),
    }


def test_the_readiness_signals_are_the_four_the_host_knows() -> None:
    assert Ready.immediately().to_data()["probe"] == "immediately"
    assert Ready.tcp(8080).to_data() == {"probe": "tcp", "port": 8080, "timeout_seconds": 0}
    assert Ready.http(8080, "/ok").to_data() == {"probe": "http", "port": 8080, "path": "/ok", "timeout_seconds": 0}
    assert Ready.on_line("up {port}").to_data()["line"] == "up {port}"
    assert Restart.never().to_data() == {"on_failure": False, "backoff_ms": []}


def test_a_daemon_class_that_leaves_out_its_program_is_refused() -> None:
    with pytest.raises(TypeError, match="program"):

        class Missing(HostDaemon):
            pass


def test_the_needs_are_the_five_kinds() -> None:
    kinds = [
        Need.setting("a", "A", "ext.x.a"),
        Need.secret("b", "B", "b_secret", detail="why"),
        Need.unlock("c", "C", "vault"),
        Need.sign_in("d", "D", "acct"),
        Need.route("e", "E", "office"),
    ]
    assert [each.kind for each in kinds] == ["setting", "secret", "unlock", "sign_in", "route"]
    assert kinds[1].to_data()["detail"] == "why"


def test_nested_writes_a_table_at_a_dotted_path() -> None:
    assert nested("a", 1) == {"a": 1}
    assert nested("a.b.c", {"d": 1}) == {"a": {"b": {"c": {"d": 1}}}}
