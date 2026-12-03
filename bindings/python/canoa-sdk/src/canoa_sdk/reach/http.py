"""HTTP through the host: pathapi and syshttp transports over the reach's `fetch` and `begin`.

The request leaves by the route the call's scope selected (the host's network, an account's route, a session's), with the proxy and the
client certificates the person configured, and never directly when that route does not open. Needs the `host` extra for
`PathapiTransport` (pathapi) and the `http` extra for `SyshttpTransport` (syshttp). A reply streamed from `begin` is read from the
host as it comes, so it is read and closed within the slot call that made the request.
"""

from __future__ import annotations

import errno
import os
import ssl
from typing import Any, Dict, Iterable, List, Optional, Tuple

from guatiao.errors import GuatiaoError

from ._wire import call, translate
from ._state import current

__all__ = ["PathapiTransport", "SyshttpTransport", "TRANSPORT_NAMES", "use_as_default"]

#: What `use_as_default()` sets, by variable.
TRANSPORT_NAMES = {
    "SYSHTTP_DEFAULT_TRANSPORT": "canoa_sdk.reach.http:SyshttpTransport",
    "PATHAPI_HTTP_TRANSPORT": "canoa",
}

_CHUNK = 64 * 1024
_SLICE_MS = 1000


def _contract(error: BaseException) -> BaseException:
    """`error` as a transport may raise it: a timeout, a connection or TLS failure, a `ValueError`, or `OSError(EIO|EFBIG)`."""
    if isinstance(error, (TimeoutError, ConnectionError, ssl.SSLError, ValueError)):
        return error
    if isinstance(error, OSError) and error.errno in (errno.EIO, errno.EFBIG):
        return error
    return OSError(errno.EIO, str(getattr(error, "strerror", None) or error))


def _milliseconds(seconds: Optional[float]) -> Optional[int]:
    return None if seconds is None else max(1, int(round(seconds * 1000)))


class _Body:
    """The body of a reply the host is still sending: `read(amount)` (empty at the end) and `close()`."""

    def __init__(self, exchange: Any) -> None:
        self._exchange = exchange
        self._ended = False

    def _some(self, size: int) -> Optional[bytes]:
        """What came within a moment (empty when nothing did), or `None` once the body has ended."""
        buffer = bytearray(size)
        try:
            count = int(self._exchange.read(buffer, _SLICE_MS))
        except GuatiaoError as error:
            raise _contract(translate(error)) from None
        if count < 0:
            self._ended = True
            return None
        return bytes(buffer[:count])

    def read(self, amount: int = -1) -> bytes:
        if self._ended or self._exchange is None or amount == 0:
            return b""
        if amount is None or amount < 0:
            pieces: List[bytes] = []
            while True:
                piece = self._some(_CHUNK)
                if piece is None:
                    return b"".join(pieces)
                pieces.append(piece)
        while True:
            piece = self._some(min(amount, _CHUNK))
            if piece is None:
                return b""
            if piece:
                return piece

    def close(self) -> None:
        exchange, self._exchange = self._exchange, None
        if exchange is None:
            return
        if not self._ended:
            try:
                exchange.cancel()
            except GuatiaoError:
                pass
        destroy = getattr(exchange, "destroy", None) or getattr(exchange, "close", None)
        if destroy is not None:
            try:
                destroy()
            except (GuatiaoError, ValueError):
                pass


def _chunks(body: Any) -> Iterable[bytes]:
    """The pieces of a request body that is not in memory: a file, a list of bytes or an iterable of them."""
    read = getattr(body, "read", None)
    if callable(read):
        while True:
            piece = read(_CHUNK)
            if not piece:
                return
            yield bytes(piece)
    else:
        for piece in body:
            yield bytes(piece)


class _ReachTransport:
    """One request through the reach, no redirect, no credential, no retry: the contract of a pathapi or syshttp transport.

    It sends by the route of the call's scope, or by `via` when one is given: an egress the host handed out (`canoa_sdk.egress`).
    """

    def __init__(self, via: Any = None) -> None:
        self._via = via

    def _invoke(self, name: str, request: Dict[str, Any]) -> Any:
        if self._via is None:
            return call(name, request)
        from ._wire import plain

        try:
            return plain(getattr(self._via, name)(request))
        except GuatiaoError as error:
            raise translate(error) from None

    #: The library's own `prepare_request` and `HTTPResponse`, set by each subclass.
    def _prepare(self, method: str, url: str, headers: Dict[str, str], body: Any, timeout: Any) -> Any:
        raise NotImplementedError

    def _response(self, head: Dict[str, Any], body: Any, decode: bool) -> Any:
        raise NotImplementedError

    def _limit(self) -> int:
        raise NotImplementedError

    def send(
        self,
        method: str,
        url: str,
        *,
        headers: Any,
        body: Any = None,
        timeout: Any = (10, 60),
        stream: bool = False,
    ) -> Any:
        prepared = self._prepare(method, url, headers, body, timeout)
        connect, read = prepared.timeout
        request: Dict[str, Any] = {
            "method": prepared.method,
            "url": prepared.url,
            "headers": [{"name": name, "value": value} for name, value in prepared.headers.items()],
            "max_redirects": 0,
            "decode": False,
        }
        for key, seconds in (("connect_timeout_ms", connect), ("read_timeout_ms", read)):
            if seconds is not None:
                request[key] = _milliseconds(seconds)
        length = next((v for k, v in prepared.headers.items() if k.lower() == "content-length"), None)
        if length is not None:
            request["body_length"] = int(length)
        content = prepared.body
        if isinstance(content, (list, tuple)):
            content = b"".join(bytes(piece) for piece in content)
        try:
            if not stream and (content is None or isinstance(content, (bytes, bytearray, memoryview))):
                if content is not None:
                    request["body"] = bytes(content)
                request["max_reply_bytes"] = self._limit()
                reply = self._invoke("fetch", request)
                return self._response(reply["head"], bytes(reply.get("body") or b""), prepared.decode)
            exchange = self._invoke("begin", request)
            try:
                if content is not None:
                    pieces = [bytes(content)] if isinstance(content, (bytes, bytearray, memoryview)) else _chunks(content)
                    for piece in pieces:
                        while piece:
                            taken = int(exchange.write(piece))
                            piece = piece[taken:]
                head = call_on(exchange, "finish")
            except BaseException:
                _Body(exchange).close()
                raise
        except GuatiaoError as error:
            raise _contract(translate(error)) from None
        except OSError as error:
            raise _contract(error) from None
        response = self._response(head, _Body(exchange), prepared.decode)
        return response if stream else response.buffered()

    def close(self) -> None:
        return None

    def __enter__(self) -> "_ReachTransport":
        return self

    def __exit__(self, *exc_info: Any) -> None:
        self.close()


def call_on(handle: Any, name: str) -> Any:
    """`name` on an object the reach handed out, its answer as plain data."""
    from ._wire import plain

    return plain(getattr(handle, name)())


def _pairs(head: Dict[str, Any]) -> List[Tuple[str, str]]:
    return [(item["name"], item["value"]) for item in head.get("headers") or ()]


class PathapiTransport(_ReachTransport):
    """A `pathapi.http` transport: `pathapi.http.HTTPClient(PathapiTransport())`, or `canoa_sdk.http.client()`."""

    def __init__(self, via: Any = None) -> None:
        super().__init__(via)
        try:
            from pathapi import http as _http
        except ImportError as error:  # pragma: no cover - the message is the test
            raise ImportError('the HTTP client needs pathapi: pip install "canoa-sdk[host]"') from error
        self._http = _http

    def _prepare(self, method: str, url: str, headers: Dict[str, str], body: Any, timeout: Any) -> Any:
        return self._http.prepare_request(method, url, headers=headers, body=body, timeout=timeout)

    def _response(self, head: Dict[str, Any], body: Any, decode: bool) -> Any:
        return self._http.HTTPResponse(head["status"], head.get("reason", ""), _pairs(head), head["url"], body, decode=decode)

    def _limit(self) -> int:
        return int(getattr(self._http, "MAX_REPLY_BYTES"))


class SyshttpTransport(_ReachTransport):
    """A `syshttp.client` transport: `syshttp.client.HTTPClient(SyshttpTransport())`, or `canoa_sdk.http.syshttp_client()`."""

    def __init__(self, via: Any = None) -> None:
        super().__init__(via)
        try:
            from syshttp import client as _client
        except ImportError as error:  # pragma: no cover - the message is the test
            raise ImportError('the syshttp client needs syshttp: pip install "canoa-sdk[http]"') from error
        self._client = _client

    def _prepare(self, method: str, url: str, headers: Dict[str, str], body: Any, timeout: Any) -> Any:
        return self._client.prepare_request(method, url, headers=headers, body=body, timeout=timeout)

    def _response(self, head: Dict[str, Any], body: Any, decode: bool) -> Any:
        return self._client.HTTPResponse(head["status"], head.get("reason", ""), _pairs(head), head["url"], body, decode=decode)

    def _limit(self) -> int:
        return int(getattr(self._client, "MAX_REPLY_BYTES"))


def _variables() -> Dict[str, str]:
    """The variables `use_as_default()` sets, by the name each library reads them under: syshttp's is read under the prefix its
    `SYSHTTP_PREFIX` names (an embedding program's own), so the name is the one its `HTTPEnv` looks for first."""
    names = dict(TRANSPORT_NAMES)
    value = names.pop("SYSHTTP_DEFAULT_TRANSPORT")
    try:
        from syshttp.env import HTTPEnv

        env = HTTPEnv()
        if env.find("SYSHTTP_DEFAULT_TRANSPORT") is None:
            names[env.name("SYSHTTP_DEFAULT_TRANSPORT")] = value
    except ImportError:
        names["SYSHTTP_DEFAULT_TRANSPORT"] = value
    return names


def use_as_default() -> Dict[str, str]:
    """Makes the clients that name no transport use the host's: sets syshttp's `SYSHTTP_DEFAULT_TRANSPORT` (read by its `HTTPClient()` and
    `fetch()`; under `SYSHTTP_PREFIX`'s prefix when that is set) and `PATHAPI_HTTP_TRANSPORT` (pathapi's `HTTPClient()`) unless the process
    already sets them. The second names a transport by its entry point, so it takes effect for an installed canoa-sdk. Nothing calls
    this at import: the interpreter is shared with other libraries.

    Returns the variables it set. Only code that builds its own `HTTPClient` is affected; `urllib`, `requests` and sockets are left as they are.
    """
    changed: Dict[str, str] = {}
    for name, value in _variables().items():
        if name not in os.environ:
            os.environ[name] = value
            changed[name] = value
    return changed
