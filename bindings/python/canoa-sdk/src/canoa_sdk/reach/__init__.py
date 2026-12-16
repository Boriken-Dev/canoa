"""What a provider's slot reaches through the host: `host()` (this machine), `env(name)` (an environment) and the HTTP client.

The host lends each slot call a `host_reach` as the slot's last argument; the base classes keep it for the call and these functions use it,
so a provider's methods name neither the argument nor the call in progress. The libraries behind them are optional: `pip install
"canoa-sdk[host]"` (hostctl and pathapi) for `host()`, `env()` and `canoa_sdk.http.client()`, and `"canoa-sdk[http]"` (syshttp) for
`canoa_sdk.http.syshttp_client()`. Importing this package imports neither.
"""

from __future__ import annotations

from typing import Any, List, Optional

from ._state import bound, current
from ._wire import PlaceInfo, ReachScope, call, place_list

__all__ = ["PlaceInfo", "ReachScope", "UnknownPlaceError", "bound", "current", "env", "host", "places", "scope"]


class UnknownPlaceError(LookupError):
    """`env(name)` named an environment this host does not have."""


def scope() -> ReachScope:
    """Where the call was made for, including `account_http_version` when the host offers origin-scoped account HTTP."""
    return ReachScope.of(call("scope"))


def places() -> List[PlaceInfo]:
    """Every place a call may name: `here` first, then the host's environments in its order."""
    return place_list()


def host() -> Any:
    """This machine, as a `hostctl` host: `.path(...)`, `.run(...)`, `.spawn(...)` and `.info()`. Always `here`, even when the session runs elsewhere."""
    from .system import open_place

    return open_place("here")


def env(name: Optional[str] = None) -> Any:
    """The environment `name`, as a `hostctl` host; without a name, the one the call's scope runs in (the session's). `UnknownPlaceError`
    when the host has no such environment."""
    from .system import open_place

    place = name if name is not None else scope().place
    return open_place(place)
