"""The mixin every Canoa provider class takes before `guatiao.provide.Provider`: the class keywords `form` and `abstract`."""

from __future__ import annotations

import functools
import inspect
from typing import Any, Callable, Mapping, Optional, TypeVar

from .forms import form_meta
from .reach._state import reset_current, set_current

F = TypeVar("F", bound=Callable[..., Any])


def abstract(method: F) -> F:
    """Marks a slot a base class leaves to its subclasses: Guatiao counts it implemented, so the base is a provider class, and
    `WithForm` refuses a concrete subclass that does not replace it."""
    method.__canoa_abstract__ = True  # type: ignore[attr-defined]
    return method


def _reach_slots(cls: type) -> "dict[str, int]":
    """The slots of the kinds `cls` serves whose last argument is the lent `host_reach`, by name, with their argument counts."""
    found: "dict[str, int]" = {}
    for base in cls.__mro__:
        kind = base.__dict__.get("kind")
        for method in getattr(kind, "methods", ()):
            last = method.args[-1] if method.args else None
            if getattr(getattr(last, "kind", None), "name", None) == "host_reach":
                found.setdefault(method.name, len(method.args))
    return found


def _takes_all(function: Callable[..., Any], arity: int) -> bool:
    """Whether `function` (a method, with `self`) accepts all `arity` arguments of its slot, the reach included."""
    try:
        parameters = list(inspect.signature(function).parameters.values())[1:]
    except (TypeError, ValueError):
        return True
    if any(p.kind is inspect.Parameter.VAR_POSITIONAL for p in parameters):
        return True
    positional = [p for p in parameters if p.kind in (p.POSITIONAL_ONLY, p.POSITIONAL_OR_KEYWORD)]
    return len(positional) >= arity


def _with_reach(function: Callable[..., Any], arity: int) -> Callable[..., Any]:
    """`function` as the host calls it: the trailing reach is kept as the current one for the call, and taken out of the arguments
    unless the method names it."""
    if getattr(function, "__canoa_reach__", False):
        return function
    takes_all = _takes_all(function, arity)

    @functools.wraps(function)
    def slot(self: Any, *args: Any) -> Any:
        token = set_current(args[-1] if len(args) == arity else None)
        try:
            return function(self, *args) if takes_all or len(args) != arity else function(self, *args[:-1])
        finally:
            reset_current(token)

    slot.__canoa_reach__ = True  # type: ignore[attr-defined]
    return slot


class WithForm:
    """Gives a provider class two keywords.

    `form` is the settings dataclass whose form (sections, placeholders, units, conditions) the provider carries in its `meta`,
    so any program that draws a guatiao provider's settings draws these. `abstract=True` says the class is a base for others and
    may leave `@abstract` slots in place; any other class that does is a `TypeError` naming them, as Guatiao refuses a missing
    required slot.

    It comes before `provide.Provider` in the bases, which it hands the merged `meta`. The settings' schema still comes from
    the `__init__` annotation, as Guatiao reads it.
    """

    def __init_subclass__(
        cls,
        *,
        form: Optional[type] = None,
        meta: Optional[Mapping[str, Any]] = None,
        abstract: bool = False,
        **keywords: Any,
    ) -> None:
        if form is not None:
            meta = {**(meta or {}), **form_meta(form)}
        # The next class in the bases is guatiao.provide.Provider, which takes `meta`; `object` does not, so the checker cannot see it.
        for name, arity in _reach_slots(cls).items():
            method = cls.__dict__.get(name)
            if inspect.isfunction(method):
                setattr(cls, name, _with_reach(method, arity))
        super().__init_subclass__(meta=meta, **keywords)  # type: ignore[call-arg]
        if not abstract:
            left = sorted(
                name for name in dir(cls) if getattr(getattr(cls, name, None), "__canoa_abstract__", False)
            )
            if left:
                raise TypeError(f"{cls.__name__} does not implement {', '.join(left)}")
