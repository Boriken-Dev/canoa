"""The `extension_contribution` and `host_daemon` kinds: what an extension gives the host besides its providers, and a process the host
keeps for it.

```python
class Beacon(ExtensionContribution):
    extension = "beacon"
    title = "Beacon"

    def env(self, request):
        return [EnvOp.set("BEACON_REGION", request.settings.get("region", "home")), EnvOp.prepend("PATH", "/opt/beacon/bin")]

    def daemons(self, request):
        return [DaemonDecl("relay", "beacon_relay", required=True, needs=[Need.secret("token", "The relay's token", "beacon_token")])]


class Relay(HostDaemon, id="beacon_relay"):
    def program(self, request):
        return "beacon-relay"

    def args(self, request):
        return ["--listen", "127.0.0.1:0"]

    def ready(self, request):
        return Ready.on_line("listening on 127.0.0.1:{port}")

    def publishes(self, request):
        return Contribution(env=[EnvOp.from_template("BEACON_RELAY", "127.0.0.1:{port}")])
```

A contribution is plain data the host reads whenever its libraries or the person's `[ext.ID]` change: environment variable operations,
settings below and above the person's canoa.cfg, values other providers read, host services and daemons, and what must be in place
(needs). A daemon is a process the host starts when its needs are met, keeps running, restarts by a backoff and ends with itself; what
its plan `publishes` is in force only while the process is ready. Both kinds are data calls: they start nothing that outlives the call.

The models are dataclasses named as the host names them, with `to_data()` and `from_data()`. The base classes ask a few small methods
that each take the request (`ContributeRequest`, `DaemonRequest`) and assemble the answer; override `contribution` or `build` to answer
the whole of it at once.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any, ClassVar, Dict, List, Mapping, Optional, Sequence

from guatiao import Ref, provide
from guatiao.errors import BadValue
from guatiao.kinds import Lent, ValueAnswer

from . import kinds
from ._model import Model
from ._provider import WithForm, abstract

__all__ = [
    "ContributeRequest",
    "Contribution",
    "ContributionInfo",
    "DaemonDecl",
    "DaemonPlan",
    "DaemonRequest",
    "EnvAction",
    "EnvOp",
    "ExtensionContribution",
    "HostDaemon",
    "Need",
    "NeedKind",
    "Ready",
    "Restart",
    "ServiceDecl",
    "nested",
]


def _plain(value: Any) -> Any:
    return value.to_python() if hasattr(value, "to_python") else value


def _body(request: Any, what: str) -> Dict[str, Any]:
    body = _plain(request)
    if not isinstance(body, dict):
        raise BadValue(f"the {what} request is a JSON object")
    return body


def nested(path: str, value: Any) -> Dict[str, Any]:
    """The table that holds `value` at the dotted `path`: `nested("network.routes.x", {...})` is `{"network": {"routes": {"x": {...}}}}`.
    What a `defaults`, `enforced` or `shared` table is made of."""
    for name in reversed(path.split(".")):
        value = {name: value}
    result: Dict[str, Any] = value
    return result


class EnvAction:
    """What an `EnvOp` does to its variable."""

    #: Sets it, replacing what is there.
    SET = "set"
    #: Sets it only when nothing above has it set, the process's own environment included.
    SET_DEFAULT = "set_default"
    #: Puts the value's entries first in the variable, read as a list of paths; an entry already in it is not added twice.
    PREPEND = "prepend"
    #: Puts the value's entries last in the variable, read as a list of paths.
    APPEND = "append"
    #: Takes it out of the environment.
    REMOVE = "remove"


class NeedKind:
    """What a `Need` asks for."""

    #: A key of canoa.cfg (dotted, as `ext.proxy.upstream`) that holds a value.
    SETTING = "setting"
    #: A secret of the host's store, by its id.
    SECRET = "secret"
    #: A secret store that is locked, by its name in `[secrets]`.
    UNLOCK = "unlock"
    #: An account that is signed out, by its id.
    SIGN_IN = "sign_in"
    #: A network route, by its name, whose provider judges its settings with nothing wrong.
    ROUTE = "route"


@dataclass
class EnvOp(Model):
    """One operation on an environment variable. Exactly one of `value`, `secret` (the id of a secret of the host's store) and
    `template` (text with `{secret:ID}` and, in a daemon's plan, `{port}`) unless the action removes it; never put a credential in
    `value`. `scope` says who sees it (`all`, `agents`, `harness:ID`, `reach`; none is `all`) and `places` where (`here`, an
    environment's name, `*`; none is `here`)."""

    name: str
    action: str = EnvAction.SET
    value: Optional[str] = None
    secret: Optional[str] = None
    template: Optional[str] = None
    scope: List[str] = field(default_factory=list)
    places: List[str] = field(default_factory=list)

    @classmethod
    def _make(cls, name: str, action: str, scope: Sequence[str], places: Sequence[str], **text: Optional[str]) -> "EnvOp":
        return cls(name, action, scope=list(scope), places=list(places), **text)

    @classmethod
    def set(cls, name: str, value: str, *, scope: Sequence[str] = (), places: Sequence[str] = ()) -> "EnvOp":
        """Sets `name` to `value`."""
        return cls._make(name, EnvAction.SET, scope, places, value=value)

    @classmethod
    def set_default(cls, name: str, value: str, *, scope: Sequence[str] = (), places: Sequence[str] = ()) -> "EnvOp":
        """Sets `name` to `value` only where nothing above has set it."""
        return cls._make(name, EnvAction.SET_DEFAULT, scope, places, value=value)

    @classmethod
    def prepend(cls, name: str, value: str, *, scope: Sequence[str] = (), places: Sequence[str] = ()) -> "EnvOp":
        """Puts the entries of the path list `value` first in `name`."""
        return cls._make(name, EnvAction.PREPEND, scope, places, value=value)

    @classmethod
    def append(cls, name: str, value: str, *, scope: Sequence[str] = (), places: Sequence[str] = ()) -> "EnvOp":
        """Puts the entries of the path list `value` last in `name`."""
        return cls._make(name, EnvAction.APPEND, scope, places, value=value)

    @classmethod
    def remove(cls, name: str, *, scope: Sequence[str] = (), places: Sequence[str] = ()) -> "EnvOp":
        """Takes `name` out of the environment."""
        return cls._make(name, EnvAction.REMOVE, scope, places)

    @classmethod
    def from_secret(
        cls, name: str, secret: str, *, action: str = EnvAction.SET, scope: Sequence[str] = (), places: Sequence[str] = ()
    ) -> "EnvOp":
        """`name` holding the secret `secret` of the host's store, read when a program starts and never kept in a layer."""
        return cls._make(name, action, scope, places, secret=secret)

    @classmethod
    def from_template(
        cls, name: str, template: str, *, action: str = EnvAction.SET, scope: Sequence[str] = (), places: Sequence[str] = ()
    ) -> "EnvOp":
        """`name` holding `template`: text with `{secret:ID}` and `{port}` (the port a daemon announced) in it."""
        return cls._make(name, action, scope, places, template=template)

    @classmethod
    def from_data(cls, data: Mapping[str, Any]) -> "EnvOp":
        return cls(
            data["name"],
            data["action"],
            data.get("value"),
            data.get("secret"),
            data.get("template"),
            list(data.get("scope") or []),
            list(data.get("places") or []),
        )

    def __repr__(self) -> str:
        return f"EnvOp({self.name!r}, {self.action!r})"


@dataclass
class ServiceDecl(Model):
    """A host service the extension offers: `provider` (its id in this library) of the kind `kind`, found by `name` (1 to 64 of
    `a-z`, `0-9`, `_`, `.`, `-`)."""

    name: str
    kind: str
    provider: str
    title: Optional[str] = None


@dataclass
class Need(Model):
    """What must be in place before something starts. `id` is 1 to 64 of `a-z`, `0-9`, `_`, `.`, `-`; the host composes it with the
    extension's. `blocks` names what stays stopped (`daemon:EXT/NAME`, `service:mail`); `required` says what it blocks cannot run
    without it. `schema` and `form` (a guatiao schema and a guatiao-intake form) are what the setup screens draw."""

    id: str
    title: str
    kind: str
    target: str
    detail: Optional[str] = None
    blocks: List[str] = field(default_factory=list)
    required: bool = False
    schema: Optional[Dict[str, Any]] = None
    form: Optional[Dict[str, Any]] = None

    @classmethod
    def _make(cls, id: str, title: str, kind: str, target: str, **more: Any) -> "Need":
        more["blocks"] = list(more.get("blocks") or [])
        return cls(id, title, kind, target, **more)

    @classmethod
    def setting(cls, id: str, title: str, path: str, **more: Any) -> "Need":
        """A value at the canoa.cfg key `path` (dotted)."""
        return cls._make(id, title, NeedKind.SETTING, path, **more)

    @classmethod
    def secret(cls, id: str, title: str, secret: str, **more: Any) -> "Need":
        """The secret `secret` in the host's store."""
        return cls._make(id, title, NeedKind.SECRET, secret, **more)

    @classmethod
    def unlock(cls, id: str, title: str, store: str, **more: Any) -> "Need":
        """The secret store `store` unlocked."""
        return cls._make(id, title, NeedKind.UNLOCK, store, **more)

    @classmethod
    def sign_in(cls, id: str, title: str, account: str, **more: Any) -> "Need":
        """The account `account` signed in."""
        return cls._make(id, title, NeedKind.SIGN_IN, account, **more)

    @classmethod
    def route(cls, id: str, title: str, route: str, **more: Any) -> "Need":
        """The network route `route` usable: its provider judges its settings and finds nothing wrong."""
        return cls._make(id, title, NeedKind.ROUTE, route, **more)

    @classmethod
    def from_data(cls, data: Mapping[str, Any]) -> "Need":
        return cls(
            data["id"],
            data["title"],
            data["kind"],
            data["target"],
            data.get("detail"),
            list(data.get("blocks") or []),
            bool(data.get("required", False)),
            data.get("schema"),
            data.get("form"),
        )


@dataclass
class DaemonDecl(Model):
    """A process the extension has the host keep: `name` (unique among its daemons, 1 to 64 of `a-z`, `0-9`, `_`, `.`, `-`) planned by
    `provider`, the id in this library of a `HostDaemon`. It stays stopped until `needs` are met; `required` has the host wait for it
    to be ready before it serves."""

    name: str
    provider: str
    title: Optional[str] = None
    needs: List[Need] = field(default_factory=list)
    required: bool = False

    @classmethod
    def from_data(cls, data: Mapping[str, Any]) -> "DaemonDecl":
        return cls(
            data["name"],
            data["provider"],
            data.get("title"),
            [Need.from_data(each) for each in data.get("needs") or []],
            bool(data.get("required", False)),
        )


@dataclass
class Contribution(Model):
    """What an extension gives the host. `env` is operations on environment variables; `defaults` and `enforced` are tables merged like
    a canoa.cfg layer, below and above the person's own (an enforced value is shown read-only and refused a change); `shared` is
    values other providers read under `[ext.ID]`; `services` and `daemons` are what it offers and runs; `needs` is what the extension as
    a whole waits for. `nested(path, value)` writes a table at a dotted path."""

    env: List[EnvOp] = field(default_factory=list)
    defaults: Dict[str, Any] = field(default_factory=dict)
    enforced: Dict[str, Any] = field(default_factory=dict)
    shared: Dict[str, Any] = field(default_factory=dict)
    services: List[ServiceDecl] = field(default_factory=list)
    daemons: List[DaemonDecl] = field(default_factory=list)
    needs: List[Need] = field(default_factory=list)

    @classmethod
    def from_data(cls, data: Mapping[str, Any]) -> "Contribution":
        return cls(
            [EnvOp.from_data(each) for each in data.get("env") or []],
            dict(data.get("defaults") or {}),
            dict(data.get("enforced") or {}),
            dict(data.get("shared") or {}),
            [ServiceDecl(**each) for each in data.get("services") or []],
            [DaemonDecl.from_data(each) for each in data.get("daemons") or []],
            [Need.from_data(each) for each in data.get("needs") or []],
        )


@dataclass
class ContributionInfo(Model):
    """Who an extension is: `id` is the key of its `[ext.ID]` table (1 to 32 of `a-z`, `0-9`, `_`)."""

    id: str
    title: str


@dataclass
class ContributeRequest(Model):
    """What `contribute` is asked with: the host's `os` (`windows`, `linux`, `macos`) and `arch`, and the person's own `[ext.ID]`
    table, read from the files alone."""

    os: str
    arch: str
    settings: Dict[str, Any] = field(default_factory=dict)

    @classmethod
    def from_data(cls, data: Mapping[str, Any]) -> "ContributeRequest":
        return cls(data.get("os", ""), data.get("arch", ""), dict(data.get("settings") or {}))


@dataclass
class DaemonRequest(Model):
    """What `plan` is asked with: the daemon's `name`, the host's `os` and `arch`, and the `[ext.ID]` table of the extension that
    declared it."""

    name: str
    os: str
    arch: str
    settings: Dict[str, Any] = field(default_factory=dict)

    @classmethod
    def from_data(cls, data: Mapping[str, Any]) -> "DaemonRequest":
        return cls(data.get("name", ""), data.get("os", ""), data.get("arch", ""), dict(data.get("settings") or {}))


class ProbeKind:
    """How the host finds out a daemon is ready."""

    IMMEDIATELY = "immediately"
    TCP = "tcp"
    LINE = "line"
    HTTP = "http"


@dataclass
class Ready(Model):
    """When a daemon is ready, within `timeout_seconds` (0 is ten). Build one with `immediately()`, `tcp(port)`, `on_line(text)` or
    `http(port, path)`."""

    probe: str = ProbeKind.IMMEDIATELY
    port: Optional[int] = None
    line: Optional[str] = None
    path: Optional[str] = None
    timeout_seconds: int = 0

    @classmethod
    def immediately(cls, *, timeout_seconds: int = 0) -> "Ready":
        """Ready once started; it has no port."""
        return cls(ProbeKind.IMMEDIATELY, timeout_seconds=timeout_seconds)

    @classmethod
    def tcp(cls, port: int, *, timeout_seconds: int = 0) -> "Ready":
        """Ready when `port` accepts a connection on loopback."""
        return cls(ProbeKind.TCP, port=port, timeout_seconds=timeout_seconds)

    @classmethod
    def on_line(cls, line: str, *, timeout_seconds: int = 0) -> "Ready":
        """Ready when the process writes a line matching `line` to its output, in which `{port}` stands for the digits of the
        port it announces (`listening on 127.0.0.1:{port}`); `{port}` in what the plan publishes is that port."""
        return cls(ProbeKind.LINE, line=line, timeout_seconds=timeout_seconds)

    @classmethod
    def http(cls, port: int, path: str, *, timeout_seconds: int = 0) -> "Ready":
        """Ready when a request for `path` on loopback at `port` is answered with a success."""
        return cls(ProbeKind.HTTP, port=port, path=path, timeout_seconds=timeout_seconds)

    @classmethod
    def from_data(cls, data: Mapping[str, Any]) -> "Ready":
        return cls(data["probe"], data.get("port"), data.get("line"), data.get("path"), int(data.get("timeout_seconds", 0)))


#: The waits, in milliseconds, before each start after a failure when a plan names none; the last repeats.
DEFAULT_BACKOFF_MS = (1000, 2000, 5000, 10000, 30000, 60000)


@dataclass
class Restart(Model):
    """When a daemon is started again: `on_failure` says whether a process that ends is, `backoff_ms` the waits before each start
    after a failure (the last repeats; none is `DEFAULT_BACKOFF_MS`) and `max` how many failures in a row it is tried after (none is
    without end)."""

    on_failure: bool = True
    backoff_ms: List[int] = field(default_factory=list)
    max: Optional[int] = None

    @classmethod
    def standard(cls) -> "Restart":
        """Started again after a failure, by the default backoff, without end."""
        return cls(True)

    @classmethod
    def never(cls) -> "Restart":
        """Not started again."""
        return cls(False)

    @classmethod
    def by(cls, backoff_ms: Sequence[int], max: Optional[int] = None) -> "Restart":
        """Started again after the waits `backoff_ms`, and given up on after `max` failures in a row."""
        return cls(True, list(backoff_ms), max)

    @classmethod
    def from_data(cls, data: Mapping[str, Any]) -> "Restart":
        return cls(bool(data["on_failure"]), list(data.get("backoff_ms") or []), data.get("max"))


@dataclass
class DaemonPlan(Model):
    """What to run: the `program` (as the system finds a command), its `args`, `env` beside the host's own (a value may be a secret
    or a template), `working_dir`, when it is `ready`, when it is started again (`restart`), how long it has to end after it is
    asked to (`stop_seconds`, 0 is five), the ids of the secrets the host makes at random once (`generate`), and what is in force
    while it is ready (`publishes`: `{port}` in any text is the port it announced; its daemons and services are ignored)."""

    program: str
    args: List[str] = field(default_factory=list)
    env: List[EnvOp] = field(default_factory=list)
    working_dir: Optional[str] = None
    ready: Ready = field(default_factory=Ready.immediately)
    restart: Restart = field(default_factory=Restart.standard)
    stop_seconds: int = 0
    generate: List[str] = field(default_factory=list)
    publishes: Contribution = field(default_factory=Contribution)

    @classmethod
    def from_data(cls, data: Mapping[str, Any]) -> "DaemonPlan":
        return cls(
            data["program"],
            list(data.get("args") or []),
            [EnvOp.from_data(each) for each in data.get("env") or []],
            data.get("working_dir"),
            Ready.from_data(data["ready"]),
            Restart.from_data(data["restart"]),
            int(data.get("stop_seconds", 0)),
            list(data.get("generate") or []),
            Contribution.from_data(data["publishes"]),
        )


class ExtensionContribution(WithForm, provide.Provider, kinds.ExtensionContribution, abstract=True):
    """Subclass it with `extension` (the key of `[ext.ID]`, 1 to 32 of `a-z`, `0-9`, `_`) and `title`, and override the methods for
    what the extension gives: `env`, `defaults`, `enforced`, `shared`, `services`, `daemons` and `needs`, each asked the
    `ContributeRequest` and answering a list (or, for the tables, a dict). A call may read through the lent reach (`host()`) and starts
    nothing that outlives it. Override `contribution(request)` to answer a whole `Contribution` instead."""

    extension: ClassVar[str]
    title: ClassVar[str]

    def info(self) -> ContributionInfo:
        """The description, from the class attributes."""
        return ContributionInfo(self.extension, self.title)

    def env(self, request: ContributeRequest) -> Sequence[EnvOp]:
        """The operations on environment variables."""
        return []

    def defaults(self, request: ContributeRequest) -> Mapping[str, Any]:
        """Settings below the person's canoa.cfg."""
        return {}

    def enforced(self, request: ContributeRequest) -> Mapping[str, Any]:
        """Settings above the person's canoa.cfg, shown read-only."""
        return {}

    def shared(self, request: ContributeRequest) -> Mapping[str, Any]:
        """Values other providers read, kept under `[ext.ID]` in the defaults layer."""
        return {}

    def services(self, request: ContributeRequest) -> Sequence[ServiceDecl]:
        """The host services the extension offers."""
        return []

    def daemons(self, request: ContributeRequest) -> Sequence[DaemonDecl]:
        """The processes the extension has the host keep."""
        return []

    def needs(self, request: ContributeRequest) -> Sequence[Need]:
        """What must be in place for the extension as a whole."""
        return []

    def contribution(self, request: ContributeRequest) -> Contribution:
        """The whole contribution, made of the methods above."""
        return Contribution(
            list(self.env(request)),
            dict(self.defaults(request)),
            dict(self.enforced(request)),
            dict(self.shared(request)),
            list(self.services(request)),
            list(self.daemons(request)),
            list(self.needs(request)),
        )

    def describe(self) -> ValueAnswer:
        return self.info().to_data()

    def contribute(self, request: Ref, reach: Lent[kinds.HostReach]) -> ValueAnswer:
        return self.contribution(ContributeRequest.from_data(_body(request, "contribute"))).to_data()


class HostDaemon(WithForm, provide.Provider, kinds.HostDaemon, abstract=True):
    """Subclass it, name it with the class keyword `id=` (the string a `DaemonDecl` gives as its `provider`), and override `program`
    and whichever of the others the daemon needs: `args`, `env`, `working_dir`, `ready`, `restart`, `stop_seconds`, `generate` and
    `publishes`. Each is asked the `DaemonRequest` every time the host starts the process. A program that wants to end with the host
    reads its standard input, which the host closes when it stops or dies. Override `build(request)` to answer a whole `DaemonPlan`."""

    @abstract
    def program(self, request: DaemonRequest) -> str:
        """The program, as the operating system finds a command."""
        raise NotImplementedError

    def args(self, request: DaemonRequest) -> Sequence[str]:
        """Its arguments."""
        return []

    def env(self, request: DaemonRequest) -> Sequence[EnvOp]:
        """What is set in its environment beside the host's own: a value may be a secret or a template."""
        return []

    def working_dir(self, request: DaemonRequest) -> Optional[str]:
        """Its working folder; the host's when none."""
        return None

    def ready(self, request: DaemonRequest) -> Ready:
        """When it is ready: at once by default."""
        return Ready.immediately()

    def restart(self, request: DaemonRequest) -> Restart:
        """When it is started again: after a failure, by the default backoff."""
        return Restart.standard()

    def stop_seconds(self, request: DaemonRequest) -> int:
        """How long it has to end after it is asked to; 0 is five."""
        return 0

    def generate(self, request: DaemonRequest) -> Sequence[str]:
        """The ids of the secrets the host makes at random, once, before it starts the process; hand one to it with
        `EnvOp.from_secret`."""
        return []

    def publishes(self, request: DaemonRequest) -> Contribution:
        """What is in force while the process is ready."""
        return Contribution()

    def build(self, request: DaemonRequest) -> DaemonPlan:
        """The whole plan, made of the methods above."""
        return DaemonPlan(
            self.program(request),
            list(self.args(request)),
            list(self.env(request)),
            self.working_dir(request),
            self.ready(request),
            self.restart(request),
            self.stop_seconds(request),
            list(self.generate(request)),
            self.publishes(request),
        )

    def plan(self, request: Ref, reach: Lent[kinds.HostReach]) -> ValueAnswer:
        return self.build(DaemonRequest.from_data(_body(request, "plan"))).to_data()
