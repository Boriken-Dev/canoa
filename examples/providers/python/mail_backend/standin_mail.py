"""A mail backend written in Python: a mailbox of two fixed messages, so canoa-mail has an account to list, search and read through a
script. Offered to the host like any extension's, it adds the backend `standin` to `mail/accounts` and takes `backend = "standin"` in
`[host.services.mail.accounts.NAME]`.

It uses `canoa_mail_sdk`, the SDK of the kinds canoa-mail defines on top of `canoa_sdk`: `MailBackend` for the provider and `Mailbox` for
the object `open` answers with.
"""

from __future__ import annotations

import json
from dataclasses import dataclass
from typing import Any, Dict, List

from guatiao.errors import BadValue
from guatiao._typed_schema import schema_for

from canoa_mail_sdk import FOLDER_INBOX, MailBackend, Mailbox, data_of, plain_subject
from canoa_sdk import form_of

__version__ = "1.0.0"
__all__ = ["StandinMail"]

FOLDERS = [{"id": FOLDER_INBOX, "name": "Inbox", "path": "Inbox", "total": 2, "unread": 1}]


@dataclass
class StandinValues:
    """The settings of an account of this backend."""

    owner: str = "ana@example.org"


def settings_of(request: Any) -> Dict[str, Any]:
    """The account's settings of a `validate` or `open` request: they come as JSON text."""
    return json.loads(data_of(request)["settings"])


def messages(owner: str) -> List[Dict[str, Any]]:
    sender = {"name": "Bo", "address": "bo@example.org"}
    return [
        {
            "id": "m1",
            "subject": "Re: Lunch on Friday",
            "from": sender,
            "to": [{"name": "", "address": owner}],
            "received": "2026-12-01T10:00:00Z",
            "unread": True,
            "folder": FOLDER_INBOX,
            "preview": "Noon works.",
            "conversation": "c1",
        },
        {
            "id": "m2",
            "subject": "Lunch on Friday",
            "from": {"name": "Ana", "address": owner},
            "to": [sender],
            "received": "2026-12-01T09:00:00Z",
            "unread": False,
            "folder": FOLDER_INBOX,
            "preview": "Are you free?",
            "conversation": "c1",
        },
    ]


class StandinMailbox(Mailbox):
    """The mailbox `open` answers with: every slot reads the two fixed messages."""

    def __init__(self, owner: str) -> None:
        self.items = messages(owner)

    def folders(self) -> Any:
        return FOLDERS

    def search(self, query: Any) -> Any:
        wanted = data_of(query)
        text = (wanted.get("text") or "").lower()
        found = [m for m in self.items if text in (m["subject"] + m["preview"]).lower()]
        return {"items": found[: int(wanted.get("limit", 20))], "more": False, "total": len(found)}

    def read(self, id: Any) -> Any:
        name = data_of(id)
        for item in self.items:
            if item["id"] == name:
                return {"summary": item, "body": f"{item['preview']}\n", "attachments": [], "message_id": f"<{name}@example.org>"}
        raise BadValue(f"no message {name}")

    def find_by_message_id(self, message_id: Any) -> Any:
        return next((m["id"] for m in self.items if f"<{m['id']}@example.org>" == data_of(message_id)), None)

    def summaries(self, ids: Any) -> Any:
        wanted = data_of(ids)
        return [m for name in wanted for m in self.items if m["id"] == name]

    def thread(self, summary: Any) -> Any:
        mine = data_of(summary).get("conversation")
        return [m for m in reversed(self.items) if m["conversation"] == mine]

    def draft(self, draft: Any) -> Any:
        wanted = data_of(draft)
        return {"id": "d1", "subject": plain_subject(wanted.get("subject") or ""), "folder": "drafts"}

    def change(self, ids: Any, change: Any) -> None:
        return None


class StandinMail(MailBackend, form=StandinValues):
    """The backend `standin`."""

    def describe(self) -> Any:
        return {
            "id": "standin",
            "title": "Stand-in mail",
            "description": "A mailbox of two fixed messages, written in Python",
            "no_secret_state": "needs no password",
            "schema": schema_for(StandinValues),
            "form": form_of(StandinValues),
        }

    def validate(self, request: Any, reach: Any) -> Any:
        owner = settings_of(request).get("owner", "")
        if "@" not in owner:
            raise BadValue("owner is not a mail address")
        return {"needs_secret": False, "details": [owner], "check_urls": []}

    def open(self, request: Any, reach: Any) -> Any:
        return StandinMailbox(settings_of(request).get("owner", "ana@example.org"))
