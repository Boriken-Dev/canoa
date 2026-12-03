"""A stand-in `host_reach` for the SDK's tests: the kind's slots over temporary folders (one per place), real child processes and real HTTP.

It answers as the host does: plain data for the models, the environment's words at the front of a failure (`not_found: ...`), handles with
the objects' own slots. It is not a mock of the SDK's code; the SDK reaches it only through the slots the kind lists.
"""

from __future__ import annotations

import http.client
import io
import os
import pathlib
import queue
import re
import shutil
import subprocess
import threading
import urllib.parse
from typing import Any, Dict, List, Optional

from guatiao.errors import BadValue, Gone, NotFound, Unsupported

STDOUT, STDERR = 1, 2


def _plain(value: Any) -> Any:
    """A `Ref` the host lends as an argument, as plain data (what the Rust side reads from it)."""
    to_python = getattr(value, "to_python", None)
    return to_python() if callable(to_python) else value


def _fail(error: OSError) -> Exception:
    if isinstance(error, FileNotFoundError):
        return NotFound(f"not_found: {error.strerror or error}")
    for cls, word in (
        (PermissionError, "denied"),
        (FileExistsError, "exists"),
        (NotADirectoryError, "not_a_directory"),
        (IsADirectoryError, "is_a_directory"),
    ):
        if isinstance(error, cls):
            return BadValue(f"{word}: {error.strerror or error}")
    if getattr(error, "errno", None) in (39, 41, 145):
        return BadValue(f"not_empty: {error.strerror or error}")
    return BadValue(f"io: {error}")


def _time(seconds: float) -> Dict[str, int]:
    whole = int(seconds // 1)
    return {"secs": whole, "nanos": int((seconds - whole) * 1e9)}


def _stat(path: pathlib.Path, follow: bool) -> Dict[str, Any]:
    try:
        st = path.stat() if follow else path.lstat()
    except OSError as error:
        raise _fail(error) from None
    import stat as s

    kind = "dir" if s.S_ISDIR(st.st_mode) else "symlink" if s.S_ISLNK(st.st_mode) else "file" if s.S_ISREG(st.st_mode) else "other"
    return {
        "kind": kind,
        "size": st.st_size,
        "modified": _time(st.st_mtime),
        "accessed": _time(st.st_atime),
        "mode": st.st_mode & 0o7777,
        "links": st.st_nlink,
    }


class FakeFile:
    def __init__(self, path: pathlib.Path, options: Dict[str, Any]) -> None:
        self.path = path
        try:
            if options.get("create_new"):
                os.close(os.open(path, os.O_CREAT | os.O_EXCL | os.O_WRONLY | getattr(os, "O_BINARY", 0)))
            elif options.get("create") and not path.exists():
                path.touch()
            if options.get("truncate"):
                path.write_bytes(b"")
            self.append = bool(options.get("append"))
            writing = bool(options.get("write"))
            self.file = open(path, "ab" if self.append else ("r+b" if writing else "rb"))
        except OSError as error:
            raise _fail(error) from None

    def read_at(self, offset: int, dst: Any) -> int:
        with open(self.path, "rb") as reader:
            reader.seek(offset)
            data = reader.read(len(dst))
        dst[: len(data)] = data
        return len(data)

    def write_at(self, offset: int, data: bytes) -> int:
        if not self.append:
            self.file.seek(offset)
        self.file.write(data)
        self.file.flush()
        return len(data)

    def set_len(self, length: int) -> None:
        self.file.flush()
        os.truncate(self.path, length)

    def sync(self) -> None:
        self.file.flush()

    def stat(self) -> Dict[str, Any]:
        self.file.flush()
        return _stat(self.path, True)

    def set_modified(self, time: Any) -> None:
        pass

    def set_mode(self, mode: int) -> None:
        pass

    def destroy(self) -> None:
        self.file.close()


class FakeProcess:
    def __init__(self, argv: List[str], cwd: Optional[str], env: Dict[str, str], stdin: bool) -> None:
        self.popen = subprocess.Popen(
            argv,
            cwd=cwd,
            env=env,
            stdin=subprocess.PIPE if stdin else subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )
        self.queues = {STDOUT: queue.Queue(), STDERR: queue.Queue()}
        self.done = {STDOUT: False, STDERR: False}
        for stream, pipe in ((STDOUT, self.popen.stdout), (STDERR, self.popen.stderr)):
            threading.Thread(target=self._pump, args=(stream, pipe), daemon=True).start()

    def _pump(self, stream: int, pipe: Any) -> None:
        while True:
            chunk = pipe.read1(65536)
            self.queues[stream].put(chunk or None)
            if not chunk:
                return

    def read(self, stream: int, dst: Any, wait_ms: int) -> int:
        if self.done[stream]:
            return -1
        try:
            chunk = self.queues[stream].get(timeout=wait_ms / 1000) if wait_ms else self.queues[stream].get_nowait()
        except queue.Empty:
            return 0
        if chunk is None:
            self.done[stream] = True
            return -1
        dst[: len(chunk)] = chunk
        return len(chunk)

    def write(self, data: bytes) -> int:
        try:
            self.popen.stdin.write(data)
            self.popen.stdin.flush()
        except (OSError, ValueError, AttributeError):
            raise Gone("the input is closed") from None
        return len(data)

    def close_input(self) -> None:
        if self.popen.stdin:
            self.popen.stdin.close()

    def wait(self, wait_ms: int) -> Optional[Dict[str, Any]]:
        try:
            return {"code": self.popen.wait(timeout=wait_ms / 1000)}
        except subprocess.TimeoutExpired:
            return None

    def kill(self) -> Dict[str, Any]:
        self.popen.kill()
        return {"code": self.popen.wait()}

    def pid(self) -> int:
        return self.popen.pid

    def signal(self, name: str) -> Dict[str, Any]:
        if name in ("terminate", "kill"):
            self.popen.terminate()
        return {"delivered": True, "ended": name in ("terminate", "kill")}

    def destroy(self) -> None:
        if self.popen.poll() is None:
            self.popen.kill()
        self.popen.wait()


class FakeExchange:
    def __init__(self, reach: "FakeReach", request: Dict[str, Any]) -> None:
        self.reach, self.request, self.body = reach, request, io.BytesIO()
        self.response: Optional[http.client.HTTPResponse] = None
        self.cancelled = False

    def write(self, data: bytes) -> int:
        return self.body.write(data)

    def finish(self) -> Dict[str, Any]:
        self.response, head = self.reach._send(self.request, self.body.getvalue())
        return head

    def read(self, dst: Any, wait_ms: int) -> int:
        chunk = self.response.read1(len(dst)) if self.response is not None else b""
        if not chunk:
            return -1
        dst[: len(chunk)] = chunk
        return len(chunk)

    def cancel(self) -> None:
        self.cancelled = True

    def destroy(self) -> None:
        if self.response is not None:
            self.response.close()


class FakeReach:
    """What `kinds.HostReach` lists. `places` is `{name: paths}` (`posix` or `windows`); each place is a folder under `root`."""

    def __init__(self, root: pathlib.Path, places: Optional[Dict[str, str]] = None, default: str = "here") -> None:
        self.root = root
        self.places_by_name = places or {"here": "posix"}
        self.default = default
        self.requests: List[Dict[str, Any]] = []
        self.processes: List[FakeProcess] = []
        self.calls: List[str] = []
        for name in self.places_by_name:
            (root / name).mkdir(parents=True, exist_ok=True)

    # where things are

    def _place(self, name: str) -> str:
        name = name or self.default
        if name not in self.places_by_name:
            raise NotFound(f"not_found: this host has no environment {name}")
        return name

    def _real(self, place: str, path: str) -> pathlib.Path:
        parts = [p for p in re.split(r"[\\/]+", re.sub(r"^[A-Za-z]:", "", path)) if p and p != "."]
        return self.root.joinpath(self._place(place), *parts)

    def services(self) -> List[Dict[str, Any]]:
        self.calls.append("services")
        return []

    def service(self, name: str) -> Dict[str, Any]:
        self.calls.append("service")
        raise NotFound(f"not_found: no service {name}")

    def config(self, path: str) -> Dict[str, Any]:
        self.calls.append("config")
        return {"json": None, "layer": None}

    def scope(self) -> Dict[str, Any]:
        self.calls.append("scope")
        return {"kind": "host", "place": self.default, "route": "the host's network"}

    def places(self) -> List[Dict[str, Any]]:
        self.calls.append("places")
        return [
            {
                "name": name,
                "title": name,
                "os": "windows" if paths == "windows" else "linux",
                "arch": "x86_64",
                "paths": paths,
                "local": True,
                "state": "ready",
                "exec": True,
                "files": True,
                "terminal": False,
                "cwd": "C:\\work" if paths == "windows" else "/work",
            }
            for name, paths in self.places_by_name.items()
        ]

    # files

    def stat(self, place: str, path: str, follow: bool) -> Dict[str, Any]:
        return _stat(self._real(place, path), follow)

    def list(self, place: str, path: str, after: str, max: int) -> Dict[str, Any]:
        folder = self._real(place, path)
        try:
            names = sorted(entry.name for entry in folder.iterdir())
        except OSError as error:
            raise _fail(error) from None
        names = [n for n in names if not after or n > after]
        page = names[: max if max else len(names)]
        return {
            "entries": [{"name": n, "stat": _stat(folder / n, False)} for n in page],
            "next": page[-1] if len(page) < len(names) else None,
        }

    def read_file(self, place: str, path: str, max_bytes: int) -> bytes:
        real = self._real(place, path)
        try:
            if real.stat().st_size > max_bytes:
                raise BadValue("invalid: the file is longer than the most this call may hold")
            return real.read_bytes()
        except OSError as error:
            raise _fail(error) from None

    def write_file(self, place: str, path: str, data: bytes, options: Dict[str, Any]) -> None:
        options = _plain(options)
        real = self._real(place, path)
        try:
            if options.get("parents"):
                real.parent.mkdir(parents=True, exist_ok=True)
            temporary = real.with_name(real.name + ".tmp")
            temporary.write_bytes(data)
            os.replace(temporary, real)
        except OSError as error:
            raise _fail(error) from None

    def open_file(self, place: str, path: str, options: Dict[str, Any]) -> FakeFile:
        options = _plain(options)
        return FakeFile(self._real(place, path), options)

    def create_dir(self, place: str, path: str, parents: bool, mode: Any) -> None:
        mode = _plain(mode)
        try:
            self._real(place, path).mkdir(parents=parents)
        except OSError as error:
            raise _fail(error) from None

    def remove(self, place: str, path: str, recursive: bool) -> None:
        real = self._real(place, path)
        try:
            if real.is_dir() and not real.is_symlink():
                shutil.rmtree(real) if recursive else real.rmdir()
            else:
                real.unlink()
        except OSError as error:
            raise _fail(error) from None

    def rename(self, place: str, from_path: str, to_path: str, overwrite: bool) -> None:
        source, target = self._real(place, from_path), self._real(place, to_path)
        if not overwrite and target.exists():
            raise BadValue("exists: the target is there")
        try:
            os.replace(source, target)
        except OSError as error:
            raise _fail(error) from None

    def read_link(self, place: str, path: str) -> str:
        try:
            return os.readlink(self._real(place, path))
        except OSError as error:
            raise _fail(error) from None

    def symlink(self, place: str, target: str, link: str, to_directory: bool) -> None:
        try:
            os.symlink(target, self._real(place, link), target_is_directory=to_directory)
        except OSError as error:
            raise _fail(error) from None

    def set_times(self, place: str, path: str, accessed: Any, modified: Any) -> None:
        accessed = _plain(accessed)
        modified = _plain(modified)
        real = self._real(place, path)
        stat = real.stat()
        seconds = lambda t, old: old if t is None else t["secs"] + t["nanos"] / 1e9  # noqa: E731
        os.utime(real, (seconds(accessed, stat.st_atime), seconds(modified, stat.st_mtime)))

    def set_mode(self, place: str, path: str, mode: int) -> None:
        os.chmod(self._real(place, path), mode)

    # programs

    def spawn(self, place: str, start: Dict[str, Any]) -> FakeProcess:
        start = _plain(start)
        self.calls.append("spawn")
        if start.get("script") is not None:
            shell = shutil.which("sh") or shutil.which("bash")
            if shell is None:
                raise Unsupported("unsupported: this machine has no shell for a script")
            argv = [shell, "-c", start["script"]]
        else:
            argv = list(start["argv"])
        env = dict(os.environ)
        for item in start.get("env") or ():
            if item.get("value") is None:
                env.pop(item["name"], None)
            else:
                env[item["name"]] = item["value"]
        cwd = str(self._real(place, start["cwd"])) if start.get("cwd") else None
        try:
            process = FakeProcess(argv, cwd, env, bool(start.get("stdin")))
        except OSError as error:
            raise _fail(error) from None
        self.processes.append(process)
        return process

    def open_terminal(self, place: str, request: Dict[str, Any]) -> Any:
        request = _plain(request)
        raise Unsupported(f"unsupported: {self._place(place)} has no terminal")

    # http

    def _send(self, request: Dict[str, Any], body: bytes):
        headers = {h["name"]: h["value"] for h in request.get("headers") or ()}
        headers = {k: v for k, v in headers.items() if k.lower() not in ("transfer-encoding", "content-length")}
        self.requests.append({"method": request["method"], "url": request["url"], "headers": headers, "body": body, "request": request})
        parts = urllib.parse.urlsplit(request["url"])
        if parts.hostname not in ("127.0.0.1", "localhost"):
            raise BadValue("route: the fake reach reaches loopback only")
        connection = http.client.HTTPConnection(parts.hostname, parts.port, timeout=10)
        connection.request(request["method"], parts.path + (f"?{parts.query}" if parts.query else ""), body=body or None, headers=headers)
        response = connection.getresponse()
        head = {
            "status": response.status,
            "reason": response.reason,
            "headers": [{"name": k, "value": v} for k, v in response.getheaders()],
            "url": request["url"],
        }
        return response, head

    def fetch(self, request: Dict[str, Any]) -> Dict[str, Any]:
        request = _plain(request)
        self.calls.append("fetch")
        response, head = self._send(request, bytes(request.get("body") or b""))
        data = response.read()
        limit = request.get("max_reply_bytes")
        if limit is not None and len(data) > limit:
            raise BadValue("too_large: the reply is longer than the most this call may hold")
        return {"head": head, "body": data}

    def begin(self, request: Dict[str, Any]) -> FakeExchange:
        request = _plain(request)
        self.calls.append("begin")
        return FakeExchange(self, request)
