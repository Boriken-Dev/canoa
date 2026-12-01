"""Programs a place runs through the reach: hostctl's executor and `Process` over `spawn` and `open_terminal`.

Needs the `host` extra (hostctl). The handles the reach gives out end with the call, and a program still running then is killed with
its tree, so a process is used within the slot that started it.
"""

from __future__ import annotations

import codecs
import threading
import time
import types
from typing import Any, Dict, List, Literal, Optional, Sequence, Tuple

try:
    from hostctl.executor import CommandLine, StreamingExecutor, command_text, expired
    from hostctl.process import Process, ProcessData, terminal_options
except ImportError as error:  # pragma: no cover - the message is the test
    raise ImportError('host() and env() need hostctl: pip install "canoa-sdk[host]"') from error

from guatiao.errors import GuatiaoError

from ._wire import call, translate

__all__ = ["ReachExecutor", "ReachProcess", "start_of"]

STDOUT, STDERR = 1, 2
_CHUNK = 64 * 1024
_SLICE_MS = 50


def start_of(
    command: Any,
    args: Sequence[Any] = (),
    *,
    cwd: Any = None,
    env: Optional[Dict[str, str]] = None,
    stdin: bool = False,
    script_shell: str = "sh",
) -> Dict[str, Any]:
    """The reach's `ExecStart` for an argv (`command` and `args`), or for a finalized command line (`CommandLine`) the shell `script_shell`
    runs."""
    start: Dict[str, Any] = {"stdin": stdin}
    if isinstance(command, CommandLine):
        start.update(shell=script_shell, script=str(command))
    else:
        start["argv"] = [command_text(command), *(command_text(item) for item in args)]
    if cwd is not None:
        start["cwd"] = str(cwd)
    if env:
        start["env"] = [{"name": str(name), "value": str(value)} for name, value in env.items()]
    return start


def _exit_code(exit: Optional[Dict[str, Any]]) -> Optional[int]:
    """The status a program's end stands for: its code, else minus the signal, else -1; `None` while it runs."""
    if exit is None:
        return None
    if exit.get("code") is not None:
        return int(exit["code"])
    if exit.get("signal") is not None:
        return -int(exit["signal"])
    return -1


class _Handle:
    """A started program or terminal, in the one shape the executor and the process use."""

    def __init__(self, handle: Any, terminal: bool) -> None:
        self.handle = handle
        self.terminal = terminal

    def read(self, stream: int, wait_ms: int) -> Optional[bytes]:
        """The bytes of `stream` (some, or `b""` when none came in time); `None` once it has ended."""
        buffer = bytearray(_CHUNK)
        try:
            if self.terminal:
                count = self.handle.read(buffer, wait_ms) if stream == STDOUT else -1
            else:
                count = self.handle.read(stream, buffer, wait_ms)
        except GuatiaoError as error:
            raise translate(error) from None
        count = int(count)
        return None if count < 0 else bytes(buffer[:count])

    def write(self, data: bytes) -> None:
        try:
            view = memoryview(data)
            while view:
                taken = int(self.handle.write(bytes(view)))
                view = view[taken:] if taken else view[len(view) :]
        except GuatiaoError as error:
            raise translate(error) from None

    def close_input(self) -> None:
        if self.terminal:
            raise NotImplementedError("a terminal has no separate end of input")
        try:
            self.handle.close_input()
        except GuatiaoError as error:
            raise translate(error) from None

    def exit(self, wait_ms: int) -> Optional[int]:
        try:
            answer = self.handle.exit() if self.terminal else self.handle.wait(wait_ms)
        except GuatiaoError as error:
            raise translate(error) from None
        from ._wire import plain

        return _exit_code(plain(answer))

    def signal(self, name: str) -> None:
        try:
            self.handle.signal(name)
        except GuatiaoError as error:
            raise translate(error) from None

    def kill(self) -> None:
        try:
            self.handle.kill()
        except GuatiaoError:
            pass

    def resize(self, columns: int, rows: int) -> None:
        if not self.terminal:
            raise NotImplementedError("process does not have a terminal")
        try:
            self.handle.resize(columns, rows)
        except GuatiaoError as error:
            raise translate(error) from None

    def destroy(self) -> None:
        destroy = getattr(self.handle, "destroy", None) or getattr(self.handle, "close", None)
        if destroy is not None:
            try:
                destroy()
            except (GuatiaoError, ValueError):
                pass


def _launch(place: str, start: Dict[str, Any], terminal: Any) -> _Handle:
    options = terminal_options(terminal)
    if options is None:
        return _Handle(call("spawn", place, start), False)
    if "script" in start:
        raise NotImplementedError("a terminal runs a program, not a script: pass the program and its arguments as an `Exec`")
    request: Dict[str, Any] = {"cols": options.columns, "rows": options.rows}
    if "argv" in start:
        request["program"] = {"argv": start["argv"]}
    for key in ("cwd", "env"):
        if key in start:
            request[key] = start[key]
    return _Handle(call("open_terminal", place, request), True)


class ReachProcess(Process):
    """A program a place runs, as hostctl's `Process`: `read`, `read_stderr`, `write`, `send_eof`, `wait`, `terminate`, `kill`, `resize`,
    `close` and `returncode`. Without an `encoding` the data is bytes."""

    def __init__(self, handle: _Handle, command: Sequence[str], *, encoding: Optional[str] = None, errors: Optional[str] = None) -> None:
        self._io = handle
        self._command = list(command)
        self._encoding = encoding
        self._errors = errors or "strict"
        self._decoders = {
            stream: (codecs.getincrementaldecoder(encoding)(self._errors) if encoding else None) for stream in (STDOUT, STDERR)
        }
        self._pending: Dict[int, bytes] = {STDOUT: b"", STDERR: b""}
        self._ended: Dict[int, bool] = {STDOUT: False, STDERR: handle.terminal}
        self._closed = False
        self._returncode: Optional[int] = None
        self._locks = {STDOUT: threading.RLock(), STDERR: threading.RLock()}

    @property
    def returncode(self) -> Optional[int]:
        if self._returncode is None and not self._closed:
            self._returncode = self._io.exit(0)
        return self._returncode

    def _decode(self, data: bytes, stream: int, final: bool = False) -> ProcessData:
        decoder = self._decoders[stream]
        return data if decoder is None else decoder.decode(data, final)

    def _read(self, stream: int, size: int) -> ProcessData:
        if self._io.terminal and stream == STDERR:
            raise NotImplementedError("a terminal combines standard output and error")
        if size == 0:
            return self._decode(b"", stream)
        with self._locks[stream]:
            buffer = bytearray(self._pending[stream])
            self._pending[stream] = b""
            while True:
                ended = self._ended[stream] or self._closed
                if size < 0:
                    if ended:
                        return self._decode(bytes(buffer), stream, final=True)
                elif buffer or ended:
                    take, rest = bytes(buffer[:size]), bytes(buffer[size:])
                    decoded = self._decode(take, stream, final=ended and not rest)
                    buffer = bytearray(rest)
                    if decoded or (ended and not rest):
                        self._pending[stream] = rest
                        return decoded
                    continue
                chunk = self._io.read(stream, _SLICE_MS)
                if chunk is None:
                    self._ended[stream] = True
                else:
                    buffer += chunk

    def read(self, size: int = -1) -> ProcessData:
        return self._read(STDOUT, size)

    def read_stderr(self, size: int = -1) -> ProcessData:
        return self._read(STDERR, size)

    def write(self, data: ProcessData) -> None:
        if self._closed:
            raise ValueError("process is closed")
        self._io.write(data if isinstance(data, bytes) else data.encode(self._encoding or "utf-8", self._errors))

    def send_eof(self) -> None:
        if self._closed:
            raise ValueError("half-close of a closed process")
        self._io.close_input()

    def resize(self, columns: int, rows: int, pixel_width: int = 0, pixel_height: int = 0) -> None:
        if columns <= 0 or rows <= 0:
            raise ValueError("terminal columns and rows must be positive")
        self._io.resize(columns, rows)

    def wait(self, timeout: Optional[float] = None) -> int:
        deadline = None if timeout is None else time.monotonic() + timeout
        while True:
            left = None if deadline is None else max(0.0, deadline - time.monotonic())
            slice_ms = _SLICE_MS if left is None else int(min(left * 1000, _SLICE_MS))
            code = self._returncode if self._returncode is not None else self._io.exit(slice_ms)
            if code is not None:
                self._returncode = code
                return code
            if left is not None and left <= 0:
                raise expired(self._command, timeout, orphaned=True)

    def terminate(self) -> None:
        self._io.signal("terminate")

    def kill(self) -> None:
        self._io.kill()

    def close(self) -> None:
        if self._closed:
            return
        if self._returncode is None:
            try:
                self._returncode = self._io.exit(0)
            except OSError:
                pass
            if self._returncode is None:
                self._io.kill()
        self._closed = True
        self._io.destroy()

    def __enter__(self) -> "ReachProcess":
        return self

    def __exit__(
        self,
        exc_type: Optional[type],
        exc_value: Optional[BaseException],
        traceback: Optional[types.TracebackType],
    ) -> Literal[False]:
        self.close()
        return False


class ReachExecutor(StreamingExecutor):
    """hostctl's `run()` over `spawn`: the program runs in `place`, its output arrives as it is written, and the call's timeout kills it."""

    executor_capabilities = frozenset(("args", "cwd", "env"))

    def __init__(self, place: str, script_shell: str) -> None:
        self.place = place
        self.script_shell = script_shell
        #: What runs a finalized command line (Windows renders one): the command interpreter there, the shell elsewhere.
        self.line_shell = "sh" if script_shell == "sh" else "cmd"
        self._runs: Dict[int, _Handle] = {}
        self._ended_streams: Dict[int, List[bool]] = {}
        self._lock = threading.Lock()

    def _send(self, request: Any) -> None:
        wants_input = request.input is not None
        start = start_of(
            request.command,
            request.args,
            cwd=request.cwd,
            env=request.env,
            stdin=wants_input,
            script_shell=self.line_shell,
        )
        handle = _launch(self.place, start, None)
        try:
            if wants_input:
                if request.input:
                    handle.write(bytes(request.input))
                handle.close_input()
        except BaseException:
            handle.kill()
            handle.destroy()
            raise
        with self._lock:
            self._runs[id(request)] = handle
            self._ended_streams[id(request)] = [False, False]

    def _receive(self, request: Any, wait: Optional[float]) -> Tuple[bytes, bytes, Optional[int]]:
        with self._lock:
            handle = self._runs[id(request)]
            ended = self._ended_streams[id(request)]
        budget = _SLICE_MS if wait is None else int(min(max(wait, 0.0) * 1000, _SLICE_MS))
        pieces = [b"", b""]
        for index, stream in enumerate((STDOUT, STDERR)):
            if not ended[index]:
                chunk = handle.read(stream, 0)
                if chunk is None:
                    ended[index] = True
                else:
                    pieces[index] = chunk
        if not any(pieces):
            if not all(ended):
                index = 1 if ended[0] else 0
                chunk = handle.read((STDOUT, STDERR)[index], budget)
                if chunk is None:
                    ended[index] = True
                else:
                    pieces[index] = chunk
            else:
                code = handle.exit(budget)
                if code is not None:
                    self._finish(request)
                    return b"", b"", code
        return pieces[0], pieces[1], None

    def _finish(self, request: Any) -> None:
        with self._lock:
            handle = self._runs.pop(id(request), None)
            self._ended_streams.pop(id(request), None)
        if handle is not None:
            handle.destroy()

    def _abandon(self, request: Any) -> bool:
        with self._lock:
            handle = self._runs.pop(id(request), None)
            self._ended_streams.pop(id(request), None)
        if handle is not None:
            handle.kill()
            handle.destroy()
        return False

    def spawn(
        self,
        *cmds: Any,
        executable: Optional[str] = None,
        cwd: Any = None,
        env: Any = None,
        terminal: Any = None,
        encoding: Optional[str] = None,
        errors: Optional[str] = None,
    ) -> ReachProcess:
        """A persistent program, optionally on a terminal (`terminal=True`), for `host.spawn(...)`."""
        from hostctl.executor import normalize_environment
        from hostctl.shell import POSIX_SHELL, POWERSHELL
        from hostctl.shell._grammar import starts_direct_command

        if errors is not None and encoding is None:
            encoding = "utf-8"
        environment = normalize_environment(env)
        direct = starts_direct_command(cmds)
        flavour = POWERSHELL if self.script_shell != "sh" else POSIX_SHELL
        if direct is not None:
            program, args = direct
            start = start_of(program, args, cwd=cwd, env=environment, stdin=True)
        elif cmds:
            script = flavour.script(cmds, cwd=None, env=None)
            start = {"shell": self.script_shell, "script": script, "stdin": True}
            if cwd is not None:
                start["cwd"] = str(cwd)
            if environment:
                start["env"] = [{"name": k, "value": v} for k, v in environment.items()]
        else:
            if cwd is not None or env is not None:
                raise ValueError("cwd and env require a command when spawning")
            start = {"argv": [executable or flavour.default_executable], "stdin": True}
        handle = _launch(self.place, start, terminal)
        return ReachProcess(handle, start.get("argv") or [start.get("script", "")], encoding=encoding, errors=errors)
