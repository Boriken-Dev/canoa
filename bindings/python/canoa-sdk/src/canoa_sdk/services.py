"""Calling the providers the host has loaded, and the host services extensions declare, from a provider's slot.

```python
from canoa_sdk import providers_of, service
from canoa_mail_sdk import MailBackendClient

for provider in providers_of(MailBackendClient):       # every loaded provider of `mail_backend`
    if provider.available():
        info = provider.client().describe()
backend = service("mail", MailBackendClient)            # the provider an extension declares under the name `mail`
```

Both go through what the host already offers a library: `host_reach.services()` names a service (`kind` and `provider`), and Guatiao's
`guatiao.host` finds the provider and binds it as the kind. A call made from a slot works while that call lasts: the pin each lookup
takes on the other provider's library, and each object it answers, are given back when the slot returns, so a call that is
abandoned cannot keep a library loaded. Look a peer up from a slot, on every call, never when the module loads.

A `Client` calls the provider's table the way its kind says: a slot whose last argument is the lent `host_reach` is given the one lent
to the slot running, a plain answer comes back as plain data, an object it hands over is a client of its own kind, and a slot the
provider left unfilled runs the kind's default (written out in the generated client, `Unsupported` otherwise).
"""

from __future__ import annotations

import inspect
from typing import Any, Callable, Dict, Iterable, List, Optional, Sequence, Type, Union

from guatiao.errors import NotFound, Unsupported

from .reach import _state, _wire

__all__ = ["Client", "Provider", "UnknownProviderError", "UnknownServiceError", "provider", "providers_of", "register", "service", "services"]


class UnknownServiceError(LookupError):
    """No extension declares the service."""


#: The kind classes Guatiao binds by kind name: `canoa_sdk.kinds` and every module `register` was given.
_KINDS: Dict[str, Any] = {}
#: The client class of each kind name that has one.
_CLIENTS: Dict[str, "Type[Client]"] = {}


def register(*modules: Any) -> None:
    """Teaches `service` and `providers_of` the kind classes of generated modules (`kinds.py`) and the clients of `Client` subclasses
    (`consumers.py`) given by name. An extension's SDK calls it for its own modules when it is imported."""
    for module in modules:
        members = [module] if inspect.isclass(module) else list(vars(module).values())
        for member in members:
            if not inspect.isclass(member):
                continue
            if issubclass(member, Client) and member is not Client:
                if member.kind is not None:
                    _CLIENTS[_kind_name(member.kind)] = member
                    _KINDS.setdefault(_kind_name(member.kind), member.kind)
            else:
                spec = getattr(member, "kind", None)
                name = getattr(spec, "name", None)
                if isinstance(name, str) and hasattr(spec, "methods"):
                    _KINDS.setdefault(name, member)


def _own_kinds() -> None:
    from . import kinds

    register(kinds)


def _kind_name(kind: Any) -> str:
    if isinstance(kind, str):
        return kind
    if inspect.isclass(kind) and issubclass(kind, Client):
        if kind.kind is None:
            raise TypeError(f"{kind.__name__} names no kind")
        return _kind_name(kind.kind)
    name = getattr(getattr(kind, "kind", None), "name", None)
    if isinstance(name, str):
        return name
    raise TypeError(f"{kind!r} is not a kind: a kind's name, its class from a generated kinds module, or a client class")


def _protocol(kind: Any) -> Any:
    """The kind class Guatiao binds `kind` (a name, a kind class or a client class) as."""
    if inspect.isclass(kind) and issubclass(kind, Client):
        if kind.kind is None:
            raise TypeError(f"{kind.__name__} names no kind")
        return kind.kind
    if not isinstance(kind, str):
        return kind
    _own_kinds()
    try:
        return _KINDS[kind]
    except KeyError:
        raise LookupError(
            f"no kind class is known for {kind!r}: import the SDK of the extension that defines it, or pass the kind class"
        ) from None


def _host() -> Any:
    """Guatiao's host services for the library whose code is calling. A test replaces it."""
    from guatiao import host

    return host.services()


def _give_back(thing: Any) -> None:
    """Gives back the pin a view or a bound table holds, now rather than when it is collected."""
    finalizer = getattr(getattr(thing, "_hold", None), "_finalizer", None)
    if callable(finalizer):
        finalizer()


def _lend(reach: Any) -> Any:
    """The reach a slot was lent, as an argument to lend to another provider's slot.

    Guatiao's Python binding serves any value that is not one of its own objects as an implementation of the kind, so a `Remote` it handed
    this slot (a lent object is a `Remote`) would be asked for every slot of `host_reach`. An `Object` over the same table is lent as it is:
    the host's, for the call. `_disarm` ends it without destroying anything, which the host owns.
    """
    table, size, ctx = getattr(reach, "_table_ptr", None), getattr(reach, "size", None), getattr(reach, "ctx", None)
    spec = getattr(reach, "kind", None)
    if table is None or size is None or spec is None:
        return reach  # a stand-in, or an object this side owns already
    from guatiao import _abi
    from guatiao.kinds import _spec

    if isinstance(reach, _spec.Object):
        return reach
    return _spec.Object(spec, _abi.Object(table, size, ctx))


def _disarm(lent: Any, reach: Any) -> None:
    """Lets go of what `_lend` made without calling `destroy` on the host's reach."""
    if lent is not reach and hasattr(lent, "_release"):
        try:
            lent._release()
        except Exception:
            pass


def _keep(release: Callable[[], None]) -> None:
    try:
        _state.hold(release)
    except RuntimeError:
        # Outside a slot there is no host call to end: the pin goes when the collector reaches it, as Guatiao's own do.
        pass


class Client:
    """A provider of one kind, called. Subclass it with `kind=` (a generated kind class) to write the slots' signatures; without a
    subclass any slot of the kind is called by its name."""

    kind: Any = None

    def __init_subclass__(cls, kind: Any = None, **keywords: Any) -> None:
        super().__init_subclass__(**keywords)
        if kind is not None:
            cls.kind = kind

    def __init__(self, remote: Any) -> None:
        self._remote = remote

    @property
    def remote(self) -> Any:
        """The Guatiao handle itself: its slots take and answer Guatiao's own types."""
        return self._remote

    def has(self, slot: str) -> bool:
        """Whether the provider fills the slot (one it does not fill runs the kind's default)."""
        return bool(self._remote.has(slot))

    def __getattr__(self, name: str) -> Any:
        remote = self.__dict__.get("_remote")
        spec = getattr(remote, "kind", None)
        if spec is None or name.startswith("_") or name not in getattr(spec, "_by_name", {}):
            raise AttributeError(name)
        return lambda *args: self._invoke(name, *args)

    def _invoke(self, slot: str, *args: Any) -> Any:
        remote = self._remote
        method = remote.kind._by_name[slot]
        if not remote.has(slot):
            default = getattr(self, f"_default_{slot}", None)
            if default is None:
                raise Unsupported(f"this provider has no `{slot}`")
            return default(*args)
        given = list(args)
        reach = lent = None
        if method.args and getattr(getattr(method.args[-1], "kind", None), "name", None) == "host_reach":
            reach = _state.current()
            lent = _lend(reach)
            given.append(lent)
        try:
            answer = getattr(remote, slot)(*given)
        finally:
            _disarm(lent, reach)
        return self._answered(method, answer)

    def _answered(self, method: Any, answer: Any) -> Any:
        returns = getattr(method, "returns", None)
        if answer is None or returns is None:
            return answer
        if hasattr(answer, "destroy") and hasattr(answer, "kind"):
            _keep(answer.destroy)
            made = _CLIENTS.get(answer.kind.name, Client)
            return made(answer)
        return _wire.plain(answer)

    def __repr__(self) -> str:
        return f"<{type(self).__name__} {getattr(getattr(self._remote, 'kind', None), 'name', '?')}>"


class Provider:
    """A provider the host has loaded: what it declares, and whether it can run. `client()` calls it."""

    def __init__(self, view: Any, kind: Any = None) -> None:
        self._view = view
        self._kind = kind

    @property
    def key(self) -> str:
        """The id the host files it under."""
        return str(self._view.key)

    @property
    def kinds(self) -> Sequence[str]:
        """The kinds it serves."""
        return tuple(self._view.kinds)

    @property
    def display_name(self) -> str:
        return str(self._view.display_name)

    @property
    def version(self) -> str:
        return str(self._view.version)

    def serves(self, kind: Any) -> bool:
        return bool(self._view.serves(_kind_name(kind)))

    def why_not(self) -> Optional[str]:
        """Why it cannot run here, or `None`; asked of the provider each time."""
        return self._view.why_not()

    def available(self) -> bool:
        return self.why_not() is None

    def client(self, kind: Any = None) -> Client:
        """The provider as `kind` (a client class, a kind class or a kind's name); the kind it was listed for when none is given."""
        wanted = kind if kind is not None else self._kind
        if wanted is None:
            raise TypeError(f"{self.key}: name the kind to call it as")
        return _bind(self._view, wanted)

    def __repr__(self) -> str:
        return f"<Provider {self.key} {list(self.kinds)}>"


def _bind(view: Any, kind: Any) -> Client:
    protocol = _protocol(kind)
    remote = _host().bind(view, protocol)
    _keep(lambda: _give_back(remote))
    name = _kind_name(kind)
    if inspect.isclass(kind) and issubclass(kind, Client):
        return kind(remote)
    return _CLIENTS.get(name, Client)(remote)


def providers_of(kind: Any) -> List[Provider]:
    """Every provider the host has loaded that serves `kind`, in the host's order, those that cannot run here included (ask
    `available()`). `kind` is a client class, a kind class or a kind's name."""
    protocol = _protocol(kind)
    views = _host().list(protocol)
    for view in views:
        _keep(lambda view=view: _give_back(view))
    return [Provider(view, kind) for view in views]


class UnknownProviderError(LookupError):
    """The host has no loaded provider of that id, or it does not serve the kind."""


def provider(kind: Any, id: str) -> Client:
    """The loaded provider `id`, bound as `kind` (a client class, a kind class or a kind's name). `UnknownProviderError` when the host has
    no such provider or it does not serve `kind`. An egress is not found this way: the host gives those out by `egress(id)`, for the
    scope of the call."""
    _state.current()
    wanted = _kind_name(kind)
    try:
        view = _host().get(id)
    except Exception as error:
        raise UnknownProviderError(f"the host has no provider {id}: {error}") from None
    _keep(lambda: _give_back(view))
    if wanted not in tuple(view.kinds):
        raise UnknownProviderError(f"the provider {id} does not serve {wanted}")
    return _bind(view, kind)


def services() -> List[Dict[str, Any]]:
    """The host services extensions declare, as the host chose them: `name`, `kind`, `provider`, `title` and `extension` of each."""
    return list(_wire.call("services"))


def service(name: str, kind: Any = None) -> Client:
    """The provider the extension declares under `name`, bound as `kind`: a client class, a kind class or a kind's name, and the
    kind the service declares when none is given. `UnknownServiceError` when no extension declares `name`; `TypeError` when the
    service is of another kind."""
    try:
        offer = _wire.call("service", name)
    except FileNotFoundError as error:
        raise UnknownServiceError(f"no service {name}") from error
    declared = str(offer["kind"])
    wanted = kind if kind is not None else declared
    if _kind_name(wanted) != declared:
        raise TypeError(f"the service {name} is a {declared}, not a {_kind_name(wanted)}")
    view = _host().get(str(offer["provider"]))
    _keep(lambda: _give_back(view))
    try:
        return _bind(view, wanted)
    except NotFound as error:
        raise UnknownServiceError(f"the service {name} names a provider that serves no {declared}") from error
