"""`read_secret(id)`: the host's answer decides which secrets exist, and a refusal is the same as an absence.

The reach here is a stand-in; the real host's rule (a secret an account's settings name, one the person shared, everything else the
same refusal as a missing one) is run in `crates/canoa-host/tests/script_providers.rs`.
"""

from __future__ import annotations

import pathlib
from typing import Iterator, List

import pytest
from fake_reach import FakeReach
from guatiao.errors import Gone, NotFound

import canoa_sdk as sdk
from canoa_sdk import reach

VALUE = "kx4-not-a-real-secret-77ab"


class SecretReach(FakeReach):
    def __init__(self, root: pathlib.Path) -> None:
        super().__init__(root)
        self.asked: List[str] = []

    def secret(self, id: str) -> str:
        self.asked.append(id)
        if id == "own":
            return VALUE
        if id == "shut":
            raise Gone("locked: the store is locked")
        if id == "down":
            raise Gone("unavailable: the keyring did not answer")
        raise NotFound(f"not_found: no secret {id}")


@pytest.fixture
def lent(tmp_path: pathlib.Path) -> Iterator[SecretReach]:
    fake = SecretReach(tmp_path)
    with reach.bound(fake):
        yield fake


def test_the_value_the_host_gives_is_a_str(lent: SecretReach) -> None:
    assert sdk.read_secret("own") == VALUE
    assert lent.asked == ["own"]


def test_a_secret_the_host_will_not_give_is_the_same_refusal_as_one_the_store_does_not_hold(lent: SecretReach) -> None:
    said = []
    for id in ("someone-elses", "ghost"):
        with pytest.raises(sdk.UnknownSecretError) as caught:
            sdk.read_secret(id)
        assert VALUE not in str(caught.value)
        said.append(str(caught.value).replace(id, "ID"))
    assert said[0] == said[1] and "no secret ID" in said[0]


def test_a_locked_store_or_one_that_did_not_answer_is_told_apart_from_a_refusal(lent: SecretReach) -> None:
    with pytest.raises(sdk.SecretUnavailableError) as shut:
        sdk.read_secret("shut")
    assert shut.value.locked is True
    with pytest.raises(sdk.SecretUnavailableError) as down:
        sdk.read_secret("down")
    assert down.value.locked is False


def test_read_secret_works_only_while_the_host_is_calling_a_slot() -> None:
    with pytest.raises(RuntimeError, match="no host call in progress"):
        sdk.read_secret("own")
