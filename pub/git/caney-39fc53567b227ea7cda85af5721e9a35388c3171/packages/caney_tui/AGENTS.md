# caney_tui: API header

A program in a terminal, in plain Dart: no Flutter, no `dart:ui`. One library, `package:caney_tui/caney_tui.dart`. The words on the screen are the app's. Chord text is `package:caney_core/chords.dart`, the same text `ShortcutTable` reads, so one file of overrides serves both.

`example/main.dart` is a whole program: a list to choose from, a line whose entries stay on the screen, the help of a `KeyTable`, and leaving.

## Drawing

```dart
typedef TerminalSize = ({int columns, int rows});

String clean(String text);
String disclose(String text);
int cells(String cluster);
String oneRow(String text, int columns);
int rowsOf(Iterable<Line> lines, int columns);

enum Style { normal, bold, dim, italic, code, warning, cursor,     // SGR 0, 1, 2, 3, 36, 33, 7
    added, addedPart, removed, removedPart }                     // 32, 7;32, 31, 7;31
final class Span { const Span(String text, [Style style = Style.normal]); }
typedef Line = List<Span>;

final class Renderer {
  Renderer(void Function(String text) write, TerminalSize size, {bool color = true});
  Renderer.plain(void Function(String text) write,
      {TerminalSize size = (columns: 80, rows: 24),
       Duration settle = const Duration(milliseconds: 300)});
  TerminalSize size;
  void start();
  void restore();
  void draw(Iterable<Line> finished, Iterable<Line> live);
}
```

- **`clean`** takes out terminal sequences, other controls and direction marks. A tab and a line feed stay.
- **`disclose`** spells every character that draws nothing, or nothing known, as `<U+XXXX>`: every `Cc` (a tab and a line end too), every `Cf` (a variation selector and a joiner too, including one that belongs to an emoji), private use, `Default_Ignorable_Code_Point`, U+2028 and U+2029. This is not `showHidden`, which leaves a tab, a line end, and a joiner or selector that belongs to a character, and does not spell private use. A name uses `oneLine`, which collapses; **`oneRow`** clips to `columns` by grapheme width after `clean`, and a tab or a line feed is a space.
- **`cells`** is the columns of one extended grapheme. An ambiguous width is narrow. A combining mark is 0. An emoji presentation, a keycap and an emoji with a variation selector are 2.
- A **line** is spans. The renderer wraps on spaces, keeps a hanging indent (`• `, `> `, `1. ` and the same family; the bar of a line that begins with `│ ` is drawn on each of its rows) and will not split a grapheme. A **finished** line wider than the window is written whole and the terminal wraps it: a copy of it has no line end of ours, and a new width wraps it anew. So it breaks inside words, and a paragraph that was live changes its breaks as it is finished. A finished line with one of those marks is still broken by the renderer, for its indent; an app that wants breaks of its own in another passes rows that fit. Pass each finished line on the frame it joins the history, not again. Pass the whole live area every time. **`rowsOf`** is how many rows live lines take at `columns`, by the same wrapping, for an app that has to know whether they fit.
- **`color: false`** still writes movement and erase, and writes no colour. **`Renderer.plain`** writes no sequence at all: for a screen reader, `TERM=dumb`, or an output that is not a terminal. Finished lines are written at once, as cleaned text and a line feed. A live line is written once it has not changed for `settle` (300 ms), and only when that text was not among the live lines written last. Nothing is erased. `start` does nothing. `restore` drops a live line that has not been written yet.
- **`start`** on a terminal turns bracketed paste and focus reports on and hides the cursor. **`restore`** puts the modes back. Call both. `size` may be replaced between frames; the next `draw` clears the old rows.

## Keys

```dart
final class Stroke {
  const Stroke.typed(String text);    // pasted false, chord null
  const Stroke.pasted(String text);   // pasted true, chord null
  const Stroke.chord(Chord chord);    // text ''
  const Stroke.focus(bool focus);     // text '', chord null: the terminal's window came to the front, or left it
  final String text;
  final bool pasted;
  final Chord? chord;
  final bool? focus;
}

Stream<Stroke> strokes(Stream<List<int>> input);
```

- UTF-8 may arrive split. A lone Escape waits 40 ms, then it is `Esc`. An unfinished sequence is dropped after 100 ms. A paste bracket (`CSI 200~` … `CSI 201~`) is one `Stroke.pasted`, and CR or CRLF inside it is a line feed. A release (`:3`) is nothing. A press and a repeat are the chord. A pause of the stream drops what had begun.
- A byte 0 is Ctrl+Space. A byte 1 to 26 is Ctrl and that letter, except the bytes a terminal sends as Backspace, Tab and Enter (Ctrl+H, Ctrl+I, Ctrl+J, Ctrl+M). Escape then a character is Alt and that key. Tab, Shift+Tab, Page Up, Page Down, F1 to F12, and the arrows, Home, End, Delete, Page Up and Page Down with Shift, Alt, Ctrl or Command, come from the CSI modifier (1, then shift, alt, control and meta as bits), from SS3, from CSI-u and from `27;modifier;key~`. Any key `Chord` can name. A Ctrl+C is `Chord('C', control: true)`. A Ctrl+D is `Chord('D', control: true)`.

## A key table

```dart
final class KeySpec { const KeySpec({required String id, required String what, required String keys}); }

final class KeyTable {
  static const none = 'none';
  KeyTable(Iterable<KeySpec> specs, {Map<String, String> overrides = const {}});
  List<KeySpec> get specs;
  List<String> get rejected;
  String? idOf(Stroke stroke);
  String keys(String id);
  List<({String keys, String what})> get help;
  KeySpec? takenBy(String keys, {String? except});
}
```

- **`none`** is the same text as `ShortcutTable.none`. An override map can be handed to both. `Mod` is Ctrl here: a terminal is not asked which machine it is.
- A blank override keeps the default. `none` clears the keys. Text that is not a chord is rejected and the default stays. An unknown id is rejected. `rejected` is those ids. A default that is not a chord, or two specs with one id, throws `ArgumentError`.
- **`idOf`** is the shortcut the stroke runs. The later spec wins when two share a chord. Typed or pasted text runs nothing, except typed text of one character when a shortcut is that key alone (`J`, `/`). A paste never does. `12` is not a shortcut.
- **`keys`** is the text to show, the person's own writing with `Mod` written `Ctrl`, or empty when the shortcut has no keys or the id is not here. **`help`** is `(keys, what)` in spec order, for a help sheet. A shortcut with no keys is left out.
- **Unreachable**: a chord no terminal sends as itself is left out of `help`. Command; Ctrl+I, Ctrl+M, Ctrl+J and Ctrl+H with no other modifier; Ctrl+Shift and a letter (Alt too); Ctrl with a digit or a mark (`, . /` `` ` `` `=` `-`). An override that is unreachable is rejected and the default stays. The chord still matches in `idOf`. Ctrl+C and Ctrl+D are reachable.
- **`takenBy`** is the other spec that has those keys, the first one, or null when they are free or not a chord.

## Pieces

No layout. Each draws its own lines and takes one stroke.

```dart
final class Choice {
  Choice(List<String> labels);
  int? selected;
  int? press(Stroke stroke);     // the marked row when Enter confirms it, otherwise null
  List<Line> lines();            // '> 1  label' on the marked row, '  1  label' on the others
}

final class InputLine {
  InputLine({String prompt = '', List<String> history = const []});
  final String prompt;
  String before;                 // before the cursor
  String after;
  String get text;               // before + after
  void clear();                  // the draft, gone; the history stays
  void replaceFrom(int start, String text);   // what is before the cursor from start on, replaced
  String? press(Stroke stroke, {bool confirm = true});  // the text Enter confirmed, or null
  List<Line> lines();            // prompt, text, and the cursor cell
}

final class PickItem<T> {
  const PickItem(T value, {required String label, String detail = '',
      List<String> keywords = const [], String? group});
}

final class PickList<T> {
  PickList(List<PickItem<T>> items, {String prompt = '', String nothing = '', T? at});
  String get query;
  PickItem<T>? get marked;
  set items(List<PickItem<T>> items);
  PickItem<T>? press(Stroke stroke);    // the one Enter picked, or null
  List<Line> lines({required int columns, int rows = 10});
}

final class CompletionList<T> {
  void offer(String? token, [List<PickItem<T>> items = const [], int more = 0]);
  bool get open;
  PickItem<T>? get marked;
  ({bool used, PickItem<T>? accepted}) press(Stroke stroke);
  List<Line> lines({required int columns, int rows = 8});   // none when not open
}

final class NumberedList<T> {          // plain lines
  NumberedList(List<PickItem<T>> items, {required String again, int rows = 20});
  set items(List<PickItem<T>> items);
  PickItem<T>? press(Stroke stroke);   // the one whose number Enter confirmed, or null
  List<Line> unwritten();              // for the finished lines; empty until there is more to say
}

final class StatusPart { const StatusPart(String text, {Style style = Style.normal, int priority = 0}); }
List<Line> statusLine(Iterable<StatusPart> parts, {required int columns});   // one line, or none

({List<Line> lines, bool whole}) diffLines(TextDiff diff, {required int columns, int? rows, int? around = 3,
    String? path, DiffWords words = const DiffWords()});
class DiffWords { const DiffWords(); /* none, folded(count), more(count, changed), ...: extend it for another language */ }
```

- **`Choice`**: digits and the arrows move the mark. Enter confirms it. One stroke does one of those, so a repeat never both moves and confirms. A whole number typed in one stroke counts (`12` marks the 12th). A paste does not. Up from nothing marks the last row. The marked row is `Style.cursor`. `selected` is null until something is marked. Enter then returns null.
- **`InputLine`** copies `history`. Enter confirms when the text is not only space, appends it to the history and clears the draft. Alt+Enter and Shift+Enter break the line, and so does Enter with `confirm: false`, for while the app cannot take the text. Left and Right move a grapheme; Ctrl+Left, Alt+Left and Alt+B move a word, and Ctrl+Right, Alt+Right and Alt+F the other way. Home and Ctrl+A go to the start, End and Ctrl+E to the end. Backspace and Delete erase a grapheme. Ctrl+W erases the word before, Ctrl+U back to the start, Ctrl+K on to the end. Tab inserts a tab. Up and Down recall the history and put the draft back. Typed and pasted text is inserted. Anything else is ignored. The cursor cell is a space at the end or before a line break, otherwise the grapheme under it, in `Style.cursor`.
- **`PickList`** is `Choice` for a list too long to number: what is typed or pasted narrows it, digits too, by the rules of `package:caney_core/search.dart` (`SearchWords.best`, then `inGroups`), which are the command palette's. The mark begins on `at`, and goes to the first row when the text changes. Up and Down go round; Page Up and Page Down move by the rows last drawn and stop at the ends. Enter picks the marked one. Tab, and Enter with a modifier, do nothing. Everything else is `InputLine`'s, for the text looked for. **Escape is the app's.** Setting `items` keeps the mark on its value (`==`) while that is still found.
  `lines` is the text looked for, then at most `rows` rows (one at least), each clipped to `columns`: a heading in `Style.bold`, the marked row in `Style.cursor` behind `> `. The marked row is always shown. When not all fit, the last of the rows is `3-9 / 40`. `nothing` is the app's word for when none is found.
- **`CompletionList`** is what may complete the word being written. It reads no line and looks nothing up. The program finds the word and `offer`s what it has for it, at once or late (an answer for a word since changed is the program's to drop); a null `token` is no word. Ask it before the `InputLine`:

  ```dart
  final (:used, :accepted) = offers.press(stroke);
  if (accepted != null) input.replaceFrom(wordStart, accepted.value);   // the value is the text to insert
  if (used) return;
  ```

  While `open`, Up and Down move the mark and go round, Tab accepts and closes, Escape closes until `token` changes. **Enter is not used**: the program sends the line, or accepts `marked`. Closed, it uses nothing, so Tab and the arrows are the line's again. The mark stays on its value (`==`) while that is offered, if the person moved it or the token is the same; otherwise it is the first. Items keep the order given, those of one `group` together. `lines` is drawn as `PickList`'s, with the details in one column; `more`, how many the program left out, is in the count of the last row (`1-8 / 40`).
- **`NumberedList`** is for plain lines, in the place of the other three: rows `1  label  detail`, each written once. Add `unwritten()` to the finished lines of every frame. A number and Enter answers, for an item on another page too. A number that is not in the list, and words nothing has, write `again` and the question stays. Words and Enter list the items that have them, in their order. Enter alone writes the next page of `rows` items, and the first after the last. **An item's number is the same on every page and in every search.** Setting `items` writes them again only when a row changed. Nothing is clipped. For a completion in plain lines, give it the items offered and do not ask it for strokes: the line is the message.
- **`statusLine`** is `parts` in order on one row, ` · ` between. When they do not fit, the one of the lowest `priority` is left out, the later of equals, until they do; the last one left is cut. Parts without text are passed over, and none at all is no line. Colour is not read aloud nor always shown, so a part says in words what its style means. Plain lines write a live line again at each change: leave it out there and write it when asked.

### A difference

`diffLines` draws what `compareTexts` or `readDiff` of `package:caney_core/diff.dart` gives, for a person who says yes to it. One call for each file.

```dart
final change = diffLines(compareTexts(before, after), path: path, columns: size.columns, rows: 30);
change.lines;    // with the question, or for the finished lines
change.whole;    // false: offer a key that writes diffLines(...) without rows into the history
```

```text
│ lib/a.dart
… 12 lines the same
│   void main() {
│ -   run(1);
│ +   run(2);··
│   }
… 40 more lines, 6 changed
```

- **Behind `│ ` is the text's own, and nothing else**: `+ `, `- `, two spaces for an unchanged line, `@@ ` for what a unified diff says itself (the heading of a part, a mode change, `Binary files ... differ`). The bar is on every row of a wrapped line, so no text can look like the program's. What has no bar is from `words`, in English unless the app extends `DiffWords`. `path` and a file's names in a unified diff are behind the bar, in bold.
- **Nothing is left out without a word**: folded runs, what a unified diff leaves out, a comparison not done (`tooLarge`), not line by line (`rough`), or only the start of a diff (`cut`; first, before the lines). A larger comparison is asked for with `DiffLimits`.
- **What is not seen is drawn**: a tab as `→` and three spaces, spaces at the end of a line as `·`, and every space where only spaces differ. All else is spelled as `disclose` does, and so is every space that is not the usual one (U+00A0). A line end that changed, an added line that ends in another way than the one above it, and a last line without a line end are said under the line.
- **`rows`** is about how many rows all of it takes at `columns`, head and last line included; a head that is longer alone is not cut. One line takes at most a quarter of them, and the rest of it is counted in characters. Null is everything. It does not follow a resize: call it again then, not in every frame.
- Changed words are in `addedPart` and `removedPart`, which is colour only. The signs are there without colour. Plain lines are the same lines once, for the finished ones. The terminal wraps those itself, without the bar.

## The program

```dart
final class ProgramScreen {
  TerminalSize get size;
  void draw(Iterable<Line> finished, Iterable<Line> live);
}

final class TerminalDrive {
  const TerminalDrive({
    required Stream<List<int>> bytes,
    required void Function(String text) write,
    required void Function() Function() raw,
    required TerminalSize Function() measure,
    Future<void> Function()? still,      // completes once a paused `bytes` is read by nobody
    Stream<void> sigint = const Stream<void>.empty(),
    Stream<void> sigterm = const Stream<void>.empty(),
    Stream<void> sighup = const Stream<void>.empty(),
    Stream<void> resized = const Stream<void>.empty(),
    bool windows = false,
    bool terminal = true,
    bool noColor = false,
    String? term,
    Duration frame = const Duration(milliseconds: 16),
  });
}

final class TerminalProgram {
  TerminalProgram({
    required void Function(ProgramScreen screen) draw,
    required FutureOr<void> Function(Stroke stroke) press,
    FutureOr<void> Function()? inputEnded,
    List<Line> Function(Object? error)? farewell,
    bool plain = false,
  });
  TerminalProgram.drive(TerminalDrive drive, {draw, press, inputEnded, farewell, bool plain = false});
  void redraw();
  void leave([int code = 0]);
  Future<T> suspend<T>(FutureOr<T> Function() work);
  bool bell();
  bool osc(String command);
  Future<int> run({FutureOr<void> Function()? start});
}
```

```dart
final program = TerminalProgram(
  draw: (screen) => screen.draw(finished, live),
  press: (stroke) {},             // may be async
  farewell: (error) => [],        // last lines; optional
  plain: false,                   // true for plain lines; also chosen where the output is no terminal
);
exit(await program.run(start: () async {}));   // redraw() and leave([code]) from anywhere
```

- **`run`** returns the exit code and does not call `exit`. 0 unless `leave` said otherwise. 1 after an error. Call it once.
- **`plain`** is plain lines. An output that is not a terminal, and `TERM` exactly `dumb`, are plain whatever `plain` says. `NO_COLOR` set, even empty, drops colour and still writes sequences, unless the run is plain. In plain mode the console is left as it is: a line read is `Stroke.typed` of that line and then Enter. Ctrl+C from the bytes is then just text; the interrupt signal is still the chord.
- The real console is raw, with bracketed paste, for the run, and the modes and the screen are put back however it ends, before a read that may never end is waited on. That wait is given up after 200 ms. `TerminalProgram.drive` stands in for the console, so a test never touches a real one. The Windows size poll (there is no resize signal) runs only for the real console, every 150 ms.
- **`redraw`** paints on the next frame, at most once per frame (16 ms). The first paint is immediate, and so is a resize whose size changed. A resize that is not a terminal, or a plain run, is not watched.
- **`press`** runs for each stroke. After it finishes, a frame is scheduled. A throw, sync or async, ends with code 1. **`leave`** ends with `code`; the first call wins, so a throw after it does not replace the code. What was not painted yet is painted first, so a line finished in the press that leaves is not lost; a stroke still waiting is dropped. **The end of the input** leaves with 0 once `start` and every press begun have finished, so a piped question gets its answer. Work that a press only queues is not counted: let its future end when what it queued is done, or a second piped line is left unanswered.
- **`inputEnded`** is called once no stroke can come any more (lines piped in and done, a terminal that closed), after the last one was given to `press`, whether that has finished or not, and it may come before `start` is done. A question still open, or asked later, has no one to answer it: without this a press that waits for an answer keeps the program for ever. Refuse it, remember it for the next, and `leave(2)` or let what is running finish: the run waits for `inputEnded` too, then leaves with 0.
- Ctrl+C (the interrupt signal) is delivered as `Chord('C', control: true)`. The app decides. It does not end the run by itself. Where the system has them, the terminate and hang-up signals call `leave()` with 0. They are not watched on Windows.
- **`suspend`** gives the terminal to another program, an editor for example, and takes it back when `work` is done, whether it returned or threw: `await program.suspend(() async => (await Process.start(editor, [path], mode: ProcessStartMode.inheritStdio)).exitCode)`. Before `work` the live lines are off the screen, the modes are as before `run`, and nothing reads the keys. Meanwhile nothing is painted, a stroke already read waits, and an interrupt is the other program's alone. Afterwards the size is measured again and a frame painted. A `leave` or an error meanwhile ends `run` once `work` is done; a terminate or hang-up signal ends it at once, and the screen and modes are left to the other program. A `StateError` when it is not running or given away already. It may be called from `press`. In plain mode too; a line the person has half typed is then still this program's.
- **Focus**: a raw run asks the terminal to say when its window comes to the front and leaves it (`CSI ?1004`), and each is a `Stroke` whose `focus` is true or false. Until the first one the app does not know: not every terminal says it. `InputLine`, `Choice`, `PickList` and `KeyTable` do nothing with it.
- **`bell`** rings, and **`osc`** writes one operating system command, always between two frames: `osc('9;text')` and `osc('777;notify;title;text')` are notices, `osc('2;text')` is the title. The text is cleaned, so it cannot end the command early. Which terminal knows which is not asked. False, with nothing written, in plain mode, while suspended, and when not running. Writing to `stdout` beside the program can land inside a frame.
- **`farewell`** draws the last lines. With none, an error is its own first line, cleaned, and a clean exit draws nothing (the live area goes). An empty cleaned line draws nothing.
- An error while starting, while painting, or from the input, ends with 1 the same way. `start` runs after the screen is up and before the first paint. `leave` from `start` skips that paint, and a `leave` from a press does not wait for a `start` that is still going.

## Not tried

A screen reader, Windows Terminal, and macOS were not tried. Keys, `suspend` with a child that reads lines, one that does not start, and the modes afterwards were tried on a Windows 11 console without a window, raw and plain, and raw on a Linux pseudo-terminal. No editor was tried. What a particular terminal sends was not compared with a live one.

## Gotchas

- `flutter analyze` at caney's root leaves this package out: run `dart pub get` and `dart analyze` here.
- `test/no_flutter_test.dart` fails when the library or a dependency reaches Flutter or `dart:ui`.
- Pass each finished line once. The renderer writes what it is given.
- No piece reads a `KeyTable`. The app decides which runs first: an open `CompletionList` before the table, as Tab and Escape are its. A key that is a shortcut and a digit is whichever the app asks first.
