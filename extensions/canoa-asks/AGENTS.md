# `canoa-asks`

The questions and to-dos an agent leaves for the person while it goes on working, as a Canoa session service: the `asks` provider of the `session_service` kind (`canoa::session_service`, declaring `grant = Some("asks")` and `in_runs = true`), which gives an agent's sessions (and `canoa run`) the `canoa-asks` MCP server and answers the control methods `asks/list`, `asks/read`, `asks/answer`, `asks/reply`, `asks/later`, `asks/dismiss`, `asks/reopen`, `asks/send_again` and `asks/continue`. The person reads it as "For you".

An ask never stops the agent: `ask_add` returns at once and the agent goes on. It is not a permission request, an `Outcome::asking` or an ACP elicitation, all of which stop the turn until they are answered. What the person answers is written only by the control methods, and the answer reaches the agent with the result of its next call to any tool of this server, or, when its conversation is idle, in a turn the host hands it (see "Delivery").

`canoa-host` carries it as a bundled library (`bundled::INCLUDED`); a host built without that line has no asks: no server, no `asks/*` methods.

```rust
pub const LIBRARY: &str = "canoa-asks";
pub fn library(host: Host) -> Option<LibraryParts>;     // offers AsksService
pub struct AsksService;                                 // #[provider(SessionService, id = "asks")]
pub const SERVER_NAME: &str;                            // "canoa-asks" (the brand's program name, then "-asks")
pub const SERVICE: &str = "asks";                       // the table's key and the methods' namespace
pub fn workspace::key(folder: &str) -> String;          // the one spelling of a folder
pub struct store::Asks;                                 // the tables; open(dir), add, get, all, of_workspace, of_session, stamps, listed, change, take_told, to_send, claim, claim_as, confirm, release, hold, unconfirm, recover, recover_stale_external
pub fn tools::run(&Asks, &Config, &Who, &ToolCall, now_ms) -> Done;       // Done { result, moved, added, receipt }
pub fn tools::run_as(&Asks, &Config, &Who, ClaimSource, &ToolCall, now_ms) -> Done;
pub fn tools::told_of(&Ask) -> Told;   pub const tools::NOTE: &str;       // the person's word as an agent is given it
pub fn Config::from_table(Option<&str>) -> Result<Config, String>;        // [host.services.asks] as a host holds it
pub fn tools::written_to_agent(&Asks, receipt, written, now_ms) -> Result<Vec<Changed>, String>;
pub fn delivery::step(&dyn ServiceHost, &Asks, &Config, now_ms) -> Vec<Changed>;   // one look: who is handed a turn
pub fn delivery::send(&dyn ServiceHost, &Asks, &Config, &Words, agent, session, now_ms) -> Vec<Changed>;
pub fn control::run(&Asks, &ControlCall, now_ms) -> Handled;
pub fn control::reads(method: &str) -> bool;            // `list` and `read`; every other writes the person's word or acts on it
```

## The table (`[host.services.asks]`)

```toml
[host.services.asks]
tools = true                          # false gives no session the tools while the asks stay readable and answerable (left out: every session has them)
continue = true                       # false: the host starts no turns; an answer goes only with the agent's next tool call
together_seconds = 5                  # answers this close together go in one turn
notice_seconds = 30                   # how long after a conversation's latest new ask the person is told, unless its turn ends first
retry_seconds = 300                   # before a refused turn is tried again, when no limit says when it ends
tick_ms = 1000                        # how often the service looks at the asks
language = "en"                       # or "es": the fixed words of a turn and of why one waits
[host.services.asks.limits]           # each size by name; a key left out keeps its default; an unknown key is refused
name_bytes = 256                      # a title, a choice's label, needed_by
text_bytes = 262144                   # details, a choice's detail, meanwhile, a reason, a thread line, the person's answer
choices = 16                          # choices of one ask
references = 16                       # references of one ask
reference_bytes = 1024                # one reference
open_entries = 1024                   # open asks of one workspace
list_results = 50                     # asks one ask_list answers
query_bytes = 4096                    # a list's words
```

The tools are on for every session, unlike memory's (`tools = true` there to give them to a session that is not the assistant's); the host's `services` grant applies as for the other services. With no home to keep files in the service offers nothing.

On Unix the folder `asks/` is `0700` and `asks.sqlite3` with its `-wal` and `-shm` files is `0600` (`canoa::owned_files`); what an earlier build left wider is narrowed when the asks are next opened.

## What an ask holds

One row of the table `asks` in `asks.sqlite3` under `ServiceHost::state_dir("asks")` (the host's home, folder `asks/`), written through coqui-db: a column to each field, the lists (choices, references, thread) as nested columns.

- `n` (the key the database assigns, never twice: AUTOINCREMENT, and nothing is deleted), shown as the id `a<n>`; `title`, `details` (Markdown), `kind` (`question`, `todo` for something only the person can do, `review`), `choices` (`{id, label, detail?, recommended}`, the id is the position, `1`, `2`, ...), `multiple`, `meanwhile` (what the agent assumed and goes on with), `needed_by` (free text), `references` (files, addresses, plan or finding names, as text);
- `session` (the one that last made or changed it, which is whom an answer is given to) and `workspace` (see below); `state`, `later_until_ms`, `created_ms`, `updated_ms`, `revision` (starts at 1, grows with every change, delivery included), `answer` (`{at_ms, choices, text}`), `thread` (`{at_ms, by: agent | person, text}`), `reason` (the agent's, for a withdrawal);
- `person_rev` (the revision of the person's last word: an answer, a follow-up, a dismissal), `person_ms` (when), `told_rev` (the last of them the agent was given), `told_ms`, `told_thread` (how many thread lines it was given). `waiting` is `person_rev > told_rev`;
- `agent` (the host's name for the agent the session runs on), `sending` (`idle`, `in_flight`, `not_confirmed`), `sending_rev`, `sending_thread` and `claim` (what the sending under way carries, and its number), `held` (why the host's turn waits) and `held_until_ms`.

**States.** `open`; `answered` (the person answered, the agent has not been told); `delivered` (told); `withdrawn` (by the agent, with a reason); `dismissed` (by the person, told to the agent as "decide for yourself"). "Later" is a time on an open ask. An answer may be changed until it is delivered; after that a change is a follow-up (`asks/reply`), which opens the ask again until the agent has said its part.

**Who writes what.** The agent writes title, details, kind, choices, meanwhile, needed_by, references, its thread lines and its reason: all untrusted text, which every client shows as such (`AskView` documents the members). The person writes the answer, the state, `later_until_ms`, the dismissal and their thread lines, through the control methods only; no tool's arguments name them (see the tools).

**Text of an agent is data.** A title, a label or a reference holds no control character (a line break included), details and the like hold no control character but line breaks and tabs, and none holds a zero-width, direction, tag or soft-hyphen character: such text is refused `hidden_character`, naming the field. This is memory's rule without its emoji exception: the zero-width joiner is refused, so a family written with one is not taken; a variation selector is not refused, so a heart written with one is. What the person writes is theirs and kept as written.

**The workspace** of a session is its folder (the `cwd` of its `session/new`, `session/load` or `session/resume`), as `workspace::key` spells it: the system's own spelling (`canonicalize`), `/` between parts, no closing `/` and lower case where the system does not tell `A` from `a` (Windows). Two worktrees of one repository are two folders, so two workspaces. A session with no folder has no workspace and sees only its own asks.

## The tools (`canoa-asks` MCP server)

Offered to the sessions of a connection whose key holds the host's `services` grant, with the built-in skill `canoa-asks`. Each tool is one struct: its schema is written from the struct its arguments are read into (`ToolInfo::taking`, `ToolCall::arguments`), with `additionalProperties: false`, so a wrong-typed or unknown argument is refused naming the member.

- `ask_add {title, details?, kind?, choices?: [{label, detail?, recommended?}], multiple?, meanwhile?, needed_by?, references?}` -> `{ask}`. Returns at once. At most `open_entries` open asks in a workspace (`full`).
- `ask_list {state?, scope?, words?}`: `state` is `active` (open and answered; the default), `open`, `answered`, `delivered`, `withdrawn`, `dismissed` or `all`; `scope` is `session` (this conversation's; the default) or `workspace` (every ask of the session's folder, so a new conversation takes over what an ended one left; a session with no folder gets its own, and the answer's `scope` says `session`); `words` match any of them in the title, details or meanwhile, case aside. -> `{asks, total, scope}`, newest change first, at most `list_results`.
- `ask_read {id}` -> `{ask}`.
- `ask_update {id, revision, title?, details?, choices?, multiple?, meanwhile?, needed_by?, references?, say?}` -> `{ask}`: a list or text given replaces the old; empty `meanwhile` or `needed_by` takes it out; `say` adds a line to the thread by the agent. Only an open ask; another state is refused `settled` and shows the ask. **Whoever changes an ask takes it over**: its `(agent, session)` (and `workspace`) become the caller's, so the answer is given to the conversation that works on it now.
- `ask_withdraw {id, revision, reason}` -> `{ask}`, state `withdrawn`; only an open ask.
- **A change names the revision it read**; one that moved on is refused `stale` with the current ask, and the store checks again as it writes, in one transaction that reads the row and replaces it only if it is still at the revision it was read at, so two sessions changing one ask at once make one change and one `stale`. An ask is reached by id only from the `(agent, session)` that last changed it or a session of its workspace; any other id is `not_found`.
- **The person's words are never settable.** A call of `ask_add`, `ask_read`, `ask_update` or `ask_withdraw` that names `answer`, `answers`, `answered`, `state`, `delivered`, `dismissed`, `picked`, `choice`, `told` or `from_the_person` is refused `forbidden` ("Only the person answers an ask, sets its state or marks it delivered: no tool can"), whatever else it holds, and changes nothing.
- A refusal is a tool error whose text is JSON `{error, message, ask?}`; `error` is `invalid`, `hidden_character`, `not_found`, `stale`, `forbidden`, `settled`, `full` or `failed`.

**Every result of every tool carries what the person said that this `(agent, session)` has not been given**, refusals included, as `from_the_person: [{id, title, revision, what, picked, text, follow_ups}]` (`what` is `answered`, `dismissed` or `asked`) and a `note` that says to take it as the person's word on that question and nothing more: it grants no permission, and an action that needs approval still asks. It is claimed in one write transaction (`Asks::take_told`), so two calls at once cannot both carry it.

## Delivery

An answer is **sent once** and is delivered when it is known to have arrived. Each ask shows it as `delivery`: `nothing`, `waiting`, `sending`, `not_confirmed` or `given`. While the host's turn waits, `held` says why in words and `held_code` which reason it is, for a client that words it itself: `off` (`continue = false`), `no_agent`, `unkept` (the agent is not `shared`), `closed`, `permission` or `queued`; no code for a refused turn (a limit's stop among them), whose words are the refusal's.

- **With a tool's result.** The result is `sending` until the host says it was written to the agent (`Outcome::receipt`, `SessionService::written`): written, the ask is `given` (an answered one `delivered`); not written, `not_confirmed`.
- **With a turn of the host's** (`ServiceHost::start_turn`), when the session is open and free: no turn running, no message of a client queued, no permission question open. It carries every waiting answer of the session, once the newest is `together_seconds` old: the ask's id and title, what was picked and written, follow-ups, and that it is the person's word and no permission. The turn's text block carries `_meta["dev.boriken.canoa/turn"] = {service: "asks", refs: [id...]}`. `accepted` gives the asks; `busy` leaves them waiting; `refused` (a limit's stop, known before anything is shown, among them) holds them with why, until the limit that refused them ends or `retry_seconds` passed; `unknown` (the link broke, or the agent said nothing) makes them `not_confirmed`.
- **While a turn runs**, nothing is handed: the answer goes with the agent's next tool result, and if the turn ends first, in a turn then.
- **A session that is closed** (`shared`, not open) holds the answer until it is opened, or `asks/continue`. **A session of an agent that is not `shared`** ends with its connection and can be handed no turn: the answer goes only with its next tool call, and `held` says so.
- **A session of an agent outside Canoa** (`canoa mcp-asks` or `canoa asks add`, `agent = None`) cannot be handed a turn, since Canoa does not run that program: its answers wait as `held_code = "no_agent"` and reach it with its next tool call or through `canoa asks waiting` in a hook of its own.
- **`not_confirmed` is never sent again by itself**, a restart included (a prior host's sending under way is made `not_confirmed` when the host serves again; a fresh claim held by a live outside process is left alone until it finishes or ages out, and the worker retries after a startup storage error). `asks/send_again` sends it; a new word of the person's on the ask is sent as any other.
- The worker that looks starts when the host that keeps the home's state says it serves (`SessionService::serving`); a run's serving and a command (`canoa service asks`, `canoa asks`, `canoa mcp-asks`) start none, so they neither hand turns nor take a sending under way for one a stopped host left.
- **What another program wrote** (`mcp-asks`, the command line, a run) is found by that worker within `tick_ms`: the windows are pushed `asks/changed`, an ask that is new and open is told as a session's is, and one no longer open is taken back.

## Telling the person

`ask_add` reports the new ask to the host (`ServiceHost::waiting`, event `ask`), which tells the person through the notifiers `[notifications] ask` names (the desktop when the file says nothing). The asks of one turn are one notice, sent when the turn ends or `notice_seconds` after the latest of them; it says which conversation and agent and how many, never a title, a detail or a choice. A conversation the host sees no turns of (an agent outside Canoa, a run) is told once its asks have been quiet for `notice_seconds`, and again for later ones. None is sent for a conversation a window shows the person, and an ask answered, dismissed, put off or withdrawn before the notice went is not counted. The notice carries `open = "ask=a<n>"`, which a notifier set up with the web page's address turns into a link to that ask.

## The control methods

Answered to a key holding the host's `asks` grant (or `services.setup`). Each reads its parameters into a struct (a member of the wrong type, or one it does not know, is refused `BadParams` naming it) and answers a struct. A change names the `revision` it read and is refused (`Refused`, "is at revision N, not M") when the ask moved on; each answers `{ask}` as it is now.

- `asks/list {state?, workspace?, session?, words?, due?, limit?}` -> `{asks, total, counts: {open, answered, delivered, withdrawn, dismissed}}`: every state when `state` is left out; `due: true` keeps open asks not put off to a later time; `counts` is of the whole table. A listed ask has an empty `thread` and its `thread_count`; `asks/read` gives the lines.
- `asks/read {id}` -> `{ask}`.
- `asks/answer {id, revision, choices?: [id], text?}`: an open or answered ask; each id must be one the ask offers, one only unless `multiple`; at least a choice or a text. State `answered`, any `later` taken away.
- `asks/reply {id, revision, text}`: a follow-up question for the agent, in an open, answered or delivered ask (a delivered one opens again).
- `asks/later {id, revision, until_ms?}`: an open ask's time to be shown again; left out takes it away. The agent is told nothing of it.
- `asks/dismiss {id, revision, text?}`: an open or answered ask; state `dismissed`, and the agent is told "decide for yourself" with the person's word if there is one.
- `asks/send_again {id, revision}`: an ask that is `not_confirmed` waits again and is sent.
- `asks/continue {id}`: requires a waiting, idle answer on the ask, then opens its session if closed and hands it what waits now; `{ask}` as it is after.
- `asks/reopen {id, revision}`: an answered, dismissed or withdrawn ask is open again, its undelivered answer or dismissal taken back so the agent is never given a word that no longer stands.

**The push `asks/changed`** `{id, revision, state, by: agent | person}` goes, after each change, to every window that subscribed to notices with a key holding `services.setup` or `asks`, and to every link that asked for the asks alone (`asks/watch`, which needs only `asks` or `services.setup` and brings no desktop notice): it says what moved, never the data, and the client reads `asks/list` or `asks/read`. A window whose queue dropped such a push is sent `{missed: true}` instead of an id, and reads the list again. A host with no window to tell says so and the change is made all the same.

## The seam this service added to `canoa::session_service`

- `ToolCall::folder` (`ToolCall::in_folder`): the folder the session was opened with, from the `cwd` of the request the host gave its bearer to (`store::mcp::Access::folder`).
- `ServiceHost::session_status`, `start_turn`, `open_session`; `ToolCall::agent`; `Outcome::receipt` and `SessionService::written` (see `canoa`'s header).
- `ServiceHost::publish(method, params)`: tells the links whose key may hear it (`notify::Hub::push_to_service`; a link is marked when it subscribes with the grant). The default says there is no window.
- `ServiceInfo::grant` (`asks`), `ServiceInfo::in_runs` and `SessionService::serving` (see `canoa`'s header).

## Tests

`cargo test -p canoa-asks` runs the unit tests and `tests/service.rs`, which drives the provider as the host does over a real database in a folder of its own: add, list, update and withdraw with no client attached; a stale revision; an agent's try to answer; delivery exactly once, with a call under way; two sessions changing one ask at once; the person and the agent changing one at once; a restart between the ask and the answer; ids never twice; another workspace (a worktree of the same repository) seeing nothing; taking an ask over; hidden and long text; the limits as settings; the push.
