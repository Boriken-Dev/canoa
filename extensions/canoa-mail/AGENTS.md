# `canoa-mail`

The person's own mail as a Canoa session service: the `mail` provider of the `session_service` kind (`canoa::session_service`), which gives an agent's sessions the `canoa-mail` MCP server and answers the control methods `mail/accounts`, `mail/add`, `mail/edit`, `mail/test` and `mail/remove`, and the `mail_section` provider of the `settings_section` kind (the section `mail`), the Mail page of Settings: a section with no form of its own whose `collection` names the `mail/*` methods, so the application draws the mailboxes, the add form of the chosen backend, Edit, the sign-in test and Remove from what they answer and holds no mail code. Mailboxes are opened through the `mail_backend` providers the host loaded (`canoa-microsoft-mail` offers `ews`, `graph` and `outlook`; any library listed in `[host.extensions]` can add more).

`canoa-host` carries it as a bundled library (`bundled::INCLUDED`); a host built without that line has no mail: no server, no `mail/*` methods, no Mail page. Nothing else in the host names mail.

```rust
pub const LIBRARY: &str = "canoa-mail";
pub fn library(host: Host) -> Option<LibraryParts>;     // offers MailService, MailSection and MailNotifier
pub struct MailService;                                 // #[provider(SessionService, id = "mail")]
pub struct MailSection;                                 // #[provider(SettingsSection, id = "mail_section")]
pub struct MailNotifier;                                // #[provider(Notifier, id = "mail_notifier")]: the `mail` notifier
```

## The table (`[host.services.mail]`)

```toml
[host.services.mail]
tools = true                          # false turns the tools off while the accounts stay (default true)
[host.services.mail.accounts.NAME]    # NAME: 1 to 32 lower-case letters, digits, - and _
backend = "ews"                       # a mail_backend provider id
id = "…"                              # the host's secret entry that holds the password; written by `mail/add`
password_env = "VAR"                  # a variable that holds it instead, read before `id`
timeout_secs = 60                     # at least 1, no ceiling
# …plus the backend's own settings, checked by the backend's `validate`
```

The table holds no password: a `password` key is refused. The service reads it through `ServiceHost::config("mail")` at each call and writes `accounts.NAME` through `set_config`, so canoa.cfg's comments and layout stay. An opened mailbox is kept per host and account while the account is as it was.

## The tools (`canoa-mail` MCP server)

Offered to the sessions of a connection whose key holds the host's `services` grant, when `tools` is not false and an account is named, with the built-in skill `canoa-mail`.

- `mail_list {account?}` (accounts, folders with counts), `mail_search {query?, from?, to?, subject?, folder?, after?, before?, has_attachment?, unread?, flagged?, limit?, offset?, account?}` (default 25, at most 100; with no account every account is searched and one that fails is reported in `errors`), `mail_read {id | message_id | item_id, account?, thread?, max_chars?}`, `mail_related {id | message_id | item_id, account?, limit?}` (each result has `related_by`: `conversation`, `subject`, `person`), `mail_draft {to, cc?, bcc?, subject?, body, account?}` or `{reply_to, reply_all?, body}`, `mail_move {ids, folder}`, `mail_archive {ids}`, `mail_update {ids, read?, flag?, add_categories?, remove_categories?}`.
- A message id is `ACCOUNT:` and the backend's own id; one change names at most 50 ids of one account. `message_id` (the Internet message id, tried with and without its brackets) and `item_id` are looked for in every account in the table's order, or only in `account`; the first account that holds it answers, and an account that cannot be searched is named in the error when none does.
- **Each tool is one struct.** A tool's input schema is written from the struct its arguments are read into (`ToolInfo::taking::<A>` and `ToolCall::arguments::<A>()`), so the schema the agent reads is what the call enforces, and a wrong-typed argument is refused naming the field (`the arguments of mail_search: limit is ...`). The schema has `additionalProperties: false`, the same descriptions, bounds (`limit` 1 to 100, `max_chars` 100 to 200000, `ids` 1 to 50 texts) and `required` as before; a member that may be left out is typed `["string", "null"]` (a `null` reads as left out), `flag` is `anyOf` the three words and null, `offset` says its ceiling (1000000), and the root carries `$schema`. A text where a list is wanted still stands for a list of one. The answers are structs too, with the same members. What a call is asked about the person is the call's own arguments text.
- **The agent's tools never send; the mail notifier does.** There is no tool, and no `Mailbox` call the tools make, that sends: a draft is saved in Drafts, and the answer says `"sent": false`. The one thing here that sends is the `mail` notifier (`MailNotifier`, a `notifier` provider): it sends the host's notice of an event through `Mailbox::send_message` of one account of `[host.services.mail.accounts]` to the addresses its notifier entry lists, any addresses (`[notifications.notifiers.NAME]` with `provider = "mail"` and `settings = { account, to }`). A backend that cannot send answers UNSUPPORTED and the notifier says so.
- **Asked first.** `mail_move`, `mail_archive` and `mail_update` read the named messages from the mailbox and answer an `Outcome` whose `ask` is the change and those messages in plain words and a digest of both; the host puts it to the person and calls `resume`, and nothing changes until the answer is `Allowed` (or `Silent`, when the session is in a mode that asks for nothing, which the host then says in the session).
- **Mail is data.** Every string of a message is stripped of control, direction and zero-width characters and cut (subject and names 300 characters, body `max_chars`, default 20000, at most 200000, newlines kept); every answer carries the note and the skill says the same.
- Related mail (`canoa_mail::mail_backend::related`) and thread summaries run over a backend's `Mailbox` methods (`search`, `summaries`, `thread`).

## The control methods

Each reads its parameters into a struct (`ControlCall::params::<P>()`: a member of the wrong type is refused as `BadParams` naming it) and answers a struct (`ControlReply::ok_with`). Answered to a key holding the host's `services.setup` grant; an answer never carries a password.

- `mail/accounts {}` -> `{accounts: [{name, backend, backend_title, state, details, settings, server?, email?, user?}], backends: [{id, title, description?, no_secret_state?, schema?, form?}], tools}` (a backend member that is not there is left out, not `null`). `settings` answers each secret the backend's schema marks, and each member it does not describe, as `canoa::settings_section::SECRET_PLACEHOLDER` (`"[redacted]"`), and never `password`; `mail/edit` takes that placeholder at a secret the account holds in its settings as that text, and refuses it where none is held (a password kept in the host's store is kept by leaving `password` out). `state` is `password stored`, `needs a password`, `password from VAR`, `needs VAR set`, or the backend's own words.
- `mail/add {name, backend, settings.., password?, id?, password_env?, timeout_secs?}` -> `{account}`: validates through `MailBackend::validate`, keeps the password with the host (`put_secret`) under a new id when the backend needs one and none was given, writes the table, and forgets the password again if the table cannot be written. A backend that needs a secret and got none is a usage error.
- `mail/edit {name, backend, settings.., password?, id?, password_env?, timeout_secs?}` -> `{account}`: changes the account `name` in place, so its name and the id its password rests under stay (what refers to it keeps working). The backend must be the one it has; the settings given replace its settings, a password given replaces the saved one under the same id and none leaves it. An account that does not exist is a usage error.
- `mail/test {name}` -> `{ok: true, folders, message}` or `{ok: false, problem}`: opens the mailbox and lists its folders; a sign-in that fails is an answer, not an error (`-32003` for an unknown name).
- `mail/allow_send {name, allow?}` -> `{allowed, ok}` or `{allowed, ok: false, problem}`: sets `send` of an account whose backend asks for the permission to send (Graph: its sign-in then also asks for Mail.Send, no other account is asked), opens the mailbox again and says whether the sign-in was given it; a backend with no `send` setting is refused.
- `mail/remove {name}` -> `{removed: true}`: takes the table out and forgets the stored password.

## Languages (`texts.rs`)

The Mail page and what the control methods answer are worded in English and Spanish. The section carries `SectionInfo::texts` (title, help, search words and the words of its list), so the host answers `settings/sections` in the person's language; `mail/accounts`, `mail/add`, `mail/test` and `mail/allow_send` take `language` (as `es` or `es-PR`) beside their other parameters and answer in it: each backend's title, description, state word, schema and form by the backend's own `BackendInfo::texts` (a `texts` member that is never part of the answer), an account's state (`password stored`, `needs a password`, `password from VAR`), the sign-in test's message and the refusals of `add`, `test` and `allow_send` that name no outside text. A refusal a backend or the server words (a sign-in problem) stays as that source wrote it. A language with no table answers English. `canoa-microsoft-mail` ships Spanish for `ews`, `graph` and `outlook`, and a test fails when a field of theirs has no word.

## The `mail` notifier

`MailNotifier` is the `mail` provider of the `notifier` kind (`canoa::notifier`): Settings, Notifications offers it as **Mail**, and `[notifications.notifiers.NAME]` with `provider = "mail"` uses it.

```toml
[notifications.notifiers.inbox]
provider = "mail"
settings = { account = "work", to = ["me@example.com", "phone@carrier.example"] }
```

- `account` is a name in `[host.services.mail.accounts]`; `to` is any addresses, as a list or as one text divided by commas, semicolons or lines. An entry with no account, an unknown one, no address or an address that is not one word with an `@` between two parts (a space, a control character, `<`, `>`, `,` or `;` in it) is refused before anything is sent.
- The message is a new one from that account with the notice's title and words as its subject (`TITLE: BODY`) and the words as its body. It carries nothing else of the notice (no action, reply nonce or session id) and nothing of the entry's settings. The host builds a notice from the session's title, the agent's name and a fixed phrase in the app's language, never a prompt, a command, a path or a tool input.
- It reaches the account through the handle of the host's session services that the host puts into a provider's settings as `_services`; a host with none, or one that is gone, answers `Unavailable`. A backend that cannot send answers `Unavailable("this mail backend cannot send")`, a refusal by the server `Rejected` with the server's words, a sign-in that fails `Auth`.
- The Graph backend sends only when its account has `send = true` (the add form's **Allow sending** box, or `mail/allow_send`): the sign-in then also asks for the Mail.Send permission. Exchange Server and Outlook send as they sign in.

## Tests

`cargo test -p canoa-mail` runs the service against a host kept in memory (`testkit.rs`) and the loopback Exchange stand-in of `canoa-microsoft-mail` (feature `standin`). The host's own tests (`cargo test -p canoa-host --lib -- store::mcp::extra_tests control::services_tests serve::tests`) drive the same library through the MCP link, the grants and the approval the person gives.

- `[host.disabled] mail_backend = ["ews"]` turns a backend off inside this service: the catalog of backends (`BackendCatalog::of`) leaves out each id `ServiceHost::is_off("mail_backend", id)` answers for, so the library's other backends stay, an account of the one that is off cannot be added, and the accounts already in canoa.cfg are kept and listed.

## SDKs for scripts (`include/`, `bindings/`)

`tests/script_kinds.rs` writes the description of `mail_backend`, `mailbox` and the reach they are lent as `include/canoa-mail.kinds.json`, and the models'
schemas as `include/canoa-mail.schemas.json` (`CANOA_WRITE_KINDS=1 cargo test -p canoa-mail --test script_kinds`; without the variable it fails when they are
stale). From them `bindings/python/canoa-sdk/tools/write_extension_sdk.py extensions/canoa-mail` and `bindings/js/canoa-sdk/tools/write_extension_sdk.mjs
extensions/canoa-mail` write the two SDKs, each a package on top of `canoa-sdk` for writing a backend in the language or calling the ones the host loaded
(`--check` says whether they are current):

| Shipped header | Covers |
| --- | --- |
| [`bindings/python/canoa-mail-sdk/AGENTS.md`](bindings/python/canoa-mail-sdk/AGENTS.md) | `canoa_mail_sdk` |
| [`bindings/js/canoa-mail-sdk/AGENTS.md`](bindings/js/canoa-mail-sdk/AGENTS.md) | `canoa-mail-sdk` |

`examples/providers/{python,js}/mail_backend` is a backend written with each, `examples/providers/{python,js}/mail_consumer` a script that calls the
backends the host loaded, and `crates/canoa-host/tests/script_providers.rs` loads both through the host and drives `mail/accounts`, `mail/add` and `mail/test`.

## `mail_backend` (`canoa_mail::mail_backend`)

The Guatiao extension kind for mailboxes (`mail_backend`, paired with the stateful Guatiao object `mailbox`), so mailbox connectors live in libraries outside `canoa-host` and `canoa` (the kind belongs to this crate; `canoa-microsoft-mail` implements it) and describe their add-account form via `guatiao-intake` schemas.

```rust
pub const KIND: &str = "mail_backend";   pub const KIND_VERSIONS: [&str; 1] = ["1"];
#[guatiao::kind(name = "mail_backend")]
pub trait MailBackend: Send + Sync {
    fn describe(&self) -> Result<BackendInfo, ProviderError>;
    fn validate(&self, request: ValidateRequest, reach: &dyn HostReach) -> Result<PreparedAccount, ProviderError>;
    fn open(&self, request: OpenMailbox, reach: &dyn HostReach) -> Result<Object<dyn Mailbox>, ProviderError>;
}
#[guatiao::kind(object, name = "mailbox")]
pub trait Mailbox: Send + Sync {
    fn folders(&self) -> Result<Vec<Folder>, ProviderError>;
    fn search(&self, query: Query) -> Result<Page, ProviderError>;
    fn read(&self, id: String) -> Result<Message, ProviderError>;
    fn find_by_message_id(&self, message_id: String) -> Result<Option<String>, ProviderError>;
    fn summaries(&self, ids: Vec<String>) -> Result<Vec<Summary>, ProviderError>;
    fn thread(&self, summary: Summary) -> Result<Vec<Summary>, ProviderError>;
    fn draft(&self, draft: Draft) -> Result<Summary, ProviderError>;
    fn change(&self, ids: Vec<String>, change: Change) -> Result<(), ProviderError>;
    fn send_message(&self, message: Draft) -> Result<(), ProviderError>;   // optional: a new message, sent; the default answers UNSUPPORTED
}
```

- `BackendInfo` (`new(id, title)`, `.taking::<S: SettingsSchema>()`, `.problem()`, `description`, `no_secret_state`, `schema`, `form`, `texts`), `ValidateRequest` (`new(settings, has_secret)`), `PreparedAccount` (`needs_secret`, `state`, `details`, `check_urls`, `no_secret_state`), `OpenMailbox` (`new(settings, timeout_secs)`, `secret`, `no_store`), `MailError` (`Bad`, `Auth`, `Unreachable`, `Backend`, converting to and from `ProviderError` without losing variant meaning), `Person`, `Summary`, `Attachment`, `Message`, `Folder`, `Query` (every member may be left out: `limit` reads 25, `offset` 0), `Page`, `Draft` (`new_message`, `reply`, `kind()`), `Change` (`move_to`, `archive`, `read`, `flag`, `categories`, `kind()`), `FlagState`, `Related`, and shared helpers `WELL_KNOWN_FOLDERS`, `is_valid_id`, `well_known`, `find_folder`, `plain_subject`, `related`, `default_summaries`, `default_thread`.

`pub fn words() -> canoa::texts::Texts` is the same table for a host that answers the Mail notifier's description (`notify/notifiers`) in the person's language; the notifier's title, help and fields are in it.
