"""`egress(id)`: the host's answer decides which routes exist, and a request leaves by the egress it was given, never the call's own.

The egresses here are stand-ins that wrap a fake reach each, so what each was asked is seen on it; the real host's rule (a scope's own
route, a route shared with it, everything else the same refusal as a missing one) is run in `crates/canoa-host/tests/script_providers.rs`.
"""

from __future__ import annotations

import http.server
import pathlib
import threading
from typing import Any, Dict, Iterator, List

import pytest
from fake_reach import FakeReach
from guatiao.errors import NotFound

import canoa_sdk as sdk
from canoa_sdk import reach


class _Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self) -> None:  # noqa: N802
        body = b"hello"
        self.send_response(200)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args: Any) -> None:
        return None


class FakeEgress:
    """What the host hands out: describes itself and sends through a fake reach of its own, so each one's requests are its own."""

    def __init__(self, root: pathlib.Path, id: str) -> None:
        self.id, self.inner, self.destroyed = id, FakeReach(root), False

    def describe(self) -> Dict[str, Any]:
        return {"id": self.id, "title": self.id or "own", "route": f"the route {self.id}"}

    def fetch(self, request: Any) -> Any:
        return self.inner.fetch(request)

    def begin(self, request: Any) -> Any:
        return self.inner.begin(request)

    def destroy(self) -> None:
        self.destroyed = True


class EgressReach(FakeReach):
    """A reach whose own route is `corp` and that shares `granted` with the scope."""

    def __init__(self, root: pathlib.Path) -> None:
        super().__init__(root)
        self.root_path, self.given = root, {}

    def egress(self, id: str) -> FakeEgress:
        if id in ("", "corp"):
            key = "corp"
        elif id == "granted":
            key = "granted"
        else:
            raise NotFound(f"not_found: no egress {id}")
        made = FakeEgress(self.root_path, key)
        self.given.setdefault(key, []).append(made)
        return made


@pytest.fixture
def server() -> Iterator[str]:
    httpd = http.server.ThreadingHTTPServer(("127.0.0.1", 0), _Handler)
    threading.Thread(target=httpd.serve_forever, daemon=True).start()
    try:
        yield f"http://127.0.0.1:{httpd.server_address[1]}"
    finally:
        httpd.shutdown()
        httpd.server_close()


@pytest.fixture
def lent(tmp_path: pathlib.Path) -> Iterator[EgressReach]:
    fake = EgressReach(tmp_path)
    with reach.bound(fake):
        yield fake


def test_the_scope_s_own_egress_is_given_with_no_id_or_its_own(lent: EgressReach) -> None:
    for id in ("", "corp"):
        own = sdk.egress(id)
        assert (own.id, own.title, own.route) == ("corp", "corp", "the route corp")
    assert len(lent.given["corp"]) == 2


def test_a_request_leaves_by_the_egress_asked_for_and_by_no_other(lent: EgressReach, server: str) -> None:
    pytest.importorskip("pathapi")
    shared = sdk.egress("granted")
    reply = shared.transport().send("GET", f"{server}/x", headers={}, timeout=(5, 5))
    assert reply.status == 200 and reply.read() == b"hello"
    [granted] = lent.given["granted"]
    assert granted.inner.calls == ["fetch"] and [r["url"] for r in granted.inner.requests] == [f"{server}/x"]
    assert lent.calls.count("fetch") == 0 and lent.requests == [], "the call's own route sent nothing"


def test_a_route_the_host_will_not_give_is_the_same_refusal_as_one_it_does_not_have(lent: EgressReach) -> None:
    said = []
    for id in ("corp-2", "ghost"):
        with pytest.raises(sdk.UnknownEgressError) as caught:
            sdk.egress(id)
        said.append(str(caught.value).replace(id, "ID"))
    assert said[0] == said[1] and "no egress ID" in said[0]


def test_a_closed_egress_is_let_go_and_refuses_another_request(lent: EgressReach) -> None:
    own = sdk.egress()
    own.close()
    [made] = lent.given["corp"]
    assert made.destroyed
    with pytest.raises(sdk.UnknownEgressError):
        own.transport()


def test_the_egress_ends_with_the_call_that_made_it(tmp_path: pathlib.Path) -> None:
    fake = EgressReach(tmp_path)
    with reach.bound(fake):
        sdk.egress("granted")
        [made] = fake.given["granted"]
        assert not made.destroyed
    assert made.destroyed


def test_egress_works_only_while_the_host_is_calling_a_slot() -> None:
    with pytest.raises(RuntimeError, match="no host call in progress"):
        sdk.egress()


def test_provider_refuses_an_unknown_id_and_an_egress_is_not_found_that_way(lent: EgressReach) -> None:
    from canoa_sdk import services

    class Views:
        def get(self, key: str) -> Any:
            raise LookupError(f"no provider is filed under {key}")

    original = services._host
    services._host = lambda: Views()  # type: ignore[assignment]
    try:
        with pytest.raises(sdk.UnknownProviderError):
            sdk.provider("egress", "corp")
    finally:
        services._host = original  # type: ignore[assignment]
