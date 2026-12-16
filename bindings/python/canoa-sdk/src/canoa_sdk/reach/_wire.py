"""Calls on the current `host_reach` and the words its failures start with, as the exceptions Python raises for them."""

from __future__ import annotations

import errno
import ssl
from typing import Any, Dict, List, Optional

from guatiao.errors import BadValue, Busy, GuatiaoError, Gone, NotFound, Unsupported

from ._state import current

__all__ = ["PlaceInfo", "ReachScope", "call", "plain", "translate"]

# The words a failure of the reach starts with: the environment's file words, then the HTTP ones.
_FILE_ERRORS: Dict[str, Any] = {
    "not_found": (FileNotFoundError, errno.ENOENT),
    "denied": (PermissionError, errno.EACCES),
    "outside_root": (PermissionError, errno.EACCES),
    "exists": (FileExistsError, errno.EEXIST),
    "not_a_directory": (NotADirectoryError, errno.ENOTDIR),
    "is_a_directory": (IsADirectoryError, errno.EISDIR),
    "not_empty": (OSError, errno.ENOTEMPTY),
    "invalid": (OSError, errno.EINVAL),
    "io": (OSError, errno.EIO),
    "crosses_devices": (OSError, errno.EXDEV),
    "too_large": (OSError, errno.EFBIG),
}
_OTHER_ERRORS: Dict[str, Any] = {
    "timeout": TimeoutError,
    "connect": ConnectionError,
    "proxy": ConnectionError,
    "route": ConnectionError,
    "unavailable": ConnectionError,
}


def plain(value: Any) -> Any:
    """An answer of the reach as plain data: a `Value` the host built is read, plain data stays as it is."""
    to_python = getattr(value, "to_python", None)
    if not callable(to_python):
        return value
    try:
        return to_python()
    finally:
        close = getattr(value, "close", None)
        if callable(close):
            close()


def translate(error: BaseException) -> BaseException:
    """The exception Python raises for a failure of the reach: `FileNotFoundError` for `not_found`, `TimeoutError` for `timeout`, and so on.

    The words are the environment's (`not_found`, `denied`, `outside_root`, `exists`, `not_a_directory`, `is_a_directory`, `not_empty`,
    `invalid`, `unsupported`, `io`, `crosses_devices`) and the HTTP ones (`timeout`, `connect`, `tls`, `proxy`, `route`, `too_large`).
    """
    if not isinstance(error, GuatiaoError):
        return error
    message = str(getattr(error, "message", "") or error)
    word, separator, rest = message.partition(": ")
    if not separator:
        word, rest = "", message
    if word in _FILE_ERRORS:
        cls, number = _FILE_ERRORS[word]
        return cls(number, rest)
    if word in _OTHER_ERRORS:
        return _OTHER_ERRORS[word](rest)
    if word == "tls":
        return ssl.SSLError(rest)
    if word == "unsupported" or isinstance(error, Unsupported):
        return NotImplementedError(rest)
    if isinstance(error, NotFound):
        return FileNotFoundError(errno.ENOENT, message)
    if isinstance(error, Gone):
        return ConnectionError(message)
    if isinstance(error, BadValue):
        return ValueError(message)
    if isinstance(error, Busy):
        return BlockingIOError(message)
    return OSError(errno.EIO, message)


def call(name: str, *args: Any) -> Any:
    """`name` on the reach lent to the call in progress: its answer as plain data, a failure as the exception Python raises for it."""
    method = getattr(current(), name)
    try:
        return plain(method(*args))
    except GuatiaoError as error:
        raise translate(error) from None


class ReachScope:
    """Where the call in progress was made for: `kind` is `host`, `account` or `session`, `name` the account's or the session's, `place` the
    place a call that names none is made in, and `route` a sentence for a log (never an address with a secret)."""

    __slots__ = ("kind", "name", "place", "route", "account_http_version")

    def __init__(
        self, kind: str, name: Optional[str], place: str, route: str, account_http_version: Optional[int] = None
    ) -> None:
        self.kind, self.name, self.place, self.route = kind, name, place, route
        self.account_http_version = account_http_version

    @classmethod
    def of(cls, data: Dict[str, Any]) -> "ReachScope":
        return cls(str(data["kind"]), data.get("name"), str(data["place"]), str(data["route"]), data.get("account_http_version"))

    def __repr__(self) -> str:
        return f"ReachScope(kind={self.kind!r}, name={self.name!r}, place={self.place!r}, route={self.route!r})"

    def __eq__(self, other: object) -> bool:
        return isinstance(other, ReachScope) and all(getattr(self, n) == getattr(other, n) for n in self.__slots__)

    __hash__ = None  # type: ignore[assignment]


class PlaceInfo:
    """One place a call may name, as `places()` lists it: `name` (`here`, or an environment's), `title`, `os`, `arch`, `paths` (`posix` or
    `windows`), `local`, `state` (`ready`, `waiting` or `down`), `detail`, what it offers (`exec`, `files`, `terminal`), `home` and `cwd`."""

    __slots__ = ("name", "title", "os", "arch", "paths", "local", "state", "detail", "exec", "files", "terminal", "home", "cwd")

    def __init__(self, data: Dict[str, Any]) -> None:
        self.name = str(data["name"])
        self.title = str(data.get("title", self.name))
        self.os = str(data.get("os", ""))
        self.arch = str(data.get("arch", ""))
        self.paths = str(data.get("paths", "posix"))
        self.local = bool(data.get("local", False))
        self.state = str(data.get("state", "ready"))
        self.detail = data.get("detail")
        self.exec = bool(data.get("exec", True))
        self.files = bool(data.get("files", True))
        self.terminal = bool(data.get("terminal", False))
        self.home = data.get("home")
        self.cwd = data.get("cwd")

    def __repr__(self) -> str:
        return f"PlaceInfo(name={self.name!r}, os={self.os!r}, arch={self.arch!r}, paths={self.paths!r}, state={self.state!r})"


def place_list() -> List[PlaceInfo]:
    return [PlaceInfo(item) for item in call("places") or ()]
