"""The `host_reach` a slot call was lent, kept for the length of that call, and what the call took from the host meanwhile.

Nothing here imports hostctl, pathapi or syshttp: the provider base classes load it for every provider.
"""

from __future__ import annotations

import contextlib
import contextvars
from typing import Any, Callable, Iterator, List, Optional, Tuple

_CURRENT: "contextvars.ContextVar[Any]" = contextvars.ContextVar("canoa_sdk_reach", default=None)
_HOLDS: "contextvars.ContextVar[Optional[List[Callable[[], None]]]]" = contextvars.ContextVar("canoa_sdk_holds", default=None)

__all__ = ["bound", "current", "hold", "set_current", "reset_current"]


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


def hold(release: Callable[[], None]) -> None:
    """Has `release` called when the slot call in progress returns: how a pin on another provider, or an object it handed over, is given
    back. `RuntimeError` outside a slot."""
    held = _HOLDS.get()
    if held is None:
        raise RuntimeError("no host call in progress: nothing to hold a pin for")
    held.append(release)


Tokens = Tuple["contextvars.Token[Any]", "contextvars.Token[Any]"]


def set_current(reach: Any) -> Tokens:
    return _CURRENT.set(reach), _HOLDS.set([])


def reset_current(tokens: Tokens) -> None:
    held = _HOLDS.get() or []
    _HOLDS.reset(tokens[1])
    _CURRENT.reset(tokens[0])
    # Last taken, first given back; one that fails does not keep the others held.
    for release in reversed(held):
        try:
            release()
        except Exception:
            pass


@contextlib.contextmanager
def bound(reach: Any) -> Iterator[Any]:
    """Makes `reach` the current one for the block: how a test calls code that uses `host()` without a host. What the block took from the
    host (`service`, `providers_of`) is given back when it ends."""
    tokens = set_current(reach)
    try:
        yield reach
    finally:
        reset_current(tokens)
