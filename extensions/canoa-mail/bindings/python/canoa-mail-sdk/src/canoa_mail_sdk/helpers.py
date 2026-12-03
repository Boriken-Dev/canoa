"""What `canoa_mail::mail_backend` ships beside the kinds, for a backend written in Python: the well-known folder names, a folder found by
name, a subject without its reply prefixes, and the errors a backend refuses with."""

from __future__ import annotations

from typing import Any, Mapping, Optional, Sequence

from guatiao.errors import BadValue, Gone, Internal

__all__ = [
    "AUTH_REFUSED_PREFIX",
    "FOLDER_ARCHIVE",
    "FOLDER_DELETED",
    "FOLDER_DRAFTS",
    "FOLDER_INBOX",
    "FOLDER_JUNK",
    "FOLDER_SENT",
    "WELL_KNOWN_FOLDERS",
    "auth_refused",
    "data_of",
    "find_folder",
    "is_valid_id",
    "plain_subject",
    "unreachable",
    "well_known",
]

FOLDER_INBOX = "inbox"
FOLDER_SENT = "sent"
FOLDER_DRAFTS = "drafts"
FOLDER_ARCHIVE = "archive"
FOLDER_DELETED = "deleted"
FOLDER_JUNK = "junk"

#: Every well-known folder name a query or a move accepts in place of a folder path.
WELL_KNOWN_FOLDERS = (FOLDER_INBOX, FOLDER_SENT, FOLDER_DRAFTS, FOLDER_ARCHIVE, FOLDER_DELETED, FOLDER_JUNK)

#: What a refusal that means "the sign-in failed" starts with, so the host can tell it from any other failure of the backend.
AUTH_REFUSED_PREFIX = "sign-in refused: "

_ALIASES = {
    "inbox": "inbox",
    "sent": "sentitems",
    "sent items": "sentitems",
    "sentitems": "sentitems",
    "drafts": "drafts",
    "archive": "archive",
    "deleted": "deleteditems",
    "deleted items": "deleteditems",
    "deleteditems": "deleteditems",
    "trash": "deleteditems",
    "junk": "junkemail",
    "junk email": "junkemail",
    "junkemail": "junkemail",
    "spam": "junkemail",
    "all": "msgfolderroot",
    "msgfolderroot": "msgfolderroot",
}

_REPLY_PREFIXES = ("re:", "fw:", "fwd:", "aw:", "wg:", "rv:", "tr:", "sv:", "vs:")


def data_of(value: Any) -> Any:
    """What a slot was handed as plain data: a `Ref` it borrows (`query`, `ids`, `id`, ...) is read, anything else stays."""
    to_python = getattr(value, "to_python", None)
    return to_python() if callable(to_python) else value


def is_valid_id(word: str) -> bool:
    """Whether `word` is 1 to 32 lower-case ASCII letters, digits or `_`: what a backend's id may be."""
    return 0 < len(word) <= 32 and all(c.islower() and c.isascii() or c.isdigit() and c.isascii() or c == "_" for c in word)


def well_known(name: str) -> Optional[str]:
    """A well-known folder name as Exchange and Graph name its folder, or `None`."""
    return _ALIASES.get(name.strip().lower())


def find_folder(folders: Sequence[Mapping[str, Any]], named: str) -> Mapping[str, Any]:
    """Resolves a folder by id, path, name or well-known alias (case-insensitive), preferring an exact path over a bare name that
    several folders share. `BadValue` when none matches or the bare name is ambiguous."""
    want = named.strip()
    for folder in folders:
        if folder["id"] == want or str(folder["path"]).lower() == want.lower():
            return folder
    matches = [f for f in folders if str(f["name"]).lower() == want.lower()]
    if len(matches) == 1:
        return matches[0]
    if not matches:
        raise BadValue(f"no folder is named {want}")
    raise BadValue(f"more than one folder is named {want} ({', '.join(str(f['path']) for f in matches)}): name a path")


def plain_subject(subject: str) -> str:
    """`subject` without the prefixes replies and forwards add (`Re:`, `Fwd:`, `AW:` and the like), so a conversation's messages share
    one."""
    rest = subject.strip()
    while True:
        lower = rest.lower()
        prefix = next((p for p in _REPLY_PREFIXES if lower.startswith(p)), None)
        if prefix is None:
            return rest
        rest = rest[len(prefix) :].lstrip()


def auth_refused(why: str) -> Internal:
    """The refusal of a sign-in that failed: raise it from `open` or `validate`."""
    return Internal(f"{AUTH_REFUSED_PREFIX}{why}")


def unreachable(why: str) -> Gone:
    """The refusal of a server that could not be reached."""
    return Gone(why)
