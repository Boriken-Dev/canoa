"""A catalog generator that calls the mail backends the host has loaded, through the SDK of the kinds canoa-mail defines.

Each skill of the catalog it answers is the result of one step, as JSON in its description: the backends the host lists and what they
say they are (`providers_of`), the mailbox of the one the entry names (`validate` and `open`, then the mailbox's `folders`, `search`,
`read` and `thread`, and a `send_message` the backend left to the kind's default), and a lookup of a service no extension declares
(`service`).

Every call is made from the slot, with the host's reach it was lent: `providers_of` and `service` find the providers through it and
Guatiao's `guatiao.host`, and what they took is given back when `generate` returns.
"""

from __future__ import annotations

import json
from dataclasses import dataclass
from typing import Any, Callable, Dict

from guatiao.errors import Unsupported

from canoa_mail_sdk import MailBackendClient
from canoa_sdk import CatalogGenerator, UnknownServiceError, fields_json, providers_of, service

__version__ = "1.0.0"
__all__ = ["MailConsumer"]

OWNER = "ana@example.org"


@dataclass
class ConsumerValues:
    backend: str = "standin"


def catalog(steps: Dict[str, Callable[[], Any]]) -> str:
    """The catalog of the steps' results; a step that raises is its exception's class and text."""
    skills = []
    for name, step in steps.items():
        try:
            result = step()
        except Exception as error:  # the test reads what each step ended in
            result = {"raised": type(error).__name__, "text": str(error)}
        skills.append({"name": name, "description": json.dumps(result), "source": "owner/repo"})
    return json.dumps({"skills": skills})


class MailConsumer(CatalogGenerator):
    """The steps, through `providers_of(MailBackendClient)` and `service`."""

    generator = "mail_consumer"
    title = "Mail consumer"
    types = ["skills"]
    reads = "absent"
    values = ConsumerValues

    def generate(self, request, spawner, content):  # type: ignore[no-untyped-def]
        spawner.destroy()
        content.destroy()
        wanted = fields_json(request).get("backend", "standin")

        def backends() -> Any:
            rows = [
                {"id": provider.client().describe()["id"], "available": provider.available()}
                for provider in providers_of(MailBackendClient)
            ]
            return sorted(rows, key=lambda row: row["id"])

        def mailbox() -> Any:
            for provider in providers_of(MailBackendClient):
                backend = provider.client()
                if backend.describe()["id"] != wanted:
                    continue
                settings = json.dumps({"owner": OWNER})
                prepared = backend.validate({"settings": settings, "has_secret": False})
                box = backend.open({"settings": settings, "timeout_secs": 5})
                found = box.search({"text": "lunch", "limit": 10})
                try:
                    box.send_message({"body": "hi", "to": []})
                    sent = "sent"
                except Unsupported:
                    sent = "unsupported"
                return {
                    "details": prepared["details"],
                    "folders": [folder["name"] for folder in box.folders()],
                    "found": found["total"],
                    "first": box.read(found["items"][0]["id"])["body"],
                    "thread": [item["id"] for item in box.thread(found["items"][0])],
                    "send": sent,
                }
            return {"raised": "LookupError", "text": f"no backend {wanted}"}

        def missing() -> Any:
            try:
                service("no-such-service")
            except UnknownServiceError as error:
                return {"lookup": isinstance(error, LookupError), "text": str(error)}
            return {"lookup": False, "text": "no error"}

        return catalog({"backends": backends, "mailbox": mailbox, "missing": missing})
