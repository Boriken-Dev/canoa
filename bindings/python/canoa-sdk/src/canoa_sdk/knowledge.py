"""The `kb_provider` kind: knowledge an agent can search beside the overlays' own, served by an extension.

```python
class Wiki(KbProvider):
    provider = "wiki"
    title = "Team wiki"
    overlays = ["team"]          # tied to this overlay; leave it empty for a provider every connection may search

    def find(self, query, limit, overlays):
        return [Hit("Deploys", "How a release is deployed ...", "wiki/deploys", 0.9)]

    def document(self, reference):
        return Document("Deploys", "The whole page ...")
```

A provider describes itself (`provider`, `title`, `help`, `overlays`) and answers `find(query, limit, overlays)` with hits: each has a
`title`, the `text` that matched, a `reference` the agent cites or opens it by, and a `score` from 0 to 1 that is comparable with
other providers' scores. Override `document(reference)` as well and the agent can read what a hit names. A failure is an exception
(`Gone` when the service cannot be reached): the host leaves the provider out of that answer with a note and does not fail the search.
"""

from __future__ import annotations

from dataclasses import dataclass
from typing import Any, ClassVar, Dict, List, Optional, Sequence, Union

from guatiao import Ref, provide
from guatiao.errors import Unsupported
from guatiao.kinds import Lent, ValueAnswer

from . import kinds
from ._model import present
from ._provider import WithForm

__all__ = ["Document", "Hit", "KbProvider", "hits_of"]


@dataclass(frozen=True)
class Hit:
    """One thing a provider found."""

    title: str
    text: str
    reference: str
    score: float

    def to_dict(self) -> Dict[str, Any]:
        return {"title": self.title, "text": self.text, "reference": self.reference, "score": float(self.score)}


@dataclass(frozen=True)
class Document:
    """A document, read."""

    title: str
    text: str

    def to_dict(self) -> Dict[str, Any]:
        return {"title": self.title, "text": self.text}


def _plain(request: Ref) -> Dict[str, Any]:
    body = request.to_python() if hasattr(request, "to_python") else request
    return body if isinstance(body, dict) else {}


def hits_of(found: Sequence[Union[Hit, Dict[str, Any]]], note: Optional[str] = None) -> Dict[str, Any]:
    """What `search` answers: `found` (`Hit`s or maps with the same members) and an optional note for the agent."""
    return present(
        {"hits": [hit.to_dict() if isinstance(hit, Hit) else dict(hit) for hit in found], "note": note}
    )


class KbProvider(WithForm, provide.Provider, kinds.KbProvider, abstract=True):
    """Subclass it with `provider` (1 to 32 lower-case letters, digits and `_`) and `title`, and override `find`; override `document`
    too and a hit can be read. `overlays` ties it to the overlays of canoa.cfg whose knowledge it covers; empty, it is global."""

    provider: ClassVar[str]
    title: ClassVar[str]
    help: ClassVar[Optional[str]] = None
    overlays: ClassVar[Sequence[str]] = ()

    def info(self) -> Dict[str, Any]:
        """The description, from the class attributes; `reads` is true when `document` is overridden."""
        return present(
            {
                "id": self.provider,
                "title": self.title,
                "help": self.help,
                "overlays": list(self.overlays),
                "reads": type(self).document is not KbProvider.document,
            }
        )

    def describe(self) -> ValueAnswer:
        return self.info()

    def find(self, query: str, limit: int, overlays: List[str]) -> Sequence[Union[Hit, Dict[str, Any]]]:
        """The hits for `query`, at most `limit`, best first. `overlays` are the overlays the connection applies that this provider
        covers."""
        return []

    def document(self, reference: str) -> Union[Document, Dict[str, Any]]:
        """The document a hit's `reference` names."""
        raise Unsupported("this knowledge provider does not read documents")

    def search(self, request: Ref, reach: Lent[kinds.HostReach]) -> ValueAnswer:
        body = _plain(request)
        found = self.find(str(body.get("query", "")), int(body.get("limit", 5)), list(body.get("overlays") or []))
        return hits_of(found)

    def read(self, request: Ref, reach: Lent[kinds.HostReach]) -> ValueAnswer:
        document = self.document(str(_plain(request).get("reference", "")))
        return document.to_dict() if isinstance(document, Document) else dict(document)
