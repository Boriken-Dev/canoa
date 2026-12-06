"""Knowledge providers written in Python: a fixed corpus of three pages, so the knowledge tools have something besides the overlays'
own files to search. Offered to the host like any extension's, `py_docs` is searched by every connection and can be read, and
`py_handbook` only by connections that apply the overlay `team`.
"""

from __future__ import annotations

from typing import List

from canoa_sdk import KbProvider
from canoa_sdk.knowledge import Document, Hit

__version__ = "1.0.0"
__all__ = ["Docs", "Handbook"]

PAGES = {
    "docs/canoes": ("Canoes", "A canoe is paddled kneeling or sitting, with a single blade."),
    "docs/rivers": ("Rivers", "A river runs downhill; read the water before you paddle it."),
    "docs/bread": ("Bread", "Bread rises when the dough rests in a warm kitchen."),
}


def score(query: str, text: str) -> float:
    """The share of the query's words the page says."""
    words = [word for word in query.lower().split() if word]
    return sum(1 for word in words if word in text.lower()) / len(words) if words else 0.0


class Docs(KbProvider):
    provider = "py_docs"
    title = "Fixed docs (Python)"
    help = "Three pages that never change."

    def find(self, query: str, limit: int, overlays: List[str]) -> List[Hit]:
        found = [Hit(title, text, reference, score(query, text)) for reference, (title, text) in PAGES.items()]
        return sorted((hit for hit in found if hit.score > 0), key=lambda hit: -hit.score)[:limit]

    def document(self, reference: str) -> Document:
        title, text = PAGES[reference]
        return Document(title, text)


class Handbook(KbProvider):
    provider = "py_handbook"
    title = "Team handbook (Python)"
    overlays = ["team"]

    def find(self, query: str, limit: int, overlays: List[str]) -> List[Hit]:
        return [Hit("Handbook", f"asked for {','.join(overlays)}", "handbook/index", 1.0)]
