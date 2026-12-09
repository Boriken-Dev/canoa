"""The `sdk_provider` kind: a vendor's client for an account type, opened over the HTTP the host lends.

```python
class VendorClient(SdkProvider):
    def describe(self): return {"title": "Vendor client"}
    def open(self, request, http): return VendorSdk(http)
```

`describe` answers what the client is and implements, with nothing run and no connection opened. `open` returns a `kinds.Sdk`
over `http` (a `kinds.LentHttp`), which the provider owns from then on and destroys.
"""

from __future__ import annotations

import json
import uuid
from typing import Any, Mapping

from guatiao import Ref, provide
from guatiao.errors import Unsupported
from guatiao.kinds import Lent, Taken, ValueAnswer

from . import kinds
from ._provider import WithForm, abstract

__all__ = ["LentClient", "LentReply", "LentStream", "Multipart", "Sdk", "SdkProvider"]


class SdkProvider(WithForm, provide.Provider, kinds.SdkProvider, abstract=True):
    """Subclass it and implement `describe` and `open`."""

    @abstract
    def describe(self) -> ValueAnswer:
        raise Unsupported("describe is not implemented")

    @abstract
    def open(self, request: Ref, http: Taken[kinds.LentHttp], reach: Lent[kinds.HostReach]) -> kinds.Sdk:
        raise Unsupported("open is not implemented")


class Sdk(kinds.Sdk):
    """An opened client, answered by `SdkProvider.open`. Override the operations `describe` declared; the others refuse with
    `Unsupported`, and the host asks only a declared one."""

    def models(self) -> ValueAnswer:
        raise Unsupported("this client lists no models")

    def chat(self, request: Ref) -> ValueAnswer:
        raise Unsupported("this client does not chat")

    def embed(self, request: Ref) -> ValueAnswer:
        raise Unsupported("this client does not embed")

    def rerank(self, request: Ref) -> ValueAnswer:
        raise Unsupported("this client does not rerank")

    def transcribe(self, request: Ref) -> ValueAnswer:
        raise Unsupported("this client does not transcribe")

    def speak(self, request: Ref) -> ValueAnswer:
        raise Unsupported("this client does not speak")

    def speak_stream(self, request: Ref) -> kinds.AudioStream:
        raise Unsupported("this client does not speak as it goes")


class Multipart:
    """A `multipart/form-data` body: `text(name, value)` and `file(name, file_name, content_type, data)` add parts, `content_type` is the
    header's value (it names the boundary) and `finish()` the body's bytes."""

    def __init__(self, boundary: str | None = None) -> None:
        self.boundary = boundary or f"canoa-{uuid.uuid4().hex}"
        self._parts: list[bytes] = []

    @staticmethod
    def _quoted(text: str) -> str:
        return text.replace("\\", "\\\\").replace('"', '\\"').replace("\r", " ").replace("\n", " ")

    def text(self, name: str, value: str) -> "Multipart":
        head = f'--{self.boundary}\r\nContent-Disposition: form-data; name="{self._quoted(name)}"\r\n\r\n'
        self._parts.append(head.encode() + value.encode() + b"\r\n")
        return self

    def file(self, name: str, file_name: str, content_type: str, data: bytes) -> "Multipart":
        head = (
            f'--{self.boundary}\r\nContent-Disposition: form-data; name="{self._quoted(name)}"; filename="{self._quoted(file_name)}"\r\n'
            f"Content-Type: {content_type}\r\n\r\n"
        )
        self._parts.append(head.encode() + bytes(data) + b"\r\n")
        return self

    @property
    def content_type(self) -> str:
        return f"multipart/form-data; boundary={self.boundary}"

    def finish(self) -> bytes:
        return b"".join(self._parts) + f"--{self.boundary}--\r\n".encode()


class LentReply:
    """What the host's HTTP answered: `status`, `body` (bytes, as the service sent it) and `content_type` (or `None`). A status is an
    answer, not an error."""

    __slots__ = ("status", "body", "content_type")

    def __init__(self, status: int, body: bytes, content_type: str | None) -> None:
        self.status = status
        self.body = body
        self.content_type = content_type

    @property
    def ok(self) -> bool:
        return 200 <= self.status < 300

    def text(self) -> str:
        """The body as text, in the charset the content type names (UTF-8 without one; what does not decode is replaced)."""
        charset = "utf-8"
        for item in (self.content_type or "").split(";")[1:]:
            key, _, value = item.strip().partition("=")
            if key.lower() == "charset" and value:
                charset = value.strip('"')
        try:
            return self.body.decode(charset, "replace")
        except LookupError:
            return self.body.decode("utf-8", "replace")

    def json(self) -> Any:
        return json.loads(self.text())

    def raise_for_status(self) -> "LentReply":
        if not self.ok:
            raise OSError(f"the service answered {self.status}")
        return self


class LentStream:
    """An answer whose body is still arriving: `status`, `content_type` and `headers` (a list of `(name, value)`) are there at once, and
    iterating gives the body's bytes a chunk at a time, as the host receives them. A status is an answer, not an error; a body that
    cannot be finished (the time ran out, the answer was longer than `max_bytes`) raises from the iteration, after the chunks that
    came. Leaving the `with` block, reading to the end or `close()` ends it.

    ```python
    with client.stream_json("/audio/speech", {"input": "hi"}) as answer:
        for chunk in answer:
            play(chunk)
    ```
    """

    def __init__(self, body: Any) -> None:
        from .reach._wire import plain

        self._body: Any = body
        try:
            head = plain(body.head())
        except BaseException:
            self.close()
            raise
        self.status = int(head["status"])
        self.content_type: str | None = head.get("content_type")
        self.headers: list[tuple[str, str]] = [(item["name"], item["value"]) for item in head.get("headers") or ()]

    @property
    def ok(self) -> bool:
        return 200 <= self.status < 300

    def __iter__(self) -> "LentStream":
        return self

    def __next__(self) -> bytes:
        from .reach._wire import plain

        body = self._body
        if body is None:
            raise StopIteration
        try:
            chunk = plain(body.next())
        except BaseException:
            self.close()
            raise
        data = chunk.get("data")
        if data is None:
            self.close()
            raise StopIteration
        return bytes(data)

    def read(self) -> bytes:
        """What is left of the body, read to its end."""
        return b"".join(self)

    def close(self) -> None:
        """Ends the body early and drops the connection; reading to the end does it too."""
        body, self._body = self._body, None
        if body is None:
            return
        for ended in (getattr(body, "stop", None), getattr(body, "destroy", None) or getattr(body, "close", None)):
            if callable(ended):
                try:
                    ended()
                except Exception:  # noqa: BLE001 - the body is being given up
                    pass

    def __enter__(self) -> "LentStream":
        return self

    def __exit__(self, *_: Any) -> None:
        self.close()


class LentClient:
    """The HTTP the host lends an `sdk_provider` (a `kinds.LentHttp`), with the verbs a client writes. Paths are below the account's
    address (`/models`, never a URL); the host applies the credential, the person's network and the answer limit.

    ```python
    def open(self, request, http, reach):
        return Vendor(LentClient(http))

    class Vendor(Sdk):
        def models(self):
            return self.client.get("/models").raise_for_status().json()
    ```
    """

    def __init__(self, http: Any) -> None:
        self.http = http

    @staticmethod
    def _wire(
        method: str,
        path: str,
        headers: Mapping[str, str] | None,
        body: bytes | str | None,
        max_bytes: int | None,
        timeout_secs: int | None,
    ) -> dict[str, Any]:
        wire: dict[str, Any] = {
            "method": method,
            "path": path,
            "headers": [{"name": name, "value": value} for name, value in (headers or {}).items()],
        }
        if body is not None:
            wire["body"] = body.encode() if isinstance(body, str) else bytes(body)
        if max_bytes is not None:
            wire["max_bytes"] = max_bytes
        if timeout_secs is not None:
            wire["timeout_secs"] = timeout_secs
        return wire

    def request(
        self,
        method: str,
        path: str,
        *,
        headers: Mapping[str, str] | None = None,
        body: bytes | str | None = None,
        max_bytes: int | None = None,
        timeout_secs: int | None = None,
    ) -> LentReply:
        wire = self._wire(method, path, headers, body, max_bytes, timeout_secs)
        from .reach._wire import plain

        reply = plain(self.http.request(wire))
        return LentReply(int(reply["status"]), bytes(reply.get("body") or b""), reply.get("content_type"))

    def stream(
        self,
        method: str,
        path: str,
        *,
        headers: Mapping[str, str] | None = None,
        body: bytes | str | None = None,
        max_bytes: int | None = None,
        timeout_secs: int | None = None,
    ) -> LentStream:
        """The same request, answered as soon as its head has come: the body is read from the `LentStream` as it arrives.
        `max_bytes` counts across the chunks and `timeout_secs` runs to the last byte."""
        wire = self._wire(method, path, headers, body, max_bytes, timeout_secs)
        return LentStream(self.http.stream(wire))

    def stream_json(self, path: str, value: Any, **options: Any) -> LentStream:
        """POSTs `value` as JSON and answers the body as it arrives."""
        headers = {"content-type": "application/json", **(options.pop("headers", None) or {})}
        return self.stream("POST", path, headers=headers, body=json.dumps(value).encode(), **options)

    def get(self, path: str, **options: Any) -> LentReply:
        return self.request("GET", path, **options)

    def post_json(self, path: str, value: Any, **options: Any) -> LentReply:
        """POSTs `value` as JSON."""
        headers = {"content-type": "application/json", **(options.pop("headers", None) or {})}
        return self.request("POST", path, headers=headers, body=json.dumps(value).encode(), **options)

    def post_bytes(self, path: str, content_type: str, data: bytes, **options: Any) -> LentReply:
        """POSTs `data` as it is."""
        headers = {"content-type": content_type, **(options.pop("headers", None) or {})}
        return self.request("POST", path, headers=headers, body=bytes(data), **options)

    def post_multipart(self, path: str, form: Multipart, **options: Any) -> LentReply:
        return self.post_bytes(path, form.content_type, form.finish(), **options)

    def close(self) -> None:
        """Ends the lent HTTP; the provider owns it from `open` on."""
        destroy = getattr(self.http, "destroy", None) or getattr(self.http, "close", None)
        if callable(destroy):
            destroy()
