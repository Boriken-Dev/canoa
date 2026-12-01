"""The `pathapi` path of a place the host reaches: `PosixReachPath` and `WindowsReachPath` over the reach's file calls.

Needs the `host` extra (pathapi). Every operation looks the reach up when it runs, so a path made in one slot call raises
`RuntimeError` when used in none; an opened file holds its handle and must be closed within the call.
"""

from __future__ import annotations

import errno
import io
import stat as _stat
from pathlib import PurePath as _StdPurePath
from typing import Any, Dict, Iterator, Optional, Tuple

try:
    from pathapi import FileStat, Path, PosixPathname, WindowsPathname
    from pathapi.providers import is_safe_child_name, is_windows_flavoured, parse_mode
except ImportError as error:  # pragma: no cover - the message is the test
    raise ImportError('host() and env() need pathapi: pip install "canoa-sdk[host]"') from error

from guatiao.errors import GuatiaoError

from ._wire import call, place_list, translate
from . import scope

__all__ = ["PosixReachPath", "WindowsReachPath", "path_class"]

_LISTING_PAGE = 1024
_READ_WHOLE = 1 << 40


def _seconds(time: Optional[Dict[str, Any]]) -> float:
    return 0.0 if not time else int(time.get("secs", 0)) + int(time.get("nanos", 0)) / 1e9


def _time_model(value: Optional[float]) -> Optional[Dict[str, int]]:
    if value is None:
        return None
    secs = int(value // 1)
    return {"secs": secs, "nanos": int(round((value - secs) * 1e9)) % 1_000_000_000}


_TYPE_BITS = {"dir": _stat.S_IFDIR, "symlink": _stat.S_IFLNK, "file": _stat.S_IFREG, "other": _stat.S_IFREG}


def file_stat(data: Dict[str, Any]) -> FileStat:
    """A `pathapi.FileStat` from the reach's `FileStat` map (`kind`, `size`, times, `mode`, `owner`, `links`, ...)."""
    kind = str(data.get("kind", "file"))
    mode = data.get("mode")
    result = FileStat(
        st_mode=None if mode is None else (int(mode) & 0o7777) | _TYPE_BITS.get(kind, _stat.S_IFREG),
        st_size=int(data.get("size", 0)),
        st_mtime=_seconds(data.get("modified")),
        is_dir=kind == "dir",
    )
    if kind == "symlink" and mode is None:
        result.st_mode = _stat.S_IFLNK | 0o777
    result.st_atime = _seconds(data.get("accessed")) or result.st_mtime
    result.st_ctime = _seconds(data.get("created")) or result.st_mtime
    result.st_nlink = int(data.get("links") or 1)
    result.st_uid = int(data.get("owner") or 0)
    return result


def _open_model(mode: str) -> Tuple[Dict[str, Any], bool, bool, bool]:
    """The reach's `OpenModel` for a binary `open()` mode, and whether it reads, writes and appends."""
    flags = mode.replace("b", "").replace("t", "")
    if (
        not flags
        or sum(flags.count(c) for c in "rwax") != 1
        or flags.count("+") > 1
        or len(flags) != 1 + flags.count("+")
    ):
        raise ValueError(f"invalid mode: {mode!r}")
    plus = "+" in flags
    base = flags[0]
    model: Dict[str, Any] = {
        "read": base == "r" or plus,
        "write": base != "r" or plus,
        "create": base in "wa",
        "create_new": base == "x",
        "truncate": base == "w",
        "append": base == "a",
    }
    return model, bool(model["read"]), bool(model["write"]), base == "a"


class _HostFile(io.RawIOBase):
    """A file the reach opened, read and written at positions."""

    def __init__(self, handle: Any, readable: bool, writable: bool, append: bool) -> None:
        self._handle = handle
        self._readable, self._writable, self._append = readable, writable, append
        self._position = 0

    def readable(self) -> bool:
        return self._readable

    def writable(self) -> bool:
        return self._writable

    def seekable(self) -> bool:
        return True

    def _size(self) -> int:
        try:
            return int(self._handle.stat()["size"])
        except GuatiaoError as error:
            raise translate(error) from None

    def readinto(self, buffer: Any) -> int:
        if not self._readable:
            raise io.UnsupportedOperation("not readable")
        try:
            count = int(self._handle.read_at(self._position, buffer))
        except GuatiaoError as error:
            raise translate(error) from None
        self._position += count
        return count

    def write(self, data: Any) -> int:
        if not self._writable:
            raise io.UnsupportedOperation("not writable")
        data = bytes(data)
        try:
            count = int(self._handle.write_at(self._size() if self._append else self._position, data))
        except GuatiaoError as error:
            raise translate(error) from None
        self._position = (self._size() if self._append else self._position + count)
        return count

    def seek(self, offset: int, whence: int = io.SEEK_SET) -> int:
        base = {io.SEEK_SET: 0, io.SEEK_CUR: self._position, io.SEEK_END: None}.get(whence)
        if whence not in (io.SEEK_SET, io.SEEK_CUR, io.SEEK_END):
            raise ValueError(f"invalid whence ({whence}, should be 0, 1 or 2)")
        target = (self._size() if base is None else base) + offset
        if target < 0:
            raise OSError(errno.EINVAL, "negative seek position")
        self._position = target
        return target

    def tell(self) -> int:
        return self._position

    def truncate(self, size: Optional[int] = None) -> int:
        if not self._writable:
            raise io.UnsupportedOperation("not writable")
        size = self._position if size is None else size
        try:
            self._handle.set_len(size)
        except GuatiaoError as error:
            raise translate(error) from None
        return size

    def close(self) -> None:
        if not self.closed:
            handle, self._handle = self._handle, None
            super().close()
            destroy = getattr(handle, "destroy", None) or getattr(handle, "close", None)
            if destroy is not None:
                try:
                    destroy()
                except (GuatiaoError, ValueError):
                    pass


class _ReachPathMixin:
    """Behaviour of a path in a place, either flavour. `place` is the name a call names (`""` for the scope's default)."""

    __slots__ = ()

    _place: str

    def __init__(self, *segments: Any, place: Optional[str] = None) -> None:
        # Python 3.14's `PurePath.__init__` takes no keyword; `__new__` has already set the path up.
        if not hasattr(self, "_raw_paths") and not hasattr(self, "_parts"):
            _StdPurePath.__init__(self, *segments)  # type: ignore[arg-type]

    def __new__(cls, *segments: Any, place: Optional[str] = None) -> Any:
        inherited = next((s._place for s in segments if isinstance(s, _ReachPathMixin)), None)
        self = super().__new__(cls, *segments)  # type: ignore[misc]
        chosen = place if place is not None else inherited
        if chosen is None:
            raise TypeError(f"{cls.__name__} needs a place")
        self._place = chosen  # type: ignore[misc]
        return self

    @property
    def place(self) -> str:
        """The place this path is in: `here`, an environment's name, or `""` for the scope's default."""
        return self._place  # type: ignore[attr-defined, no-any-return]

    def with_segments(self, *segments: Any) -> Any:
        return type(self)(*segments, place=self._place)  # type: ignore[attr-defined]

    def __truediv__(self, key: Any) -> Any:
        return type(self)(self, key, place=self._place)  # type: ignore[attr-defined]

    def joinpath(self, *args: Any) -> Any:
        return type(self)(self, *args, place=self._place)  # type: ignore[attr-defined]

    @property
    def parent(self) -> Any:
        return type(self)(str(super().parent), place=self._place)  # type: ignore[attr-defined, misc]

    @property
    def parents(self) -> Any:
        return tuple(type(self)(str(item), place=self._place) for item in super().parents)  # type: ignore[attr-defined, misc]

    def _rebind(self, derived: Any) -> Any:
        return type(self)(str(derived), place=self._place)  # type: ignore[attr-defined]

    def with_name(self, name: str) -> Any:
        return self._rebind(super().with_name(name))  # type: ignore[misc]

    def with_stem(self, stem: str) -> Any:
        return self._rebind(super().with_stem(stem))  # type: ignore[misc]

    def with_suffix(self, suffix: str) -> Any:
        return self._rebind(super().with_suffix(suffix))  # type: ignore[misc]

    def relative_to(self, *other: Any, **kwargs: Any) -> Any:
        return self._rebind(super().relative_to(*other, **kwargs))  # type: ignore[misc]

    # The reach's calls: each looks the reach up when it runs.

    def stat(self, *, follow_symlinks: bool = True) -> FileStat:
        return file_stat(call("stat", self._place, str(self), follow_symlinks))  # type: ignore[attr-defined, no-any-return]

    def _scandir(self) -> Iterator[Tuple[str, Optional[FileStat]]]:
        windows = is_windows_flavoured(self)
        after = ""
        while True:
            page = call("list", self._place, str(self), after, _LISTING_PAGE)  # type: ignore[attr-defined]
            for entry in page.get("entries") or ():
                name = entry["name"]
                if entry.get("unnamed") or not is_safe_child_name(name, windows=windows):
                    continue
                known = entry.get("stat")
                yield name, (file_stat(known) if known else None)
            after = page.get("next") or ""
            if not after:
                return

    def iterdir(self) -> Iterator[Any]:
        for name, _ in self._scandir():
            yield self / name

    def _open(self, mode: str = "r", buffering: int = -1) -> io.IOBase:
        model, readable, writable, append = _open_model(mode)
        handle = call("open_file", self._place, str(self), model)  # type: ignore[attr-defined]
        raw = _HostFile(handle, readable, writable, append)
        if buffering == 0:
            return raw
        size = buffering if buffering > 0 else 64 * 1024
        if readable and writable:
            return io.BufferedRandom(raw, size)
        return io.BufferedWriter(raw, size) if writable else io.BufferedReader(raw, size)

    def read_bytes(self) -> bytes:
        try:
            data = call("read_file", self._place, str(self), _READ_WHOLE)  # type: ignore[attr-defined]
        except OSError as error:
            if error.errno != errno.EINVAL:
                raise
            with self._open("rb") as stream:
                return stream.read()
        return bytes(data)

    def write_bytes(self, data: Any) -> int:
        view = memoryview(data)
        call("write_file", self._place, str(self), bytes(view), {"atomic": True, "parents": False})  # type: ignore[attr-defined]
        return view.nbytes

    def _mkdir(self, mode: int) -> None:
        call("create_dir", self._place, str(self), False, mode)  # type: ignore[attr-defined]

    def unlink(self, missing_ok: bool = False) -> None:
        try:
            if _stat.S_ISDIR(self.stat(follow_symlinks=False).st_mode):
                raise IsADirectoryError(errno.EISDIR, "is a directory", str(self))
            call("remove", self._place, str(self), False)  # type: ignore[attr-defined]
        except FileNotFoundError:
            if not missing_ok:
                raise

    def rmdir(self) -> None:
        if not _stat.S_ISDIR(self.stat(follow_symlinks=False).st_mode):
            raise NotADirectoryError(errno.ENOTDIR, "not a directory", str(self))
        call("remove", self._place, str(self), False)  # type: ignore[attr-defined]

    def _rename_to(self, target: Any, overwrite: bool) -> Any:
        if isinstance(target, (str, _StdPurePath)) and not isinstance(target, Path):
            target = self.with_segments(target)  # type: ignore[attr-defined]
        if not isinstance(target, _ReachPathMixin) or target._place != self._place:  # type: ignore[attr-defined]
            raise OSError(errno.EXDEV, "cannot rename across places", str(target))
        call("rename", self._place, str(self), str(target), overwrite)  # type: ignore[attr-defined]
        return target

    def rename(self, target: Any) -> Any:
        return self._rename_to(target, not is_windows_flavoured(self))

    def replace(self, target: Any) -> Any:
        return self._rename_to(target, True)

    def chmod(self, mode: Any, *, follow_symlinks: bool = True) -> None:
        if not follow_symlinks:
            raise NotImplementedError("the host sets the mode of what a link points at only")
        call("set_mode", self._place, str(self), parse_mode(mode))  # type: ignore[attr-defined]

    def _utime(self, *, atime: Optional[float] = None, mtime: Optional[float] = None) -> None:
        call("set_times", self._place, str(self), _time_model(atime), _time_model(mtime))  # type: ignore[attr-defined]

    def readlink(self) -> Any:
        return self.with_segments(call("read_link", self._place, str(self)))  # type: ignore[attr-defined]

    def _symlink_to(self, target: Any, target_is_directory: bool = False) -> None:
        call("symlink", self._place, str(target), str(self), bool(target_is_directory))  # type: ignore[attr-defined]

    def _same_filesystem(self, other: Any) -> bool:
        return isinstance(other, _ReachPathMixin) and other._place == self._place  # type: ignore[attr-defined]

    def _cwd(self) -> Any:
        place = self._place or scope().place  # type: ignore[attr-defined]
        for info in place_list():
            if info.name == place and (info.cwd or info.home):
                return self.with_segments(info.cwd or info.home)  # type: ignore[attr-defined]
        return self.with_segments("\\" if is_windows_flavoured(self) else "/")


class PosixReachPath(_ReachPathMixin, PosixPathname, Path):  # type: ignore[misc]
    """A path in a place whose paths are POSIX."""

    __slots__ = ("_place",)


class WindowsReachPath(_ReachPathMixin, WindowsPathname, Path):  # type: ignore[misc]
    """A path in a place whose paths are Windows'."""

    __slots__ = ("_place",)


def path_class(paths: str) -> type:
    """The path class for a place by the `paths` its `PlaceInfo` states (`posix` or `windows`)."""
    return WindowsReachPath if paths == "windows" else PosixReachPath
