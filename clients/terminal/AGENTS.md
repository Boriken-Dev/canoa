# canoa_terminal

Standalone Dart application. Run `dart run bin/canoa_tui.dart [--plain] PROGRAM [ARG ...]` here.
The executable and its arguments are the person's choice. The process inherits the
current directory and environment. Its standard streams carry one local ACP conversation.

Drawing, keys and the run of the program are `caney_tui`. `TerminalProgram` owns the
terminal: raw mode, bracketed paste, resize, and putting the modes back however it ends.
`TERM=dumb`, an output that is not a terminal, and `--plain` print plain lines and do not
touch the console modes. A plain line is the typed text and then Enter.

Ctrl+D exits with an empty message. Ctrl+C stops the active turn, clears an idle draft,
or exits when both are empty, and exits when pressed again for an agent that does not stop.
Alt+Enter and Shift+Enter insert a newline. Up and Down recall drafts. The full permission
goes into history. Its options take keys after 700 ms of quiet; earlier input stays in the
draft, and Enter in that quiet time becomes a new line. A paste never answers a question.
If the options do not fit, enlarge the window. Pick a number or use the arrows, then press
Enter. Esc stops the turn.

## What stays in this package

- `lib/chat.dart` draws one attached session through the program's screen. `press(Stroke)`
  sends, stops or chooses. `exits(Stroke)` is whether that key ends the program. `Choice`
  is the question and `InputLine` is the prompt. `visibleRequest` spells hidden characters
  before the chat session prepares a permission. `markdown` and `tr` are the text.
- `bin/canoa_tui.dart` starts the agent, and says in words when it cannot. The exit code is
  not 0. The child is stopped after the terminal is put back.
- `tool/tmux/` tries the compiled program in a real terminal: `stream_and_resize.sh`,
  `ctrl_c.sh` and `leaving.sh`, each with a folder that holds the program as `tui` and the
  stand-in agent `agent.py`, on a system with tmux and Python 3. They print what the terminal
  shows and use a tmux server of their own (`tmux -L canoatry`).

Run `dart pub get --offline`, `dart analyze` and `dart test -j 1`.
Set `CANOA_TEST_AGENT` to the host's `stdio_agent` example for the process test.
`CANOA_TEST_TUI` optionally names a compiled executable for the process tests.
