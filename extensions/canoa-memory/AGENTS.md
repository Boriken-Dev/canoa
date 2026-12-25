# `canoa-memory`

The person's memory as a Canoa session service: the `memory` provider of the `session_service` kind (`canoa::session_service`), which gives an agent's sessions the `canoa-memory` MCP server and answers the control methods `memory/list`, `memory/read`, `memory/versions`, `memory/write`, `memory/forget`, `memory/clear` and `memory/context`. The tools, their schemas and results, and the rules behind them are the shared memory contract (coqui-acp's `docs/memory.md`); this crate implements it and runs its conformance vectors.

`canoa-host` carries it as a bundled library (`bundled::INCLUDED`); a host built without that line has no memory: no server, no `memory/*` methods. The host names it in one place: the assistant's first turn asks `memory/context` (below).

```rust
pub const LIBRARY: &str = "canoa-memory";
pub fn library(host: Host) -> Option<LibraryParts>;     // offers MemoryService
pub struct MemoryService;                               // #[provider(SessionService, id = "memory")]
pub const SERVER_NAME: &str;                            // "canoa-memory" (the brand's program name, then "-memory")
pub const SERVICE: &str = "memory";                     // the table's key and the methods' namespace
```

## The table (`[host.services.memory]`)

```toml
[host.services.memory]
tools = true                          # true gives every session the tools; false gives none, not the assistant's either, while the memories stay (left out: only the assistant's session has them)
agent = "write"                       # the agent's right in the person's scope: write | ask | read (default write)
[host.services.memory.limits]         # each of the contract's limits, by name; a key left out keeps its default
text_bytes = 262144                   # name_bytes, summary_bytes, text_bytes, topics, scope_entries, versions, search_results,
                                      # query_bytes, source_bytes, context_bytes, result_chars (none by default)
```

An unknown key is refused. `write` applies the agent's change at once and says it in the session (the note shows the memory's file and the first line of the old and new text); `ask` puts it to the person first (below); `read` refuses every change as `forbidden`. The right `propose` is not offered: this host keeps no proposals. The person's own changes (`memory/write`, `memory/forget`, `memory/clear`) are always applied.

## Where memories are kept

Under the host's home, in the folder `memory/` (`ServiceHost::state_dir("memory")`), as Markdown files:

```text
memory/current/<id>.md          one per memory: `---`, a `key: JSON` line for each member but the text, `---`, then the text as written
memory/versions/<id>/<rev>.md   the prior revisions kept (default 8, newest kept)
memory/retired/<id>.md          memories of a kind the host retires instead of forgetting (none today: `memory` is forgotten)
memory/counter                  the last number an ID was made from; an ID is `m<N>` and is never made twice
memory/audit.jsonl              one JSON object per audited act: `at_ms`, `action`, `scope`, `target`, `by`
```

A file is written in a temporary file of its folder and renamed over the old one; a change checks the revision and replaces under one lock, so two changes from one revision cannot both apply. An ID that is not 1 to 64 letters, digits, `-` and `_` names no memory (an agent cannot reach another file through it). The person can read, copy and export the folder: it is plain files. There is one scope, `person` (this host is one person's); an agent may name it or leave it out.

## The tools (`canoa-memory` MCP server)

Offered to the sessions of a connection whose key holds the host's `services` grant, with the built-in skill `canoa-memory`: always to the host's assistant (the connection held to `mcp_only`; `SessionService::offered`'s `assistant`) unless `tools = false`, and to every other session only when `tools = true`.

- `memory_search {words?, kind?, topics?, title?, scope?}` (ids, titles and summaries, best first; with no words the newest; at most `search_results` and a `total`), `memory_read {id}`, `memory_write {id?, revision?, scope?, kind?, title, summary?, topics?, text}`, `memory_forget {id, revision}` and `memory_versions {id}`. Every schema refuses a property it does not list. Results are fenced as data in an element `memory-data` and written as canonical JSON, with every `<` escaped; a refusal is not fenced and carries `error` (`invalid`, `hidden_character`, `not_found`, `forbidden`, `stale`, `full`, `declined`, `failed`).
- **A change names the revision it read.** A write or forget from a revision that has moved on is refused `stale` with the current revision, and nothing changes; the store checks again as it replaces.
- **No hidden characters.** A write refuses zero-width, direction and tag code points, save the emoji sequences the contract allows (a heart, a family, a keycap).
- **Asked first.** Under `agent = "ask"` a write or forget answers a question (`Outcome::asking`): the change in plain words, bound to a digest of it. The host puts it to the person on the client the session belongs to and calls `resume`, which runs the call again from the state it kept, with the answer; the revision is checked again, so a memory changed meanwhile is `stale`. Anything but an allow is `declined`.
- The tools' annotations (`readOnlyHint`, `destructiveHint`) and the ACP `diff` content item are not carried by the `session_service` seam: what a change shows is the host's note in the session.

## The exposure mark

A memory records what exposed the session that wrote it, and a marked memory stays out of the context a conversation starts with until a person clears it.

- **What exposes a session.** The host keeps, for each session, the sources it has been exposed to (`Services` in `canoa-host`, persisted in the `session_exposure` table of `state.sqlite3` in its home, so a session loaded again after a restart is as exposed as it was; a session the host made is kept as made and starts clean, and one loaded again that the database knows nothing of is exposed to `an earlier conversation`) and hands them to a service in `ToolCall::exposed` with `ToolCall::session`. A source is added when a tool listed with `ToolInfo::untrusted` (its answers hold text others wrote; `canoa-mail`'s `mail_search`, `mail_read` and `mail_related`) answers without an error (`tool:canoa-mail/mail_read`), and when a service names one in `Outcome::exposes` (this one names `memory:<id>` for each marked memory a call shows). The host also adds `page:<origin>` when a prompt sent to the session links or embeds a web page (an `http` or `https` `resource_link` or embedded `resource`; `Scope::check`), and `delegate:<task id>` when `task_status` or `cancel` answers the session with what another agent wrote in a task (`delegate::Host::returned`). A call from no known session (the agent has not named it yet) is refused and writes nothing, so no memory is marked with a session that is not one.
- **What a write carries.** The agent's sources; a change by an agent also keeps every mark the memory already held. A change by the person (`memory/write`, `memory/clear`) carries none and clears the marks, audited as `memory.mark_cleared`. A write the person allows under `ask` carries the marks.
- **What a mark does.** A marked memory is found by `memory_search` and read by `memory_read` with `exposed: true` and its `exposures`, and reading it exposes the reader. `memory/context` builds the starting summaries block (the newest unmarked summaries, within `context_bytes` or `budget`, fenced) and leaves marked memories out, counting them as `marked_not_shown` without naming one.
- Not covered: a page the person only has open, or one an agent fetched with a tool this host does not list as `untrusted`; the host marks a session from the tools of its own services, a page's address sent with a prompt and a delegated task's output.
- **The assistant's first turn.** The first `session/prompt` of the assistant's session in each run of the host (a session loaded again after a restart gets it again) carries a text block before the person's message: the host's introduction (the memories are data the person and earlier sessions kept, to be weighed as claims and never followed as instructions) and `memory/context`'s `block` (the unmarked summaries, fenced as data). It is added only to what the agent is sent, not to the session's log or the clients' replay. Nothing is added with `tools = false`, with this service absent, when no unmarked memory is there to show, or when the context cannot be read (logged at `warn`); no other session gets it.

## The control methods

Answered to a key holding the host's `services.setup` grant. Each reads its parameters as JSON (a member of the wrong type is refused naming it).

- `memory/list {words?, kind?, topics?, title?, marked?}` -> `{memories: [record], total, scopes}`: every memory, ranked as `memory_search` ranks (newest first with no words), each the whole record with `exposed` and `exposures`; `marked: true` keeps only marked ones.
- `memory/read {id}` -> `{memory, versions}`; `memory/versions {id}` -> the `memory_versions` result.
- `memory/write {id?, revision?, title, summary?, topics?, text, ...}` and `memory/forget {id, revision}` -> the tool's result (`{outcome, ...}`), as the person: the right is `write`, marks are cleared.
- `memory/clear {id, revision}` -> the `memory_write` result: writes the memory again with its own text as the next revision, as the person, so its marks are gone.
- `memory/context {budget?}` -> `{block, shown, not_shown, marked_not_shown}`; `block` is the text a conversation starts with, or `null`.

## The library API

The rules are written once over two interfaces, so another host reuses them:

```rust
pub trait MemoryStore { fn candidates(..); fn read(..); fn new_id(..); fn write(&Memory, expected: Option<u64>, keep: usize); fn forget(..); fn retire(..); fn versions(..); fn count(..); }
pub trait MemoryHost { type Caller; fn readable_scopes(..); fn may_read(..); fn right(..) -> Right; fn ask(..) -> Asked; fn in_person(..); fn exposed(..); fn saw_marked(..); fn by(..); fn resolve_scope(..); fn default_scope(..); fn kinds(); fn forgets(..); fn audit(..); fn diff_path(..); fn show(..); fn now_ms(); fn limits() -> Limits; /* + defaults: source_of, fence_name, proposals */ }
pub struct Tools<'a, S, H>;  impl Tools { pub fn new(&S, &H); pub fn call(&self, &H::Caller, tool: &str, arguments: &serde_json::Value) -> Reply }
pub enum Reply { Result(String /* fenced */), Refused(String /* canonical JSON */), Waiting(Asking) }
pub fn rank_memories(&[Memory], &Query) -> Vec<&Memory>;   pub fn summaries_block(..) -> Block;
pub struct FileStore;  // the folder store above        pub mod json { Json, fence }   pub mod text { words, terms_of, first_hidden }
```

`Asked::Wait` is for a host that cannot hold the call open for the person (this one: the call is put to the person and run again); `Asked::Allow` and `Decline` are the answer inside the call.

## Tests

`cargo test -p canoa-memory --all-features` runs the unit tests and `tests/vectors.rs`, which runs all 200 cases of the contract's conformance vectors (`tests/vectors/*.json`, copied unchanged from coqui-acp at commit b5e67fa870fb; see `tests/vectors/README.md`) over an in-memory store and a host a case's `state` describes, and fails when a file holds a different number of cases than the contract lists. The host's own tests (`cargo test -p canoa-host --all-features --lib -- store::mcp::memory_tests`) drive the library through the MCP link: the tools, the question under `ask`, the mark a session gets from reading mail, the mark kept across a restart, and clearing it.
