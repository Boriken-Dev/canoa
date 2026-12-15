"""The `panel_tab` kind: a view the application's panels can open.

```python
class Builds(LogPanelTab):
    tab = "builds"
    title = "Builds"

    def lines(self):
        return ["build 41 passed", "build 42 failed"]
```

A tab shows a shell on the host (`shows = "terminal"`, optionally the one `shell` names), a log, lines of text the provider keeps which
the application asks for every couple of seconds while the tab is open (`shows = "log"`, answered by `tail`), or a page the extension
serves on this computer's loopback (`shows = "page"`, at `url`: `http` or `https` on `127.0.0.1`, `[::1]` or `localhost`, which the
application opens in the person's browser).

A `SurfacePanelTab` draws A2UI in the bottom or side panel and receives its button events through the host.
"""

from __future__ import annotations

import json
from typing import Any, ClassVar, Dict, List, Optional

from guatiao import Ref, provide
from guatiao.errors import Unsupported
from guatiao.kinds import Lent, ValueAnswer

from . import kinds
from ._model import present
from ._provider import WithForm, abstract

__all__ = ["LogPanelTab", "MAX_TAIL_LINES", "PagePanelTab", "PanelTab", "SurfacePanelTab", "TerminalPanelTab"]

#: The most lines a `tail` answers.
MAX_TAIL_LINES = 5000


class PanelTab(WithForm, provide.Provider, kinds.PanelTab, abstract=True):
    """Subclass it with `tab` (1 to 32 lower-case letters, digits and `_`), `title` and `shows`."""

    tab: ClassVar[str]
    title: ClassVar[str]
    help: ClassVar[Optional[str]] = None
    icon: ClassVar[Optional[str]] = None
    shows: ClassVar[str] = "log"
    shell: ClassVar[Optional[str]] = None
    url: ClassVar[Optional[str]] = None
    place: ClassVar[str] = "bottom"
    refresh_seconds: ClassVar[Optional[int]] = None

    def info(self) -> Dict[str, Any]:
        """The description, from the class attributes."""
        return present(
            {
                "id": self.tab,
                "title": self.title,
                "help": self.help,
                "icon": self.icon,
                "shows": self.shows,
                "shell": self.shell,
                "url": self.url,
                "place": self.place if self.shows == "surface" else None,
                "refresh_seconds": self.refresh_seconds,
            }
        )

    def describe(self) -> ValueAnswer:
        return self.info()

    def tail(self, request: Ref, reach: Lent[kinds.HostReach]) -> str:
        """The latest lines of the log, oldest first, each ended by a newline; empty for a kind that shows no log."""
        return ""

    def render(self, request: Ref, reach: Lent[kinds.HostReach]) -> str:
        raise Unsupported("this tab shows no surface")

    def act(self, action: Ref, reach: Lent[kinds.HostReach]) -> str:
        raise Unsupported("this tab shows no surface")


class TerminalPanelTab(PanelTab, abstract=True):
    """A shell on the host: the one `shell` names, or the host's own choice."""

    shows = "terminal"


class PagePanelTab(PanelTab, abstract=True):
    """A page the extension serves on this computer's loopback: set `url` to `http` or `https` on `127.0.0.1`, `[::1]` or `localhost`."""

    shows = "page"


class LogPanelTab(PanelTab, abstract=True):
    """A log: override `lines()` to answer every line the log holds so far, oldest first; `tail` answers the latest of them."""

    shows = "log"

    def lines(self) -> List[str]:
        """Every line the log holds, oldest first, with no line break."""
        return []

    def tail(self, request: Ref, reach: Lent[kinds.HostReach]) -> str:
        body = request.to_python() if hasattr(request, "to_python") else request
        asked = body.get("lines") if isinstance(body, dict) else 0
        wanted = min(max(int(asked or 0), 0), MAX_TAIL_LINES)
        latest = self.lines()[-wanted:] if wanted else []
        return "".join(f"{line}\n" for line in latest)


class SurfacePanelTab(PanelTab, abstract=True):
    """A provider-drawn view. Implement `surface(request)` and `action(event)` to return A2UI messages."""

    shows = "surface"

    @abstract
    def surface(self, request: Dict[str, Any]) -> List[Dict[str, Any]]:
        """A complete view, given the tab, folder, place and state."""

    @abstract
    def action(self, event: Dict[str, Any]) -> List[Dict[str, Any]]:
        """Updates in response to an event's name, surfaceId and context."""

    def render(self, request: Ref, reach: Lent[kinds.HostReach]) -> str:
        data = request.to_python() if hasattr(request, "to_python") else request
        return json.dumps(self.surface(data))

    def act(self, action: Ref, reach: Lent[kinds.HostReach]) -> str:
        data = action.to_python() if hasattr(action, "to_python") else action
        return json.dumps(self.action(data))
