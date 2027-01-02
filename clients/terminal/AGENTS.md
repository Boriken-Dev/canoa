# canoa_terminal

Standalone Dart application. Run `dart run bin/canoa_tui.dart [--plain] PROGRAM [ARG ...]` here.
The executable and its arguments are the person's choice. The process inherits the
current directory and environment. Its standard streams carry one local ACP conversation.

Build the standalone `-tui` executable with `python app/tool/build.py terminal` from the repository root.
The target uses the pinned Dart SDK and resolves this package's lockfile offline by default.
Place the executable beside the host or on PATH. The host with no command starts this client when both
streams are terminals, or with `--plain` on pipes. It passes its own path as `--host` and forwards
`--agent NAME` and `--resume [ID]`. Run the host with `ui` for the desktop app.

Drawing, keys and the run of the program are `caney_tui`. `TerminalProgram` owns the
terminal: raw mode, bracketed paste, resize, and putting the modes back however it ends.
`NO_COLOR` turns off styling. Chat text and diffs use the terminal's default colours,
with bold, dim and reverse video for emphasis.
`TERM=dumb`, an output that is not a terminal, and `--plain` print plain lines and do not
touch the console modes. A plain line is the typed text and then Enter. When the input ends, the
run waits for the answers still coming and ends with 0. A question nobody can answer any more is
refused, and the run then ends with 2.

Ctrl+D exits with an empty message. Ctrl+C stops the active turn, clears an idle draft,
or exits when both are empty, and exits when pressed again for an agent that does not stop.
Alt+Enter and Shift+Enter insert a newline. Enter while the agent works queues the message and
the waiting lines stay on screen. Alt+S sends the draft now into the running turn; when the
agent cannot take it, the words say so and the draft stays. Alt+U takes the last waiting
message back into an empty draft. Esc stops the turn and keeps what waits. Up on the first
row and Down on the last row walk this conversation's own messages; between those rows they
move in the draft. A paste of many lines is one line that says how many, and Enter sends it
whole. When the terminal reports loss of focus, a finished turn or a new question sends
one notice. `--quiet` disables these notices. Alt+E gives the terminal to the editor named in `VISUAL` or `EDITOR`, then reads
its draft back. Arguments and quoting are accepted. The full permission
goes into history. Its options take keys after 700 ms of quiet; earlier input stays in the
draft, and Enter in that quiet time becomes a new line. A paste never answers a question.
If the options do not fit, enlarge the window. Pick a number or use the arrows, then press
Enter. Esc stops the turn. An edit shows the lines it removes and adds, with a few lines
around them; the rest are counted. F4 writes a truncated preview's whole available
change to the transcript. A change too long to compare says so. A permission
another window answered first closes here, with a line that says so. Answering it here
settles it there.

## What stays in this package

- `lib/chat.dart` draws one attached session through the program's screen. `press(Stroke)`
  sends, stops or chooses. `exits(Stroke)` is whether that key ends the program. `Choice`
  is the question and `InputLine` is the prompt. `visibleRequest` spells hidden characters
  before the chat session prepares a permission. `markdown` and `tr` are the text.
- `lib/keys.dart` resolves a launch's effective key table and translates strokes for the shared pieces.
  The host's `config/get` supplies `[shortcuts]` for `stop_turn_esc` and `show_changes` and
  `[terminal_shortcuts]` for the other configurable IDs. The direct agent uses defaults.
  Bad overrides keep their defaults and appear together in one startup line. Plain input
  still submits each line with Enter.
- `lib/pictures.dart` recognizes one dropped picture path or file URI and reads the clipboard
  with PowerShell, `wl-paste` or `xclip`, or `osascript`. Images use the shared ACP attachment
  type and limits. The draft marker controls what is attached, including after recall or unqueue.
- `bin/canoa_tui.dart` starts the agent, and says in words when it cannot. The exit code is
  not 0. The child is stopped after the terminal is put back.
- `tool/tmux/` tries the compiled program in a real terminal: `stream_and_resize.sh`,
  `ctrl_c.sh` and `leaving.sh`, each with a folder that holds the program as `tui` and the
  stand-in agent `agent.py`, on a system with tmux and Python 3. They print what the terminal
  shows and use a tmux server of their own (`tmux -L canoatry`).

With no program, it runs `canoa link` (`canoa` beside this executable, else on `PATH`;
`--host PROGRAM` names another) and opens a session in the current folder. `--agent NAME`
chooses the host's entry. One agent, or the one this folder last used in the host's own
history, skips the list. `--resume` and `--resume ID` open an earlier session of this folder,
newest first, by title and time. The id is the host's or the agent's. Plain mode prints a
list once, as numbered lines. A number and Enter chooses. Esc, Ctrl+C and Ctrl+D leave.
Closing the terminal closes the link. The host goes on.

Typing `/` lists that agent's commands, and Tab completes the marked one, or the first.
`@` lists files of the folder: through the host for one of its sessions, otherwise from
the folder itself. Twenty are shown and the rest are counted. A digit stays in the draft.
The model, the mode and what is left of the usage are one line under the prompt, when the
agent has said them. Plain mode prints a completion list once, as numbered lines.
The agent's plan is a numbered checklist (done, in progress, to do, cancelled) drawn again
while its steps change. It is written into the history once when the plan ends or the steps
change as a whole. A status change alone stays on the checklist. Plain mode, which cannot
redraw, also writes the first look.
`/model`, `/mode` and each other session option except an agent open a numbered list of what
the session offers, and the choice goes through the session. An agent command of the same name
is the one listed. `/help` lists the keys and these commands. `/keys` always lists the active
bindings and their configurable IDs. `/new` and `/resume` open another
conversation on the same host link; without the host they say so. Each conversation starts with
a finished line, so plain mode shows the change. Esc closes that list and does not stop the turn.
`/sessions` or Alt+O lists open conversations with the ones that need an answer first.
`/close` or the list's Close a conversation action ends one. Switching leaves the other
conversations, their drafts and their turns open. A background question gets one notice and
bell, unless quiet, and counts under the prompt. The host keeps shared conversations when
the terminal leaves. Its other conversations end when their links close.
`lib/open_conversations.dart` holds the order and tracks attention without drawing.
`lib/conversation_picker.dart` draws and handles the numbered list in both modes.
`/open` offers the desktop app and the host's web page for the shared session on screen.
The terminal stays attached and keeps its own queue. `lib/conversation_handoff.dart` reads
the running host's web address from `@hello` and the phone address from the ask notifier.
`/foryou` opens the host's For you list. Its waiting count and new-item notices follow the
host's pushes. `lib/for_you.dart` draws the list, the item and its actions using the shared
asks model. The picker and answer text have their own input, with numbered lines in plain mode.
`/subagents` lists the current conversation's children as a tree, with waiting tasks first
among siblings. Enter reads a child and Esc returns. S stops a host task and T also stops
its descendants. Plain mode prints the numbered tree, and `/subagents 2` reads the second
entry. `lib/subagents.dart` draws the rows and reader from the shared child models.
`lib/host_session.dart` opts in to delegated tasks and routes their events and requests.
`/usage`, `/accounts` and `/roles` read the host's accounts, usage and roles through the
shared `canoa_client` models and control wrappers. `/usage` (`lib/usage_panel.dart`) shows
cached limits at once with the conversation's account first, refreshes each account in parallel
via `usage/read`, formats refill times in local time and key spending where reported, and never
draws unreported limits as 0% or full. `/accounts` (`lib/accounts_panel.dart`) lists account
states, agents and where to sign in, and switches the conversation's account through
`history/account` where allowed. `/roles` (`lib/roles_panel.dart`) lists each role's serving
member and skip reasons and starts a new conversation via `roles/resolve` and `roles/bind`.
`roles/moved` prints one line, `roles/ask` asks like a permission and closes on
`roles/withdrawn`, and the status line names what is left of the tightest limit only once low
by `[usage] warn_permille`.
Finished prose wraps at spaces while keeping styles and hanging indents; code blocks and single
overlong words stay whole for copying. `/copy` copies the agent's last Markdown reply and
`/copy code` copies its last code block via base64 OSC 52 (plain mode says it needs a terminal).
`CompletionList`, `statusLine` and `NumberedList` are the shared terminal pieces.

`lib/args.dart` reads the flags. `lib/host_session.dart` opens the link, the agents and the
sessions. `lib/host_run.dart` is the list and the conversation.

Run `dart pub get --offline`, `dart analyze` and `dart test -j 1`.
Set `CANOA_TEST_AGENT` to the host's `stdio_agent` example for the process test.
`CANOA_TEST_TUI` optionally names a compiled executable for the process tests.
`CANOA_TEST_HOST` names a built `canoa` for the link tests, with `examples/stdio_agent` beside it.
