"""`providers_of`, `service` and `Client`, over a stand-in for what Guatiao's `guatiao.host` answers (a real one needs a host that loaded
the code: `crates/canoa-host/tests/script_providers.rs` runs that) and a stand-in `host_reach` that names the services.

The kinds are real: a kind class written from the descriptions, so what the clients ask of a table (its slots, the lent reach) is what
Guatiao's `Remote` would be asked.
"""

from __future__ import annotations

import types
from typing import Any, List

import pytest
from guatiao.errors import NotFound, Unsupported

import canoa_sdk as sdk
from canoa_sdk import kinds, reach, services


class Value:
    """What Guatiao answers a `value` slot with: read as plain data, then closed."""

    def __init__(self, data: Any) -> None:
        self.data, self.closed = data, False

    def to_python(self) -> Any:
        return self.data

    def close(self) -> None:
        self.closed = True


class Backend:
    """A table of `config_store`: `read` takes the lent reach, which is how the client's filling of it is seen."""

    kind = kinds.ConfigStore.kind

    def __init__(self) -> None:
        self.calls: List[Any] = []
        self._hold = None

    def has(self, slot: str) -> bool:
        return True

    def describe(self) -> Value:
        return Value({"title": "Memory"})

    def read(self, given: Any) -> Value:
        self.calls.append(given)
        return Value({})


class View:
    def __init__(self, key: str, available: bool = True) -> None:
        self.key, self.kinds, self.display_name, self.version = key, ("config_store",), key.title(), "1"
        self._available = available

    def serves(self, kind: Any) -> bool:
        return kind in self.kinds

    def why_not(self) -> Any:
        return None if self._available else "not here"


class FakeHost:
    def __init__(self) -> None:
        self.views = [View("memory"), View("broken", available=False)]
        self.bound: List[Any] = []

    def list(self, kind: Any) -> List[Any]:
        assert kind is kinds.ConfigStore
        return self.views

    def get(self, key: str) -> Any:
        for view in self.views:
            if view.key == key:
                return view
        raise NotFound(0, f"no provider is filed under `{key}`")

    def bind(self, view: Any, kind: Any) -> Any:
        self.bound.append((view.key, kind))
        return Backend()


class Reach:
    """A `host_reach` that offers one service."""

    def services(self) -> Value:
        return Value([{"name": "store", "kind": "config_store", "provider": "memory", "title": None, "extension": "demo"}])

    def service(self, name: str) -> Value:
        if name != "store":
            raise NotFound(0, f"not_found: no service {name}")
        return self.services_one()

    def services_one(self) -> Value:
        return Value(self.services().data[0])


@pytest.fixture
def host(monkeypatch: pytest.MonkeyPatch) -> FakeHost:
    fake = FakeHost()
    monkeypatch.setattr(services, "_host", lambda: fake)
    return fake


class StoreClient(sdk.Client, kind=kinds.ConfigStore):
    pass


def test_the_providers_of_a_kind_are_listed_with_what_they_declare_and_whether_they_run(host: FakeHost) -> None:
    with reach.bound(Reach()):
        found = sdk.providers_of(StoreClient)
        assert [(p.key, p.available(), p.why_not()) for p in found] == [("memory", True, None), ("broken", False, "not here")]
        assert found[0].kinds == ("config_store",) and found[0].serves("config_store")


def test_a_client_fills_the_lent_reach_and_answers_plain_data(host: FakeHost) -> None:
    here = Reach()
    with reach.bound(here):
        client = sdk.providers_of(StoreClient)[0].client()
        assert isinstance(client, StoreClient)
        assert client.describe() == {"title": "Memory"}
        assert client.read() == {}
        assert client.remote.calls == [here]


def test_what_a_call_took_is_given_back_when_it_returns(host: FakeHost, monkeypatch: pytest.MonkeyPatch) -> None:
    given: List[Any] = []
    monkeypatch.setattr(services, "_give_back", lambda thing: given.append(thing))
    with reach.bound(Reach()):
        provider = sdk.providers_of(StoreClient)[0]
        provider.client()
        assert given == []
    # each view the host listed, and the table bound from one
    assert len(given) == len(host.views) + 1


def test_an_object_a_slot_answers_is_a_client_of_its_kind_and_is_destroyed_when_the_call_returns() -> None:
    class Handle:
        kind = types.SimpleNamespace(name="spawned_process")
        destroyed = 0

        def destroy(self) -> None:
            self.destroyed += 1

    handle = Handle()
    with reach.bound(Reach()):
        made = sdk.Client(Backend())._answered(types.SimpleNamespace(returns=object()), handle)
        assert isinstance(made, sdk.Client) and made.remote is handle
        assert handle.destroyed == 0
    assert handle.destroyed == 1


def test_a_slot_the_provider_left_unfilled_runs_the_kinds_default() -> None:
    class Defaulting(sdk.Client, kind=kinds.ConfigStore):
        def _default_revision(self, *args: Any) -> str:
            return "default"

    backend = Backend()
    backend.has = lambda slot: slot != "revision"  # type: ignore[method-assign]
    with reach.bound(Reach()):
        assert Defaulting(backend)._invoke("revision") == "default"
        with pytest.raises(Unsupported):
            sdk.Client(backend)._invoke("revision")


def test_a_service_is_found_by_name_and_bound_as_the_kind_it_declares(host: FakeHost) -> None:
    with reach.bound(Reach()):
        client = sdk.service("store", StoreClient)
        assert isinstance(client, StoreClient) and host.bound == [("memory", kinds.ConfigStore)]
        assert isinstance(sdk.service("store"), sdk.Client)
        assert host.bound[-1] == ("memory", kinds.ConfigStore)


def test_a_service_nobody_declares_or_of_another_kind_is_refused(host: FakeHost) -> None:
    with reach.bound(Reach()):
        with pytest.raises(sdk.UnknownServiceError):
            sdk.service("missing")
        with pytest.raises(TypeError, match="not a notifier"):
            sdk.service("store", "notifier")


def test_a_kind_named_by_a_string_needs_an_sdk_that_defines_it(host: FakeHost) -> None:
    with reach.bound(Reach()):
        with pytest.raises(LookupError, match="no kind class is known"):
            sdk.providers_of("no_such_kind")


def test_the_services_are_listed_as_plain_data() -> None:
    with reach.bound(Reach()):
        assert [offer["name"] for offer in sdk.services.services()] == ["store"]


def test_the_host_of_a_place_offers_them_too(host: FakeHost) -> None:
    pytest.importorskip("hostctl")
    pytest.importorskip("pathapi")
    from fake_reach import FakeReach

    class Offering(FakeReach):
        def services(self) -> Value:
            return Reach().services()

        def service(self, name: str) -> Value:
            return Reach().service(name)

    import pathlib
    import tempfile

    with tempfile.TemporaryDirectory() as folder:
        with reach.bound(Offering(pathlib.Path(folder), {"here": "posix"}, default="here")):
            here = sdk.host()
            assert [offer["name"] for offer in here.services()] == ["store"]
            assert isinstance(here.service("store", StoreClient), StoreClient)
            assert len(here.providers_of(StoreClient)) == 2

