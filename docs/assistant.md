# The assistant (design)

**This page is a design. Only step 1's host side and step 2's service are built** (`[host.assistant]` and the control methods `assistant/info` and `assistant/open`, see [Configuration](#configuration)): [the roadmap](roadmap.md) says what is. It says what the
assistant is, which parts of {{ name }} it is made of, what has to be added, and in which order.

## What it is

One conversation per person that lasts. You open it and type: there is no source, folder, model or effort to
choose first. It remembers what you told it, looks at what you connected (mail, calendars, the tasks it started)
a few times a day, and writes to you only when something needs you. It keeps working while your own computer is
off, because it runs in a host that stays on. It never acts outward on its own: anything that sends, buys,
changes or deletes is a card you answer.

It does four things: it talks, it remembers, it triages and it delegates. Work on code or files is not its own:
it becomes a task for another session (a worker in its own folder or worktree), whose questions come back to
you through the assistant.

## The rules

- **It never writes.** The agent behind it runs with its built-in tools off (no shell, no file tools, no web)
  and only the MCP servers the assistant's loadout names. What it may change is what those servers offer.
- **Outward actions are cards.** Every tool of its servers that sends, buys, changes or deletes something
  outside its own memory asks you through a permission card, in every mode, as the Store already asks about a
  protected file in any mode. The card shows the exact request; what you confirm is what was asked.
- **Its memory is yours.** It keeps what it learns about you in its memory without asking, shows the diff in
  the conversation as it writes, and you can read, correct and forget any of it from the app.
- **What it reads can steer it.** Mail, web pages and a delegated task's output are untrusted input. A session
  that has read one is marked, and so is what it writes to memory afterwards (see [Memory](#memory)). The
  cards are the control that holds: text it read can at most make it propose something, in plain view.
- **One host per person.** The host is already one person's ([the portal](portal.md) starts one per person),
  so "per person" means "in this host's home"; nothing is shared between people.

## What exists and what is missing

| Need | What {{ name }} has | What is missing |
| --- | --- | --- |
| A conversation that lasts and that every device joins | Shared sessions: `shared = true` on a `[host.agents.NAME]` entry, the log kept across restarts (`shared_keep_log`), attached from any client with replay | Nothing names one session as the assistant's: no method answers "the assistant's session, made if missing", and the app opens nothing by itself at start |
| A screen with nothing to choose | The chat-only mode (`?mode=chat`) of the extension's panel and the Office pane: no workspace, terminal, Store or Settings | The assistant's own entry point (the chat-only start now lists it first); the composer there shows only the source and model pills |
| No built-in tools, only its servers | A loadout's `mcp` list turns off the person's servers it does not name; the Claude agent's narrowing to the named servers (`--strict-mcp-config`); the assistant's agent is held to `mcp_only` | Nothing for Claude: the host starts the assistant's agent held to the `mcp_only` requirement (`--tools=`, the named servers only, no project settings), only for its own connection. A source that cannot be held to it (Codex today, or an entry that is a program of its own) is refused by name and never started without it |
| Standing instructions | A preset's `context`, appended to the agent's own prompt | Nothing |
| A morning brief and check-ins | `[schedules.ID]` runs a prompt on a schedule with no app connected and survives a restart, but starts a new session each run; `sessions/watch` prompts a shared session again on an interval or cron line when it is quiet, but only while the host runs, at most five times between your own prompts, and stops when you write | A schedule whose target is the assistant's session, and a way for a check-in to say nothing: a check-in that found nothing must not leave a message or a notification |
| Writing to you only when it matters | The notifiers (`desktop`, the phone through `ntfy`, mail) and their events (`permission`, `question`, `finished`, `failed`, ...); a permission answered from the phone (`[permissions.approvers]` with `provider = "notified"`) | An event for "the assistant has something for you", and the tool it calls to raise it |
| Working while the device is off | `{{ program }} serve` on a machine that stays on, the portal, `canoa-containers`; a shared session's agent keeps running with no client | A running turn and a waiting question do not survive a host restart; a delegated task's question is cancelled when the delegating connection closes, which on the assistant's session must instead wait and notify |
| A Tasks view | Delegation: `delegate_task` to a source or a role, the task list and child threads in the session that started them, the child's questions on the parent's card | A list of every task across sessions (tasks are only seen in their own session today); delegating to a folder outside the assistant's own (a task's folder must be inside the session's today); a worktree made for a task |
| An Inbox | `sessions/running` counts the questions waiting in each shared session | A list of the waiting questions themselves, answerable from the Inbox, beside what the check-ins raised |
| Memory | `canoa-kb` searches the overlays' knowledge, and only reads | Everything: a new extension, below |
| Where you are | The extension captures a page's address, title and selection; the Office pane knows the open mail or document | Both are kept with the session as a note and never sent to an agent, by design. Sending them is a change of that rule, below |
| Falling back to a cheaper model | Roles (`[host.roles.NAME]`) choose a member with usage left | Nothing: the assistant names a role instead of an entry |

## Configuration

`[host.assistant]` is built; the rest of the sketch (the profile, the loadout, the check-ins and the notice) is not:

```toml
[host.assistant]
role = "assistant"            # or entry = "NAME": a [host.agents.NAME] with shared = true; exactly one of the two
preset = "assistant"          # the [profiles.NAME] its session starts with
folder = "assistant"          # its working folder, under <Documents>/{{ folder }}/ unless absolute

[profiles.assistant]
model = "..."
effort = "low"
context = "assistant.md"      # its standing instructions
loadout = "assistant"

[loadouts.assistant]
mcp = ["canoa-memory", "canoa-mail", "canoa-delegate"]

[host.assistant.checkins]
brief = "07:00"               # once a day, in time_zone
every = "3h"                  # between the hours below; left out, no check-ins
hours = "08:00-20:00"
time_zone = "America/Puerto_Rico"
quiet_minutes = 10            # not while you are writing to it

[notifications]
assistant = ["ntfy"]
```

The entry or role carries what it already carries (the agent, accounts, `shared`). `[host.assistant]` adds
only what is the assistant's: which session is its, the preset, the folder, the built-in tools off, and the
check-ins. Without the table there is no assistant, and nothing in the app offers one.

What the host reads today: exactly one of `role` and `entry` (the entry, or every member's entry of the role,
needs `shared = true`), `preset` (a `[profiles.NAME]` the file holds) and `folder` (`assistant`, under
`<Documents>/{{ folder }}/` unless absolute). Any other key, `checkins` among them, is refused by name until it
is built. `assistant/open` answers the session the host kept in `assistant.json` of its home while that session
is running; one the host stopped on, or whose agent ended, is loaded again from its kept log (`shared_keep_log`),
and a new one is made in the folder only when that log is gone or the load is refused. The host never ends this
session for being idle and never takes its log for old, whatever `shared_idle_seconds` says of the entry's others.

## Screens

### The assistant

A button in the app's rail, and `Ctrl+Alt+I` (`⌃⌘I` on macOS), open it as a panel over the app; it can be
widened into the centre or popped out into its own window, as any conversation can. It shows three tabs:

- **Chat**: the conversation. The composer has the source and model pills with the preset's chosen, and
  nothing else to choose. A check-in that found nothing is one folded line ("Looked at mail and 2 tasks at
  10:00").
- **Tasks**: the tasks it started, running, waiting on you, and done, each opening its child thread.
- **Inbox**: what the check-ins raised, and every question waiting for you in a shared session, its own and
  its tasks' first.

The full app stays one click away, and the assistant's session is also an ordinary shared session in its
list.

### The browser extension and the Office add-in

These are chat and nothing else. A pane opens on the conversations that belong to the page or the item, each
with **Resume**, and **New conversation**. The source and model pills are there, already set (the default
preset's, else the last used), so you can start typing at once; the folder is the pane's own (the site's
scratch folder, or the item's) and never asked. Anything more (a workspace, a terminal, files, Settings,
effort, mode) is **Open in {{ name }}**, which opens the full app on the same conversation. The assistant is
one of the conversations the pane offers.

## Memory

`canoa-memory` is a session service as `canoa-mail` is: an MCP server for the agent and control methods for the person
(built, with the shared memory contract's rules; see the extension's own header), and a Memories view in the assistant's
panel for the person (built; a page in Settings is not).

- **Kept in the host's home**, as Markdown files under `memory/`, one per memory: an id, a title, a one-line
  summary, the text, who wrote it and when, and its earlier revisions. One host per person makes it per person.
- **Tools**: `memory_search` (by words, best first: ids, titles, summaries), `memory_read` (the text and its
  revision), `memory_write` (a new memory, or a change naming the revision it read: a change to a memory that
  moved on is refused, so nothing written meanwhile is lost) and `memory_forget` (with its revisions).
- **Who has the tools**: the assistant's session, always; any other session only when the person sets
  `[host.services.memory] tools = true`. `tools = false` gives none, the assistant's included.
- **Seen as it happens**: a write is a tool call whose content is the diff, so the chat shows it.
- **Read at start**: the first prompt of the assistant's session (again after a restart of the host) carries the
  newest unmarked summaries before the person's message, introduced as their saved memories and fenced as data,
  within a byte bound; it reads the rest when it needs it. Nothing is added when memory is off or empty, and no
  other session gets it.
- **Marked when exposed**: once a session has had an answer from a tool that returns untrusted input (a mail's
  body, a fetched page, a page or item sent with a message, a delegated task's output), what it writes to
  memory carries the mark and where it came from (`tool:SERVER/TOOL`, `page:ORIGIN`, `delegate:TASK`). A marked memory is found by search and shown with the mark,
  but is not put in a new session's starting summaries until you clear the mark on the memory page.
- **The Memories view** is where you see and forget them: the memory button in the panel's header swaps the
  conversation for the list, newest first, each with its title or text and when it was written. A marked memory
  shows the mark, what it was exposed to, and that it is kept out of the assistant's context until cleared; **Clear
  the mark** writes it again as you, which removes the mark. Opening a memory shows its whole text and the earlier
  revisions kept. **Forget** asks first and removes the memory with its revisions. A host without the service
  shows the host's own refusal in place of the list. Searching and editing the text are not built. The person can
  export the folder; it is plain files.

## Check-ins and the brief

A check-in is a schedule whose target is the assistant's session: at its time, while no question is waiting
and you have not written for `quiet_minutes`, the host sends the check-in prompt into that session as a turn
of its own. The brief is the same at `brief`'s time with the brief prompt. Both survive a restart, as
`[schedules.ID]` do, and run with no client attached.

The assistant tells you something only by calling `tell` (a tool of its own server) with a short title and
the text. That raises the `assistant` event (to the notifiers `[notifications] assistant` names) and puts an
item in the Inbox. A check-in turn that called no `tell` is folded into one line and raises nothing.

A check-in costs a turn. With `every = "3h"` over twelve hours that is four a day and the brief; a role can
put them on a cheaper member, and the usage limits of `[usage]` stop them as they stop any turn.

## Tasks and the Inbox

The assistant delegates with `delegate_task`, naming a role or a source and a folder. What delegation needs
for it:

- **A folder outside its own**: a task may name a folder inside the assistant entry's working roots, not only
  inside the assistant's folder.
- **A worktree per task**, when the folder is a git checkout and the task asks for one (`worktree = true`):
  made beside the checkout under a branch named for the task, and left for you to merge or drop.
- **Questions that wait**: on the assistant's session, a task's question waits for any client (and is sent to
  the notifiers as `permission`), instead of being cancelled when no client is attached.
- **A list across sessions**: `tasks/list` on the control channel, every task the host is running or ran,
  with its session, state and result, so the Tasks tab does not depend on having watched it start.

The Inbox reads `permissions/waiting`, a list of the questions waiting in every shared session (session, tool
call, options), and answers one by attaching to its session, as an attached client answers today.

## Where you are

Today the extension's page and the Office pane's item are notes kept with the session and never sent. For
the assistant the composer would show a chip naming them ("This page: …", "This mail: …"): off by default,
one click sends the address and title (and the selection, or the item's identifiers) with that one message.
The contents are never sent by the chip: the agent reads a mail or a page only through a tool, which marks the
session. Whether the chip may be on by default is an open question.

## Order of work

1. **The session and its screen.** `[host.assistant]`, a control method that answers the assistant's
   session and makes it when missing, the panel and its shortcut, the composer with only source and model.
   Beside it, in coqui-acp, the narrowing that turns an agent's built-in tools off (`mcp_only`: done for Claude, refused by Codex). Then the
   extension's panel and the Office pane on the same simple start (Resume, New, source and model set).
2. **`canoa-memory`**, with the exposure mark. Built: the extension, a session service carried like `canoa-mail`, the five tools of the shared memory contract, the files under `memory/` of the host's home, the `memory/*` control methods (the mark shown on each memory, and clearing it) and the starting summaries block as `memory/context`; the starting block is put before the person's message in the assistant's first prompt, and a web page's address sent with a prompt and a delegated task's output mark the session; the memory page of Settings is not built.
3. **Check-ins and the brief**: the schedule that targets a session, `tell`, the `assistant` event.
4. **Tasks and Inbox**: `tasks/list`, `permissions/waiting`, the delegation changes above.
5. **Where you are**: the page and item chips.

## Open questions

- May the page or item chip be on by default, or only per message?
- Should a marked memory ever reach a new session's start without your clearing it?
- Is one assistant per host enough, or does a person want two (work, home) on one host?
