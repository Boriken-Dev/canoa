"""HTTP for a provider, through the host's configured network.

`client()` is pathapi's `HTTPClient` and `syshttp_client()` syshttp's, each over a transport that sends through the host: the route the
call's scope selected (the host's network, an account's route, a session's), the proxy and the client certificates the person configured.
Call them inside a slot, and finish with the response there. `use_as_default()` is the opt-in for code that builds its own client.
Python's `urllib`, `socket` and the rest of the standard library are not touched.

```python
from canoa_sdk import http

with http.client() as client:
    reply = client.request("GET", "https://example.org/list.json")
```
"""

from __future__ import annotations

from typing import Any

from .reach.http import PathapiTransport, SyshttpTransport, use_as_default

__all__ = ["PathapiTransport", "SyshttpTransport", "client", "fetch", "syshttp_client", "use_as_default"]


def client(**options: Any) -> Any:
    """A `pathapi.http.HTTPClient` that sends through the host (needs the `host` extra). `options` are the client's own (`headers`,
    `timeout`, `deadline`, `user_agent`)."""
    transport = PathapiTransport()
    from pathapi.http import HTTPClient

    return HTTPClient(transport, **options)


def syshttp_client(**options: Any) -> Any:
    """A `syshttp.client.HTTPClient` that sends through the host (needs the `http` extra): cookies, tokens, retries and the rest of
    syshttp's client over the host's transport. `options` are the client's own, except the ones that configure a transport of its
    own (`proxymap`, `ssl_context`, `proxy_ssl_context`, `verify`), which the host's network decides."""
    transport = SyshttpTransport()
    from syshttp.client import HTTPClient

    return HTTPClient(transport, **options)


def fetch(url: str, method: str = "GET", **options: Any) -> Any:
    """`syshttp.fetch(url, method, ...)` through the host: one request and its whole reply (needs the `http` extra)."""
    transport = SyshttpTransport()
    from syshttp.client import fetch as _fetch

    return _fetch(url, method, transport=transport, **options)
