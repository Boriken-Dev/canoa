"""`egress(id)`: one route of the host, for requests that must leave by it.

```python
from canoa_sdk import egress

corp = egress("corp")                      # an id the person's configuration shares with this provider
with corp.client() as client:              # pathapi's HTTPClient, sending by `corp` alone
    reply = client.request("GET", "https://intranet.example/list.json")
own = egress()                             # the route the call's scope uses: the same as `http.client()`
```

`host().egress(id)` is the same call. The host decides which routes a call may have. The one the scope uses is always there (no id, or its
own id); any other is there only when `[network.routes.ID] share_with` names the scope, and one that is not raises `UnknownEgressError`, as
one the host does not have does. A route that does not open raises `ConnectionError` and nothing is sent: no request falls back to a direct
one.

An egress lasts as long as the slot call it was made in; `close()` lets go of it sooner.
"""

from __future__ import annotations

from typing import Any, Dict

from guatiao.errors import GuatiaoError, NotFound

from .reach import _state, _wire

__all__ = ["Egress", "UnknownEgressError", "egress"]


class UnknownEgressError(LookupError):
    """The host will not give this call the route: it has none of that name, or the person did not share it with the call's scope."""


class Egress:
    """One route of the host: `id`, `title` and `route` (where requests leave by, as a sentence, never an address with a secret)."""

    def __init__(self, handle: Any, info: Dict[str, Any]) -> None:
        self._handle = handle
        self.id = str(info.get("id", ""))
        self.title = str(info.get("title", ""))
        self.route = str(info.get("route", ""))

    def _live(self) -> Any:
        if self._handle is None:
            raise UnknownEgressError(f"the egress {self.id or '(own)'} is closed")
        return self._handle

    def transport(self) -> Any:
        """A pathapi transport that sends by this route (needs the `host` extra)."""
        from .reach.http import PathapiTransport

        return PathapiTransport(self._live())

    def syshttp_transport(self) -> Any:
        """A syshttp transport that sends by this route (needs the `http` extra)."""
        from .reach.http import SyshttpTransport

        return SyshttpTransport(self._live())

    def client(self, **options: Any) -> Any:
        """A `pathapi.http.HTTPClient` that sends by this route (needs the `host` extra); `options` are the client's own."""
        from pathapi.http import HTTPClient

        return HTTPClient(self.transport(), **options)

    def syshttp_client(self, **options: Any) -> Any:
        """A `syshttp.client.HTTPClient` that sends by this route (needs the `http` extra)."""
        from syshttp.client import HTTPClient

        return HTTPClient(self.syshttp_transport(), **options)

    def close(self) -> None:
        """Lets go of the egress before the call ends. A request made after raises `UnknownEgressError`."""
        handle, self._handle = self._handle, None
        destroy = getattr(handle, "destroy", None)
        if callable(destroy):
            try:
                destroy()
            except GuatiaoError:
                pass

    def __enter__(self) -> "Egress":
        return self

    def __exit__(self, *exc_info: Any) -> None:
        self.close()

    def __repr__(self) -> str:
        return f"<Egress {self.id!r}>"


def egress(id: str = "") -> Egress:
    """The egress `id` for the call in progress; none names the one the call's scope uses. `UnknownEgressError` when the host will not
    give it: it has no such route, or the person did not share it with this call's scope."""
    try:
        handle = _state.current().egress(id)
    except NotFound as error:
        raise UnknownEgressError(str(getattr(error, "message", "") or error)) from None
    except GuatiaoError as error:
        translated = _wire.translate(error)
        if isinstance(translated, FileNotFoundError):
            raise UnknownEgressError(str(translated.strerror or translated)) from None
        raise translated from None
    try:
        made = Egress(handle, _wire.plain(handle.describe()))
    except GuatiaoError as error:
        destroy = getattr(handle, "destroy", None)
        if callable(destroy):
            destroy()
        raise _wire.translate(error) from None
    try:
        _state.hold(made.close)
    except RuntimeError:
        pass
    return made
