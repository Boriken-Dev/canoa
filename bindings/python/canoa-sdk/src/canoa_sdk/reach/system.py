"""The `canoa` scheme of hostctl: a place the host reaches, as a hostctl `Host` with `path()`, `run()`, `spawn()` and `info()`.

`canoa:` is the scope's default place, `canoa://here` this machine and `canoa://NAME` the environment `NAME`. Needs the `host` extra
(hostctl and pathapi). A host holds no reach: it looks the one lent to the call in progress up each time it runs something, so a host
made in one slot call is useful in the next, and raises `RuntimeError` where no call is in progress.
"""

from __future__ import annotations

import threading
from typing import Any, Dict, Optional, Tuple
from urllib.parse import quote, unquote

try:
    from hostctl import (
        ExecutorProvider,
        HostInfo,
        PathProvider,
        PosixHost,
        SystemConfig,
        WindowsHost,
        strict_uri_query,
    )
    from hostctl.provider import ProviderProbe
except ImportError as error:  # pragma: no cover - the message is the test
    raise ImportError('host() and env() need hostctl: pip install "canoa-sdk[host]"') from error

from . import UnknownPlaceError, scope
from ._wire import PlaceInfo, place_list
from .path import path_class
from .process import ReachExecutor

__all__ = ["CanoaConfig", "CanoaHost", "CanoaWindowsHost", "canoa_providers", "open_place"]

#: What the reach's files do not offer: hard links, and ownership.
_PATH_CAPABILITIES = PathProvider.DEFAULT_CAPABILITIES - {"hardlink_to", "chown"}


def place_info(name: str) -> PlaceInfo:
    """The place `name` (`""` for the scope's default) as the reach lists it; `UnknownPlaceError` when there is none."""
    wanted = name or scope().place
    for info in place_list():
        if info.name == wanted:
            return info
    raise UnknownPlaceError(f"this host has no environment {wanted}")


class CanoaExecutorProvider(ExecutorProvider):
    """Runs programs in a place; `spawn` starts a persistent one, on a terminal when asked."""

    def __init__(self, executor: ReachExecutor) -> None:
        self.transport = None
        super().__init__("canoa", executor, capabilities={"args", "cwd", "env", "spawn", "tty"})

    def probe(self) -> Any:
        return ProviderProbe("available", capabilities=self.capabilities)

    def spawn(self, *cmds: Any, **options: Any) -> Any:
        return self.executor.spawn(*cmds, **options)  # type: ignore[attr-defined]

    def close(self) -> None:
        return None


class CanoaPathProvider(PathProvider):
    """Paths in a place."""

    def __init__(self, info: PlaceInfo) -> None:
        cls = path_class(info.paths)
        place = info.name
        super().__init__("canoa", lambda *segments: cls(*segments, place=place), capabilities=_PATH_CAPABILITIES)

    def probe(self) -> Any:
        return ProviderProbe("available", capabilities=self.capabilities)

    def close(self) -> None:
        return None


def canoa_providers(host: Any) -> Tuple[Optional[ExecutorProvider], Optional[PathProvider]]:
    """The `canoa` provider descriptor: the executor and path providers of `host`'s place (`None` for a part the place does not offer)."""
    info: PlaceInfo = host.place_info
    windows = info.paths == "windows"
    executor = (
        CanoaExecutorProvider(ReachExecutor(info.name, "powershell" if windows else "sh")) if info.exec else None
    )
    return executor, (CanoaPathProvider(info) if info.files else None)


class CanoaConfig(SystemConfig, schemes=("canoa",)):
    """`canoa:`, `canoa://here` and `canoa://NAME`. A URI carries no credential and no address: the host's own configuration says
    where a place is."""

    uri_scheme = "canoa"
    uri_credentials = ()

    def __init__(self, place: str = "here", **options: Any) -> None:
        super().__init__(place or "here", **options)
        #: The name a call names; `""` is the scope's default place.
        self.place = place

    @property
    def connection_uri(self) -> str:
        head = "canoa:" if not self.place else f"canoa://{quote(self.place, safe='')}"
        query = super().connection_uri.partition("?")[2]
        return f"{head}?{query}" if query else head

    @classmethod
    def _from_parsed_uri(cls, parsed: Any, **credentials: Any) -> "CanoaConfig":
        if credentials:
            raise ValueError("a canoa: host takes no credential")
        strict_uri_query(parsed, ())
        return cls(unquote(parsed.netloc) or unquote(parsed.path))

    def _create_host(self) -> Any:
        info = place_info(self.place)
        family = CanoaWindowsHost if info.paths == "windows" else CanoaHost
        return family(
            self,
            place_info=info,
            info=HostInfo(os_family=info.paths, os_name=info.os or None, architecture=info.arch or None),
        )


class _CanoaHostMixin:
    config_type = CanoaConfig
    provider_resolvers = {"canoa": canoa_providers}

    def default_providers(self) -> Tuple[Tuple[str, ...], Tuple[str, ...]]:
        return ("canoa",), ("canoa",)

    def services(self) -> Any:
        """The host services extensions declare (`name`, `kind`, `provider`, `title`, `extension`), whatever place this is."""
        from .. import services

        return services.services()

    def service(self, name: str, kind: Any = None) -> Any:
        """The provider an extension declares under `name`, bound as `kind` (a client class, a kind class or a name; the service's own
        kind by default): see `canoa_sdk.service`."""
        from .. import services

        return services.service(name, kind)

    def providers_of(self, kind: Any) -> Any:
        """Every provider the host has loaded that serves `kind`: see `canoa_sdk.providers_of`."""
        from .. import services

        return services.providers_of(kind)

    def provider(self, kind: Any, id: str) -> Any:
        """The loaded provider `id`, bound as `kind`: see `canoa_sdk.provider`."""
        from .. import services

        return services.provider(kind, id)

    def secret(self, id: str) -> str:
        """The value of the secret `id` of the host's store, if the host lets this call read it: see `canoa_sdk.read_secret`."""
        from ..held_secret import read_secret

        return read_secret(id)

    def egress(self, id: str = "") -> Any:
        """The egress `id`, one route of the host to send requests by (no id: the one the call's scope uses): see `canoa_sdk.egress`."""
        from ..egress import egress

        return egress(id)


class CanoaHost(_CanoaHostMixin, PosixHost):  # type: ignore[misc]
    """A place whose paths are POSIX."""

    def __init__(self, config: Any = None, *, place_info: PlaceInfo, **options: Any) -> None:
        #: The reach's description of the place, read when the host was made.
        self.place_info = place_info
        super().__init__(config, **options)


class CanoaWindowsHost(_CanoaHostMixin, WindowsHost):  # type: ignore[misc]
    """A place whose paths are Windows'."""

    def __init__(self, config: Any = None, *, place_info: PlaceInfo, **options: Any) -> None:
        self.place_info = place_info
        super().__init__(config, **options)


_HOSTS: Dict[str, Any] = {}
_LOCK = threading.Lock()


def open_place(name: str) -> Any:
    """The hostctl host of the place `name` (`""` for the scope's default); one per place, made at the first use."""
    info = place_info(name)
    with _LOCK:
        found = _HOSTS.get(info.name)
        if found is None:
            found = _HOSTS[info.name] = CanoaConfig(info.name).open()
        return found


def forget_hosts() -> None:
    """Drops the hosts made so far, so the next `host()` or `env()` describes its place again (a test that changes what the reach says)."""
    with _LOCK:
        _HOSTS.clear()
