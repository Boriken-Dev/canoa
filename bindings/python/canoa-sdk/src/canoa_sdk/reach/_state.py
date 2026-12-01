"""The `host_reach` a slot call was lent, kept for the length of that call.

Nothing here imports hostctl, pathapi or syshttp: the provider base classes load it for every provider.
"""

from __future__ import annotations

import contextlib
import contextvars
from typing import Any, Iterator

_CURRENT: "contextvars.ContextVar[Any]" = contextvars.ContextVar("canoa_sdk_reach", default=None)

__all__ = ["bound", "current", "set_current", "reset_current"]


def current() -> Any:
    """The `host_reach` lent to the slot call in progress (`kinds.HostReach`).

    Raises `RuntimeError` outside a slot: at module level, or on a thread the provider started.
    """
    reach = _CURRENT.get()
    if reach is None:
        raise RuntimeError(
            "no host call in progress: host(), env() and the HTTP client work only while the host is calling one of the provider's slots"
        )
    return reach


def set_current(reach: Any) -> "contextvars.Token[Any]":
    return _CURRENT.set(reach)


def reset_current(token: "contextvars.Token[Any]") -> None:
    _CURRENT.reset(token)


@contextlib.contextmanager
def bound(reach: Any) -> Iterator[Any]:
    """Makes `reach` the current one for the block: how a test calls code that uses `host()` without a host."""
    token = _CURRENT.set(reach)
    try:
        yield reach
    finally:
        _CURRENT.reset(token)
