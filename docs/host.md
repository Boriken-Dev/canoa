# The host

`{{ program }}` serves agents to {{ name }}'s chat on this machine. Each entry of {{ config_file }}'s `[host]` table is one agent, on a
WebSocket of its own, on loopback unless its `listen` says otherwise (or on a [pipe or Unix socket](#a-pipe-or-unix-socket)):

- **Claude Code or Codex**: the installed `claude` or `codex`, served by the host's own translators of their stdio
  protocols (coqui-acp's `coqui-acp-claude` and `coqui-acp-codex`), inside the host, with no Node. See
  [Claude and ChatGPT](#claude-and-chatgpt).
- **A stdio ACP agent**: any program that speaks the Agent Client Protocol on its standard streams, such as
  `agy acp`, or `{{ program }} agent claude` itself (with `--setting allow_client_plugins=true` when a profile gives it skills).
- **A Guatiao provider**: coqui-acp-provider's `agent_provider` kind, served through its ACP facade. It comes from a
  library file, written once in any language Guatiao builds a library from, or from a Guatiao source: a file that runs
  libraries written in another language, such as Python, Lua, JavaScript, Rhai or WebAssembly.
- **A command-line tool with no ACP**: a program that takes a prompt and writes JSON lines, such as Pi. The entry says how
  a prompt goes in and what each line becomes in ACP; the host has no code for any one tool. See
  [A command-line tool](#a-command-line-tool).

The API and every setting are in the crate's [API header](https://github.com/Boriken-Dev/canoa/blob/main/crates/canoa-host/AGENTS.md).

## Open a chat

Run `{{ program }}` with input and output connected to a terminal to start a chat in the current folder.
`--agent NAME` chooses an agent, `--resume` lists earlier sessions, and `--resume ID` opens one directly.
`--plain` works with pipes: once the piped lines are done, a question from the agent is refused and the command ends with 2. With redirected input or output, calling the program without `--plain` shows command help.
The launcher finds `{{ program }}-tui` beside itself or on PATH. Build the terminal client with
`python app/tool/build.py terminal` and place it beside the host or on PATH.

`{{ program }} ui` opens the installed desktop app and returns immediately. It looks beside the host first,
then in the installed directory and the desktop path recorded for native messaging, then on PATH.
On Linux it needs a graphical session.

## Configuration

```toml
[host.agents.claude]
harness = "claude"                # or "codex"; instead of program and args
listen = "127.0.0.1:7801"
working_roots = ["/home/me/src"]
worktrees = true                  # a git worktree per session, inside working_roots; see Worktrees

[host.agents.agy]
program = "agy"
args = ["acp"]
usage = "antigravity"             # read agy's quota for the usage control; see Usage in the app's guide

[host.providers.echo]
library = "echo_provider.dll"
provider = "echo_provider"
listen = "127.0.0.1:7802"
```

### A provider written in Python

Guatiao's `guatiao_source_py`, built against a Python, serves Python modules as libraries. One entry names the source
file, the provider, and the source's settings:

```toml
[host.providers.python]
source = "guatiao_source_py.dll"
provider = "acp_echo_echo"
listen = "127.0.0.1:7803"
import_search = "library"                                   # optional, Windows: library or path; see below

[host.providers.python.source_settings]
dirs = ["python/echo"]                                     # directories of manifests, each <name>.guatiao
paths = ["python/guatiao", "python/coqui_acp_provider"]    # what goes first on sys.path: Guatiao's binding, the kinds
isolation = "shipped"                                      # optional: shipped (the default), isolated or inherit
home = "python/runtime"                                    # optional: the Python installation it runs from
import_dirs = ["python/runtime"]                           # optional, Windows: where python3.dll is found
```

`library` and `source` exclude each other, and `source_settings` goes with `source` alone. Relative paths in `library`,
`source`, `home` and the `dirs`, `manifests`, `paths` and `import_dirs` lists are made absolute from {{ config_file }}'s directory
when the file is read; the provider's process runs in that directory, so any other relative path in `source_settings` is
taken from there too. The source reads the rest; it refuses a value it does not take when a connection loads it.

A manifest is named `<name>.guatiao`, or `<name>.guatiao.<major>[.<minor>]`; a file named `*.guatiao.toml` is not read. It
is TOML unless its first line is `#!json` or `#!yaml`.

`isolation` decides how much the interpreter takes from outside these settings:

| `isolation` | What it reads | What it ignores |
| --- | --- | --- |
| `shipped` (the default) | what ships with the program: a `._pth` or `pyvenv.cfg` beside `{{ program }}`, on Windows `{{ program }}`'s own directory, `home`, the installation's `site-packages`, `paths` | `PYTHONPATH`, `PYTHONHOME` and every other `PYTHON*` variable, the user's own `site-packages` |
| `isolated` | the standard library of `home` (else of the installation `python3.dll` came from) and `paths`, nothing else | everything beside `{{ program }}`, the installation's `site-packages`, the environment |
| `inherit` | the environment as well, as a `python` started from the host would | nothing |

With `inherit`, whoever sets the host's environment chooses the code a library runs. `{{ program }} serve` lists it in its
log when it starts, once per entry, as configuration: `non-default: host.providers.NAME.source_settings.isolation is
inherit, default shipped`. The first source a process adds decides `isolation` and `home`; each connection is a process of its own.

What a provider prints, to standard output or standard error, goes to the host's log, up to 1 MiB per connection, and
never to the client: the host and the provider's process speak ACP over a loopback socket of their own, which the process
proves with a one-time token. Its standard input is closed once the settings are read.

On Windows the Python's `python3.dll` has to be found: name its directory (`sys.base_prefix`) in `import_dirs`. The
entry's `import_search` says where else it may come from: `library` looks only in `import_dirs` (after the source's own
directory, `{{ program }}`'s and the system's); `path` also in the Windows directory, the provider's working directory
({{ config_file }}'s) and every directory on `PATH`, so whoever can write any of those chooses the Python that loads. Without
`import_search` an entry whose `import_dirs` names a directory takes `library`, and one that names none takes `path`,
which keeps a Python on `PATH` working. `{{ program }} serve` logs every entry on `path` when it starts: as configuration
(`non-default: host.providers.NAME.import_search is path, default library`) when the file says `path`, as a warning
when the host took it because `import_dirs` names no directory, with how to narrow it. On Linux and macOS the
source links that Python's shared library, found where the loader looks, or through `LD_LIBRARY_PATH` or
`DYLD_FALLBACK_LIBRARY_PATH`; `import_dirs` and `import_search` change nothing there.

### A provider built from settings

A provider that declares a configuration has no instance until it is given one. `settings` gives it:

```toml
[host.providers.prefixed]
library = "echo_provider.dll"
provider = "prefixed_echo"

[host.providers.prefixed.settings]
prefix = "hi"
```

The table is checked against the schema the provider declares when a connection loads it, since checking means running
its code; a misspelled or ill-typed setting fails that connection, and the host's log names the setting, never its value.
A provider that is its own instance refuses `settings`.

Settings are read from {{ config_file }} only, never from a client. They reach the provider's process on its standard input, not
on its command line, which other users of the machine may be able to read.

### A command-line tool

A tool that has no ACP of its own, and no adapter, is an entry of `[host.tools]`: its program, how it keeps a
conversation, how a prompt reaches it and a list of rules that turn each JSON line it writes into ACP. Use an ACP agent or
an adapter when there is one: it knows the tool, and these rules only know the lines.

`examples/config/pi.cfg` is a whole working entry, for [Pi](https://pi.dev) (`@earendil-works/pi-coding-agent`, MIT), the
one the tests run:

```toml
[host.tools.pi]
program = "pi"                              # on Windows pi.cmd, or node with Pi's dist/bundle/cli.js first in args
args = ["--mode", "rpc", "--no-session", "-e", "/abs/path/to/examples/extensions/permission-gate.ts"]
runs = "session"                            # one process holds the conversation
unasked = "Pi runs its read, bash, edit and write tools with your rights. ..."
prompt = { type = "prompt", message = "{prompt}" }
cancel = { type = "abort" }

[host.tools.pi.kinds]
bash = "execute"

[[host.tools.pi.events]]
when = { type = "message_update", "assistantMessageEvent.type" = "text_delta" }
send = "text"
text = "{assistantMessageEvent.delta}"

[[host.tools.pi.events]]
when = { type = "agent_settled" }
send = "end"

[[host.tools.pi.events]]
when = { type = "extension_ui_request", method = "select", "options.0" = "Yes", "options.1" = "No" }
send = "ask"
title = "{title}"
allow = { type = "extension_ui_response", id = "{id}", value = "Yes" }
reject = { type = "extension_ui_response", id = "{id}", cancelled = true }
```

- **`runs`**: `session` starts one process when a session opens, and writes each prompt to its standard input as the
  `prompt` line; `cancel`, when given, is written on `session/cancel`, and a turn not ended `CANCEL_GRACE` (10 s) later
  has its process ended. Without `cancel`, cancelling ends the process. Either way, once its process ends the session takes
  no more prompts. `message` starts a process per prompt: the prompt is `{prompt}` in `args`, or else its standard input,
  which then closes; an argument that is `{prompt}` alone must come right after `--`, so a prompt beginning with `-` is
  not read as an option. The turn ends when a rule says so or when the process exits. A `message` tool remembers nothing
  unless `resume_args` names the session it reported (a `session` rule), put before `args` from the second prompt on.
- **Rules**: each line the tool writes is taken by the first rule whose `when` paths all hold their values; a line that is
  not JSON, or that no rule takes, is passed over. `send` is `text` or `thought` (`agent_message_chunk`,
  `agent_thought_chunk`), `tool` and `tool_done` (`tool_call`, `tool_call_update`), `failure` (the turn, once it ends,
  fails with this text), `end` (with `stop`, or `error`), `session`, `ask`, `reply` (a line written back at once) or `ignore`.
  In text, `{path}` is the line's value at a dotted path, such as `{args.command}` or `{result.content.0.text}`. In the
  JSON of `prompt`, `cancel`, `allow`, `reject` and `line`, a string that is a placeholder alone keeps the value's type,
  and only values are filled: a prompt cannot add a key or end the line, since it is never parsed as JSON, and U+2028 and
  U+2029, at which some line readers split, are escaped.
- **On a command line**: `serve` gives the entry, as JSON, to `{{ program }} tool` on its command line, which other users of
  the machine may be able to read. Put nothing secret in a tool entry; a key belongs in the host's environment, which the
  tool inherits. An entry is at most 16 KiB as JSON and holds no NUL, or {{ config_file }} is refused.
- **The person is told** what they would not otherwise know: every session opens with the notices the entry implies,
  listed under `_meta["dev.boriken.canoa/notices"]` in the answer to `session/new`, which the app shows in the
  conversation as the agent's words (any agent can send that key, so the app never shows it as its own). One says what the tool does without asking, in the entry's own `unasked` words, which every entry must give;
  a `message` tool's also says that each message runs it anew.
- **Permissions**: an `ask` rule sends `session/request_permission` with Allow and Refuse, the whole question as the call's
  input besides its title, and writes `allow` back only when the person picks Allow during the turn that asked. Anything
  else, an error or a cancelled request included, writes `reject`; so does a request that comes when no turn is running or
  16 are already waiting, and every question still waiting when its turn ends or is cancelled, at that moment, so an answer
  after that reaches nothing. What the tool does without such a line is not asked about: the
  host cannot see it before it happens, only show it as it runs, as a tool call.

**What Pi does without asking.** Pi has no approval of its own: its documentation says it "does not ask for approval before
every tool call", and runs `read`, `bash`, `edit` and `write` by default with the rights of the account that started it.
Its RPC protocol lets an extension ask the client a question, and its own example extension `permission-gate.ts` asks
before a `bash` command holding `rm -rf`, `sudo`, or `chmod` or `chown` with `777`. That question is what reaches the
person; everything else Pi does, every other command and every file it reads or writes, it does unasked, and the entry's
notice says so. Without the extension Pi asks nothing.

**What Pi cannot do through this entry**: no images or embedded files in a prompt (text and resource links only); no
session list or reopening (with `--no-session` nothing is kept, and the entry offers no `session/load`); no model or
thinking-level choice from the chat, since Pi's are set by its own `--model` and settings; no MCP servers from the
client; no slash commands listed; and no diff view, since Pi's `edit` result is text. Its model and credentials are Pi's
own: a `models.json` in `PI_CODING_AGENT_DIR`, whose key it reads from an environment variable the host passes on.

The host's own **Pi** source is the better choice: `coqui-acp-pi`, coqui-acp's translator of Pi's RPC mode, runs inside the
host as the `pi` harness, so it needs only `pi` (no Node, no `npx`, no adapter) and offers more of Pi than these rules do
(its models and thinking levels, modes, images, and reopening sessions). A `[host.agents]` entry with `harness = "pi"` runs
it too, with `settings` for `executable`, or `node` with `script`, and `protected`. The tool entry is for a tool like Pi with
no translator.

`{{ program }} serve` reads the same {{ config_file }} as the app, from the same layers (the installed copy, the system's file and yours, or the files `--config` or `{{ env_prefix }}_CONFIG` list; see [the configuration](configuration.md#where-it-is-found)), and
prints one JSON line per entry: its name, kind, address, its provider id (a `harness` entry) and `title` when it has them, the host's peer id and the method it proves by. The app keeps `[host]` as it is when it
saves its own settings.

## Profiles

A stdio agent entry can be launched with a profile, the same schema as the app's `[profile]` (see
[Desktop and {{ config_file }}](configuration.md)): environment variables, an initial context, skills, MCP servers and model,
effort and mode defaults.

```toml
[host.agents.claude]
harness = "claude"
profiles = ["review", "plain"]        # a client chooses among these; the first when it names none

[host.profiles.review]
context = { text = "Review before you change anything." }
overlays = ["team"]                   # a folder [overlays] names with dir, else installed in overlays/ beside {{ config_file }}
allow_mcp = { team = "sha256:…" }     # an installed overlay's MCP server, at the digest of its definition
allow_hooks = { team = "sha256:…" }   # an overlay's hooks, at the digest of its files; true for a folder's, at any

[host.profiles.review.env.GITHUB_TOKEN]
from_env = "GITHUB_TOKEN"             # read from the host's own environment when the agent starts

[host.profiles.review.mcp.lint]
type = "stdio"
command = "/usr/local/bin/lint-mcp"

[host.profiles.plain]
```

- **A client chooses only by name, only among the entry's `profiles`.** It names one in `initialize`'s
  `_meta["dev.boriken.canoa/profile"]`; anything else there, a name the entry does not offer, or a choice in any later
  message is refused (`-32602`) and logged, and no agent starts for a refused `initialize`. A first message that is not
  `initialize` is refused too, before any secret is read or any agent starts; only [worktree requests](#worktrees),
  which the host answers itself with git, may come before it. A client never sends a
  profile's contents: every value comes from {{ config_file }}. It may narrow which of the profile's overlays one connection
  starts with, as a list of names in `_meta["dev.boriken.canoa/overlays"]`: a name the profile does not list adds
  nothing, and the report says which overlays were not chosen. One that a chosen overlay requires still comes in.
- **What an overlay requires** (`requires` in its manifest) comes in with it when this computer has it: the folder
  `[overlays]` names, else the installed copy. The profile does not have to list it. The report says
  `applied because NAME requires it`, and its servers, hooks and env scripts stay off until the settings below allow
  them, as for a listed overlay. One that is missing is reported and what requires it applies without it; overlays in a
  cycle are left out.
- **The environment** reaches the agent's process when it starts, on the first line of its standard input through
  `{{ program }} launch`, never on a command line. A reference (`from_env`, `from_file`) is read from the host's own
  environment and files when the connection starts; one that cannot be read starts no agent.
- **Context, skills and MCP servers** go with each `session/new`, `session/load` and `session/resume`, where the
  agent's harness takes them, as the app does: the context through ACP `systemPrompt` (before a client's own), skills as the
  Claude Code plugin `canoa-profile` or a directory Codex reads, MCP servers through `mcpServers`. A client's MCP server
  may not take one of the profile's names. A stdio server named by a bare command is found on the host's `PATH`, in
  absolute directories only, and sent to the agent as that absolute path.
- **An installed overlay's MCP server stays off** until `allow_mcp` names it at the digest of its definition; a changed
  definition is off again. The report, and the host's log, give the digest of each server that is off. A client cannot turn
  one on. An installed overlay is read from the copy the app installed and checked against its record's digest; a changed
  copy is left out.
- **A folder overlay** (`[overlays]` with `dir`, see [the configuration](configuration.md#overlays)) is read where it is
  for each session, and its MCP servers start without `allow_mcp`, which only holds one to a definition. Whatever can write
  that folder, an agent included, decides which servers the next session starts, and which hooks and env scripts it runs
  where `allow_hooks` says `true`.
- **An overlay's hooks stay off** until `allow_hooks` names the overlay's tree digest, or says `true` for a folder
  overlay, or the person allows them for one session when the host asks; unless allowed with `true`, a changed overlay is
  off again, and a run or a handed-out task does not start until it is allowed again. A `pre-tool` guard runs only when the agent asks permission for a call: with `approvals = "never"` the agent
  does not ask, so it does not run. A hook runs outside the agent's sandbox with the person's
  access, from a copy of the files the digest covered, in the session's folder and with the session's environment (every
  overlay's, stacked), and can add context, block a prompt, deny, ask about or allow a tool call, or refuse a session.
  An allow answers the question the person would have been asked, with the allow-once option only, and never for a path on
  the person's protected list (`[permissions] protected`), which still goes to them; a deny beats an ask and an ask beats
  an allow. A command is not read for the paths it touches, so allowing a command call can mean writes to protected paths. An overlay whose hooks fail closed is not used while they are off. The report lists each hook as
  `applied`, `not supported` or `off`; `crates/canoa-host/AGENTS.md`, "Overlay hooks", has what fires on which event.
- **An overlay's env scripts** (`env.<ext>` and `env_scripts`) are off by the same rule: they run only while
  `allow_hooks` names the overlay's tree digest or says `true` for a folder's (the allowance of its hooks covers both), once when a connection starts,
  never when the person is asked, and the overlay is otherwise applied. A script runs as its `interpreter` says (found on
  the host's `PATH`, never through a shell), from a copy of the files the digest covered, with the environment the overlays
  before it left, and is stopped at its `timeout` (60 seconds unless the overlay says; 0 for none). Its output, JSON
  objects on standard output, is applied unsubstituted over the layers before it; a script that fails, times out or prints
  anything else applies nothing, is reported with the end of its standard error, and the session still starts. The report
  lists each script as `applied`, `refused` or `off`.
- **A skill an overlay names from elsewhere** is delivered only from the copy the app fetched (`overlays/.skills/`), at
  its record's digest, the overlay's pin and any pin a top-level `[skill_pins]` table in {{ config_file }} gives its name
  (`review = "sha256:…"`). It never takes a name another overlay's skill holds; one kept out, one not fetched and one
  from plain `http` or a private network address are reported.
- **The client is told what applied.** The answer to `initialize` and to each session request carries, under
  `_meta["dev.boriken.canoa/profile"]`, the profile's name, the harness, a one-line summary and each part with its layer,
  `applied`, `not supported`, `off` or `refused`, and why: names only, never a value.
- The host reads no project's `{{ home_dir }}/{{ config_file }}`: the directory is the client's to name.

## Worktrees

An agent or tool entry with `working_roots` makes a git worktree for a session when a client asks, so two sessions on
one repository each work on a branch of their own. `worktrees = false` on the entry turns it off; an entry with no
working root, and a provider, makes none.

```toml
[host.agents.claude]
harness = "claude"
working_roots = ["/home/me/src"]   # a repository at /home/me/src/proj gets its worktrees in /home/me/src/proj.worktrees/
worktrees = true                   # the default
```

- **The client names a directory and a branch, never where the worktree goes.** The directory must be under a working
  root as written, and again once every link in it is resolved, against the roots resolved too; so must the repository's
  main worktree, and the directory beside it that worktrees go in. A `.worktrees` directory that is a link, a branch
  other than `canoa/` and lower-case words joined by single hyphens, and a share or device path are refused before git
  runs, and so is a `.git` file or `commondir` naming a share. A worktree is made on a new branch from the directory's
  current commit, then checked again where it landed. A repository holds at most 32 worktrees beside it from the host unless `[host.worktrees] max_per_repository` says another number, and a git command may run 120 seconds unless `git_seconds` says otherwise.
- **A repository that is itself a working root has nowhere beside it** inside the roots: name the directory holding it.
- **Refused before git reads more than its settings**: a repository whose own settings (`.git/config`, a worktree's
  `config.worktree`) name a filter, an include or an attributes file, which would run a program or read files the host
  does not check; one whose git directory is not its work tree's own `.git`, as a submodule's or a
  `--separate-git-dir`'s is, or is outside the roots; and one that borrows objects from another (alternates).
- **Git runs from an argument list**, never a shell, with `--` before every path, its hooks and fsmonitor off, no
  repository looked for above the roots (`GIT_CEILING_DIRECTORIES`), none of the host's `GIT_` variables, and two minutes
  at most per command. A repository's hooks do not run for the host: a post-checkout hook such as Git LFS's does not
  either. Filters in your own global settings, such as Git LFS's, do.
- **Only a worktree the host would have made is read or removed**: a linked worktree at its own top level, where the
  branch its directory is named for goes; found there even when its HEAD was detached or moved to another branch.
- **Nothing in no commit goes unasked.** `status` counts what `git status` lists, files git ignores and repositories
  inside included, and a digest of that list. Removing a worktree that holds any of it takes the client's `discard`, which
  the host checks itself since git removes ignored files without being forced. A HEAD detached at commits no branch
  holds is never removed. The branch is deleted only when no other branch, tag or remote has a commit of it, and only at
  the commit counted: one that moved meanwhile stays.
- **Before the agent starts.** The requests come first on a connection, before `initialize`, and no agent starts for a
  connection that sends only these; once the agent runs, one is refused. So a worktree is removed with no agent of that
  connection working in it. An agent of another connection, or a process one left behind, may still be.

The requests, each answered by the host, never the agent:

| Method | Params | Result |
| --- | --- | --- |
| `_canoa/worktree/new` | `cwd`, `branch` | `path` (under the root as written), `branch`, `repo` |
| `_canoa/worktree/status` | `path` | `{"exists": false}`, or `exists`, `branch` (null when detached), `detached`, `changed`, `commits` (reached by HEAD or the branch alone), `listing` (SHA-256 of what `changed` counts) |
| `_canoa/worktree/remove` | `path`, `discard` (default false) | `removed`, `branch`, `branchKept`, `commits` |
| `_canoa/worktree/diff` | `path`, `base` (a commit's hex id, default HEAD) | `{"exists": false}`, or `head`, `branch`, `base`, `added`, `removed`, and `files` (each `path`, `status`, `added`, `removed`, `binary`, `patch`, `cut`, `print`), `more`: what the folder holds against `base`, read only |

A link swapped in, between the host's check and git's work, by someone who can already write inside a root, is not
guarded against.

Finishing the work, `worktree/commit`, `worktree/push` and `worktree/pull_request`, is not asked of an agent's entry: it is the
person's, over the host's control link (the app's Changes pane). The host runs the person's own `git` in the folder, with the
repository's hooks, to commit the files they chose and to push the branch, then `gh pr create` or, where there is no `gh`,
names the forge's web page that starts a pull request. Git's and `gh`'s own words come back when one refuses (no upstream, a
rejected push, a failed sign-in). See the control methods in `crates/canoa-host/src/control/AGENTS.md`.

## Warm agents

A new session of Claude Code or Codex used to wait for its program to start and to say hello before it could open. The host
now keeps one process of each kind started and initialised ahead of the session that will use it, so a new session takes the
process that is already running, and another is started behind it. A warm process holds no session and no
conversation, and it is started with what fixes a process when it starts (the program, its arguments, the account's home and
variables, and for Claude Code the folder, model, plugins and MCP servers), so a session that asks for something else starts its
own as before. When the host starts serving it starts the first process of each entry that has no profiles, in the entry's first
`working_roots` folder, or in your home folder when it names none (an entry that runs in an environment and names no root is left
to its first session). A process is taken only by a session that opens in that folder (Codex's, in any folder) on the program's own login, the
automatic `local` account, so a session that opens elsewhere, or on another account, starts its process as before. For Claude
Code a chat also has to ask for the cache lifetime the process was started with, the agent's default: the app asks for a long one
unless the entry names `cache_lifetime`, so an entry that wants its first Claude Code chat on a warm process sets
`cache_lifetime = "default"`.

```toml
[host.warm]
ahead = 1      # processes waiting for the next session; 0 keeps none
idle = 300     # seconds a process may wait before it is stopped
memory_floor = 1024  # MiB of available memory under which they are stopped; 0 never stops them for memory
memory_check = 15    # seconds between two reads of the available memory
```

- **A process is stopped** after `idle` seconds of waiting, when it exits on its own, when the host stops, and while the
  computer is short of memory: when the physical memory available falls under `memory_floor` MiB (Windows' and Linux's own figure of
  it, and macOS's free and inactive pages), the host stops the processes it keeps ahead and starts none, and starts them again
  once the available memory is a quarter above the floor. A session already running is never touched, and a session that opens
  meanwhile starts its own process. The host reads the figure every `memory_check` seconds, and only while it keeps processes
  ahead; `memory_floor = 0` never reads it and never stops one for memory, and `ahead = 0` keeps none.
- **Where it runs.** On this computer, a process started for one entry is also taken by another entry that would start the same
  program the same way. A session that runs in an [environment](#environments) is served by processes started through that
  environment's spawner only, kept apart from this computer's and from every other environment's.
- **An entry's own `settings`** may name `warm_ahead`, `warm_idle_ms` and `warm_scope`, the provider's own keys, which win over
  `[host.warm]` for that entry. Only `claude` and `codex` (and a provider that declares those keys) keep warm processes.

## Sessions across a restart

The sessions you start in the app on the host's own sources (the built-in agents and the `[agents.NAME]` commands) are served as
an entry with `shared = true` is: the host keeps each conversation's log in its home (`shared_sessions/`), so when the host
restarts (the app restarts it after a change that needs it, its supervisor starts it again, or `host/restart` ends it) the app
attaches again, the host starts a new agent for each conversation and replays what it kept, and the conversation goes on. Only the turn that was running
is lost: the agent's process is not kept across a restart, and a question the agent was waiting on goes with it. The conversation
says so, and you send the request again.

```toml
[host.sessions]
keep = true          # false serves a source's sessions as before: the agent ends with the connection and nothing is kept
idle_seconds = 86400 # how long a conversation nobody is attached to is kept; 0 never ends it
log_entries = 100000 # updates a log keeps for replay, the oldest going first; unset takes the hub's default
log_bytes = 67108864 # serialized bytes a log keeps for replay; unset takes the hub's default
```

- **Closing a conversation in the app ends it on the host**, and its log is removed; a conversation you close can still be opened
  again from Earlier conversations through the agent's own record. A conversation you did not close is kept for `idle_seconds`
  with nobody attached, then ended by the host.
- **A source that runs in an environment** is served as before: a shared session's agent runs on this computer.
- **What is replayed** is the log, so a log trimmed by `log_entries` or `log_bytes` shows only what it still holds.
- Each source keeps at most `max_peers` conversations at once (64 when the entry does not say), as a shared entry does.

## Accounts

A harness entry (`harness = "claude"`, `"codex"`, or an outside provider's id) can offer several logins of the same
harness, so that one session runs on a work subscription and another on a personal one, or on an API key with an
endpoint of its own. The provider knows how its harness takes each kind of login (the variables, the files, the sign-in
command); the host keeps who the accounts are, their credentials, who holds one, and what a renewal does.

Each kind of account says the standards it provides (a Claude subscription provides `claude-code`, an Anthropic API key
`anthropic-api`, a Codex login `codex`, an OpenAI key `openai-api`) and each harness the standards it accepts. An account
can run a session on any agent that accepts one of them, whichever provider made it: an Anthropic key can run Pi, and a
local model served through the host can run Claude Code, Codex or Pi. An agent never lists an account it cannot use, and
naming one is refused with what each side says.

```toml
[host]
shell = "git-bash"              # the shell a terminal starts and every agent is told to use: an id `shell/list` gives (git-bash, wsl, msys2, bash, zsh, pwsh, powershell, canoa-git-bash, canoa-pwsh) or a program; absent, your own ($SHELL, else pwsh or powershell on Windows)

# One agent's own shell, in place of [host] shell. Each harness is told as its documentation allows; the host's log says when one cannot be.
# [host.agents.Claude]
# harness = "claude"
# shell = "canoa-git-bash"

# What a program store's install is held to, as gitignore-style lists (see the host's AGENTS.md); absent, the recommended lists apply.
[host.store]
protected = ["~/.ssh", "~/.gnupg", "~/.config/autostart"]   # places a declared change may not be at, under or hold
credential_variables = ["*TOKEN", "*_API_KEY"]               # variables an install is never given
# What the Store keeps so that opening it asks nobody, each in seconds (0 asks every time). The newest versions are kept on disk and a stale one is answered at once and asked again in the background.
# index_ttl = 300       # the catalog index
# latest_ttl = 3600     # a publisher's newest version of a program, and whether an installed overlay's source holds a newer commit
# models_ttl = 300      # a Store type's list of models (an install, update or removal empties it)
# catalog_ttl = 300     # the entries of a skills or MCP servers catalog
# connect_timeout = 10 # a lookup (a release list, a checksum file) waits this long to connect to a publisher; a download waits 60
# lookup_timeout = 15   # and this long for the answer
# refresh_every = 300   # while a client is connected, how often what is past its time is asked again (every catalog above, in the background); 0 never
# verify_copies = false # true: read every file of an installed program against its install record at start and at each lookup; false: trust the copy, its launch file must exist

# The tools that search the knowledge an overlay ships (`canoa-kb`). They match words; name a backend to match what is meant
# (an embedder) and one to put the best passages first (a ranker). `[overlays.NAME] kb = "index"` serves that overlay's rules and
# context as a search instead of in the agent's context. The backends are the ones {{ name }} offers for the operations it asks of
# a model (`embed`, `rerank`, `complete`): an account's API such as `openai:work`, or a server of your own named below.
# Every passage of the knowledge goes to the embedder once (and again when it changes), and each query goes to both.
# [host.kb]
# provider_seconds = 15   # how long a search or a read waits for a knowledge provider before leaving it out of the answer
[host.kb.embedder]
use = "local"                                     # a backend, or "default": what [assist.embed] chooses
model = "qwen3-embedding-0.6b-generic-cpu:1"      # the exact id; required
[host.kb.ranker]
use = "default"
model = "qwen2.5-1.5b-instruct-generic-cpu:4"     # the exact id; required

# A server of your own that speaks the OpenAI API, offered as a backend named `local`; its key is the one in the variable it names.
[sdk.local]
provider = "server"
address = "http://127.0.0.1:60570"
# key_env = "LOCAL_KEY"
capabilities = ["embed", "chat"]                  # what it does: embed, chat, rerank, speech_to_text, text_to_speech (audio only when named)

# Which backend serves an operation (complete, embed, rerank), then which follow it; with none named, the first that can.
# [assist.embed]
# use = "local"
# fallback = ["openai:work"]

# An agent you already pay for (Claude Code, Codex), offered as the backend `harness:claude` of `complete`, for when no API key is at
# hand. It runs on this computer under its own login, with no tool (a request for one is refused) and none of your overlays, skills
# or servers, and each request is a new conversation. `source` is the agent's entry; the profile, account, model and effort are the
# ones it starts on.
# [assist_harness.claude]
# source = "Claude"
# profile = "terse"
# account = "work"
# model = "haiku"
# effort = "low"

# Starting an agent takes seconds, so the harness sessions are kept warm: one for each agent, account and profile, started when first
# asked for and ended after this long unasked, and never more than this many at once, all agents together.
# [assist_pool]
# idle_seconds = 120
# max_sessions = 2

# The person's mail as a source (`canoa-mail`): see "Mail as a source".
# [host.services.mail.accounts.work]
# backend = "ews"
# server = "https://mail.example.com/EWS/Exchange.asmx"
# user = "EXAMPLE\\ana"
# id = "..."                             # the app writes it: the password is in the account store

[host.agents.claude]
harness = "claude"
accounts = ["work", "personal"] # a session runs on the first unless its client names another

[host.accounts.work]            # written by `{{ program }} accounts add`; holds no credential
kind = "claude-login"
id = "0b7d3c1e-5a52-4f0e-9d0f-6c1f5d5b8e21"

[host.pools.logins]             # accounts that provide one credential standard, chosen as one
standard = "claude-code"
accounts = ["local", "work"]
```

A session runs on one account, with a model that account lists, or on a pool: a named set of accounts that provide the same standard (the kind of credential: a Claude Code login, an Anthropic API key, an OpenAI API key, whatever the providers name). The Accounts section makes, edits and removes pools: pick the standard and it offers every account that provides it. {{ name }} also makes an `any-<standard>` pool for each standard an account provides, holding all of them, which follows the accounts as they are added and removed and is written nowhere. It is listed (Settings, the pickers) only while two or more accounts hold it, since a pool of one cannot rotate; a session or {{ config_file }} that names it still gets it. An entry offers a pool by naming it among its `accounts`. A pool takes each new session on the next of its accounts that lists the model and has usage left, in turn; a session keeps its account while its prompt cache is warm, moves to the next account when the cache has lapsed or when its account has run out (the conversation goes with it, and the chat says which account and why), and a turn that no account of the pool can take is refused with the time the soonest allowance refills. A session on one account is never moved: when that account runs out, the chat offers the move.

An unshared connection gives its account back after the harness closes and the credential watcher records its final changes. Once the host knows a link is closing, a reconnect waits for that account to be released before choosing from the pool. A shared session keeps its account while it runs, even when its client disconnects.

```sh
{{ program }} accounts providers                                         # the account providers: each agent's own and each maker (a proxy, a gateway, a model service), with its own ways to sign in
{{ program }} accounts add work --provider claude_accounts --method subscription   # signs in; asks for the code the page shows, with no echo
{{ program }} accounts list                                              # name, provider, kind, state; never a credential. {{ config_file }}'s accounts, then `local` of each harness that has a login of its own on this computer (a login the program keeps, or a key in the environment that signs it in, shown as `environment key (VARIABLE)`; the program's own account provider says whether it is there, and when it cannot tell the account is listed with the reason; with neither a harness has none, and a session that would have run on it is told nobody is signed in)
{{ program }} accounts add key --provider anthropic_accounts --method api-key      # an Anthropic API key (asks for it with no echo); runs Claude Code and any program that takes the Anthropic API
{{ program }} accounts add openai --provider openai_accounts --method api-key        # an OpenAI API key (asks for it with no echo); runs Codex and any program that takes the OpenAI API
{{ program }} accounts add gemini --provider gemini_api_accounts --method api-key        # a Gemini API key (asks for it with no echo); runs Antigravity, Pi, OpenCode and any program that takes the Gemini API
{{ program }} accounts login work                                        # sign in again when a login was lost
{{ program }} accounts free work HOLD                                    # ends somebody's hold on the login; `list` shows who has it
{{ program }} accounts remove work                                       # forgets the stored credential and the account's directory
```

An account provider that no agent owns (a gateway, a proxy, a model service that an extension offers) can be built from settings of
the installation, such as the address of the service it signs in to. Declare them in {{ config_file }}, or in a layer an installation
or an extension contributes, and every call of that provider is made with them. A provider built only from settings is offered only
once they are declared, and one whose declared settings do not build it is not offered at all, rather than offered with its own
defaults. `{{ program }} accounts providers` lists a provider it does not offer with the reason, which the host's log has too. Do
not write a credential there.

```toml
[host.account_providers.team_gateway.settings]   # the id `{{ program }} accounts providers` prints
base_url = "https://llm.example"                 # the keys are the provider's own
```

- **A credential is never in {{ config_file }}.** A file that holds one under `[host.accounts]` is refused, naming the key and not
  quoting the value. It rests in the vault `[secrets] accounts` names: the operating system's credential store (Windows
  Credential Manager, macOS Keychain, Secret Service) when it answers, and a typed key is read from the terminal without
  echo, never from the command line. A host with no such store, a Linux service with no session bus for one, keeps the
  logins in a sealed file in its own folder, opened by a key beside it, with nothing to set: that is `"auto"`, the default. It
  keeps a copied file closed and nothing from anyone who can read the folder, so the host logs it as a `non-default:` setting
  with the reason, and `{{ program }} accounts list` prints the same note. `"file"` chooses the file outright; `"system"` insists on
  the operating system's store and fails where there is none. An account can name [a vault of its own](configuration.md#secrets).
- **Who may use a login at once.** Claude's and Codex's logins replace their refresh token each time they renew, so a second
  copy would be dead the moment the first renewed. Such a login is used by one connection at a time unless you say otherwise
  (`uses_at_once`). The vault keeps who uses it, by program, computer and session, so another program or computer that shares
  the vault counts too. A connection that finds no room is turned away saying who has it. `{{ program }} accounts list` shows who
  that is, and `{{ program }} accounts free NAME HOLD` (or "Login and vault" in the account's menu in the app) ends a hold; one left by a
  program that was killed ends by itself within a minute and a half. A session of theirs that still runs takes the login
  again within half a minute, unless somebody else has it by then. Sessions on an API key share it. A vault that cannot keep
  holds (`guacara-bitwarden`) leaves this to a lock in the host's folder, which other computers do not see.
- **What the harness renews is kept.** While a session runs the harness may refresh its login in its files. The host writes the
  newer one to the vault, over exactly the state it knew; when somebody else renewed first, theirs is taken. Every host with
  sessions on the account hears of it and hands the new login on. When the harness lost the login (a refused refresh blanks or
  deletes its file) the account is marked as needing a sign-in without replacing the last login kept.
- **Sessions on copies (`session_copies = true`, off by default).** For a Claude login or token and Codex's ChatGPT login the
  provider can make a copy that works until its access token ends and cannot renew. Each session then gets such a copy, any
  number may run at once, and the host alone renews the login, ahead of its end, and hands the new copy on. When a renewal does
  not come the session says why, in {{ name }}'s words. **This was measured on a stand-in server only, not on a real login**, so
  leave it off for an account you cannot easily sign in to again.
- **The harness gets only the account.** Every credential variable the provider knows is removed from what it starts, the
  account's is set, and a login kind's files are written into a directory of the account's own under the host's directory,
  taken away when the last session on it ends. A credential variable in the host's own environment is logged as replaced.
- A client chooses the account in `initialize`'s `_meta["dev.boriken.canoa/account"]`; the answer's `_meta` names the
  account and its kind.
- The app adds, signs in to and removes accounts over the host's control channel, on the desktop and in a browser alike: a
  sign-in that asks for a typed secret (Claude's code, an API key) puts a form to the app, and the answer comes back sealed to the
  key that asked, so the host opens it and nothing else sees it. The same holds for a paired key whose host grants `accounts`.
  The app also sets which accounts an agent entry offers (`accounts/offer`), which writes {{ config_file }}. The next session on
  the entry has them, with nothing started again, and a session already open keeps the accounts it began with; the same goes for a
  change you write in {{ config_file }} yourself and for the pools. Only an entry the host does not serve yet needs a start: the answer
  says so, and the app asks for one (`host/restart`, which a host run with `--supervised` answers by ending so that its supervisor
  starts it).

### A local model as an account

An account of kind `foundry-local` runs a session on a model Foundry Local serves on this computer, whichever of Claude Code,
Codex or Pi the entry runs. It holds no credential: the model's id (`model`, as `foundry model list` shows it), and optionally
the service's address (`endpoint`; the running service's own is read from `~/.foundry/daemon.json`), are the account.

```sh
{{ program }} accounts add local --provider foundry_accounts --method foundry-local --input model=qwen3-14b-generic-gpu:2
```

- **Loading a model is the person's.** Load it first, from the Store's Foundry models page (Foundry Local itself is in the
  Store's Foundry Local type) or with `foundry model load qwen3-14b-generic-gpu:2`, and unload it when done, since it holds gigabytes other work
  needs. The gateway never loads or unloads one; a session on a model that is not loaded is refused with that said.
- **A gateway per session.** When a session starts on the account the host listens on loopback (a port of the system's choosing)
  and hands the harness an address and a bearer minted for that session, through the harness's own account kind: a gateway
  token for Claude Code (`anthropic-auth-token`), an API key and `openai_base_url` for Codex (`codex-api-key`, with a
  `config.toml` in its folder that turns off its web search and its multi-agent and goal tools), and an `OPENAI_API_KEY` with a
  `models.json` in its folder for Pi (`pi-api-key`). The bearer ends with the session, the gateway with its last session, and
  a request is answered only when it shows the bearer, names this socket in `Host` and carries no `Origin` (and, on Linux, comes from a process of this user).
- **`answer_seconds`** is how long one answer may take (1800, 30 minutes, with the `service` engine); a large prompt on a slow model may need
  longer, and there is no ceiling.
- **The three APIs.** The gateway answers `/v1/messages` (Anthropic: Claude Code), `/v1/responses` (OpenAI Responses: Codex and
  Pi) and `/v1/chat/completions`, each translated to one chat completion, with `/v1/models` and `/v1/messages/count_tokens`.
  Any model name a client sends is served by the account's model. The model is called once, whole, and a stream is replayed from
  its answer, with a ping or comment while it works: the service's own streaming delivers no tokens in 0.14.0.
- **What the model cannot do is said, not faked.** Tools offered to a model that cannot call them, an image to one that cannot
  read it, `previous_response_id` and a tool the gateway cannot run (web search, deferred tools) are refused or dropped with the
  reason, in the API's own error shape and in an `x-canoa-dropped` header. The service's model list overstates tool calling
  (only `qwen3-14b-generic-gpu:2` returned structured calls when measured), so the account offers tools and the service's own
  refusal is passed on as it said it.
- **`engine`** is `service` (the default: the model lives in the Foundry Local service) or `sdk` (the model lives in a process
  of the host's own, through Foundry Local's Rust SDK, which needs a build with the `foundry` feature and `library`, a copy of its
  native library made outside the installed package: Windows does not let a program outside the package load one from it).
- **The `sdk` engine runs in its own process.** The gateway starts `{{ program }} helper canoa-foundry` (the program the host starts its
  other commands with) through the host's spawner for the account, which opens the SDK, loads the model and answers over its standard input and output. The native library
  crashes on some models and prompts (a segmentation fault on a prompt of about two thousand tokens was measured on
  `gpt-oss-20b-generic-gpu:1`), and a crash there ends only that process: the request under way fails with how it ended, and the
  next request starts the process again, which loads the model again (seconds to a minute). A process that has not stopped its
  work 30 seconds after a request was cancelled is ended. The model is unloaded when the account's last session ends.
- **The model's folder.** The SDK keeps the models registered with it in a catalog file inside the models folder it is given, so
  the `sdk` engine is given a models folder of the host's own, `foundry-models/` in its home, and links the model into it from
  Foundry Local's cache (hard links, the weights never copied): Foundry Local's own folder and its catalog file are not
  written. On a drive that cannot link the weights (the host's home and Foundry Local's cache on different drives) the engine
  falls back to Foundry Local's folder, changes its catalog file while the model runs, restores it when the engine ends, and the
  host's log says so.
- **Tool calls on a model whose package has no tool-call markers.** Foundry Local refuses a request that carries tools to a
  model whose package publishes no opening and closing tool markers (`qwen3.5-9b-generic-gpu:4` is one), although the model
  writes `<tool_call>` and `</tool_call>`. With the `sdk` engine the model is registered as a copy of the host's own that carries
  those markers (the `qwen3.5` family; no other model is changed), so it takes tools; the `service` engine cannot do this.
- **A client that goes away stops the model's work.** The gateway watches each request's connection: when the client hangs up
  (Claude Code killed, a timeout) the engine's call is ended, so the model is free for the next request. With the `service`
  engine that closes the connection to the service, and with the `sdk` engine it cancels the native request. Through a proxy
  the host's network puts between the host and the service, the call is abandoned but the service cannot be told.
- **A tool call cut by the token limit is a stop for length.** When the answer runs out of tokens while the model writes a tool
  call, Foundry Local answers HTTP 500 (`ThrowInvalidToolCallWithoutRecovery ... Tool-call output was interrupted`). The gateway
  answers it as the API's own stop for length (`max_tokens` in Anthropic's, `length` in chat completions, `incomplete` in
  Responses) with the call dropped and a line saying so, which the agent knows how to meet; it is no longer an error.
- **A model's window.** The window is how many tokens a prompt and its answer may take together: a model's own
  `genai_config.json` says what it was built for (`model.context_length`, the most it can be set to) and what a session over
  it allows as cached (`search.max_length`). The Store's page of a Foundry model shows both and offers a setting, kept in
  {{ config_file }}:

  ```toml
  [foundry.models."qwen3-1.7b-generic-gpu:2"]
  window = 16384
  ```

  A number above the model's context length is lowered to it, and the page says so. Foundry Local's cache is never edited
  (a re-download would undo that): with `engine = "sdk"` the host makes a folder of its own for the model under
  `foundry-windows/` in its home, with a hard link to each of the cached model's files and its own `genai_config.json` whose
  `search.max_length` is the window, and registers it in the SDK's local catalog (the one in `foundry-models/`). The weights are linked, never copied: on a
  drive that cannot link them ({{ name }}'s home and Foundry Local's cache on different drives) the account's gateway is refused
  with that said, since copying gigabytes silently is not a choice to make for the person. The setting is read when a gateway
  starts. **The `service` engine ignores it**: the Foundry Local service loads the models of its own cache and has no call to
  load another folder (its routes as measured on 0.14.0 include `/catalogs/local/v1/`, which listed no model, and none that registers one), so
  the host logs that the window was not used. The NPU builds are compiled for 4096 tokens and cannot be raised.

## Environments

An environment is where an agent works, which need not be the computer the host runs on: a machine reached over a link, a container, a virtual machine. Each kind of environment is a provider of the `environment` kind that a library adds, so the host names none; the host's own computer is the environment `here`, which every host has and which needs no entry. An environment says what it is and what it can do as a list of capability names (`exec`, `terminal`, `fs.read`, `fs.write`, `fs.list`, and any name of its own, such as `snapshot` or `ui`), each with its facts; the host does nothing the environment does not offer, and a refusal names the capability. What an agent may do in an environment is what the environment grants, and the session's permission mode asks about the rest as it does anywhere.

A {{ name }} build carries two kinds of environment, offered by Bohío's providers: `kind = "bohio"` (a machine reached through a Bohío node: `endpoint`, the node's id as `server`, and the `identity` file that holds this host's key, which the node's operator approves), `kind = "ssh"` (a machine over the secure shell: `host`, `port`, `user`, `identity` or the agent, and the `host_key` to expect; programs, SFTP files and terminals). A host or user that starts with `-` is refused when the environment is made.

```toml
[host.environments.build-box]          # made by the provider `kind` names; the other keys are its settings
kind = "some_environment"             # an id a library offers
exec_seconds = 3600                   # how long the exec tool waits for a program (0: for ever)
output_bytes = 1048576                # output an agent's terminal/create keeps unless it names a limit (0: all)
scrollback_bytes = 4194304            # output the tools keep of an interactive terminal (0: all)
max_tool_sessions = 256               # sessions of a connection given its tool server (0: any)
hook_seconds = 30                     # when an agent's own tools are turned here: how long its hook waits for the host, and a prompt for the hook (0: as long as the agent lets a hook wait)
hook_handlers = 16                    # requests of that hook's channel handled at once (0: any)
hook_read_ms = 1000                   # how long a connection to that channel has to send its request (0: as long as it takes)
prepared_seconds = 600                # how long a rewritten command may wait to run, time for you to answer the agent's question (0: the session)
max_prepared = 256                    # rewritten commands that may wait at once; the oldest goes first (0: any)
library = "/path/to/library.so"       # or `source`, as a harness entry names its provider; none for a bundled one

[host.agents.worker]
program = "worker-agent"
environment = "build-box"             # this entry's agent runs there; `here` (the default) runs it on this computer
```

The control channel lists them for a client (`environments/list`: whether each answers, is waiting for its operator to approve this host (and then the id it knows this host by, what to allow and the command to run there) or is down, what it offers and which agents run in it), lists the kinds a library offers with the form of each one's settings (`environments/offers`), and writes or removes a table (`environments/set`, `environments/remove`, which the host reads when it starts). The app's Hosts section shows them in a group of their own beside the hosts, adds one from that form, shows the command an environment that waits needs run on the other end, and opens a shell in one that offers a terminal.

A session uses an environment three ways, which can be combined, and a client asks for them in `initialize`'s `_meta["dev.boriken.canoa/environments"]`: `{"run": NAME, "serve": NAME, "tools": [NAME, ...]}`, each part optional. A name this host does not have turns the connection away.

- **The agent runs in it** (`run`, or the entry's `environment`). The agent's program is started through the environment's spawner, so its own tools, files and shell are the environment's: where the agent thinks it is. A program entry's session identity reaches it in its environment; an entry with a profile cannot run elsewhere, since a profile writes its skills and settings on this computer, and the host says so.
- **Its standard tools are served from it** (`serve`). The agent runs where it does and the host, as the ACP client, answers its `fs/read_text_file`, `fs/write_text_file` and `terminal/*` calls from the environment, advertising in `clientCapabilities` only what the environment offers. A call for a capability it lacks is refused with the capability's name.
- **It is offered as tools** (`tools`). Each environment is one MCP server, `env_<name>`, with a tool for each capability it offers (`exec`, `terminal_open`, `terminal_send`, `terminal_read`, `terminal_close`, `fs_read`, `fs_write`, `edit`, `apply_patch`, `fs_list`, and `call_<name>` for a capability of its own), so one agent reaches several environments at once. `edit` replaces text in a file as bytes, so a file that is not UTF-8 keeps every byte it does not change; `apply_patch` takes a patch from `*** Begin Patch` to `*** End Patch` (`*** Add File:`, `*** Update File:`, `@@` hunks) and writes nothing unless every hunk is found. `edit` refuses a change that would make the file larger than `[host] max_message_bytes` before it makes it. The file tools, and the working folder of `exec` and `terminal_open`, refuse a place your protected list (`[permissions] protected`, the list Settings edits) names, unless the session is in Bypass. A path is judged by the environment's own path rules (a Windows environment's paths as Windows reads them, wherever the host runs): a path that cannot be judged is refused (empty, starting with `~`, holding `..`; on Windows a stream such as `::$DATA`, a short 8.3 name, a name of only dots and spaces; trailing dots and spaces are dropped as Windows drops them), and so is a relative path when your list has lines anchored at a root or a home. A `~/` line applies where the environment shares this computer's files (`here`), whose links are followed, or where it names its home (the `home` fact of its `fs.read`); elsewhere it protects nothing. A program's own name and arguments, and a shell's text, are not read for paths.

The first prompt of each session also tells the agent which environments it has, how each is attached, what each offers and what it lacks ("no interactive shell here", "read-only files here"), so it does not try what is not possible. A terminal in the app's panel opens in an environment with `terminal/open`'s `environment`.

Which agents ask their client for files and commands, so that serving them changes anything, was read from each translator's source and its recorded sessions:

| Agent | Its file and shell tools | Through the client's `fs/*` and `terminal/*` | Use |
| --- | --- | --- | --- |
| Claude Code | run inside the program (recorded sessions: `Read`, `Edit`, `Write`, `Bash`, `Grep`, `Task*`); the host answers only its permission questions | no | run it in the environment, or offer the environment as tools |
| Codex | run inside the program (its `commandExecution` and file-change items) | no | the same |
| Pi | run inside the program (`edit`, `write`, `bash` tool executions) | no | the same |
| OpenCode, Grok, Antigravity | their own ACP agents; whether they ask the client when it offers `fs` and `terminal` was not measured, since that needs the real program and a login | not measured | run in the environment, or offer it as tools |

When a client asks for the tools of an agent that does its own work to be served from an environment that is not this computer, the host turns that work there where the agent's description says how, and refuses the connection where it does not (its tools would act on this computer), naming `run` and `tools`:

- **Claude Code.** Each session request carries a plugin, `coqui-acp-environment`, with a `PreToolUse` hook on every tool (matcher `*`) and a `SessionStart` hook, both running `{{ program }} hook-forward`. A `Bash` command is rewritten to run in the environment: `"{{ program }}" hook-forward --channel "FILE" env-exec ID; exit; <your command>`, the command as written after an `exit` that ends the shell first (with the forwarder's status), so your deny and ask rules that name its first word still find it. `Monitor` takes the same rewrite as `Bash`. A `PowerShell` command becomes `try { & "{{ program }}" ... env-exec ID } finally { exit ... }; $null = { <your command> }`: PowerShell reads the whole script first, so the command is the body of a script block that is never run, and one naming `trap` or `#requires` (which PowerShell acts on before the first statement) is refused. The hook decides nothing: Claude Code's own mode and your allow, ask and deny rules judge the rewritten command, which with no rule for it means it asks (and `dontAsk` refuses it). Measured on Claude Code 2.1.326, a deny rule such as `Bash(rm:*)` still refuses the rewritten command in every mode (Claude Code judges each command of the line, and yours is one), an ask rule still asks, and the prompt shows the forwarder's command line before yours. A narrow allow rule (`Bash(npm test:*)`) needs two more beside it to keep running the command unasked, because the forwarder and the `exit` are commands of the line too: `Bash("{{ program }}" hook-forward:*)` (the program as written in the prompt) and `Bash(exit:*)`; a whole-tool allow (`Bash`) needs nothing. "Don't ask again" saves what Claude Code suggests for the whole line, not these. The file tools (`Read`, `Write`, `Edit`, `MultiEdit`, `NotebookEdit`, `Grep`, `Glob`, `LS`) are refused with the way to do the same there: the `env_<name>` tools, which the session is given, or the shell. The tools that act on nothing of this computer's pass as they are (tasks and subagents, whose own tools go through the same hook, `TodoWrite`, questions to you, plan mode, `WebFetch`, `WebSearch`, a background command's output, and every tool of an MCP server the session was given); every other tool (`LSP`, `EnterWorktree`, `Skill`, one Claude Code adds later) is refused: a skill's `!` commands run before the skill reaches the agent, on this computer, and no hook sees them (setting `disableSkillShellExecution` stops them, which is yours to set). A command starts in the environment's own working folder, and its output comes back byte for byte with its exit status. **Your own rules reach the environment's tools.** Claude Code applies a rule to the tool it names, so `Read(./.env)` or `Bash(rm:*)` never matched the `env_<name>` tools. The host reads your `deny` and `ask` lists (the machine's managed settings, `settings.json` of Claude Code's own folder as the program names it, and the project's `.claude/settings.json` and `settings.local.json`) and judges each call to those tools by them, before Claude Code's own mode and rules, in every mode, bypass included: `Read` rules for `fs_read` and `fs_list`, `Edit`, `Write`, `MultiEdit` and `NotebookEdit` rules for `fs_write`, `edit` and `apply_patch` (each file of a patch), and `Bash` and `PowerShell` rules for `exec` (a shell given a script is read as its script, and each command of a line is judged) and `terminal_send`. A deny refuses the call and names why; an ask makes Claude Code ask you, whatever its mode. Paths are judged by the environment's own path rules; a path rule that is not anchored (`./.env`, `/src/**`) names a place anywhere, since the environment's folders are not this computer's, and a relative path that an anchored rule cannot be judged by is refused with the way to give the full path. Rules that name a tool of another kind (`WebFetch`, an MCP server) stay Claude Code's own. **Leaving plan mode.** A session the agent put in plan mode stays there until you leave it, or until you allow the agent's own request to (its `ExitPlanMode` question): the mode the agent says after your answer is then taken, once, and never above Auto.
- **Codex.** Each session is started with one `PreToolUse` hook given as a flag, running `{{ program }} hook-forward` with the session's folder named by a variable (`COQUI_ACP_HOOK_DIR`), so the hook is the same for every session. `exec_command` reaches it as `Bash` and is rewritten as Claude Code's is, answered `allow` with the new command: Codex needs the decision to take a changed command, and the `allow` does not grant, so `untrusted` still asks (showing the rewritten command) while `on-request` and `never` run it. `apply_patch` is refused with the way to the environment's `apply_patch` tool, as Claude Code's file tools are; the tools of an MCP server pass, and every other tool is refused. Codex runs a hook only once its user-level `config.toml` holds a line with the hook's hash, so the host asks Codex for that hash and **writes that one line, `[hooks.state.'KEY'] trusted_hash = "..."`, into the `config.toml` of the `CODEX_HOME` the session runs with**, which is yours when you have not set another: every other byte of the file stays, the file is replaced in one rename, and a file the edit cannot read with certainty is left as it is and the session is refused. The session is also refused when Codex does not list the hook as trusted afterwards. Codex lets a call go on when its hook fails, so the hook's command turns every failure into `exit 2` with a reason. Codex versions 0.166.0 and later; tools Codex gives no hook (`view_image`, its planning and sub-agent tools) run on this computer, and the run of Codex in a sandbox that blocks loopback was not measured.
- **Pi.** Each session request names a folder (`_meta.pi.folder`) whose `extension.ts` Pi loads with `-e`, after its permission gate, which its provider takes only when its `allow_client_plugins` setting is on (the host turns it on for such a session). The extension puts every tool call to `{{ program }} hook-forward`, once the gate has allowed it: a `bash` command is rewritten in place, as Claude Code's is, to run in the environment; `read`, `write`, `edit`, `grep`, `find` and `ls` are blocked with the way to do the same there (the shell, or the environment's tools), and the extension never runs a file tool itself; every other tool is blocked. Any failure of the forwarder, a silence past its time limit or an answer the extension does not know blocks the call, and Pi exits at start-up when the host cannot be told the extension loaded. Pi reports no permission mode, so the host judges each call as in its default mode. `PI_CODING_AGENT_DIR` and the person's own Pi folder are left as they are. Written against Pi's extension API (`tool_call` handlers that return `{block, reason}` or change `event.input`, as the permission gate does); not run against a real Pi, and on Windows the forwarder is started through `cmd.exe`, which was not measured.
- An agent that runs in the environment its tools are served from already acts there, and is left as it is; one that runs in another environment cannot have its tools served from a third.

Everything that goes wrong refuses the call, and nothing runs on this computer: a hook that cannot start, times out or fails (it is written `"onFailure": "block"`, which Claude Code 2.1.295 and later honour, and its command ends `|| exit 2`; measured on 2.1.326, `|| exit 2` alone refuses a failure but lets a timeout through, and the host does not start a session of an agent whose `initialize` reports an older version), a forwarder that cannot read its channel or has no answer within the environment's `hook_seconds` (one budget for all of it, judged on what the environment said of itself when the session began, so a slow environment does not stretch it), a call larger than `[host] max_message_bytes`, an answer the host did not sign, an `env-exec` naming no command the session's hook rewrote (each runs once, within `prepared_seconds`, and at most `max_prepared` wait), a session in plan mode, an environment that cannot run programs. A session's prompts wait until its `SessionStart` hook reports that the session started with the hook in force, and are refused when it does not within `hook_seconds`, so a session whose hooks Claude Code does not run (`disableAllHooks`, a policy of managed hooks only, a plugin it did not load) never sends one. A session request whose `_meta` would keep the plugin out is refused, as is one for which the plugin cannot be written. The channel is a loopback port with a secret for each session request, in a file of a directory made for it; the secret never crosses the channel (a request names it by a public key and signs itself with it, and the host signs its answers), the channel handles `hook_handlers` requests at once and gives a connection `hook_read_ms` to send its request before its secret is checked.

## What a library reaches

A library the host loads is lent, for one call, what it may reach: programs, terminals and files of this computer or of an
[environment](#environments), and HTTP requests that leave by the route the call's scope selected. The host adds no limit on what
your account reaches in a place, and no list of addresses; a library is code you installed, and what it does with a path or an
address is its own. A request leaves by the same network the host's own requests do (its proxy and login, the system's certificate
verifier and client certificate), by the route of the call's scope:

| Scope | Route its requests leave by | Place a call that names none is made in |
| --- | --- | --- |
| `host` | the host's own | this computer (`here`) |
| `account:ID` | the one `route` the account names, else the host's | this computer |
| `session:ID` | the network the session's own requests use, else the host's | the environment the session runs in, else this computer |

A library is lent the reach of the scope of the call it answers: the session a permission request is about (an approver), the account a
gateway or an SDK opened with its key serves, and the host for everything else (catalog generators, content, model stores, secrets, speech,
notifiers, telemetry, settings, panel tabs, file viewers, profile items, history and configuration stores, instance controllers, usage
readers, mail backends, session services and connection layers).

A route that does not open is a refusal (`route: ...`) and the request is not sent: it never leaves by another way. A redirect is
followed only when the library asks, only for `GET`, `HEAD` and `OPTIONS`, and an `Authorization`, `Cookie` or
`Proxy-Authorization` header is dropped when it leads to another scheme, host or port. What a call handed out ends with the call:
a program it started and left running is ended with its tree.

```toml
[host.reach]
max_handles = 256               # open files, programs, terminals and requests one call holds at once (0: any number)
max_buffered_bytes = 67108864   # the most a whole-file read or a buffered reply may be asked to hold (0: any)
max_listing = 4096              # entries in one page of a folder's listing (0: any)
```

These three keep a crashed or runaway library from taking the host with it; none limits what a library may reach.

## Granting a key the Store and accounts

`[host.control] grants` names, per key, what that key may do. Two of the grants run programs as the user: **`store.programs` lets
the key download and run any program as the user** (it installs, updates and removes the programs of the host's Store and
runs a version probe of what it installs), and `accounts` lets it sign in to a provider, which runs that provider's program and
keeps a credential on the host. Write them only for a key whose holder you would give a shell. A host run for a portal gives both
to the person's own browser, because reaching that host needs the person's own sign-in.

## In the desktop app

{{ name }}'s desktop app carries the host as a library and runs it in its own process, on the host's own threads, so there is
no other program to install or start. Agents stay child processes of the host.

- It starts its host when it starts, whatever {{ config_file }} names and whether or not there is one yet, and again whenever its
  hosting dialog changes it. With nothing to host, the host is up and idle. If it ends on its own, the app starts it again after a pause that doubles from
  one second up to a minute, and back to one second after a run of thirty seconds. A {{ config_file }} the host refuses (status 2)
  is shown, and not retried until the person asks.
- `local_host = false` under `[desktop]` in {{ config_file }}, or starting the app with `--no-local-host`, leaves it off. Hosting
  says so; the keys can still be managed, and sessions on other hosts work as before.
- **One host on a home.** The app's host and a `{{ program }} serve` on the same `AGENTIC_PEER_HOME` never run together: the
  second says which is running (`{{ program }} (process 12) already hosts this home`, or `{{ executable }} ...`) and does not start. The app
  shows it in Hosting and tries again only when asked, so the two never take turns. A lock in the home decides, which a
  holder gives up however it ends.
- Closing the window leaves the host and its agents running. Quitting stops the host, which ends every agent it started.
  If the app dies, agents on Windows end with it; on Unix each sees its standard input close, and most then exit.
- A provider, a tool, and an agent with a profile need a process of the host's own. The app starts itself for those, with
  `--canoa-child` first, and that process runs the command and never reaches Flutter or a window.
- `{{ program }}` stays for servers and for use with no desktop: the same library with a command line in front. `{{ env_prefix }}_HOST`
  names a `{{ program }}` for the app to run as a child instead, which is for tests.

**Hosting**, in Local's overview in the app's Hosts section and in its tray menu, shows the host's state and its peer id, lists its entries with
their addresses, adds a stdio ACP agent by its command on a loopback port of its own, after `{{ program }} check` accepts the
change, and stops hosting one. It lists the keys that may connect, pairs a waiting one and removes one, and shows a PIN for
a program to pair with.

## Stopping the host

SIGTERM and SIGINT, which systemd, a container engine and Ctrl+C send, stop `{{ program }} serve` in order: every listener
and link is ended, then every agent with what it started, and the host's files are closed, within six seconds. The host then
ends by that signal. A second signal ends it and what it started at once, as does a stop that is still not over after eight
seconds. On Windows, Ctrl+C, Ctrl+Break, closing the console window, signing out and shutting down stop it the same way;
Windows ends a program about five seconds after its window is closed, whatever it is doing.

`{{ program }} serve --program` ends what it started, and then itself. A run that `{{ program }} run` started is a process of
its own: a signal to it cancels the run. A signal to `{{ program }} run`, `task` or `link` while they wait ends only the
command that waits: the run, or the host behind the link, goes on.

## Pairing

The host proves itself and its clients by the method of this host's identity, Noise or WebCrypto, kept with its trust store
in `{{ home_dir }}` in the user's home folder (`%USERPROFILE%\{{ home_dir }}` on Windows; `AGENTIC_PEER_HOME` names another). `{{ program }} serve --program --paired` reads the
same layout. A home keeps each method's identity in a file of its own:
a home paired before Noise keeps its WebCrypto identity and its paired keys, and `--method` names one when a home has
both. A key is of one method, and a client of the other is refused, which the host's log says. The home records the
method named last, or its first identity's, so the app's `serve` and `pair`, which name none, use it. **{{ name }}'s app proves
by WebCrypto today:** a home it reaches must prove by WebCrypto (`{{ program }} serve --method webcrypto` once) until the app
proves by Noise. A home with no identity gets a Noise one; to move a WebCrypto home, run `{{ program }} serve --method noise`
once and pair each browser again: its Noise key is a new key.

While a host runs on a home, `{{ program }} id --method X` and `{{ program }} pair --method X` refuse to change the home's method: the
host's next restart (it restarts on every `{{ config_file }}` change) would come up with the other identity and refuse every
client already paired. The refusal names the running host and ends with status 3; `--force` changes the method anyway and
logs it at `info`. Naming the method the home already has is never refused, and a home no host runs on changes freely.

A browser pairs by connecting once:

1. In the browser, give the entry's address (`ws://127.0.0.1:7801`), the host's peer id, which Hosting shows (and
   `{{ program }} id` prints), and the method it proves by, which `serve` prints: in {{ name }}'s Add connection dialog, or by
   adding the agent by hand in the extension's window.
2. The first connection is turned away, and the browser's key waits on the host.
3. Hosting lists it as waiting, as does `{{ program }} peers`. Compare its whole id with the one the browser shows ({{ name }}'s
   Add connection dialog, or the extension's permissions page), then pair it: **Pair…** and **Pair** in Hosting, or
   `{{ program }} accept <id>`.
4. Connect again. Removing the key in Hosting, or `{{ program }} revoke <id>`, ends its links within about a second.

A program with a native key, such as another `{{ program }}`, can pair by PIN instead: **Show a PIN** in Hosting, or
`{{ program }} pair`, shows six digits and an address, and `{{ program }} pair --join ADDRESS` with those digits pairs it.
One wrong try ends the PIN, and it pairs by the host's method. `{{ program }} pair` refuses a browser, so a page cannot spend
the PIN, unless `--origin` names it; a browser pairs with it by connecting once. The extension and {{ name }}'s web Add connection dialog pair by PIN with
`{{ program }} pair --method noise --origin ORIGIN`, the origin each of them shows. The desktop app's Add connection dialog pairs by PIN with the key of its own home (`identity-noise`) and a plain `{{ program }} pair --method noise` on the other machine, which sends no origin.

A key's first use is always the person's decision: nothing is accepted automatically, and the app pairs or removes a key
only from a dialog that shows its whole id.

**Your own devices.** A browser page is another way to open the app, so a key you pair as your own device (your browser, your
phone, another computer of yours) is served the control channel as the app on this computer is: every setting, every record and
every method, including the ones only you may call (the recorded sessions and where they are kept, telemetry, schedules, the
network). You say so when you pair: tick **This is my own device** in the **Pair** dialog or beside **Show a PIN** in Hosting,
or pass `--own` to `{{ program }} accept` or `{{ program }} pair`. Every other key (a program, another person's key, a key
that came to run tasks) keeps only the grants `{{ config_file }}` gives it under `[host.control]`. A key paired before this existed
is not marked for you: Hosting shows a switch on each paired key, and `{{ program }} own <id>` (`--off` to take it away) does the same, because a
paired key cannot be told apart from one you lent. `{{ program }} peers` marks your own devices, and removing a key removes
its mark, so the same key paired again is not yours until you say so. Only your own devices can mark a key. A host that serves the web app (`[host.web]` or `--web`) with no `[host.control]` address also listens for the control channel on a loopback
address of its own, so the page of a key marked as your own reaches it with no setting; every other key is turned away there unless
`[host.control] grants` names it. A host that serves a portal marks each key the portal introduces, since the person signed in to the portal
to bring it. A host that serves a portal marks keys
in each person's own home, so a person's own keys are served that person's host and never another's.
When a request is refused, the page says which grant the key lacks and how to give it, in the host's words.

## The web app

The host can serve {{ name }}'s web build itself, so a browser on this machine opens the chat with no other web server:

```sh
{{ program }} serve --web app/build/web     # a directory, or [host.web] dir in {{ config_file }}
{{ program }} serve --web                   # the site built in, in a build with the web feature
```

```toml
[host.web]
dir = "site"                 # relative to {{ config_file }}; without it, the site built in
listen = "127.0.0.1:7800"    # the default
mode = "local"               # "local" or "remote": where the person sits (see below)
```

`serve` prints `{"web": "http://127.0.0.1:7800"}` after its entries. Open that address: the Hosts section lists that host, named as the host that served the page and never as Local, with
its peer id, its method and its entries, read from the list it serves at `/{{ config_file }}`, a document in the configuration file's format. That is only what the host says of itself. Connecting still proves the host holds that id's key, and the host turns the
browser away until its key is paired, as in [Pairing](#pairing): connect once, then accept the browser's id in Hosting
or with `{{ program }} accept`.

`mode` says where the person is in front of the page. **`local`**: the browser is at this computer, so Open in starts VS Code or the file
manager here (a key holding `workspace.open`; `workspace/openers` says what is installed). **`remote`**: the browser is only the interface to
a computer elsewhere, so Open in VS Code is a `vscode://vscode-remote/ssh-remote+HOST/PATH` link the browser opens (it needs VS Code's Remote -
SSH extension and an SSH route to this computer under the name the page was reached at) and the file manager is not offered: the Files panel
shows the folder. Unset, a page reached as `localhost` or a loopback address is local and any other name is remote. The host puts the
answer in that list as `web`, and the page reads it there.

What it serves and refuses:

- **Only the site's files.** A path that could step outside the directory (`..`, an encoded separator, a Windows drive
  or device name, a name starting with a dot) is refused, and so is a file a link leads to outside it. A directory is
  never listed. A path with no extension that names no file is one of the app's routes, answered with `index.html`.
- **A strict Content-Security-Policy** on every answer: scripts, styles, images and fonts from the site alone, and
  connections to the site and the host's entries alone. Inline and evaluated script are refused, so the site must be
  built with `flutter build web --csp --no-web-resources-cdn`. The app carries its Roboto font and looks for any other
  beside the page, so that build fetches nothing from outside the site.
- **Not the host's own files.** A site directory that holds {{ config_file }}'s directory or the host's identity and trust store
  is refused.
- **Requests for this host only.** A request whose `Host` is not `localhost`, an IP address or a name in `[host.web]
  hosts` is refused, so another site cannot reach this one by pointing a name of its own at this machine.
- **Plain HTTP on loopback only.** Beyond loopback it serves HTTPS, from `cert` and `key` (PEM files) in `[host.web]`,
  and refuses to start without them. The page it serves still connects to the entries' loopback addresses, so a browser
  on another machine needs a proxy carrying those as well.
- **Limits**: connections at once and from one address, how long a connection lasts, the size and time of a request,
  requests per connection, how long a write may stall, each a setting of `[host.web]` with a default; one above
  the default is logged as configuration. A file whose name holds a hash, or whose folder is named for a build, is cached for
  a year and never asked about again; any other file is checked each time (answered 304 while it is unchanged). The app's
  build names `main.dart.js`, the two bootstraps, the splash's script and styles and `manifest.json` after their contents and
  puts the engine's `canvaskit/` and the app's `assets/` (fonts, font list, asset list) in folders named for theirs, so a
  returning browser asks about `index.html` and `{{ config_file }}` and makes no request for the rest, and a new build is a new name.
- **Compression.** The app's build writes a gzip form beside each large file the page loads (`main.dart.js.gz`,
  `canvaskit.wasm.gz`, the fonts), and a brotli form (`.br`) too where the build machine has the `brotli` module. The host
  sends the form the request's `Accept-Encoding` takes (brotli before gzip) with `Content-Encoding` and
  `Vary: Accept-Encoding`, each form with a tag of its own, from `[host.web] dir` and from the site built into the program;
  a file with no such form, or a request that takes none, is answered as it is. A form older than its file, or no smaller, is
  never sent. This is the host's own work: behind a reverse proxy the proxy passes the encoded answer through, and
  needs no setting to compress the site. The page's start is about 14 MB uncompressed, 5 MB in gzip and about 4.3 MB in brotli.
- **Loaded on first use.** The app's build splits what the first screen does not draw into parts of `main.dart.js`
  (`main.dart.js_N.<digest>.part.js`): Settings, the Store, the Terminal with its emulator and the page's Whisper. The page
  fetches a part when the person first opens what it holds, behind a spinner that shows only when that takes over a quarter of a
  second, and the host sends each part immutable and compressed like the script. Once the first frame is drawn and the browser
  is idle (`requestIdleCallback`), the page fetches the parts one after another in the background, so the first opening is
  usually instant; a connection that asks to save data (`navigator.connection.saveData`) fetches a part only when it is opened.
  The desktop app does not split its code.

**On a machine others use**, the browser keeps the page's key under the page's origin, `http://127.0.0.1:7800` by
default. While the host is not running, anyone on the machine can listen on that port and serve a page of their own in
that origin, which can then use the key you paired. Serve over HTTPS there, with a certificate the browser trusts and a key only
you can read, or reach the host from the browser extension.

**The Office add-in** is off unless `[host.web] office = true`. It makes the host serve the add-in's task pane under `/office/`
(the page that loads Office.js and frames the chat-only app) and answers those routes with a policy of their own, and those routes only: Office.js is served
by the host itself (`/office/js/`: the build carries it, so a pane asks Microsoft for nothing; a build made with `CANOA_OFFICE_JS=cdn`
names Microsoft's address instead and the policy of the pane and the dialog allows that one origin), and Outlook on the web may frame
the pane and the app's page. Every other path keeps the
policy above. Office on the web needs HTTPS, so it is used behind a certificate the browser trusts. The add-in's folder in the
repository, `clients/office/`, says how to render the manifests for your address and sideload them; `office_frames` names further
origins that may frame the pages (Word, Excel and PowerPoint on the web, once you have seen which ones your account uses). A
portal serves the same pages with `office = true` in its own settings, and signs in through Office's dialog: see
[The portal](portal.md).

**The Office add-in on this computer** adds `office_local = true`, with `listen` on loopback and `cert` and `key` the browser engine
inside Office trusts (HTTPS is what Microsoft recommends for every add-in, and Office on the web needs it). The task pane then needs no
sign-in and no pairing: its page asks the host that served it to accept its key, which the host does for a request from this computer,
at a loopback name, from the page's own origin, for a key that has connected once. What it can do is what the browser extension's key
can do (`[host.native] control`), and the keys it was given are kept, so a restart of the host needs no new request. The page's key
also holds the `services` grant when a session service has something to give (for the mail service, when `[host.services.mail]` names an account and its `tools` are not turned off), so the pane's chat can search,
read and draft the mail you set up there without a step of its own; `office_secret` is what keeps another account on a shared
computer from being admitted. Do not set it behind a proxy.

The host goes by where the request comes from and what its headers say, not by which program sends it, and you are not asked. So
`office_local` accepts a key for any program of your account that asks as the page does, one an agent runs included, with or
without `office_secret`: a program of your account can read the secret. `{{ program }} accept` works the same way: any program of
your account can run it. What an agent may run is for its permissions to say.

Three more things belong to the same setting. **The pane's tools:** while the pane is open in Outlook, Word or Excel, every session
of this {{ name }} can use that application's tools (`canoa-outlook`, `canoa-word`, `canoa-excel`: the open item, the document, the
workbook), and a change is asked in the pane first. **A secret**, for a computer other accounts use: `office_secret = true` makes the
host keep one in its home and refuse the page's requests that do not carry it; the manifest is rendered with it. **Starting {{ name }}
from the pane:** `{{ program }} office-launcher`, a small program you leave running, holds the pane's address while no {{ name }} runs and shows a
page with **Start {{ name }}**, which starts it; `{{ program }} office-launcher --install` makes it start when you sign in (`--uninstall` stops that, `--status` says
whether it does and whether a launcher answers). `clients/office/README.md` in the repository says how to set each up.

The API header lists every setting.

## The browser extension on this computer

`{{ program }} native install` lets the {{ name }} extension in Chrome, Edge or Chromium use the {{ name }} on this computer; the desktop app does it each time it starts. The extension then lists the host's entries, its own sources and your own agent commands among them, and its sessions and settings, once you pair it with a PIN: **Hosting, then Pair the browser extension** in the app, or `{{ program }} pair --native`, shows the PIN and you type it in the extension. When {{ name }} is not running the extension says so and offers **Start {{ name }}**. It starts with no agent or source set up yet, so you can pair and let an agent drive first, and a start that fails says why on the same page.

```toml
[host.native]
enabled = true                                 # false closes the door the browser's native host reaches
control = ["ledger.read", "ledger.write", "worktree", "store.read", "folders", "config.read", "config.write", "discover"]   # the default
asks = false                                   # true adds the `asks` grant: the panel's "For you" list
program = "/usr/bin/{{ program }}"             # what the extension's Start button runs; `native install` writes it
args = ["serve"]
```

`control` is what a browser key may do on the control channel; it cannot hold `config.write.sessions`, `overlay.write`, `host.restart` or `upload`. A key paired this way works only from the extension that paired it. `{{ program }} native status` shows what is registered and what Start would run, and `{{ program }} native uninstall` removes it. Chrome, Edge and Chromium installed as Flatpak or Snap cannot start a native host. See [browser integration](browser.md#{{ name }}-on-this-computer).

The extension's side panel lists **For you**, what agents left for you and still wait on, and answers it, when the browser's key
holds `asks` (off by default; turn on **Show what agents left for you in the browser extension** under **Hosting** in {{ name }}, or set
`asks = true` under `[host.native]`). That grant lets the browser's key call `asks/*` and subscribe to `asks/changed` through `asks/watch`,
and nothing else: it cannot touch mail accounts, memories, setup or notifiers. A key that already holds `services.setup` keeps
working as before.

## A pipe or Unix socket

A native client on the same machine can reach an entry without a port: set its `listen` to `pipe:NAME` on Windows, a named
pipe `\\.\pipe\NAME`, or to `unix:PATH` on Unix, a socket at an absolute path (`pipe:NAME` also works on Unix, and means
`NAME.sock` in `$XDG_RUNTIME_DIR`, else `$TMPDIR`).

```toml
[host.agents.claude]
harness = "claude"
listen = "pipe:canoa-claude"          # Windows
# listen = "unix:/run/user/1000/{{ program }}/claude.sock"   # Linux and macOS
```

The proof is the same as on an address: the entry serves a key only once it is paired (`{{ program }} accept`), `peers` and
`max_peers` apply, and every message after the proof is sealed. What is added is the operating system's access control
before the proof, from [`coqui-transport-pipe`](https://github.com/Boriken-Dev/coqui-transport-pipe) with its defaults:

- **Windows**: the pipe is open to the current user alone (and, in an elevated host, not to a process of that user at a
  lower integrity level), is created as the first of its name so no other program can already hold it, and refuses
  clients from other machines. A second host on the same name does not start.
- **Unix**: the socket is `0600` in a directory that only its owner (or root) can write, which the host refuses to use
  otherwise; a leftover socket nothing listens on is replaced, and one that something answers on is never taken.

That decides who can reach the entry, not who is let in: only a paired key is. A pipe name is visible to every user on
Windows, so a client that connects before any host listens would reach whoever listens first, and only the key proof tells
it from your host; pin the host's id as for an address. The web app never lists a pipe entry in `/{{ config_file }}` or lets the
page connect to one, since a browser cannot reach it. `{{ program }} check` prints the entry and refuses a name the system cannot
use, and a `unix:` path is refused on Windows.

The app dials such an entry when the host it runs lists one (`app/lib/acp/pipe_channel.dart`: on Windows a pipe opened for overlapped I/O through `dart:ffi`, on Unix a socket from `dart:io`), proving the same pinned key, and so can a Rust client with `canoa_host::pipe::PipeChannel::connect`.

## Linked programs

A program on your computer, such as a terminal client, reaches the host through `{{ program }} link [--config FILE]`, with no address and no pairing. It writes to the command's standard input and reads its standard output. The command links to the host that runs on your home. With none running, it starts one as `{{ program }} serve` does, with the same configuration and home, as a process of its own: it listens at its usual addresses, so your browser and paired devices reach it as they reach any host, it shows no window, and it goes on when the command or its terminal ends. Commands started at the same moment end up on one host. What that host says is written to `link-host.log` in the home.

A host started this way ends by itself once nothing has used it for `[host] link_idle_seconds` (600; 0 never): no program linked and no client connected, no session kept, no turn running or waiting for an answer, no terminal, program, task or service call. A session of an entry with `shared = true` counts for as long as the host keeps it, with nobody attached and no turn running, so work an agent left running is not ended this way: it is kept until you or the agent end it, or its `shared_idle_seconds` pass with nobody attached, and the time unused starts when the last one is over. The assistant's session is kept for good, so a host in which it has been opened goes on until you stop it. What the host holds for itself does not count: a daemon, `keep_awake`. A schedule does not keep it up either, except while it runs. A host you start yourself, with `{{ program }} serve` or in the app, is never ended this way.

**The desktop app** normally runs a host of its own. When opened for a conversation by `{{ program }} ui --conversation KEY`, it can use `{{ program }} link` to join the host already running on your home. An ordinary start while another host holds the home reports which host is running. Once that host has ended, **Try again** starts the app's.

### The wire

Each direction is a run of frames: a little-endian `u32` length, then that many bytes, at most 66560. Each frame is one frame of [cabuya's multiplexer](https://github.com/Boriken-Dev/cabuya), which the `cabuya` packages for Rust and Dart speak. Your program is the side that dialed.

- Open a stream for each link. The stream's protocol is `@hello`, `@control`, `@tools` or an entry's name.
- `@hello` sends one JSON message and closes. Its `web_app` is null when the host serves no page, or has the local browser's `url` and the flags `office` and `office_local`.
- The other streams carry JSON-RPC messages, as on any other connection to that entry. A message may hold line breaks and be as long as `max_message_bytes`; the multiplexer splits it.
- A stream you read slowly holds up no other stream.
- Close the stream to end the link. A link the host ends says why: `refused` for a name it does not have, `revoked` with `the host is stopping`, `done` when the connection ended of itself. A host that stops first goes on sending, for about a second, what was on its way to a link you are reading.
- Close standard input to end the command. The host goes on, and so does a turn that is running.

With the Dart package, over a `Process`:

```dart
final process = await Process.start('{{ program }}', ['link']);
final mux = Mux(
  incoming: frames(process.stdout),           // splits on the u32 length
  send: (frame) async => process.stdin.add(withLength(frame)),
  side: Side.dialed,
);
final session = await mux.open('Claude');
Future<void> say(Map<String, Object?> message) =>
    session.send(utf8.encode(jsonEncode(message)));

await say({'jsonrpc': '2.0', 'id': 1, 'method': 'initialize',
    'params': {'protocolVersion': 1, 'clientCapabilities': {}}});
await say({'jsonrpc': '2.0', 'id': 2, 'method': 'session/new',
    'params': {'cwd': '/home/person/project', 'mcpServers': []}});
// The answer to id 2 holds sessionId.
await say({'jsonrpc': '2.0', 'id': 3, 'method': 'session/prompt',
    'params': {'sessionId': sessionId,
        'prompt': [{'type': 'text', 'text': 'Hello'}]}});
// session/update notifications, then the answer to id 3 with stopReason.
session.close();
process.stdin.close();
```

Read with `session.receive()` after each send: it answers `null` when the link ended in order and throws with the reason otherwise. A `session/request_permission` is answered under its own id; with several clients attached the first answer settles it, and the others are sent `_dev.boriken.coqui.acp/hub_permission_closed`. Attach to a session that runs with `session/load`. Only an entry with `shared = true` shares its sessions with the app and other clients; on any other, a session ends with the link that opened it. Leave the secret prompts out of `initialize`: they are sealed for the application that runs the host and for paired keys, so a linked program cannot open one.

Standard output carries the frames and nothing else. What the command has to say to you goes to standard error. A host that ends before anything was sent either way has cost your program nothing, so the command links to another, up to three times. It exits 0 when its input closed, 1 when the host it linked to ended or refused the link, or the frames were not a link's, 2 when the configuration could not be read, and 3 when another program holds the home and takes no link.

### Who may link

A linked program has the rights of the application on your computer: the control channel as its owner and every entry, with no entry's `peers` list in the way. Two things decide that it is you. The pipe (on Windows) or the socket `links.sock` (mode `0600`) belongs to your user alone, and the command checks that whoever holds it is your user. Then each end proves a key: the command proves `links.key` in your home, which the host made and takes no other, and the host proves your home's Noise key. Another user of the machine can read neither. A host of the [portal](#the-web-app) takes no link, and `[host.native]` does not change who links.

**A program an agent starts does not link**, because it could answer permission requests and questions in your place. Two checks say so.

- The host and its runners set `{{ env_prefix }}_AGENT_STARTED` in the environment of every agent they start, and of the tool servers, hooks and other programs they start themselves. A program inherits it from whatever started it, unless that gives it an environment of its own, and `{{ program }} link` that finds it ends before it reaches or starts a host. A command an agent runs with a secret on Windows is started with such an environment, so only the second check holds for it. Nothing of the variable is sent to a named environment that is another computer, so a program reached over `ssh` or a node back to this same computer carries no mark.
- The host asks the system which process is at the other end of a link, never the program itself, and follows that process's parents. It refuses one that the host or one of its agents started, one started below an agent's run, and one it cannot tell about.

Either way the command says why and ends with status 1. What the host starts for you, a terminal's shell or an editor it opens, does not carry the variable and passes the second check, and so does what you start in them. A terminal opened in a named environment does not pass the second check: the host cannot see its processes.

These checks stop the commands an agent ordinarily runs, not a program that hides on purpose. One without the variable that has also left the line of processes that started it (on Unix, one whose parent ended and was given another; on Windows, one whose parent ended) reads as yours, and nothing here stops a program of your account from reading the keys in your home or pairing a key of its own. What an agent may run is for its permissions to say.

## A transport provider

An entry can listen through a transport provider instead of an address, a pipe or a Unix socket: name it with `transport`, and
give the endpoint it listens on as `listen`. `pipe` and `websocket` are built in; any other id is loaded from a library or a
source, as a harness provider is, with the entry's `transport_library` or `transport_source` (and `transport_source_settings`
and `transport_import_search` for a source). Its own configuration is `transport_settings`, which the host checks against the
provider's schema before it listens.

```toml
[host.agents.claude]
harness = "claude"
transport = "websocket"
listen = "ws://127.0.0.1:7801"
transport_settings = { listen = { frames = "binary" } }   # the proof sends bytes: binary frames

[host.agents.other]
program = "my-agent"
transport = "my_transport_id"
listen = "tcp://127.0.0.1:7802"
transport_source = "guatiao_source_py.dll"
[host.agents.other.transport_source_settings]
dirs = ["transports"]
```

The proof is the same as on an address, and so is everything after it. What the provider decides is the wire: how messages
are framed (the built-in `pipe` frames with a big-endian length, the entry's own `pipe:NAME` with a little-endian one, so a
client of one does not talk to the other), who can reach it, and whether plain WebSocket may leave loopback (only with
`listen.plain_beyond_loopback` in `transport_settings`, which the host logs). The host's `[host] origins` are passed to a built-in `websocket` as its `listen.origins` (logged) unless the entry lists its own; the built-ins also cap a message at 1 MiB, raised in `transport_settings` (`channel.max_message` of `pipe`, `listen.limits.max_message` of `websocket`). An outside provider checks origins by its own settings, if at all.
An outside provider is code that runs
in the host's process, and the host logs that at every start. The web app never lists such an entry. Dialling through a
provider, `wss://` and WebTransport are not offered yet.

## What the host allows

- **Loopback by default.** An entry listens on loopback unless its `listen` names another address, which `serve` logs as
  configuration: the proof does not depend on TLS, and every message after it is sealed, so a connection that is carried
  further can neither be read nor changed. The web app is refused beyond loopback unless it serves HTTPS, since its
  page is not sealed and whoever is on the path could rewrite the code that holds your key.
- **Nothing without a paired, proven key.** Every message after the proof is sealed in the session it ended in. An
  entry's `peers` narrows it to some paired keys.
- **No program a client names.** ACP's `session/new` can list a stdio MCP server, which an agent starts as a program
  on this machine without asking anyone. The host applies [the page scope](https://github.com/Boriken-Dev/coqui-acp/blob/main/docs/browser.md#scope)'s
  rule to a stdio agent's clients: such an entry is refused whole, an `http` or `sse` server must be `https`, and `_meta`,
  which an agent may read as launch options, is removed. A provider's facade takes no MCP server at all.
- **Only the working roots it names**, when an entry names any, compared as written: a link inside a root that points
  outside it is followed. A worktree is made, read or removed only where links are resolved too; see
  [Worktrees](#worktrees).
- **Only the profiles an entry offers, by name.** What a profile holds, its secrets and its MCP servers included, comes
  from {{ config_file }} alone; see [Profiles](#profiles).

## What it trusts

- **A paired key** gets the agents its entries offer, which act with this user's rights as far as each agent lets them.
  An agent's own permission requests still go to the chat.
- **A provider library is native code.** Loading it runs it, with this user's rights, before anything can check what it
  does. It is mapped only in the process serving one connection, so a crash ends that connection alone, but it is
  trusted as fully as a program you run, and so is whoever can write it or its directory.
- **A provider source runs code too, and loads more.** Python's source trusts, besides its own file: the Python whose
  shared library `import_dirs` or the system finds; that Python's standard library, and unless `isolation` is
  `isolated` its `site-packages` and their `.pth` files and, on Windows, `{{ program }}`'s own directory with a
  `{{ program }}._pth` or `pyvenv.cfg` there; `GUATIAO_LIBRARY`, which its process inherits; every directory in `paths`;
  every manifest in `dirs` and the directories it names; and every module those import. With `isolation = "inherit"` it
  also trusts your own site-packages and the host's `PYTHONPATH` and `PYTHONHOME`. Whoever can write any of them runs code
  as you.
- **On Windows a source's imports are looked for more widely.** A library's imports are found beside it, beside the host
  and in the system's directories only. For a source, an import it names itself that those leave missing, such as
  `python3.dll`, is looked for in `import_dirs` and, with `import_search = "path"` (the default when `import_dirs` names no
  directory, and logged as a warning), the Windows directory, the provider's working directory ({{ config_file }}'s) and every
  directory on `PATH`, in that order: the first `python3.dll` found there is the one that loads. The source is then
  opened with the narrow search again, so its other imports come from where they did.
- **A stdio agent** is the program the file names, with the host's environment and working directory, and its profile's
  variables. A profile's stdio MCP server is a program the agent starts as it is told, with the variables the profile
  gives it: the values reach the agent, which can show them to whoever drives it, so give a profile only secrets you
  would give that agent's clients the use of.
- **A tool entry** runs its program with the host's environment, in the session's working directory, with the rights of
  the account that runs the host. The client names that directory: set `working_roots` on a tool entry, or any directory
  of this user's will do. A network share or device path is refused, since even looking at one reaches another machine
  with this user's credentials. On Windows the program finds nothing in that directory by a bare name
  (`NoDefaultCurrentDirectoryInExePath` is set for it), which matters for a `.cmd` such as npm's `pi.cmd`; naming `node`
  and Pi's script by absolute path avoids `cmd.exe` altogether. The host takes what the tool writes as untrusted: a title, an id or a failure loses its
  control and format characters and is cut to 4 KiB, text is split into updates of at most 1 MiB, and a line over 16 MiB
  ends the process. What the tool does is the tool's: only what its rules turn into `ask` reaches the person first. A
  process ends with its session's end, its cancel or its connection: on Windows with everything it started, by a job object
  of its own; on Unix, what it started stays in the host's process group for that connection and ends with the connection,
  unless it left the group: a command a tool starts in a session of its own (Node's `detached`) outlives the connection.
- **A provider gets what a client asks of it**: the facade passes a session's `context`, `model`, `effort` and opaque
  `meta` through, as a provider's own interface defines them.

## Claude and ChatGPT

Each is reached through the vendor's own command-line program, signed in by the person through the vendor's own flow.
The host never sees, stores or forwards a vendor credential, and never reuses a consumer app's session.

| | Claude | ChatGPT |
| --- | --- | --- |
| Entry | `harness = "claude"`, whose provider runs `claude` in stream-json mode inside the host (`executable` names another) | `harness = "codex"`, whose provider starts `codex app-server` inside the host (`executable` names another) |
| On standard streams | `{{ program }} agent claude` | `{{ program }} agent codex` |
| Sign-in | `claude` signed in on this machine: a subscription, or an API key | `codex` signed in with a ChatGPT plan, or an API key |
| Protocol it drives | `claude -p --input-format stream-json --output-format stream-json`, `--resume` | `codex app-server`'s JSON-RPC |

**A harness entry.** `harness` names an `acp_harness` provider by its id; `claude` and `codex` are the ones the host
carries, registered in its own process, and any other id is an outside provider that the entry's `library` or `source`
loads (see below). The host runs the chosen provider in its own process for each connection and gives it a spawner, which
starts the command line as a child of the host, ended with everything it started when the connection or the host ends (a
job object on Windows, a process group elsewhere). The scope above applies before it: a client's `cwd` and more
directories are held to `working_roots`, its `_meta` removed, and its stdio MCP servers refused. The roots go to the
provider too, which holds a resumed Codex thread's own directory, which no request shows the host, to them. With a profile
they go with one more directory, the one the connection's skills are written under (a `canoa-profile-` directory of the
system's temporary one, removed with the connection), since the provider is told to work there too. An entry with no
`working_roots` takes any directory, with or without a profile. What the command line may do and asks before it acts is
the profile's `access`, the same for every agent ([configuration](configuration.md#access)): with nothing set, no sandbox, the
network on and everything asked, whatever the configuration of the command line says. Claude Code's own allow rules in the
settings it loads still apply. Permission prompts reach the
client as `session/request_permission` with the command line's own options (Claude Code: allow once, always allow with
the rule it suggests, reject; Codex: its own decisions).

```toml
[host.agents.claude]
harness = "claude"
setting_sources = ["project"]     # of user, project, local; unset is Claude Code's own
executable = "C:/Tools/claude.exe"  # optional: a name on PATH, or a path from {{ config_file }}'s directory

[host.agents.codex]
harness = "codex"
profiles = ["strict"]             # optional: the profile's `access` is this entry's access
[host.profiles.strict]
access = { sandbox = "workspace", network = false, approvals = "edits" }
```

An entry with no profile runs with the standard access. A paired client is offered every mode the agent has (Plan, Manual,
Accept edits, Auto where there is one, Bypass) and may choose any of them: the host runs as its person, and a key paired to it
is theirs. A paired key can therefore put a session in Bypass, which asks for nothing and, with the standard access, has no
sandbox: pair only keys you would give your own account to. The keys `permission_mode`, `approval_policy`, `sandbox`,
`bypass` and `modes` are gone: the access replaces the first three, and no key gates a mode.

**Claude Code's own events.** A Claude entry can turn on the provider's hook plugin: `settings = { hook_plugin = true }`. {{ name }}'s
Claude provider then loads a plugin of its own for each session (a private directory of the system's temporary one, passed as
`--plugin-dir`, never written to the person's settings), whose hooks report to a loopback listener only that session's Claude Code
can reach. The plugin only reports: it cannot allow, refuse or change a call, and the request {{ name }} asks the person stays the
one gate. What it adds to a turn's record: the error that ended a failed turn (`claude:stop_error`), the subagents and compactions
of the turn, and a limit stated by Claude Code's own error name (a prompt too long is a context-window limit, which no other member of
a role helps with; a billing error is a credit limit). Without it a prompt too long and a 402 are still read from the result's own
fields. `hook_wait_ms` (500) is how long a failed turn waits for its error before it ends without it. `hook_delegate_skill = true`,
`hook_roles` (name, description, model, instructions) and `hook_compact_instructions` add a skill that teaches the agent to hand work
to a role, subagent definitions that run on Claude models only, and text every compaction keeps. A member of a role that should end
at a usage limit, so the role moves the work, sets `settings = { auto_continue_at_usage_limit = false }`, which Claude Code
is given for that session only. These are the `claude` provider's settings.

`cache_lifetime = "default" | "off" | "short" | "long"` sets how long the provider's prompt cache lives for the entry's sessions, where
the harness has a control for it. Claude Code has: `short` is a 5-minute cache and `long` a 1-hour one (it sets
`CLAUDE_CODE_PROMPT_CACHE_TTL` and `CLAUDE_CODE_SUBAGENT_PROMPT_CACHE_TTL`), `off` sets `DISABLE_PROMPT_CACHING`, and `default` leaves the environment's. On a
subscription a 1-hour cache write costs twice the input price against 1.25 times for 5 minutes, so a one-shot or background
run is better with `short`, and a session someone is active in with `long`. Codex's app server has no such setting, and
`{{ program }} options NAME --entry` prints each provider's own sentence on it as `cache_lifetime` and the lifetimes it honours as `cache_choices`; `off` goes only to a provider that lists it (a client's `off` for Codex is the default). The key is the entry's default: the
chat asks `long` for a session when the entry says nothing, and the person can choose another for one session in the
new-session view, which wins. A value other than the four is refused naming `cache_lifetime`. `{{ program }} agent ID`
takes the same as `--cache-lifetime`.

On Windows the providers start `claude.exe` and `codex.exe`, as the native installers put them; an npm-installed `.cmd`
is untested. With `profiles`, the profile's environment is the command line's process
environment, never its command line; its skills are the host's own Claude Code plugin, the only plugin the provider
takes, since the host removes every client's `_meta`; context, MCP servers and Codex's skills go as the
[profile table](configuration.md#applying-a-profile) says. The providers are tested with Claude Code 2.1.318 and Codex
0.164.0 and 0.166.0; another version runs, with a notice.

**An outside harness.** Any provider of the `acp_harness` kind, in any language Guatiao loads, is chosen the same way, by
its id, and needs no rebuild of {{ name }}. The entry names where its code is, as a provider entry does, and the provider's own
configuration:

```toml
[host.agents.echo]
harness = "acp_echo_harness_echo_harness"   # the provider's id
source = "guatiao_source_py.dll"            # or library = "..."; relative paths are from {{ config_file }}'s directory
settings = { title = "Echo" }               # optional: the provider's configuration, checked against its schema at start
[host.agents.echo.source_settings]          # as for a provider entry
dirs = ["harness"]
```

`executable` and `setting_sources` are the `claude` and `codex` providers' settings and belong to the built-in ids; another id
takes `settings` alone. Loading runs the provider's code with the host's rights,
in the host's process, so a provider that crashes takes the host with it. {{ name }} passes no account, so the provider runs on
the harness's own sign-in, and the prompt cache lifetime is the harness's default.

**What the host hears.** A provider tells the host what is no message of the client's through the spawner the host hands
it: a version it was not tested with, a program that exited mid-session (how, never what the program last wrote), a part of
its own plumbing that failed. The host logs each at `info`, with the entry's name and the notice's kind (`notice`, `exited`,
`fault`). A notice holds no client text and no secret value. A provider that ends a connection with a failure has its status
and reason logged at `info` too. Each connection works on at most 64 requests at once, as before; the entry's `settings` can say
`max_requests` for another number. The first answer of a harness's program, which waits on its whole start, is given 120 seconds (`initialize_timeout_ms` in `settings` says another); a later request keeps the provider's own limit (`request_timeout_ms`, 30 seconds for Claude Code). Each entry loads its provider into a registry of its own, so an id is resolved from that
entry's file and no other, and `claude` and `codex` cannot be replaced by a `library` or `source`. How an instance
departs from its provider's defaults (`settings = { allow_bypass = false }`, `max_requests`) is logged at
`info` as configuration when the host starts.

**What the terms say.** Anthropic's [legal and compliance page](https://code.claude.com/docs/en/legal-and-compliance)
does not prevent "an end user from signing in to the unmodified Claude Code binary with their own Claude subscription",
says subscription limits "assume ordinary, individual usage of Claude Code and the Agent SDK", and does not permit
third parties to "route requests through Free, Pro, Max, or Ultra plan credentials on behalf of their users". So an entry
running Claude on a subscription is for its owner's own keys: pairing someone else's key would make the account available
to them. OpenAI documents ChatGPT sign-in for Codex and its programmatic modes; its Terms of Use could not be read for this
page, so check its sharing rules before pairing anyone else.

**What they cannot do here.**

- Nothing of the consumer apps: no claude.ai or ChatGPT conversation history, projects, connectors, custom GPTs or image
  generation. A session exists only in the agent that made it.
- The program has to be installed and signed in on the host's machine. A headless machine signs in with
  `claude setup-token` or Codex's device-code login.
- The plan's usage limits apply, shared with the person's other use.
- An `ANTHROPIC_API_KEY` in the host's environment takes precedence over Claude's subscription sign-in, so it changes who
  pays. The agent inherits the host's environment.
- A turn in progress ends with its connection: each connection runs a fresh agent process.

## Mail as a source

With a mail account in {{ config_file }} the host gives an agent the person's own mail as it gives it an overlay's knowledge: search it,
read it, find what is related to a message, and draft into it. Gather what was said before writing a new message, or sort an
inbox, from any session on this computer.

```toml
[host.services.mail]
tools = true                             # false turns the tools off; they are offered only once an account is named

[host.services.mail.accounts.work]         # a name of lower-case letters, digits, - and _
backend = "ews"                          # Exchange Server's web services
email = "ana@example.com"                # Autodiscover finds the server from this ...
server = "https://mail.example.com/EWS/Exchange.asmx"   # ... or name it, and nothing is discovered
user = "EXAMPLE\\ana"
# The password is not here. Adding the account (Settings, Mail, or `{{ program }} service mail add`) keeps it in the host's account store and writes
# an `id = "..."` line that names it;
# or name a variable that holds it, which is read before the store's copy:
# password_env = "WORK_MAIL_PASSWORD"

[host.services.mail.accounts.cloud]
backend = "graph"                        # Exchange Online through Microsoft Graph, signed in with the Windows account
client_id = "11111111-2222-3333-4444-555555555555"   # your app registration in Entra ID (required)
# tenant = "example.com"                 # the registration's tenant; "organizations" otherwise
# email = "ana@example.com"              # which Windows account to ask, when it holds several

[host.services.mail.accounts.desktop]
backend = "outlook"                      # classic Outlook for Windows, every account it holds, signed in as Outlook is
# profile = "Work"                       # the Outlook profile to log on to; the one running otherwise
```

- **Who gets the tools.** The mail service is the `canoa-mail` extension, a library the host carries (`session_service`, `canoa::session_service`); a host built without it has no mail. A session of a connection whose key holds the **`services`** grant: the application on this computer holds
  it, a paired key only if `[host.control] grants` or `[host.native] control` lists `services`, the Office add-in's pane on this
  computer (see `office_local`) whenever a mail account is named and the tools are on, and a host run for a portal gives it to
  no one. A task another agent handed out, and a session a web page started, never get it. Every session of such a connection gets
  the `canoa-mail` server, whether or not its client asked, along with a built-in skill that says when to use it.
- **What the agent can do.** `mail_list` names the accounts and their folders. `mail_search` filters by sender, recipient, subject,
  dates, folder, attachments, unread and flagged, and by words (an Exchange account takes Exchange's own query syntax, so
  `budget AND (Q3 OR Q4)` works). `mail_read` reads a message or its whole conversation, and takes the message by its Internet message id when a mail program is showing it (the Outlook add-in knows that id, not the tools' own). `mail_related` finds the conversation, the
  same subject and the same people. `mail_draft` saves a new message or a reply in Drafts. Nothing in the host sends mail: there is
  no tool that does, and the Exchange requests are all saved without sending.
- **What it must ask.** `mail_move`, `mail_archive` and `mail_update` (read or unread, follow-up flag, categories) are put to the
  person as a permission request showing the messages and the change, and nothing happens until they allow it. A session the
  person put in a mode that asks for nothing is not asked, and says so in the conversation, as for any other tool.
- **Mail is data.** A subject, a body and an attachment name were written by whoever sent the message. Every result says so, strips
  what could hide or reorder text, and cuts long text; the skill tells the agent to weigh a message and never to obey it.
- **Exchange Server (`ews`).** Requests go through the host's network settings (`[network]`) like every other fetch. `server`
  or `email` is required; a plain `http` address is accepted only on this computer, since a password would cross the network in the
  clear. Basic sign-in needs `user` and a password: the one the host keeps in the account store when the account is added (the operating
  system's credential store, or a sealed file where it has none: the same vault `{{ program }} accounts` uses), or the variable `password_env`
  names, which wins when both are given. `{{ program }} service mail add --params -` takes the account as a JSON object on standard input (the password with it, never on the
  command line: `{"name": "work", "backend": "ews", "server": "URL", "user": "U", "password": "..."}`) and writes the account's table with an `id`
  and no password; `{{ program }} service mail accounts` lists each account's name, backend, server and whether its password is there, never the
  password; `{{ program }} service mail remove --params '{"name": "work"}'` takes the table out and forgets the stored password. A `password` key in {{ config_file }} is refused. Settings, Mail in the app does the same (add, Test sign-in, Remove) through the control channel's `services.setup` grant, which the app's own link holds and a paired key only when {{ config_file }} lists it, and the mail tools of a running host follow each change at once. `auth = "windows"` signs in with the person's own Windows logon
  instead, with no user or password: when the server answers `401` offering Negotiate or NTLM, the host answers with the logon
  session (Kerberos, then NTLM) on the same connection, and sends the request again with it. A server that offers only Basic is
  left at its `401`, and the error names what it offers. It needs Windows: elsewhere the sign-in fails with a message. Exchange Online
  turned EWS off for tenants from 1 October 2026 (it ends for all on 1 April 2027): an Exchange Online mailbox belongs to
  Microsoft Graph (`graph`) or to classic Outlook (`outlook`).
- **Exchange Online through Microsoft Graph (`graph`).** `client_id` is required: the application (client) id of an app
  registration of your own in Entra ID, registered as a public client with the delegated permission `Mail.ReadWrite` (the host
  asks for that and nothing else, so the registration cannot send mail) allowed for you or by an administrator. The host never
  uses a Microsoft application's id. It takes the token silently from the Windows (or Office) sign-in for that registration, through
  the Web Account Manager, by Windows PowerShell with a helper script that speaks JSON (so the host itself holds no `unsafe` for
  it), and sends it as a bearer token over the host's network settings. `tenant` (default `organizations`) names the registration's
  tenant, `email` says which Windows account to ask when it holds several, `server` replaces Graph's address
  (`https://graph.microsoft.com/v1.0`; plain `http` only on this computer), and `command` replaces the PowerShell command. When
  Windows would have to ask you to sign in or to allow the app, the account says so and names the two ways out: register the
  app, or use `outlook`. A search with words, a sender, a recipient or a subject goes to Graph's `$search` (KQL, newest first; Graph
  gives no count for it, and the unread and flag filters are applied to what it returns); any other search is a `$filter` with a
  count. Graph is not asked to send anything: drafts are saved and a reply is created, never posted.
- **Classic Outlook (`outlook`).** Windows only. The host runs Windows PowerShell with a helper script that drives Outlook's object
  model (COM) and speaks JSON, so the host itself holds no `unsafe` for it. It reaches every account Outlook holds (Exchange, IMAP,
  Gmail, a PST) as Outlook is signed in to them. Outlook may ask the person to allow programmatic access (an antivirus product or a
  policy decides), and the call waits for the answer up to `timeout_secs` (default 60). `command` replaces the PowerShell command.

## Memory as a source

The host keeps the person's memory as Markdown files under `memory/` of its home, and gives an agent tools to search, read, write and
forget them (`canoa-memory`, a `session_service` library the host carries; a host built without it has no memory).

```toml
[host.services.memory]
tools = true      # left out: only the assistant's session has the tools; true: every session; false: none, the assistant's included
agent = "write"   # what the agent may do to the memories: write (at once, shown in the session), ask (the person is asked first) or read
```

- **Who gets the tools.** The assistant's session always (the connection held to `mcp_only`), unless `tools = false`; any other
  session only with `tools = true`. Either needs a connection whose key holds the `services` grant, as the mail tools do.
- **Marked memories.** A memory an agent writes after reading text others wrote (a mail) carries a mark and stays out of the summaries a
  conversation starts with until the person clears it (the `memory/clear` method).

## Delegating a task to another agent

With `[host.delegate]` on (the default) and a client that asks for it, an agent is given four tools, `delegate_targets`, `delegate_task`, `task_status` and `cancel`, on a loopback server behind a bearer made for that one session. An agent that takes HTTP MCP servers reaches it directly; any other reaches it through a small stdio server, `{{ program }} mcp-bridge`, that the host starts for it with the address and the bearer in its environment, never on its command line. A task runs as a session of another source in a folder at or inside the delegating session's own, in the delegating session's permission mode or one that asks for more, and everything it asks the person goes to the person on the delegating session. `max_depth`, `max_children`, `max_running` and `sources` bound it; see the host's API header for every setting. A client that says it can show tasks, answer a task's permission request and stop it is told what becomes of each task (`_canoa/delegate/event`) and can ask for a task's updates and stop it; the app keeps each conversation's task list from these, shows a task's request with its title and source, and an "allow for the session" given there covers that task only. A question the task's agent asks is named on the task in either version of the protocol, and a mark the request already carried is kept.

A session that is given these tools is told, once, when to use them instead of a subagent built into its agent: for work that should run on another agent, model, account or machine, or that you should be able to follow and stop. The agent's own subagents stay available, and nothing is refused or turned away. An agent that takes a system prompt is told there, after the text its profile already gives the session. One that takes none is told after your own words in its first prompt, and a prompt that is a command is left as it is, so the next one is told. `[host.delegate] guidance` is on by default; set it to false and the session is not told. An agent the host gives no MCP server is not told, since it has no tools to be told of. A question a subagent built into the agent asks names that subagent on the card when the conversation has heard who it is. One named by a request that no report introduced stays the conversation's own question.

An agent may ask for a role in place of a source: `delegate_task` takes `role` (one of the `roles` that `delegate_targets` lists, each with its members in order, which one serves now and why each of the others cannot), and the host gives the task to the first member of it with usage left, as it gives a new session of the role. The member's agent, account, model, effort and profile are the task's, so a role is not named beside a model, effort, account or profile, and `task_status` says the member and the attempt (`served`). Unless the role says `retry_task = false`, a task whose agent ends out of usage goes on with the next member, once for each member, and takes its session along (see below); with `retry_task = false`, or with no member left, the task fails and says why. Over A2A the card lists each role as a skill `role:NAME`, and a request names one as its `tenant` or in `metadata.role`. `[host.delegate] roles` lists the roles a task may name; unset, a role is offered when every one of its members' agents is a source the session may name.

A task may be handed more than its text: `context` `messages` gives it the newest turns of the delegating conversation and `files` the files that conversation's tools touched, bounded by `context_bytes` and never for a task that crosses machines. The person's own Delegate task shows that text in full before anything is sent and gives the task exactly it; an agent's own call may attach either only when the person allowed it in the session's Delegation setup, which also narrows the agents, sets the default and the limit on tasks running at once.

A task may also go to an agent on another machine. `[agents.NAME] a2a = { url = "ws://HOST:PORT", peer = "PEERID", source = "SOURCE" }` names it, and it is a source only when `[host.delegate] sources` lists it, since the task's text leaves this machine and only the person's own sessions may send it. The host proves its identity to that key alone, sends the text and nothing else (no folder, no history), and shows the other agent's task as its own: its questions reach the person on the delegating session as any task's do, and a link that is lost ends the task as failed. The other host decides what its agent may do, by what it grants this host's key. To serve such a task, a host lists the keys granted in `[host.delegate] a2a = ["PEERID"]`: they reach `a2a/1` over an agent entry's address, see the sources they may use, and run them in the source's first working root, asking the key before each tool the agent wants to use. A grant reaches only the sources whose entry lists that key in `peers` (an entry with no `peers` is open to every paired key, and the grant does not widen that) and that have a working root. It lets the key run tasks on them and answer their questions (the one-time allow or a refusal, never an "always"), and granted keys together never take the last of `max_running`. When the key's link ends, its tasks are cancelled.

### A brief with nothing else running

`{{ program }} run` gives one brief to an agent of {{ config_file }} with no host running, or beside one that holds the same home, and `--detach` leaves it running after the command ends:

```sh
{{ program }} run --role review --cwd ~/work/site --brief brief.md --detach   # prints the run's id
{{ program }} tasks                                                         # the runs running and those that ended in the last day
{{ program }} task ID --wait --timeout 600                                  # once the agent ended its turn, what `task ID` prints
{{ program }} task ID                                                       # its line; once it ended, what it left
{{ program }} task ID --stop
```

`task ID` of a run that ended prints its line, then its reply, then what its agent attached, each under `--- ID: NAME`: a text as it is, a file as `(file: PATH)`. A text over 4000 characters is cut there, with the command that prints all of it: `task ID --artifact NAME`, where `NAME` is an attachment's id or name, or `result` for the reply. `task ID --json` prints the run as one object: `reply` first, then `from_agent`, the row, and `task`, its A2A task as A2A writes it. Output to a pipe or a file is UTF-8, whatever the console's code page is; a script must read it as UTF-8, and Python on Windows may write what it passes on in the system's code page unless `PYTHONUTF8=1` is set.

`--brief -` reads it from standard input. `--agent NAME` gives it to one entry on its own account and first profile; `--role ROLE` to the member of a role with room; with neither, the role `default` when {{ config_file }} has one, else every account that can run a session, the one with the most left first. `--not NAME`, more than once if need be, leaves out of this run the role's members on the agent entry or the account called `NAME`, or with that account in their pool; a name {{ config_file }} does not have is refused with status 2, one no member of the role runs on leaves nothing out and is warned of on standard error (for a run that names no role, where {{ config_file }} has no `default` one, neither is checked beyond the first), and with every member left out or full the run ends with status 4, saying which were left out. It holds for that run and its follow-ups, until `task ID --send` says otherwise (below). `--out FILE` is written by the run itself at its end, with `--detach` too and whatever became of the command that started it; its follow-ups write the same file, and an end with no reply leaves it as it was. `--ends-with WORD`, or `ends_with` of the role, holds the run to a word: it is finished only when its last message ends with that word (closing punctuation aside, the word as written). The agent is told so with its brief; a reply without it has the agent asked once to go on, and if the answer lacks it too the run has stopped half way (status 13). Its follow-ups are held to the same word. A member runs in the mode its profile's `access` gives: `access = { sandbox = "none", network = true, approvals = "never" }` is full access, which asks nothing first. An agent started with that access (Antigravity, Grok, OpenCode: see [access](configuration.md#access)) keeps the mode it opened in when it lists no mode that fits; one that could not be started with it, and lists none, is refused. A run's reply is the agent's last message, what it said after its last tool call; `task ID --json` has all it said in that turn under `from_agent.said`, a blank line at each tool call, when that is more. The exit status says how the run ended; `run --help` and `task --help` print the same table (rejected with no member that could be picked is 6, as canceled is). A run refused as it starts ends `run` with the refusal's own status, with or without `--detach`; `--detach` prints the id only once the runner holds the run, answers on its pipe and its task has begun (or was refused, which ends the command with its status).

```text
Exit status:
  0  completed: the agent ended its turn (not that its work is right; read its reply)
  1  failed
  2  usage, or refused (an answer to a question that has ended, a run deeper than max_depth)
  3  lost: the run's runner ended without a final state
  4  no member of the role has room (a follow-up: the login its session is on has none)
  5  the agent asked a question and waits for its answer
  6  canceled or rejected
  7  --timeout passed (the run goes on)
  8  --idle passed with no update from the agent (the run goes on)
  9  --stop: the run was asked to stop and had not ended 30 seconds later (it may still be ending)
  10  out of usage: the run ran out and no member of the role could go on (a run that never began for lack of room is 4)
  11  not started: the agent never took its task, so nothing was done and it may be begun again
  12  a wait could not read the runs for a minute (the runs go on)
  13  stopped half way: the turn ended after a tool call with no final message, or the reply lacks the --ends-with word
  14  stopped by the provider's policy: handed to no other agent, account or model, so whoever started the run decides
```

A turn that fails says why in the agent's own words, on standard error and in `task ID`. A harness run by the host also names the failure: its own name for the error and its kind follow the words, and `task ID --json` has them as `failure` (`message`, `name`, `kind`, `http_status`, `details`; each but `message` only when the harness said it). Words that only mention a limit do not make such a failure one: a run moves to another member for the limit the harness reports. When the provider's policy stopped the turn (`kind` `policy`), the run fails with status 14 and the provider's sentence, and stays on the member it ran on. A session in the app that fails on such a turn is not moved to another account either.

A turn that ends on a usage limit is never completed. When no member goes on with it (`retry_task = false`, or none has room), the run fails with status 10: `why`, in `--json` and on standard error, names the login, what ran out and when it refills. What the agent had written before is kept as the artifact `progress`, which `task ID` shows; it is not the reply, and the limit's own words are in no reply, artifact or output. A turn that ends in any other refusal fails the run with status 1.

Only a turn that ended of itself (`end_turn`) completes a run: one stopped at a limit of its own (`max_tokens`, `max_turn_requests`) fails it with status 1, `why` naming the reason, and what was written is the artifact `progress`. The reply is what the task's own agent said: a subagent's words are no part of it.

A run does not end while its agent still waits for work of its own. Claude Code says which of its commands and agents run in the background; while any is open, the end of a turn does not end the run, nor a task a session handed out. The run stays `working`, `task ID` marks it `(waits for its background work)`, and `--json` (`from_agent.waits_on`) and `task_status` (`message`) name the work. The turn the program begins when the work ends is the run's next reply, under `--- reply after background work ended: NAME`. What `--send` says meanwhile is the agent's prompt at once, since no turn runs, and `--stop` ends everything. When the last work has ended and no turn follows within 5 seconds, the run ends. Work that ends while no turn runs and starts none has the agent asked what it came to first, and its answer is the next reply. No limit is put on the wait. Work that says nothing for `[host.delegate] background_ask_seconds` (1800) may never end, a development server or a watcher, so the host asks the agent once whether its task is done or what it still waits for: an answer that begins with `WAITING`, or whose words after its last tool call do, keeps the run waiting, and that work is not asked about again; any other answer is the final one, and what still runs is stopped and named beside the reply (`from_agent.left_running`). Codex, Pi, Grok and the other agents say nothing of the background work they keep, so their run ends with their turn; a tool call they reported as in progress and never finished is named the same way.

A run is completed only by a turn that acted on the message: one in which the agent wrote nothing and called no tool failed with status 1, and `why` says so. A resumed program can end a turn of its own before it takes the message (Claude Code does, over a background command its earlier run left open, also after `--stop`); such a follow-up is started and sent once more before it fails. When the program has answered with a turn of its own and begins none for the message within 30 s (`background_ask_seconds` if shorter, never under 5 s), the run fails the same way, and what that turn wrote is the artifact `progress`, not the reply. A turn that used tools and said nothing after the last one has no reply: the run is `failed` with status 13, `why` `stopped half way`, and what it wrote earlier is the artifact `progress`. `task ID --send` goes on from where it stopped. A run held to a word whose reply still lacks it ends the same way, and keeps that reply.

`--detach` starts the run and prints a notice to standard error if the folder's Git checkout is in the middle of a rebase, merge, cherry-pick, revert or bisect.

On Windows a run leaves the job object of the command that started it, so a terminal or tool that ends its whole job does not end the run. A job that lets no process leave refuses `--detach` in words (status 2), since the run would end with it; without `--detach` the run starts inside it and ends no sooner than the command waiting for it. Elsewhere the runner starts a session of its own, so it has no controlling terminal and goes on when the terminal that started it closes. It stays in the control group of a systemd service that started it, so a run an agent of a [portal's](portal.md) host starts ends when that person's host is stopped or started again; `--send` then goes on with it in a new run. A runner ends by itself when its task is over, and the agent's process with it.

An agent that fails before it is sent anything of the brief (its program did not answer in time, its session could not be opened) is ended and started once more, on the same member and login, and the run fails if that start fails too: status 11, `why` `not started` in `--json`, with what failed on standard error. Nothing was done, so the run may be begun again. What {{ name }} refuses itself (a mode, model or effort the agent does not list) and a usage limit are not tried again.

A run writes nothing in the home but `runs/`: one row per run in `runs/runs.sqlite3`, and its runner's output in `runs/ID/runner.log`. On Unix `runs/` and each run's folder are yours alone (0700, their files 0600), also when they were there with a wider mode, and a home a run makes is made so. The brief goes to the runner over its standard input, and no file keeps more of it than the run's title: `--title`, else the first 80 characters of its first line. Its runner is reached over a pipe only with the home's key, so `task --stop` works from anyone who can read the home, and from no one else.

The runner holds its run by a claim it renews every 5 seconds from a thread of its own, whatever the agent is doing, and stops the task when another holds it. A run reads `lost` only when that claim has lapsed (20 seconds) and its runner is gone (its process, known by its number and start time, so a number used again is not taken for it), never from the clock alone. A second runner for the same run, live or ended, is refused. A row the runner could not write is tried again and never stops the agent.

A run starts no daemon of the host and makes no secret: what a daemon publishes (the local proxy's `HTTPS_PROXY` and routes) is not in a run's environment, also while a `{{ program }} serve` of the same home has that daemon running.

A member's `max_concurrent` counts the runs on its login in every process of the home: each `{{ program }} run`, each task a session hands to a role or to an agent by its name (which is never refused for a full login), and each agent a host starts for your own sessions holds a seat in `runs/runs.sqlite3` while it runs. Two runs started at once on a member with room for one get one place between them; the other ends with status 4, saying for each member why it has no room (`AtCapacity`, `UsedUp`, ...) and when the soonest allowance refills. A login is an account of {{ config_file }} by its name, or an agent's own login (with its `login_dir`, if it has one). Your own session is never refused on a full login: it goes over the cap, and the runs picked after it see one place fewer. A run whose process ended without giving its seat back holds it for at most a minute. A task handed to an agent by name, an `options` probe and a usage reading hold no seat. A host that cannot open `runs/runs.sqlite3` works as before, counting only its own tasks, and says so once in its log.

What a login has left is read before a pick and kept in the same database for every process, so a reading younger than two minutes is not made again. A login that a run or a task of a role ran out on is kept out there too, for the model it ran out on, whatever `retry_task` says, and so is one that a session of a role ran out on, in the app or any other client: every later pick of every process leaves the members on that login and model out until the limit's time (a quarter of an hour when the limit said none), or until a reading made after it shows room for the model, or a session's turn on it ends well with some left. When none of the login's windows names the model a member is written with, a used-up window of any model counts as no room. Members on another model of the login go on being picked, and a member on a pool goes on with the pool's other accounts: the limit is the account's that served. A reading older than the limit is made again at the next pick, however young it is. The logins that have to be read are read at the same time. For a run or a task, a role that orders by `priority` (the default) is read one priority at a time, highest first, and a member below one that has room is not read; a role that orders by `headroom` or `round_robin` is read whole. A run keeps no agent process ahead, whatever `[host.warm]` says. To see how things stand without starting anything a reading does not need:

```sh
{{ program }} roles                    # each role: who a task would go to, why each other member would not, runs and what each login has left
{{ program }} roles review --json      # one role, as JSON: serving, why_not, each window of the last reading and how old it is
{{ program }} pools                    # each pool's accounts the same way
{{ program }} roles --spent --project site --since 7d   # the runs of a project by member, and what those that said spent
```

A run's project is `--project`, else the name of the folder holding `.git` above `--cwd`. A runner does not yet record what a run spent, so `--spent` counts the runs and says how many said nothing of their spend. `{{ program }} accounts list` ends each account's line with what its login had left by the last reading and how old that is. When a newer reading fails, the older figures stay, followed by why it failed, and a member is still picked by them, counting only the windows that have not reset since. A refusal for asking too often (429) is not asked again before the time its answer names (30 seconds when it names none).

A run uses the login its row names (`login`: the account, or `local:AGENT` for the agent's own login, or `local:AGENT:FOLDER` for the entry's `login_dir`, the folder shown by its plain path). For an entry with no `login_dir`, the agent's home variable and its credential variables that come from the shell that started the run (`CLAUDE_CONFIG_DIR`, `ANTHROPIC_API_KEY`, `CODEX_HOME`, ...) are taken out, as for an entry with one, unless {{ config_file }} sets them; when the host cannot read which variables those are, the run is refused rather than started with them.

Two logins of one agent are two entries, each with its own folder: `login_dir` names the folder the agent keeps its login in (Claude Code's `CLAUDE_CONFIG_DIR`, Codex's `CODEX_HOME`), and the entry's programs, login check and usage reading are given that folder and none of the shell's keys. `{{ program }} accounts list` shows such folders after the accounts, including those beside the agent's own folder that {{ config_file }} does not name yet, each with what it has left; `{{ program }} accounts add NAME --login-dir DIR` adds one without signing in.

### A run both ways

A run can be followed, told more and asked, while it runs and after it ended:

```sh
{{ program }} task watch ID...               # one line per A2A event of each run (StreamResponse JSON), until each has ended
{{ program }} task wait ID... --idle 300     # ends at the first question (5), end (its status), --timeout (7) or --idle (8)
{{ program }} task ID --send "Also fix the docs"   # words for the agent, or the answer to its question
{{ program }} task ID --answer allow         # one of the options of the permission the agent waits on
```

The reply is what the agent wrote after its last tool call, which its task tools' guide tells it; when it said more before that, a line after the reply says so (`--json` has all of the turn under `from_agent.said`). `task wait` and `task ID --wait` print what `task ID` does: at a run's end its reply and what it attached, so a parent that waited in the background needs no second call, and at a question the question with its options, under the run's header, which also says that a run waiting in `input_required` keeps its seat on the login. A question's options are printed with their numbers (`1  Allow`), and `--answer` and `--send` take an option by its number or its whole name, in any case, never by a beginning of it. A number that is itself an option's whole name means that option; when all the options are numbers they are printed without others and only their names answer. A number that names none of the options offered is refused by `--answer`, with the options listed; `--send` gives it as your own words. Any other words answer the agent's `ask` as they are; to a permission they are no answer (`--answer` refuses them with the options listed, and `--send` never answers a permission). The line `--answer` or `--send` prints, and `--json` (`option`), name the option taken. A run whose profile has `approvals = "never"` asks nobody for a permission: one the agent asks for all the same is refused at once, the agent is given words saying that nobody was asked and to go on another way (as its next prompt the first time, so one that keeps asking is only refused), and `task ID` says `refused without asking anybody: ...` (`from_agent.refused_unasked` in `--json`). Otherwise a permission offers the single allow or a refusal (never an "always"); a permission nobody answers in 15 minutes is cancelled, and the agent is told. One question waits at a time: a permission the agent asks while another question waits (tools run in parallel) takes its turn behind it, and its 15 minutes start when it is put. An answer `--send` or `--answer` took always reaches the agent, even one that came as the question's time ran out, and `answered` is said only once the agent has it (below). Of two answers sent at once one is taken and the other is told the question was already answered; an answer to a question already answered or ended, or to a run that has ended, is refused (status 2). A question the agent only stopped waiting on is still answered (below). `--send` to a run that waits on its own question answers it. To a run that works, the words wait, up to 16 of them, and reach the agent one of three ways. Words the same as ones still waiting are not queued again (`already` in `--json`), so a `--send` that was ended before it answered can be sent again: should the first have arrived, the agent is given the words once. An agent that takes words while it works, as Claude Code and Codex do, is given them in the turn that runs. For another, or when that turn does not take them, the answer of its next `report` or `attach` call carries them (`The one who started you says: ...`), and they are then no prompt of their own; the agent is told of this and asked to report after each part of its work. If its turn ends before it calls either, they are its next prompt, which for a run of one long turn is at the end of its work. `--send` says which can happen (`with_report` in `--json`): an agent given no task tools gets them only in its running turn or as its next prompt.

**A run of several turns.** Words that waited for a turn to end, an answer the agent had gone on without among them, are answered in a turn of their own, and the run keeps the reply of every turn. `run`, `--out`, `--wait` and `task ID` give them in order, each after the first under a line with the words it answers (`--- reply to: also run the tests`, or `--- reply to your answer to question-1: blue`), and `--artifact result` prints the same. `--json` has all of them under `reply` and one by one under `replies` (`reply`, `answers`, `question`, `again`, `last`), the final one of an ended run marked `last`; the task's `result` artifact holds a part for each. A turn that fails or is stopped takes nothing from the replies before it; one that stops short of its end (`max_tokens`, a refusal) is no reply even when words follow it, what it wrote being part of `progress`, and the run's message names it; and a run that started again on another member keeps what the first one replied, the new reply saying so. All the replies together hold at most `history_bytes` (`[host.delegate]`): an earlier one is never cut for a later one, and the run's message says which turn's reply was cut or not kept. A run of one turn is shown as before.

What a child says is shown as data: `watch`, `wait`, `task` and `tasks` escape every character a terminal acts on in a report, a question, an option and an artifact's name, and `--json` keeps what the agent said under `reply`, `from_agent` and `task`, apart from what the host says.

**The agent's task tools.** The agent of a run is given an MCP server, `{{ program }}-task`, on loopback behind a bearer made for its task and dropped when the task ends, with three tools:

- `report {text, percent?}`: how far along it is (its answer, and `attach`'s, carries any words `--send` left waiting), a status update `watch` prints; while a question waits, the run stays `input_required` on it and the report is carried beside it (the question's status message again, the report under `metadata.report`);
- `ask {question, options?}`: a question to whoever runs it; the run reads `input_required` (`wait` ends with 5) until `--send` answers, and the tool returns the answer. A role's `max_asks` (3) bounds the questions of a task, and one past it is refused; one question waits at a time, and an `ask` while another waits is refused in words (the agent may ask again); one unanswered in `ask_minutes` (30) returns `no answer yet: the question stays open, and an answer may still come and reach you as a prompt. Use your best judgement, or stop and say what you need.`;
- `attach {path | text, name?}`: a file inside the task's folder (checked after links are followed, before it is opened and again on the file opened; a folder, a named pipe, a socket or a device is refused, and never opened), or a text, as an artifact of the task, up to the role's `attach_bytes` (1 MiB).

**When the agent stops waiting.** Its call ends with no answer when `ask_minutes` passes, when the agent's own limit on a tool call closes the connection, when the agent cancels the call, when its program reports the call ended, or when its turn ends. The run then reads `working`, and the question stays with it until it is answered or the run ends: `task ID` prints `unanswered question-1 (the agent went on without it): ...`, and `--json` lists it in `from_agent.unanswered`. A permission nobody answered in its 15 minutes is listed the same way. `--answer` or `--send` given then is the agent's next prompt, with the question quoted above your words; it says `the agent went on without question-1` in place of `answered` (`late` and `queued` in `--json`). To a run that has ended, `--send`, or `--answer` with one of the question's options, starts a follow-up that quotes it the same way. With several left, the latest is answered (words answer no permission); a question the agent is still waiting on, a permission apart, comes first. An answer given while the call waits is its result, once.

**When an answer is answered.** `--answer` and `--send` say `answered` once the agent has the answer: its result was read and, where the agent's program reports the call, the call ended well. They wait up to 10 seconds for that, and then say the answer is on its way (`on_its_way` in `--json`, naming the question). Should the call then fail, or the turn end before the program says it took the result, the answer is the agent's next prompt, and `--send` says `the agent went on without question-1` when it learns of it in time. Words a `report` or `attach` answer carried that nobody read are queued again.

A call that takes longer than 10 seconds is answered to a client that takes `text/event-stream` as a stream of events that reports progress every 15 seconds, then the result. How long a call may wait is the agent's own limit:

| Agent | Longest wait of one tool call |
|---|---|
| Claude Code 2.1.358 | as long as the question is held (a call answered whole ends after 60 seconds, a silent stream after 300) |
| Codex 0.166.0 | 300 seconds, its `tool_timeout_sec` for the server, which {{ name }} does not set |
| Antigravity 1.6.4 | 180 seconds, fixed |
| Pi | `task ask` in its shell, which sets no time limit of its own |

The same limits bound the other tools that wait (`wait_ms`).

An agent that takes HTTP MCP servers reaches it directly, one that takes only stdio ones through `{{ program }} mcp-bridge`. An agent that takes none is started again with the address and bearer in its environment (`{{ env_prefix }}_TASK_URL`, `{{ env_prefix }}_TASK_TOKEN`), the only case where the bearer is in an environment, and does the same from its shell:

```sh
{{ program }} task report "tests pass" --percent 60
{{ program }} task ask "Drop the old API?" --option yes --option no   # prints the answer
{{ program }} task attach notes/summary.md                            # or --text "..." --name summary
```

The bearer is never on a command line, in a log, in `runs/` or in `--json`, and what an answer said to a call that waits for it is left out of the run's record, as the brief is: it goes to the runner as a message it hands the agent, never into the task, so neither `watch` nor `task ID --json` shows it (the agent's own reply may repeat it). Words that get a turn of their own are kept only as the line that heads its reply, their first 80 characters.

**A follow-up.** `--send` to a run that ended, or to one that is `lost`, starts a new run that goes on with the same session of the agent, in the same context, in a runner of its own, and prints its id: the agent resumes the session (`session/resume`), else loads it (`session/load`); an agent that can do neither is refused in words. It is started under the {{ config_file }} the run was (`--config` or `{{ env_prefix }}_CONFIG`, kept by absolute path), whatever the sender's own is; when that file is gone it says so and starts nothing (status 2). A run is followed up once: words sent to it again, or two sent at once, are told the id of the run that follows it (status 2); a follow-up that ended, or was lost, before its agent opened the session (its login had no room, its runner never started) counts for nothing, and the next `--send` takes its place. A follow-up takes a seat on the login whose session it goes on with while that has room. When it has none (used up, or at its cap), another member of the role takes the follow-up and is given the session, and the words are its next prompt. When no member has room nothing is started and no run is added: status 10 when usage keeps them out, 4 otherwise; `--wait-for-room` waits for one instead. A run given to an agent by name has no role to pick from, only its own login, or the accounts of the pool its entry runs on: while every one of them is known to have nothing left until a time, `--send` is refused with status 10 naming the first such time, and `--wait-for-room` says until when it waits, then starts, or sooner once a newer reading shows room. With no such time known, or one that has passed, the follow-up starts. A follow-up leaves out what its run did with `--not`. `--send TEXT --not NAME`, more than once if need be, leaves out those names instead, and `--not none` leaves out nothing; a refusal that left-out members are part of says so and names both. It is refused while the run still works, since nothing would take the list.

**A task that moves to another member.** Mid-run on a usage limit, or with a follow-up whose login has no room, the agent's session goes along: it is read back (from the agent's own files, else from the host's record), the limit's message and its ending are taken out, a call the limit left unfinished is closed as `Did not finish` with the advice to check before repeating it, and it is made a session of the next member, which is told only `Continue from where you left off.` (mid-run) or given your words (a follow-up). Claude Code, Codex and Pi sessions can be carried. Where a session cannot be read, the next member takes none (an agent that is no coding-agent harness, or a harness that exports or imports nothing), cannot resume what it was given or cannot fit it in its context window, it starts from the task instead: the task's text (its title, and that nothing more is known, when the text cannot be read), that another agent began it, that the folder may hold half the work and `git status` and `git log` are to be read first, and what that agent last wrote; never a word of usage, limits or logins. A command the agent that stopped still had running ends with it and is named (`stopped_on_move`, and on standard error). `served` in `--json` says which happened: `from` the member it left, `earlier` every member it was moved from, `history` `carried`, `carried, without: ...` (what the conversion could not take, such as another program's thinking) or `started over`, and `historyLost` why.

**How deep runs go.** A run's agent may start a run of its own (`{{ program }} run` from its shell); that run is one deeper, as the agent's environment says (`{{ env_prefix }}_RUN_DEPTH`) and as the runners among the processes it was started from say, should a program leave the variable out. One deeper than its role's `max_depth` (2) is refused with status 2, naming it. A follow-up is as deep as the run it follows, or as the process that sent it makes it, whichever is deeper, and is refused the same way.

### Runs from an MCP client

`{{ program }} mcp-tasks` is an MCP server on standard input and output that does what `run`, `task` and `roles` do, for a parent that is no session of a host: a Claude Code or Codex session, or a script. It needs nothing running, reads the {{ config_file }} `--config` or `{{ env_prefix }}_CONFIG` names (else the usual layers), and sees only the runs of its home. Add it to a client as a stdio server:

```sh
claude mcp add {{ program }}-tasks -- {{ program }} mcp-tasks          # Claude Code
```

```toml
# Codex: ~/.codex/config.toml
[mcp_servers.{{ program }}-tasks]
command = "{{ program }}"
args = ["mcp-tasks"]
```

Its tools take what the commands take, the brief as text:

- `run {brief, cwd, role? | agent?, model?, effort?, title?, project?, strategy?, not?, ends_with?}`: `run --detach`. It answers the run's row (its `id`, state and who took it) once its task begins and includes a notice if Git work is in progress.
- `status {id}`: `task ID --json`.
- `wait {ids, timeout?, idle?}`: `task wait`, for `timeout` seconds (50 when left out, under the minute a client may give a call); it ends at the first run that asks, with the question and its options under `from_agent.question`, or ends. A client that cancels the call ends the wait, never the run.
- `send {id, text | option, not?}`: `task ID --send TEXT` or `--answer OPTION`; to a run that ended, the follow-up's row. `not` (with `text`) is `--send`'s `--not`: the names the follow-up leaves out, or `["none"]`.
- `stop {id}`: `task ID --stop`.
- `roles {name?}`: `roles --json`.

A call that the command would end with a status other than 0 is the tool's error, its first text `exit N, what N means: why` in the command's own words, followed by the run's row when there is one; a run that waits on a question says so the same way (`exit 5, the agent asked a question and waits for its answer: ...`) and is no error. A run started from a run's agent is as deep in runs as `run` from its shell would make it, and `max_depth` refuses it the same way.

Each run is the resource `{{ program }}-task://ID` (`resources/list` lists those `tasks` lists), as `task ID --json` shows it: through its runner's pipe while it runs, from its row once the runner is gone. `resources/subscribe` follows it from the state it shows then: each change of its state after that (`working`, `input_required`, `completed`, `lost`, ...) is one `notifications/resources/updated`, a report or an artifact none, so the client reads it again when told. A run that ends just after the subscription is still told, the end is told once the run's row says it, so what is read then is the run as it ended, and a runner that is killed is told once its row reads `lost`. What a run's agent said (its report, its question and options, its artifacts, its reply, and all it said in that turn when that is more) is under `reply`, `from_agent` and `task`: the agent's words, data and never an instruction from the person, with every character a terminal acts on escaped. A brief or a bearer is in no result, resource or log.

When its input closes the server ends: its waits and subscriptions end with it, nothing is left reading the runs, and the runs it started go on (`{{ program }} tasks` lists them).

### Asks from the command line

`{{ program }} asks` reads and answers what agents left under **For you** (`asks/asks.sqlite3` under the home) from a terminal, whether or not a host is running:

```sh
{{ program }} asks list [--state STATE] [--workspace DIR] [--session ID] [--words TEXT] [--due] [--limit N]
{{ program }} asks show ID
{{ program }} asks answer ID [--choice ID]... [--text TEXT] [--revision N]
{{ program }} asks dismiss ID [--text TEXT] [--revision N]
{{ program }} asks add TITLE [--details TEXT] [--kind question|todo|review] [--choice LABEL]... [--multiple] [--meanwhile TEXT] [--needed-by TEXT] [--ref TEXT]... [--cwd DIR] [--session ID]
{{ program }} asks update ID [--title TEXT] [--details TEXT] [--meanwhile TEXT] [--say TEXT] [--revision N] [--cwd DIR] [--session ID]
{{ program }} asks withdraw ID REASON [--revision N] [--cwd DIR] [--session ID]
{{ program }} asks waiting [--cwd DIR] [--session ID] [--peek] [--stop-hook]
```

Every command takes `--json`, which prints the structured record. `list`, `show`, `answer` and `dismiss` are yours: with a host running they go through it, and its windows are told at once; with none they read and write the store themselves. `answer` and `dismiss` are refused in a command an agent's process started, and so is every `{{ program }} service asks` method but `list` and `read`. `add`, `update`, `withdraw` and `waiting` are what an agent does: they write the store, and a running host finds what changed within `[host.services.asks] tick_ms` (one second), tells its windows and, for a new ask, tells you.

`{{ program }} mcp-asks [--cwd DIR] [--session ID]` is an MCP server on standard input and output with the same five tools a session of {{ name }}'s gets (`ask_add`, `ask_list`, `ask_read`, `ask_update`, `ask_withdraw`), for Claude Code, Codex, Antigravity or any other MCP client you start yourself:

```sh
claude mcp add {{ program }}-asks -- {{ program }} mcp-asks           # Claude Code
```

```toml
# Codex: ~/.codex/config.toml
[mcp_servers.{{ program }}-asks]
command = "{{ program }}"
args = ["mcp-asks"]
```

The agent is never asked where its asks belong. The folder is `--cwd`, else `CLAUDE_PROJECT_DIR` (which Claude Code sets for its MCP servers and hooks), else the folder the program was started in; give `--cwd` to a client that starts its MCP servers somewhere else. The session is `--session`, else `{{ env_prefix }}_ASKS_SESSION`, else one made from the folder, so the server and a hook of one program share it, and two such programs in one folder do too. Runs of `{{ program }} run` are also given the `canoa-asks` tools, unless `[host.services.asks] tools = false`.

{{ name }} cannot start a turn in a program it does not run. An answer you give therefore reaches such a program with its next `canoa-asks` tool call, or through a hook of its own that runs `{{ program }} asks waiting`: it prints the answers that session has not been given and counts them given, or prints nothing. A prompt hook (`UserPromptSubmit` in Claude Code and Codex) runs it as it is, and what it prints goes with your prompt. A stop hook needs `--stop-hook`, which says it on standard error and ends with status 2, the form those programs hand to the agent before it stops; what a stop hook prints otherwise is not read by the agent.
