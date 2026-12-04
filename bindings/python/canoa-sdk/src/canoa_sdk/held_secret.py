"""`secret(id)`: the value of one secret of the host's store, for a provider that needs it (a key, a password).

```python
from canoa_sdk import read_secret

key = read_secret("work-key")        # a str: use it, then let it go
```

`host().secret(id)` is the same call. The host decides which secrets a call may read: the ones its own account's settings name
(`{secret:ID}`, a `password_secret`) and the ones the person shared with its scope (`[host.secrets.ID] share_with`). Any other, and
one the store does not hold, raises `UnknownSecretError`, the same for both. A store that is locked raises `SecretUnavailableError`
with `locked` true: the host does not ask the person from inside a call.

A `str` cannot be wiped: keep the value in a variable for as long as it is needed and no longer, and never write it to a log, a reply
the person did not ask for or a file.
"""

from __future__ import annotations

from guatiao.errors import GuatiaoError, NotFound

from .reach import _state, _wire

__all__ = ["SecretUnavailableError", "UnknownSecretError", "read_secret"]


class UnknownSecretError(LookupError):
    """The host will not give this call the secret: the store holds none of that id, or the call's scope may not read it."""


class SecretUnavailableError(OSError):
    """The store that holds a secret this call may read is locked (`locked` is true) or did not answer. The host asked no one."""

    def __init__(self, message: str, locked: bool) -> None:
        super().__init__(message)
        self.locked = locked


def read_secret(id: str) -> str:
    """The value of the secret `id` for the call in progress. `UnknownSecretError` when the host will not give it,
    `SecretUnavailableError` when the store is locked or did not answer."""
    try:
        held = _state.current().secret(id)
    except GuatiaoError as error:
        text = str(getattr(error, "message", "") or error)
        if isinstance(error, NotFound) or text.startswith("not_found: "):
            raise UnknownSecretError(text) from None
        if text.startswith("locked: "):
            raise SecretUnavailableError(text, True) from None
        translated = _wire.translate(error)
        # `unavailable` is a word of the environment's, so it has already become a ConnectionError without the word.
        if isinstance(translated, ConnectionError):
            raise SecretUnavailableError(str(translated), False) from None
        raise translated from None
    plain = _wire.plain(held)
    return plain if isinstance(plain, str) else str(getattr(held, "expose", lambda: plain)())
