# canoa-mail-sdk (Python) — API header

The Python SDK of the kinds `canoa-mail` defines, `mail_backend` and its `mailbox`, on top of `canoa-sdk`: write a backend, or call the
ones the host loaded. Python 3.9 or later; depends on `canoa-sdk` and Guatiao's Python binding (`guatiao`), both put on `sys.path` by a
guatiao source for a library. Not published. `kinds.py`, `providers.py`, `consumers.py` and `models.py` are written from
`include/canoa-mail.kinds.json` and `include/canoa-mail.schemas.json` by `bindings/python/canoa-sdk/tools/write_extension_sdk.py
extensions/canoa-mail` (`--check` says whether they are current); `helpers.py`, `__init__.py` and `pyproject.toml` are written by hand.

## Writing a backend

```python
from canoa_mail_sdk import MailBackend, Mailbox, auth_refused

class Imap(MailBackend, form=ImapValues):       # form= is canoa_sdk's: the settings' dataclass, drawn by Settings' Add form
    def describe(self) -> dict: ...             # BackendInfo: id (1-32 [a-z0-9_]), title, description?, no_secret_state?, schema?, form?
    def validate(self, request, reach) -> dict: ...   # request: settings (JSON text), has_secret -> PreparedAccount: needs_secret, state?, details, check_urls
    def open(self, request, reach) -> Mailbox: ...    # request: settings (JSON text), secret?, timeout_secs -> the mailbox

class Session(Mailbox):                          # an object, not a provider: every required slot refuses with Unsupported until implemented
    def folders(self); def search(self, query); def read(self, id); def find_by_message_id(self, message_id)
    def summaries(self, ids); def thread(self, summary); def draft(self, draft); def change(self, ids, change)
    # send_message(self, message) is left unfilled unless defined: the host runs the kind's default, "this backend cannot send"
```

A class is listed in the module's `__all__` and named by a `*.guatiao` manifest with `kinds = ["mail_backend"]` and `paths` that name this
package's `src` and canoa-sdk's. The models are plain data (`canoa_mail_sdk.models`: `Summary`, `Message`, `Folder`, `Query`, `Page`, `Draft`,
`Change`, ... as `TypedDict`s). A sign-in that fails is `raise auth_refused("why")`, a server that cannot be reached `raise unreachable("why")`,
settings that do not fit `BadValue`.

## Calling the backends the host loaded

```python
from canoa_sdk import providers_of, service
from canoa_mail_sdk import MailBackendClient, MailboxClient

providers_of(MailBackendClient)        # -> [Provider]: key, available(), client()
backend = service("mail", MailBackendClient)    # a service an extension declares
backend.describe(); backend.validate({"settings": "{}", "has_secret": False}); box = backend.open({"settings": "{}", "timeout_secs": 30})
box.folders(); box.search({"text": "lunch", "limit": 10}); box.send_message({...})   # Unsupported when the backend does not send
```

Every method of a client is the kind's slot by name, minus the lent `reach` (the slot running's is given); answers are plain data; `open`
answers a `MailboxClient`, given back when the slot returns. Call from a slot, on every call.

## Helpers

`WELL_KNOWN_FOLDERS`, `FOLDER_INBOX`, `FOLDER_SENT`, `FOLDER_DRAFTS`, `FOLDER_ARCHIVE`, `FOLDER_DELETED`, `FOLDER_JUNK`, `well_known(name)`,
`find_folder(folders, named)` (`BadValue` for none or an ambiguous name), `plain_subject(subject)`, `data_of(value)` (a `Ref` a slot borrows, read as plain data), `is_valid_id(word)`, `AUTH_REFUSED_PREFIX`,
`auth_refused(why)`, `unreachable(why)`: what `canoa_mail::mail_backend` ships beside the kinds.

## Gotchas

- A kind's `floor_hash` is carried by the generated class: a host whose `mail_backend` differs refuses the table (`kinds.FloorMismatch`), so a
  library built against an older description says why instead of calling a wrong slot.
- `kinds.py` imports the kinds `canoa_sdk.kinds` has (`HostReach`) rather than writing them again.
