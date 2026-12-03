"""The mail SDK for Python: its helpers, the providers and clients it writes, and that a backend written with it is a provider of
`mail_backend` whose mailbox the host's kind reads.

Needs a build of Guatiao's C surface (`GUATIAO_LIBRARY`), as `canoa-sdk`'s tests do.
"""

from __future__ import annotations

from typing import Any, Optional

import pytest
from guatiao import provide
from guatiao.errors import BadValue, Gone, Internal, Unsupported

import canoa_mail_sdk as mail
import canoa_sdk as sdk
from canoa_sdk import kinds as canoa_kinds

FOLDERS = [
    {"id": "f1", "path": "Inbox", "name": "Inbox"},
    {"id": "f2", "path": "Work/Reports", "name": "Reports"},
    {"id": "f3", "path": "Home/Reports", "name": "Reports"},
]


def test_a_folder_is_found_by_id_path_or_an_unshared_name_and_a_shared_name_is_refused() -> None:
    assert mail.find_folder(FOLDERS, " inbox ")["id"] == "f1"
    assert mail.find_folder(FOLDERS, "f2")["path"] == "Work/Reports"
    assert mail.find_folder(FOLDERS, "home/reports")["id"] == "f3"
    with pytest.raises(BadValue, match="name a path"):
        mail.find_folder(FOLDERS, "reports")
    with pytest.raises(BadValue, match="no folder is named nothing"):
        mail.find_folder(FOLDERS, "nothing")


def test_a_subject_loses_the_prefixes_replies_and_forwards_add() -> None:
    assert mail.plain_subject("Re: AW: Fwd: Lunch") == "Lunch"
    assert mail.plain_subject("  Lunch ") == "Lunch"


def test_the_well_known_names_and_the_backend_id_rule() -> None:
    assert mail.well_known("Sent Items") == "sentitems"
    assert mail.well_known("nothing") is None
    assert mail.WELL_KNOWN_FOLDERS[:2] == ("inbox", "sent")
    assert mail.is_valid_id("my_mail2") and not mail.is_valid_id("My Mail") and not mail.is_valid_id("")


def test_the_refusals_a_backend_makes_carry_the_words_the_host_reads() -> None:
    assert isinstance(mail.auth_refused("bad"), Internal) and str(mail.auth_refused("bad")).endswith(mail.AUTH_REFUSED_PREFIX + "bad")
    assert isinstance(mail.unreachable("down"), Gone)


class Memory(mail.Mailbox):
    def folders(self) -> Any:
        return [{"id": "f1", "path": "Inbox", "name": "Inbox", "total": 0, "unread": 0}]


class Backend(mail.MailBackend):
    def describe(self) -> Any:
        return {"id": "memory", "title": "Memory", "schema": None}

    def validate(self, request: Any, reach: Any) -> Any:
        return {}

    def open(self, request: Any, reach: Any) -> Any:
        return Memory()


def test_a_backend_is_a_provider_of_mail_backend_and_its_mailbox_is_the_kinds_object() -> None:
    assert provide.library("memory", "1", providers=[Backend]).kinds == ("mail_backend",)
    assert mail.kinds.Mailbox in Memory.__mro__
    assert Memory().folders()[0]["name"] == "Inbox"
    with pytest.raises(Unsupported):
        Memory().search({})
    # a slot the kind lets a backend leave is not on the base, so the host runs its default
    assert getattr(Memory, "send_message") is mail.kinds.Mailbox.send_message


def test_a_backend_that_leaves_a_required_slot_is_refused() -> None:
    with pytest.raises(TypeError, match="does not implement open"):

        class Half(mail.MailBackend):
            def describe(self) -> Any:
                return {}

            def validate(self, request: Any, reach: Any) -> Any:
                return {}


def test_the_clients_are_of_their_kinds_and_found_by_name() -> None:
    assert mail.MailBackendClient.kind is mail.kinds.MailBackend
    assert mail.MailboxClient.kind is mail.kinds.Mailbox
    assert sdk.services._CLIENTS["mail_backend"] is mail.MailBackendClient
    assert sdk.services._KINDS["mailbox"] is mail.kinds.Mailbox


def test_the_kinds_canoa_sdk_has_are_the_same_classes() -> None:
    assert mail.kinds.HostReach is canoa_kinds.HostReach


def test_a_mailbox_client_runs_the_default_of_a_slot_the_backend_left() -> None:
    class Table:
        kind = mail.kinds.Mailbox.kind

        def has(self, slot: str) -> bool:
            return slot != "send_message"

    with pytest.raises(Unsupported, match="send_message"):
        mail.MailboxClient(Table()).send_message({"to": []})


def test_the_models_name_what_a_slot_answers() -> None:
    assert {"id", "path", "name"} <= set(mail.models.Folder.__annotations__)
    assert mail.models.Summary.__annotations__["from"] == Optional[mail.models.Person]
