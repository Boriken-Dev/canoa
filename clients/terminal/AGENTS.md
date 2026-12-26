# canoa_terminal

Standalone Dart application. Run `dart run bin/canoa_tui.dart PROGRAM [ARG ...]` here.
The executable and its arguments are the person's choice. The process inherits the
current directory and environment. Its standard streams carry one local ACP conversation.
The program owns the terminal while it runs. Ctrl+D exits with an empty message.
Ctrl+C stops the active turn, clears an idle draft or exits when both are empty,
and exits when pressed again for an agent that does not stop.
Alt+Enter and encoded Shift+Enter insert a newline.
Up and Down recall drafts. The full permission goes into history. Its options take
keys after 700 ms of quiet. Earlier input stays in the draft. If the options do
not fit, enlarge the window. Pick a number or use the arrows, then press Enter.
Esc stops the turn.

## lib/renderer.dart

- `Renderer(void Function(String) write, Size size, {bool color = true})` with mutable `size`
  (`(columns: int, rows: int)`, both positive). Call `start()`, then
  `draw(Iterable<Line> finished, Iterable<Line> live)` per frame and `restore()`
  on exit. Supply each finished line once and the whole live area every time.
  `height(Iterable<Line>)` counts wrapped rows at this width. The last screenful
  of live rows fits. The sink receives synchronized VT output.
- `Line = List<Span>`, `Span(String text, [Style style = Style.normal])`.
  Pass plain text. `clean(String) → String` strips controls, terminal sequences
  and direction marks. LF and tab are layout input. `cells(String) → int`
  takes one grapheme. `oneRow(String, int columns) → String` clips labels.
- `disclose(String) → String` spells out hidden characters in questions.
  The program disables colour for `NO_COLOR` or `TERM=dumb`.

## lib/keys.dart and lib/console.dart

- `shortcuts` lists the `ShortcutSpec` records (`id`, `what`, `keys`, `reserved`)
  used in the hints.
- `keys(Stream<List<int>>) → Stream<Stroke>` decodes UTF-8 and VT input.
  A stroke is `(key: Key, text: String)`. Bracketed paste is one stroke.
- `Composer.press(Stroke) → String?` returns a submitted prompt. `before`
  and `after` meet at the insertion point. `Choice.press(Stroke, int count) → int?`
  returns a confirmed zero-based option. Use a fresh Choice per question.
- `rawConsole() → void Function()` returns the function that restores the
  console modes. `consoleBytes() → Stream<List<int>>` uses one cancellable
  Windows console reader or standard input. Cancel the subscription before
  restoring the modes.

## lib/chat.dart

- `Conversation(ChatSession session, Renderer screen)` draws one attached
  session with `draw()`. Call it after changes and resize. `press(Stroke) → Future<void>`
  sends, stops or chooses through the session. Use `exits(Key)` before dispatch.
- `visibleRequest(AcpPermissionRequest)` marks controls in question text before
  the chat session prepares the permission for display.
- `markdown(String) → Iterable<Line>`, `tr(String key) → String` (Spanish for
  an es locale, English otherwise).

Run `dart pub get --offline`, `dart analyze` and `dart test -j 1`.
Set `CANOA_TEST_AGENT` to the host's `stdio_agent` example for the process test.
`CANOA_TEST_TUI` optionally names a compiled executable for the process tests.

`tool/tmux/` tries the compiled program in a real terminal: `stream_and_resize.sh`, `ctrl_c.sh` and `leaving.sh`, each with a folder
that holds the program as `tui` and the stand-in agent `agent.py`, on a system with tmux and Python 3. They print what the terminal shows
and use a tmux server of their own (`tmux -L canoatry`).
