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

__all__ = ["LentClient", "LentReply", "Multipart", "Sdk", "SdkProvider"]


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
        from .reach._wire import plain

        reply = plain(self.http.request(wire))
        return LentReply(int(reply["status"]), bytes(reply.get("body") or b""), reply.get("content_type"))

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
