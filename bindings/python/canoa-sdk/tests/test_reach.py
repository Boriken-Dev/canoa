"""`host()`, `env()` and the HTTP client, over a stand-in `host_reach` (tests/fake_reach.py): the folders, programs and loopback server it
answers with are real, so what is checked is what the SDK asks of the reach and what it hands the provider back.

Needs the `host` extra (hostctl and pathapi); the syshttp cases need the `http` extra. Like the SDK's other tests it needs a build of
Guatiao's C surface (`GUATIAO_LIBRARY`).
"""

from __future__ import annotations

import gzip
import http.server
import json
import os
import pathlib
import subprocess
import sys
import threading
from typing import Any, Iterator, List

import pytest
from fake_reach import FakeReach
from guatiao.errors import BadValue, Gone, NotFound, Unsupported

import canoa_sdk as sdk
from canoa_sdk import reach
from canoa_sdk.reach import _wire

hostctl = pytest.importorskip("hostctl")
pathapi = pytest.importorskip("pathapi")

from canoa_sdk import http as sdk_http  # noqa: E402
from canoa_sdk.reach import system  # noqa: E402

PYTHON = sys.executable


def exe(*args: str) -> Any:
    return hostctl.Exec(PYTHON, *args)


@pytest.fixture(autouse=True)
def fresh_hosts() -> Iterator[None]:
    system.forget_hosts()
    yield
    system.forget_hosts()


@pytest.fixture(params=["posix", "windows"])
def paths(request: Any) -> str:
    return str(request.param)


@pytest.fixture
def fake(tmp_path: pathlib.Path, paths: str) -> Iterator[FakeReach]:
    fake = FakeReach(tmp_path, {"here": paths, "box": paths}, default="box")
    with reach.bound(fake):
        yield fake
    for process in fake.processes:
        assert process.popen.poll() is not None, "a program the test started still runs"


def where(paths: str, *names: str) -> str:
    """An absolute path of the place's flavour, the way the provider would write one."""
    return ("C:\\" if paths == "windows" else "/") + ("\\" if paths == "windows" else "/").join(names)


# The reach is the argument a slot is lent: the SDK keeps it for the call


def test_a_slot_that_does_not_name_the_reach_still_sees_it_for_the_call(tmp_path: pathlib.Path) -> None:
    seen: List[Any] = []

    class Mine(sdk.CatalogGenerator):
        generator = "mine"
        title = "Mine"

        def generate(self, request: Any, spawner: Any, host: Any) -> str:
            seen.append(reach.current())
            return reach.scope().place

    fake = FakeReach(tmp_path, default="here")
    assert Mine().generate({}, None, None, fake) == "here"
    assert seen == [fake]
    with pytest.raises(RuntimeError, match="no host call in progress"):
        reach.current()


def test_a_slot_that_names_the_reach_is_handed_it_too(tmp_path: pathlib.Path) -> None:
    class Explicit(sdk.CatalogGenerator):
        generator = "explicit"
        title = "Explicit"

        def generate(self, request: Any, spawner: Any, host: Any, reach: Any) -> str:
            return "named" if reach is fake else "wrong"

    fake = FakeReach(tmp_path)
    assert Explicit().generate({}, None, None, fake) == "named"


def test_the_reach_is_gone_when_the_slot_returns_and_a_failing_slot_lets_it_go(tmp_path: pathlib.Path) -> None:
    class Failing(sdk.CatalogGenerator):
        generator = "failing"
        title = "Failing"

        def generate(self, request: Any, spawner: Any, host: Any) -> str:
            reach.current()
            raise ValueError("no")

    with pytest.raises(ValueError):
        Failing().generate({}, None, None, FakeReach(tmp_path))
    with pytest.raises(RuntimeError):
        reach.current()


def test_a_host_made_in_a_call_raises_when_used_outside_one(fake: FakeReach, paths: str) -> None:
    path = sdk.host().path(where(paths, "x.txt"))
    path.write_text("kept")
    with reach.bound(None):
        with pytest.raises(RuntimeError, match="no host call in progress"):
            path.read_text()


def test_outside_a_slot_host_and_env_say_so() -> None:
    with pytest.raises(RuntimeError, match="no host call in progress"):
        sdk.host()
    with pytest.raises(RuntimeError, match="no host call in progress"):
        sdk.env("box")


# Paths


def test_a_path_writes_reads_lists_and_removes(fake: FakeReach, paths: str) -> None:
    host = sdk.host()
    folder = host.path(where(paths, "data"))
    folder.mkdir()
    note = folder / "note.txt"
    note.write_text("héllo", encoding="utf-8")
    note.write_bytes(note.read_bytes() + b"!")

    assert note.read_text(encoding="utf-8") == "héllo!"
    assert note.exists() and note.is_file() and folder.is_dir() and not (folder / "nope").exists()
    assert note.stat().st_size == len("héllo!".encode())
    assert sorted(p.name for p in folder.iterdir()) == ["note.txt"]

    note.rename(folder / "moved.txt")
    assert not note.exists()
    (folder / "moved.txt").unlink()
    folder.rmdir()
    assert not folder.exists()


def test_a_path_is_in_the_place_it_names_and_the_session_default_is_env(fake: FakeReach, paths: str) -> None:
    sdk.host().path(where(paths, "a.txt")).write_text("here")
    sdk.env("box").path(where(paths, "a.txt")).write_text("box")

    assert (fake.root / "here" / "a.txt").read_text() == "here"
    assert (fake.root / "box" / "a.txt").read_text() == "box"
    assert sdk.env().path(where(paths, "a.txt")).read_text() == "box"  # the scope's place is `box`


def test_a_file_opens_for_positioned_reads_writes_and_appends(fake: FakeReach, paths: str) -> None:
    target = sdk.host().path(where(paths, "f.bin"))
    with target.open("wb") as stream:
        stream.write(b"0123456789")
    with target.open("r+b") as stream:
        stream.seek(2)
        assert stream.read(3) == b"234"
        stream.seek(0)
        stream.write(b"AB")
        stream.truncate(8)
    with target.open("ab") as stream:
        stream.write(b"++")
    assert (fake.root / "here" / "f.bin").read_bytes() == b"AB23456 ++".replace(b" ", b"7")[:8] + b"++"
    with pytest.raises(FileExistsError):
        target.open("xb")
    with target.open("rb") as stream:
        stream.seek(-2, os.SEEK_END)
        assert stream.read() == b"++"


def test_a_failure_is_the_exception_python_raises_for_it(fake: FakeReach, paths: str) -> None:
    host = sdk.host()
    with pytest.raises(FileNotFoundError):
        host.path(where(paths, "missing")).read_bytes()
    with pytest.raises(FileNotFoundError):
        host.path(where(paths, "missing", "x")).write_text("no parent")
    (fake.root / "here" / "f").write_text("file")
    with pytest.raises(FileExistsError):
        host.path(where(paths, "f")).mkdir()
    with pytest.raises(NotADirectoryError):
        list(host.path(where(paths, "f")).iterdir())
    with pytest.raises(NotADirectoryError):
        host.path(where(paths, "f")).rmdir()
    (fake.root / "here" / "d").mkdir()
    with pytest.raises(IsADirectoryError):
        host.path(where(paths, "d")).unlink()


def test_a_listing_longer_than_a_page_is_read_page_by_page(fake: FakeReach, paths: str) -> None:
    folder = fake.root / "here" / "many"
    folder.mkdir()
    for index in range(2600):
        (folder / f"{index:05}").touch()
    names = [p.name for p in sdk.host().path(where(paths, "many")).iterdir()]
    assert len(names) == 2600 and names == sorted(names)


def test_a_symbolic_link_is_made_and_read(fake: FakeReach, paths: str) -> None:
    host = sdk.host()
    (fake.root / "here" / "t").write_text("t")
    link = host.path(where(paths, "l"))
    try:
        link.symlink_to("t")
    except OSError as error:  # Windows without the right to make links
        pytest.skip(str(error))
    assert str(link.readlink()) == "t"


def test_a_place_the_host_does_not_have_is_refused_by_name(fake: FakeReach) -> None:
    with pytest.raises(reach.UnknownPlaceError, match="this host has no environment nope"):
        sdk.env("nope")
    assert isinstance(reach.UnknownPlaceError("x"), LookupError)


def test_places_and_scope_say_what_the_reach_says(fake: FakeReach) -> None:
    assert [p.name for p in sdk.places()] == ["here", "box"]
    assert sdk.scope() == _wire.ReachScope("host", None, "box", "the host's network")


# Programs


def test_run_answers_a_completed_process(fake: FakeReach) -> None:
    result = sdk.host().run(exe("-c", "print('hi')"), text=True)
    assert result.returncode == 0 and result.stdout.strip() == "hi"
    assert fake.calls.count("spawn") == 1


def test_run_of_a_list_asks_the_place_to_run_the_command_in_its_own_shell(fake: FakeReach, paths: str) -> None:
    asked: List[Any] = []
    original = fake.spawn

    def record(place: str, start: Any) -> Any:
        asked.append(start)
        return original(place, {"argv": [PYTHON, "-c", "print('listed')"]})  # this machine has no POSIX shell to run it in

    fake.spawn = record  # type: ignore[method-assign]
    assert sdk.host().run(["git", "log", "--oneline"], text=True).stdout.strip() == "listed"
    (start,) = asked
    line = start["script"] if "script" in start else " ".join(start["argv"])
    assert "git" in line and "--oneline" in line


def test_run_raises_on_a_failing_status_and_returns_it_without_check(fake: FakeReach) -> None:
    failing = exe("-c", "import sys; sys.stderr.write('bad'); sys.exit(3)")
    with pytest.raises(subprocess.CalledProcessError) as caught:
        sdk.host().run(failing, text=True)
    assert caught.value.returncode == 3 and caught.value.stderr == "bad"
    assert sdk.host().run(failing, check=False, text=True).returncode == 3


def test_run_takes_input_a_working_folder_and_environment_changes(fake: FakeReach, paths: str) -> None:
    (fake.root / "here" / "work").mkdir()
    script = "import os, sys; print(sys.stdin.read().upper(), os.getcwd().replace(chr(92), '/').split('/')[-1], os.environ['PROBE'])"
    result = sdk.host().run(exe("-c", script), input="abc", cwd=where(paths, "work"), env={"PROBE": "42"}, text=True)
    assert result.stdout.split() == ["ABC", "work", "42"]


def test_run_gives_up_on_a_program_past_its_timeout_and_the_host_kills_it(fake: FakeReach) -> None:
    with pytest.raises(subprocess.TimeoutExpired):
        sdk.host().run(exe("-c", "import time; time.sleep(60)"), timeout=0.5)
    assert fake.processes[-1].popen.poll() is not None


def test_run_in_the_other_place_asks_that_place(fake: FakeReach) -> None:
    seen: List[str] = []
    original = fake.spawn
    fake.spawn = lambda place, start: (seen.append(place), original(place, start))[1]  # type: ignore[method-assign]
    sdk.env("box").run(exe("-c", "pass"))
    sdk.host().run(exe("-c", "pass"))
    assert seen == ["box", "here"]


def read_line(process: Any) -> Any:
    """What a program printed up to its line end (a line may arrive in pieces)."""
    seen = process.read(64)
    while not seen.endswith(b"\n" if isinstance(seen, bytes) else "\n"):
        more = process.read(64)
        if not more:
            break
        seen += more
    return seen


def test_spawn_is_a_persistent_process_that_reads_and_writes(fake: FakeReach) -> None:
    script = "import sys\nfor line in sys.stdin:\n    print(line.strip().upper(), flush=True)\n"
    with sdk.host().spawn(exe("-X", "utf8", "-u", "-c", script), encoding="utf-8") as process:
        process.write("ping\n")
        assert read_line(process).strip() == "PING"
        process.write("héllo\n")
        assert read_line(process).strip() == "HÉLLO"
        process.send_eof()
        assert process.wait(10) == 0
        assert process.read() == ""
        assert process.returncode == 0


def test_spawn_without_an_encoding_reads_bytes_and_a_running_one_is_killed_on_close(fake: FakeReach) -> None:
    with sdk.host().spawn(exe("-u", "-c", "import time; print('up', flush=True); time.sleep(60)")) as process:
        assert read_line(process).strip() == b"up"
        assert process.returncode is None
    assert fake.processes[-1].popen.poll() is not None


def test_a_terminal_is_what_the_place_offers(fake: FakeReach) -> None:
    with pytest.raises(NotImplementedError):
        sdk.host().spawn(exe("-c", "pass"), terminal=True)
    with pytest.raises(NotImplementedError, match="a program, not a script"):
        sdk.host().spawn("echo hi", terminal=True)


def test_info_names_the_place_it_describes(fake: FakeReach, paths: str) -> None:
    info = sdk.env("box").info()
    assert (info.os_family, info.os_name, info.architecture) == (paths, "windows" if paths == "windows" else "linux", "x86_64")
    assert type(sdk.host()).__name__ == ("CanoaWindowsHost" if paths == "windows" else "CanoaHost")


def test_the_canoa_scheme_opens_a_host_from_a_uri(fake: FakeReach) -> None:
    config = hostctl.HostConfig("canoa://box")
    assert isinstance(config, system.CanoaConfig) and str(config) == "canoa://box" and config.place == "box"
    assert hostctl.HostConfig("canoa:").place == "" and str(hostctl.HostConfig("canoa:")) == "canoa:"
    with config as host:
        host.path("/probe").write_text("x") if fake.places_by_name["box"] == "posix" else host.path("C:\\probe").write_text("x")
    assert (fake.root / "box" / "probe").read_text() == "x"
    with pytest.raises(ValueError):
        hostctl.HostConfig("canoa://box?executor=ssh")


# Through Guatiao: the reach is a real lent object and every answer a real value


def test_a_slot_called_through_guatiao_reaches_paths_programs_and_the_network(tmp_path: pathlib.Path, server: str) -> None:
    from guatiao import provide
    from guatiao.registry import Registry

    class Probe(sdk.SettingsSection):
        section = "probe"
        title = "Probe"
        stored = "provider"

        def read(self) -> Any:
            here = sdk.host()
            note = here.path("/g.txt")
            note.write_text("hi")
            with note.open("rb") as stream:
                raw = stream.read()
            try:
                here.path("/missing").read_bytes()
                missing = "no error"
            except FileNotFoundError as error:
                missing = type(error).__name__
            with sdk_http.client() as client:
                web = client.request("GET", f"{server}/hello").read().decode()
            return {
                "raw": raw.decode(),
                "listing": [p.name for p in here.path("/").iterdir()],
                "ran": here.run(exe("-c", "print(1 + 1)"), text=True).stdout.strip(),
                "missing": missing,
                "web": web,
                "scope": sdk.scope().place,
                "places": [p.name for p in sdk.places()],
            }

    fake = FakeReach(tmp_path, {"here": "posix"})
    with Registry("reach-test", "0.1") as registry:
        registry.register_library(provide.library("probe", "1", providers=[Probe]))
        remote = registry.bind("probe_probe", sdk.kinds.SettingsSection)
        with remote.read(fake) as answer:
            seen = answer.to_python()
    assert seen == {
        "raw": "hi",
        "listing": ["g.txt"],
        "ran": "2",
        "missing": "FileNotFoundError",
        "web": "hello",
        "scope": "here",
        "places": ["here"],
    }
    assert (tmp_path / "here" / "g.txt").read_text() == "hi" and fake.calls.count("begin") == 1


def test_the_example_provider_reads_a_folder_of_the_environment_and_falls_back_to_its_mirror(fake: FakeReach, paths: str, server: str) -> None:
    import importlib.util

    path = pathlib.Path(__file__).resolve().parents[4] / "examples" / "providers" / "python" / "reach" / "reach_ui.py"
    spec = importlib.util.spec_from_file_location("reach_ui_example", path)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module  # a dataclass reads its module
    spec.loader.exec_module(module)

    class Handed:
        def destroy(self) -> None:
            return None

    (fake.root / "box" / "catalog.json").write_text('{"skills": []}')
    source = module.FolderCatalog()
    name = where(paths, "catalog.json")
    request = {"fields": json.dumps({"path": name, "mirror": f"{server}/hello"})}
    assert source.generate(request, Handed(), Handed(), fake) == '{"skills": []}'  # the file wins: `env()` is `box`, the session's place
    request = {"fields": json.dumps({"path": where(paths, "absent.json"), "mirror": f"{server}/hello"})}
    assert source.generate(request, Handed(), Handed(), fake) == "hello"
    request = {"fields": json.dumps({"path": where(paths, "absent.json")})}
    with pytest.raises(FileNotFoundError):
        source.generate(request, Handed(), Handed(), fake)
    assert module.GitLogTab().tail({"lines": 5}, fake).strip() != ""


# Words a failure starts with


@pytest.mark.parametrize(
    ("word", "expected"),
    [
        ("not_found", FileNotFoundError),
        ("denied", PermissionError),
        ("outside_root", PermissionError),
        ("exists", FileExistsError),
        ("not_a_directory", NotADirectoryError),
        ("is_a_directory", IsADirectoryError),
        ("not_empty", OSError),
        ("crosses_devices", OSError),
        ("timeout", TimeoutError),
        ("connect", ConnectionError),
        ("proxy", ConnectionError),
        ("route", ConnectionError),
        ("too_large", OSError),
    ],
)
def test_every_word_of_the_reach_is_an_exception_python_knows(word: str, expected: type) -> None:
    error = _wire.translate(BadValue(f"{word}: why"))
    assert type(error) is expected and "why" in str(error)


def test_the_errno_of_a_word_is_the_one_python_uses() -> None:
    import errno

    assert _wire.translate(BadValue("not_empty: x")).errno == errno.ENOTEMPTY  # type: ignore[attr-defined]
    assert _wire.translate(BadValue("crosses_devices: x")).errno == errno.EXDEV  # type: ignore[attr-defined]
    assert _wire.translate(BadValue("too_large: x")).errno == errno.EFBIG  # type: ignore[attr-defined]
    import ssl

    assert isinstance(_wire.translate(BadValue("tls: bad certificate")), ssl.SSLError)
    assert isinstance(_wire.translate(Unsupported("unsupported: no files")), NotImplementedError)
    assert isinstance(_wire.translate(Gone("handle gone")), ConnectionError)
    assert isinstance(_wire.translate(NotFound("something")), FileNotFoundError)


# HTTP


class _Handler(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args: Any) -> None:
        return None

    def _reply(self, status: int, body: bytes, **headers: str) -> None:
        self.send_response(status)
        self.send_header("Content-Length", str(len(body)))
        for name, value in headers.items():
            self.send_header(name.replace("_", "-"), value)
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self) -> None:
        if self.path == "/hello":
            self._reply(200, b"hello", Content_Type="text/plain", X_Seen=self.headers.get("X-Probe", ""))
        elif self.path == "/gzip":
            body = gzip.compress(b"zipped " * 50)
            self._reply(200, body, Content_Encoding="gzip") if "gzip" in self.headers.get("Accept-Encoding", "") else self._reply(200, b"plain")
        elif self.path == "/big":
            self._reply(200, b"x" * (9 * 1024 * 1024))
        elif self.path == "/redirect":
            self._reply(302, b"", Location="/hello")
        else:
            self._reply(404, b"nothing here")

    def do_POST(self) -> None:
        length = int(self.headers.get("Content-Length", "0"))
        body = self.rfile.read(length)
        self._reply(201, json.dumps({"path": self.path, "length": length, "text": body.decode("utf-8", "replace")}).encode(), Content_Type="application/json")


@pytest.fixture
def server() -> Iterator[str]:
    httpd = http.server.ThreadingHTTPServer(("127.0.0.1", 0), _Handler)
    threading.Thread(target=httpd.serve_forever, daemon=True).start()
    try:
        yield f"http://127.0.0.1:{httpd.server_address[1]}"
    finally:
        httpd.shutdown()
        httpd.server_close()


def test_a_get_goes_through_begin_and_comes_back_a_pathapi_response(fake: FakeReach, server: str) -> None:
    with sdk_http.client() as client:
        reply = client.request("GET", f"{server}/hello", headers={"X-Probe": "42"})
    assert (reply.status, reply.reason) == (200, "OK")
    assert reply.read() == b"hello" and reply.headers["x-seen"] == "42" and reply.url == f"{server}/hello"
    assert fake.calls.count("begin") == 1 and "fetch" not in fake.calls  # the client asks for a stream, which is how it bounds a reply
    sent = fake.requests[0]
    assert sent["method"] == "GET" and sent["headers"]["X-Probe"] == "42" and sent["request"]["max_redirects"] == 0
    assert sent["request"]["decode"] is False


def test_a_post_with_a_body_sends_the_bytes_and_its_length(fake: FakeReach, server: str) -> None:
    with sdk_http.client() as client:
        reply = client.request("POST", f"{server}/echo", data=json.dumps({"k": "v"}).encode(), headers={"Content-Type": "application/json"})
    assert reply.status == 201
    assert json.loads(reply.read()) == {"path": "/echo", "length": 10, "text": '{"k": "v"}'}
    assert fake.requests[0]["request"]["body_length"] == 10 and fake.requests[0]["body"] == b'{"k": "v"}'


def test_a_transport_asked_for_no_stream_sends_a_whole_request_through_fetch(fake: FakeReach, server: str) -> None:
    transport = sdk_http.PathapiTransport()
    reply = transport.send("POST", f"{server}/echo", headers={"Content-Type": "text/plain"}, body=b"abc", timeout=(5, 5))
    assert reply.status == 201 and json.loads(reply.read())["text"] == "abc"
    assert fake.calls == ["fetch"] and fake.requests[0]["request"]["body"] == b"abc"
    assert fake.requests[0]["request"]["max_reply_bytes"] == pathapi.http.MAX_REPLY_BYTES
    assert fake.requests[0]["request"]["connect_timeout_ms"] == 5000
    streamed = transport.send("GET", f"{server}/hello", headers={}, timeout=(5, 5), stream=True)
    assert streamed.read() == b"hello" and fake.calls == ["fetch", "begin"]


def test_a_body_that_is_not_in_memory_is_sent_through_begin_and_a_stream_is_read_as_it_comes(fake: FakeReach, server: str) -> None:
    pieces = (part for part in (b"one,", b"two,", b"three"))
    with sdk_http.client() as client:
        reply = client.request("POST", f"{server}/stream", data=pieces)
        assert json.loads(reply.read())["text"] == "one,two,three"
        streamed = client.request("GET", f"{server}/hello", stream=True)
        assert streamed.read(2) == b"he" and streamed.read() == b"llo"
        streamed.close()
    assert fake.calls.count("begin") == 2


def test_a_gzip_reply_is_decoded_by_the_client_not_the_host(fake: FakeReach, server: str) -> None:
    with sdk_http.client() as client:
        reply = client.request("GET", f"{server}/gzip")
    assert reply.read() == b"zipped " * 50
    assert fake.requests[0]["request"]["decode"] is False


def test_the_client_owns_redirects_and_an_error_status_is_a_reply(fake: FakeReach, server: str) -> None:
    with sdk_http.client() as client:
        assert client.request("GET", f"{server}/redirect").read() == b"hello"
        missing = client.request("GET", f"{server}/missing")
    assert missing.status == 404 and missing.read() == b"nothing here"
    assert [r["request"]["url"] for r in fake.requests] == [f"{server}/redirect", f"{server}/hello", f"{server}/missing"]


def test_a_reply_longer_than_the_client_holds_is_a_file_too_big_error(fake: FakeReach, server: str) -> None:
    import errno

    with sdk_http.client() as client, pytest.raises(OSError) as caught:
        client.request("GET", f"{server}/big")
    assert caught.value.errno == errno.EFBIG
    with pytest.raises(OSError) as direct:  # a transport that is asked to hold the reply is told the same by the host
        sdk_http.PathapiTransport().send("GET", f"{server}/big", headers={}, timeout=(5, 5))
    assert direct.value.errno == errno.EFBIG


@pytest.mark.parametrize(
    ("word", "expected"),
    [("timeout", TimeoutError), ("connect", ConnectionError), ("route", ConnectionError), ("tls", __import__("ssl").SSLError), ("invalid", OSError)],
)
def test_a_failure_of_the_request_is_one_of_the_exceptions_a_transport_may_raise(
    fake: FakeReach, server: str, word: str, expected: type, monkeypatch: pytest.MonkeyPatch
) -> None:
    def refuse(request: Any) -> Any:
        raise BadValue(f"{word}: the host could not")

    monkeypatch.setattr(fake, "fetch", refuse)
    monkeypatch.setattr(fake, "begin", refuse)
    with sdk_http.client() as client, pytest.raises(expected) as caught:
        client.request("GET", f"{server}/hello")
    with pytest.raises(expected):
        sdk_http.PathapiTransport().send("GET", f"{server}/hello", headers={}, timeout=(5, 5))
    assert "127.0.0.1" not in str(caught.value)
    if word == "invalid":
        import errno

        assert caught.value.errno == errno.EIO  # type: ignore[attr-defined]


def test_a_request_the_contract_refuses_is_refused_before_the_reach_is_asked(fake: FakeReach) -> None:
    with sdk_http.client() as client:
        with pytest.raises(ValueError):
            client.request("GET", "ftp://example.org/")
        with pytest.raises(ValueError):
            client.request("GET", "http://user:pw@example.org/")
    assert fake.requests == []


def test_the_syshttp_client_and_fetch_go_through_the_host_too(fake: FakeReach, server: str) -> None:
    pytest.importorskip("syshttp")
    with sdk_http.syshttp_client() as client:
        assert client.request("GET", f"{server}/hello").content == b"hello"
        posted = client.request("POST", f"{server}/echo", data=b"abc")
    assert posted.json()["text"] == "abc"
    assert sdk_http.fetch(f"{server}/hello").text() == "hello"
    assert sdk_http.fetch(f"{server}/echo", "POST", json={"a": 1}).status == 201
    assert fake.calls.count("begin") == 4


def _clear_defaults(monkeypatch: pytest.MonkeyPatch) -> str:
    """Unsets what `use_as_default()` sets, under every name it may be read by; the name syshttp reads its setting under."""
    pytest.importorskip("syshttp")
    from syshttp.env import HTTPEnv

    variable = HTTPEnv().name("SYSHTTP_DEFAULT_TRANSPORT")
    for name in ("SYSHTTP_DEFAULT_TRANSPORT", variable, "PATHAPI_HTTP_TRANSPORT"):
        monkeypatch.delenv(name, raising=False)
    return variable


def test_use_as_default_sets_the_variables_only_when_asked_and_only_when_unset(monkeypatch: pytest.MonkeyPatch) -> None:
    variable = _clear_defaults(monkeypatch)
    assert variable not in os.environ and "PATHAPI_HTTP_TRANSPORT" not in os.environ  # importing the SDK sets nothing
    monkeypatch.setenv("PATHAPI_HTTP_TRANSPORT", "builtin")
    changed = sdk_http.use_as_default()
    assert changed == {variable: "canoa_sdk.reach.http:SyshttpTransport"}
    assert os.environ["PATHAPI_HTTP_TRANSPORT"] == "builtin"
    assert sdk_http.use_as_default() == {}
    monkeypatch.delenv(variable)


def test_a_client_that_names_no_transport_uses_the_hosts_after_use_as_default(fake: FakeReach, server: str, monkeypatch: pytest.MonkeyPatch) -> None:
    _clear_defaults(monkeypatch)
    from syshttp.client import HTTPClient

    with HTTPClient() as before:
        assert not isinstance(before.transport, sdk_http.SyshttpTransport)
    changed = sdk_http.use_as_default()
    try:
        with HTTPClient() as client:
            assert client.request("GET", f"{server}/hello").content == b"hello"
        assert fake.calls.count("begin") == 1
        if "canoa" in pathapi.http.transport_names():  # the entry point exists once the SDK is installed
            assert isinstance(pathapi.http.default_transport(), sdk_http.PathapiTransport)
    finally:
        for name in changed:
            os.environ.pop(name, None)


def test_python_s_own_urllib_is_left_alone(fake: FakeReach, server: str) -> None:
    import urllib.request

    with urllib.request.urlopen(f"{server}/hello") as reply:
        assert reply.read() == b"hello"
    assert fake.calls.count("fetch") == 0 and fake.calls.count("begin") == 0


# The libraries are optional


def test_a_provider_without_the_extras_loads_and_the_calls_that_need_them_say_which_extra(tmp_path: pathlib.Path) -> None:
    code = """
import sys, pathlib
for name in ("hostctl", "pathapi", "syshttp"):
    sys.modules[name] = None
import canoa_sdk
from canoa_sdk import http, reach
class Mine(canoa_sdk.CatalogGenerator):
    generator = "mine"
    title = "Mine"
    def generate(self, request, spawner, host):
        return "ok"
assert Mine().generate({}, None, None, None) == "ok"
for call, extra in ((canoa_sdk.host, "host"), (lambda: canoa_sdk.env("box"), "host"), (http.client, "host"), (http.syshttp_client, "http")):
    try:
        with reach.bound(object()):
            call()
    except ImportError as error:
        assert f'canoa-sdk[{extra}]' in str(error), str(error)
    except Exception as error:
        raise SystemExit(f"{type(error).__name__}: {error}")
    else:
        raise SystemExit("no ImportError")
print("ok")
"""
    # `env("box")` asks the reach for its scope before it needs hostctl, so give it one that answers.
    code = code.replace("with reach.bound(object()):", "with reach.bound(__import__('fake_reach').FakeReach(pathlib.Path(sys.argv[1]))):")
    environment = {**os.environ, "PYTHONPATH": os.pathsep.join([*sys.path, str(pathlib.Path(__file__).parent)])}
    done = subprocess.run([PYTHON, "-c", code, str(tmp_path)], env=environment, capture_output=True, text=True, timeout=120)
    assert done.stdout.strip() == "ok", done.stdout + done.stderr
