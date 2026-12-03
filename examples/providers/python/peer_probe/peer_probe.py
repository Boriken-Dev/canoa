"""A catalog generator that asks its host which providers the host has loaded, so a test can see what a script reaches.

Its catalog has two skills, each described by the sorted keys of the providers one kind has: `mail` (the kind `mail_backend`, which the
host's own libraries serve) and `own` (the kind `catalog_generator`, which this library serves too).
"""

from __future__ import annotations

import json
from typing import Any

from canoa_sdk import CatalogGenerator

__version__ = "1.0.0"
__all__ = ["PeerProbe"]


class PeerProbe(CatalogGenerator):
    generator = "peer_probe"
    title = "Peer probe"
    types = ["skills"]
    reads = "absent"

    def generate(self, request, spawner, content):  # type: ignore[no-untyped-def]
        from guatiao import host

        spawner.destroy()
        content.destroy()

        def keys(kind: str) -> Any:
            return sorted(view.key for view in host.providers(kind))

        skills = [
            {"name": name, "description": json.dumps(keys(kind)), "source": "owner/repo"}
            for name, kind in (("mail", "mail_backend"), ("own", "catalog_generator"))
        ]
        return json.dumps({"skills": skills})
