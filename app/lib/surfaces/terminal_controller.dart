import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart' show HardwareKeyboard, KeyDownEvent, KeyEvent, KeyUpEvent, LogicalKeyboardKey;
import 'package:flutter/widgets.dart' show BuildContext, FocusNode;
import 'package:xterm2/xterm.dart';

import '../desktop/control_client.dart';
import '../session_store.dart' show ChatSession;
import '../shell/surface.dart' show SurfaceController, SurfaceTab;
import 'terminal_answers.dart';
import 'terminal_ask.dart';
import 'terminal_clipboard.dart';
import 'terminal_host.dart';
import 'terminal_surface.dart' show TerminalSurface, TerminalWorkspaceHandle;

export 'terminal_ask.dart' show TerminalAsk, TerminalAskKind;
export 'terminal_host.dart';

/// One shell and the screen that shows it: the emulator, the selection, and the shell on the host. Lives in a tab for as long as
/// the tab does, whatever panel it is drawn in.
class TerminalPane extends ChangeNotifier {
  TerminalPane({required this.host, required this.cwd, this.shell, this.maxLines = 10000, this.clipboard = const SystemTerminalClipboard()}) {
    terminal = _PaneTerminal(maxLines: maxLines);
    view = TerminalController();
    terminal.onOutput = _typed;
    // A program's request to fill the clipboard is a question for the person, never an action: the view would otherwise write it at
    // once. Reading the clipboard is not offered (`onClipboardQuery` stays unset).
    terminal.onClipboardStore = _requested;
    terminal.onResize = (cols, rows, _, _) => _resized(cols, rows);
    terminal.onTitleChange = (title) {
      shellTitle = title;
      notifyListeners();
    };
  }

  final TerminalHost host;

  /// The clipboard copy and paste use.
  final TerminalClipboard clipboard;

  /// The folder the shell starts in on its host; null for the host's default.
  final String? cwd;

  /// The id of the shell the host starts, one it listed; null for the host's own choice.
  final String? shell;

  /// The lines the screen keeps above what is showing.
  final int maxLines;

  late final Terminal terminal;

  /// The emulator's own view state: the selection.
  late final TerminalController view;

  /// The keyboard's place on the screen. It is the pane's, so it stays with the shell while the screen is hidden and shown again.
  final focusNode = FocusNode(debugLabel: 'terminal');
  RemoteTerminal? _remote;
  StreamSubscription<String>? _printing;

  /// The running shell; null while it starts and once it ended.
  RemoteTerminal? get remote => state == PaneState.running ? _remote : null;

  PaneState state = PaneState.starting;

  /// Why the shell did not start or was lost, in the host's words.
  String? problem;
  int? exitCode;

  /// The shell's own idea of its title (an escape sequence it printed).
  String? shellTitle;
  bool _closed = false;

  /// Opens the shell. A host that refuses, or a link that fails, leaves [problem].
  Future<void> start() async {
    // A shell that ended still counts against the host's limit until it is closed.
    final before = _remote;
    _remote = null;
    await _printing?.cancel();
    _printing = null;
    if (before != null) unawaited(before.close());
    state = PaneState.starting;
    problem = null;
    exitCode = null;
    // What the earlier shell asked is not asked of this one.
    ask = null;
    _askWait?.cancel();
    _askWait = null;
    notifyListeners();
    try {
      final remote = await host.open(cwd: cwd, shell: shell, cols: terminal.viewWidth, rows: terminal.viewHeight);
      if (_closed) {
        await remote.close();
        return;
      }
      _remote = remote;
      _printing = remote.output.transform(const Utf8Decoder(allowMalformed: true)).listen(_printed);
      state = PaneState.running;
      notifyListeners();
      final waiting = [..._pending];
      _pending.clear();
      for (final entry in waiting) {
        switch (entry) {
          case _Pasted(:final text):
            terminal.textInput(text);
          case _Command(:final command):
            _typeCommand(command);
        }
      }
      unawaited(remote.exited.then((code) {
        if (identical(_remote, remote)) _ended(code);
      }));
      // The view may have been laid out while the shell was starting.
      if (terminal.viewWidth != 80 || terminal.viewHeight != 24) unawaited(_resized(terminal.viewWidth, terminal.viewHeight));
    } on Object catch (error) {
      if (_closed) return;
      state = PaneState.failed;
      problem = error is ControlFailed ? error.message : 'The host could not be reached.';
      notifyListeners();
    }
  }

  void _ended(int? code) {
    if (_closed) return;
    exitCode = code;
    state = code == null ? PaneState.failed : PaneState.exited;
    problem = code == null ? 'The link to the host ended, and the shell with it.' : null;
    notifyListeners();
  }

  /// Whether the emulator is reading a program's output, when nothing it sends is the person's typing.
  bool _reading = false;

  /// Shows what the shell printed. A sequence the emulator cannot take is dropped with the rest of its piece, and the shell goes on.
  void _printed(String text) {
    _reading = true;
    try {
      terminal.write(text);
    } on Object {
      // Numbers no terminal has: there is nothing to show for them.
    } finally {
      _reading = false;
    }
  }

  void _typed(String data) {
    if (_reading && !isPlainAnswer(data)) return;
    final remote = _remote;
    if (remote == null || state != PaneState.running) return;
    unawaited(remote.write(data).catchError((Object error) {
      // The host holds only so many keystrokes for a shell that is not reading; say so where the person looks.
      terminal.write('\r\n\x1b[31m[${error is ControlFailed ? error.message : 'the input was not sent'}]\x1b[0m\r\n');
    }));
  }

  Future<void> _resized(int cols, int rows) async {
    final remote = _remote;
    if (remote == null || state != PaneState.running) return;
    try {
      await remote.resize(cols, rows);
    } on Object {
      // A size the host refused leaves the shell at the last one.
    }
  }

  /// Types [command] as the person would, and never presses Enter for them. A line break in it is an Enter, so a command of several
  /// lines goes in as one paste when the shell has bracketed paste on; otherwise nothing is typed until the person answers the
  /// strip ([ask]). Control characters other than line breaks and tabs are taken out first, and the strip says so.
  void type(String command) {
    if (state != PaneState.starting && state != PaneState.running) return;
    final prepared = prepareCommand(command);
    if (prepared.isEmpty) return;
    if (state == PaneState.starting) {
      _pending.add(_Command(prepared));
      return;
    }
    _typeCommand(prepared);
  }

  void _typeCommand(PreparedCommand command, {bool confirmed = false}) {
    if (command.lines == 1) {
      terminal.textInput(command.text);
    } else if (terminal.bracketedPasteMode) {
      terminal.paste(command.text.replaceAll('\n', '\r'));
    } else if (confirmed) {
      terminal.textInput(command.text.replaceAll('\n', '\r'));
      return;
    } else {
      _ask(TerminalAsk.command(command));
      return;
    }
    if (command.cleaned) _ask(const TerminalAsk.cleaned());
  }

  /// What was typed or pasted while the shell was starting, sent once it is up.
  final List<_Waiting> _pending = [];

  /// The question the strip shows: the last one only. It goes when the person answers it and when another shell starts here; one that
  /// came while the screen was hidden is there when it is drawn again.
  TerminalAsk? ask;

  /// Whether the person said a program here may fill the clipboard, until this terminal is closed.
  bool alwaysCopy = false;

  /// The keyboard's place on the strip's first button, which F6 brings it to.
  final askFocus = FocusNode(debugLabel: 'terminal question');

  /// Whether the strip takes an answer. A question that took the place of another one waits a moment first, so that a press meant for
  /// the text that was there does not answer for the one that has just come.
  bool get askReady => _askWait == null;
  Timer? _askWait;

  /// The keys that were down when the strip was answered. Their repeats are not typed: a held Enter would run what was just typed.
  final _held = <LogicalKeyboardKey>{};

  /// Remembers which keys are down as the strip is answered.
  void answeredByKey() => _held
    ..clear()
    ..addAll(HardwareKeyboard.instance.logicalKeysPressed);

  /// Whether [event] is of a key still down from an answer, which is not the shell's; its release ends that.
  bool heldFromAnswer(KeyEvent event) {
    if (event is KeyUpEvent) return _held.remove(event.logicalKey);
    if (event is KeyDownEvent) _held.remove(event.logicalKey);
    return _held.contains(event.logicalKey);
  }

  void _ask(TerminalAsk? next) {
    if (_closed) return;
    final before = ask;
    if (next == null) {
      _askWait?.cancel();
      _askWait = null;
    } else if (before != null && (before.kind != next.kind || before.text != next.text)) {
      _askWait?.cancel();
      _askWait = Timer(const Duration(milliseconds: 700), () {
        _askWait = null;
        if (!_closed) notifyListeners();
      });
    }
    ask = next;
    notifyListeners();
  }

  void _requested(String selector, String text) {
    final request = TerminalAsk.copy(text);
    if (!alwaysCopy || request.tooLarge) {
      _ask(request);
      return;
    }
    // Not in a key or a click of the person's, which a browser may refuse; the strip then says so and keeps the request.
    unawaited(_write(request));
  }

  Future<void> _write(TerminalAsk request) async {
    final context = viewContext;
    try {
      if (context == null) throw const ClipboardRefused('The terminal is not on screen.');
      await clipboard.write(context, request.text);
      if (identical(ask, request)) _ask(null);
    } on ClipboardRefused catch (refused) {
      _ask(request.failed(refused.message));
    }
  }

  /// Answers the strip with Copy: the text goes to the clipboard in this call, so a browser takes it as the person's own press.
  Future<void> answerCopy() {
    final current = ask;
    if (current == null || current.tooLarge || !askReady) return Future.value();
    return _write(current);
  }

  /// Answers Always in this terminal: this request and the later ones are copied.
  Future<void> answerAlways() {
    if (!askReady) return Future.value();
    alwaysCopy = true;
    return answerCopy();
  }

  /// Answers Type it: the command goes in with each line break as an Enter.
  void answerType() {
    final current = ask;
    if (current == null || current.kind != TerminalAskKind.command || !askReady) return;
    _ask(null);
    if (state != PaneState.running) return;
    _typeCommand(prepareCommand(current.text), confirmed: true);
  }

  /// Answers Don't, or dismisses a note.
  void dismissAsk() {
    if (ask == null) return;
    _ask(null);
  }

  /// The view the pane is drawn in, which its panel keeps up to date, so that a copy or a paste reaches the window it is in; null
  /// before it is drawn and after it is gone.
  BuildContext? viewContext;

  /// The text selected on the screen, or null.
  String? get selectedText {
    final range = view.selection;
    if (range == null) return null;
    final text = terminal.buffer.getText(range);
    return text.trim().isEmpty ? null : text;
  }

  /// The text selected on the screen exactly as it is, blanks included; null when nothing is selected.
  String? get selection {
    final range = view.selection;
    if (range == null) return null;
    final text = terminal.buffer.getText(range);
    return text.isEmpty ? null : text;
  }

  /// Puts the selected text on the clipboard; false when nothing is selected. [clear] drops the selection after, as Windows
  /// Terminal does when Ctrl+C copies, so that the next Ctrl+C interrupts. Throws [ClipboardRefused].
  Future<bool> copy({bool clear = false}) async {
    final text = selection;
    if (text == null) return false;
    if (clear) view.clearSelection();
    final context = viewContext;
    if (context == null) throw const ClipboardRefused('The terminal is not on screen.');
    await clipboard.write(context, text);
    return true;
  }

  /// Selects everything the screen holds.
  void selectAll() {
    final buffer = terminal.buffer;
    view.setSelection(
      buffer.createAnchor(0, 0),
      buffer.createAnchor(terminal.viewWidth, buffer.height - 1),
      mode: SelectionMode.line,
    );
  }

  /// Sends [text] to the shell as one paste: line ends become the Enter key's `\r`, and when the shell asked for bracketed paste the
  /// whole is wrapped in its markers, so it can tell a paste from typing. Escape sequences and control characters other than tab and
  /// line ends are removed (`Terminal.paste`), since text copied from a page can carry the end marker and run what follows. Before the
  /// shell is up it waits, as typing does.
  void paste(String text) {
    if (text.isEmpty || (state != PaneState.running && state != PaneState.starting)) return;
    final lines = text.replaceAll(RegExp(r'\r\n|\n'), '\r');
    if (state == PaneState.starting) {
      final plain = StringBuffer();
      (Terminal()..onOutput = plain.write).paste(lines);
      _pending.add(_Pasted('$plain'));
    } else {
      terminal.paste(lines);
    }
  }

  /// Pastes the clipboard's text; the problem in words when it could not, or null.
  Future<String?> pasteClipboard() async {
    try {
      final context = viewContext;
      if (context == null) return 'The terminal is not on screen.';
      final text = await clipboard.read(context);
      if (text == null) return 'The clipboard holds no text.';
      paste(text);
      return null;
    } on ClipboardRefused catch (refused) {
      return refused.message;
    }
  }

  /// The last [lines] lines the screen holds, with the blank ones at the end dropped; null when it holds nothing.
  String? lastOutput({int lines = 200}) {
    final all = terminal.buffer.getText().split('\n');
    while (all.isNotEmpty && all.last.trim().isEmpty) {
      all.removeLast();
    }
    if (all.isEmpty) return null;
    final from = all.length > lines ? all.length - lines : 0;
    return all.sublist(from).map((line) => line.trimRight()).join('\n');
  }

  /// Ends the shell and what it started.
  Future<void> close() async {
    if (_closed) return;
    _closed = true;
    await _printing?.cancel();
    final remote = _remote;
    _remote = null;
    await remote?.close();
  }

  @override
  void dispose() {
    unawaited(close());
    focusNode.dispose();
    _askWait?.cancel();
    askFocus.dispose();
    super.dispose();
  }
}

/// The emulator of a pane, without the requests of a program that act for the person. What a program prints may come from a file or
/// from another computer, and an answer to it arrives at the prompt as if it had been typed.
final class _PaneTerminal extends Terminal {
  _PaneTerminal({super.maxLines});

  /// The title is the program's own text, so saying it back would type that text.
  @override
  void reportTitle() {}

  /// As the title: a variable's value is what a program set.
  @override
  void reportITerm2Variable(String data) {}

  /// The set's name is the program's own text.
  @override
  void sendUserPreferredSupplementalSet() {}

  /// A program does not lock the person's keyboard.
  @override
  void setKeyboardActionMode(bool enabled) {}

  /// The most a count of a program's can do on this screen: a larger one shows nothing more, and one of many digits would hold the app
  /// or turn negative.
  int get _screenful => viewWidth * viewHeight;

  @override
  void repeatPreviousCharacter(int count) => super.repeatPreviousCharacter(count.clamp(0, _screenful));

  @override
  void moveForwardTabs(int count) => super.moveForwardTabs(count.clamp(0, viewWidth));

  @override
  void moveBackwardTabs(int count) => super.moveBackwardTabs(count.clamp(0, viewWidth));

  @override
  void insertLines(int amount) => super.insertLines(amount.clamp(0, viewHeight));

  @override
  void deleteLines(int amount) => super.deleteLines(amount.clamp(0, viewHeight));

  @override
  void cursorNextLine(int amount) => super.cursorNextLine(amount.clamp(0, viewHeight));

  @override
  void cursorPrecedingLine(int amount) => super.cursorPrecedingLine(amount.clamp(0, viewHeight));

  @override
  void insertBlankChars(int amount) => super.insertBlankChars(amount.clamp(0, viewWidth));

  @override
  void deleteChars(int amount) => super.deleteChars(amount.clamp(0, viewWidth));

  @override
  void eraseChars(int amount) => super.eraseChars(amount.clamp(0, viewWidth));

  @override
  void insertColumns(int amount) => super.insertColumns(amount.clamp(0, viewWidth));

  @override
  void deleteColumns(int amount) => super.deleteColumns(amount.clamp(0, viewWidth));

  @override
  void scrollUp(int amount) => super.scrollUp(amount.clamp(0, viewHeight + maxLines));

  @override
  void scrollDown(int amount) => super.scrollDown(amount.clamp(0, viewHeight + maxLines));

  /// The panel decides the size, and its view gives the size in pixels too; a program's request has none.
  @override
  void resize(int newWidth, int newHeight, [int? pixelWidth, int? pixelHeight]) {
    if (pixelWidth == null || pixelHeight == null) return;
    super.resize(newWidth, newHeight, pixelWidth, pixelHeight);
  }
}

/// Text kept while the shell starts.
sealed class _Waiting {
  const _Waiting();
}

/// The person's own paste, as it is to be typed.
final class _Pasted extends _Waiting {
  const _Pasted(this.text);

  final String text;
}

/// An agent's command, which is decided on once the shell is up.
final class _Command extends _Waiting {
  const _Command(this.command);

  final PreparedCommand command;
}

/// A tab: one shell, or two side by side.
class TerminalTab {
  TerminalTab(this.id, this.name, TerminalPane first) : panes = [first] {
    focused = first;
  }

  final int id;

  /// What the tab is called until the person renames it.
  String name;
  final List<TerminalPane> panes;
  late TerminalPane focused;

  /// How many shells in this tab are currently starting or running.
  int get runningCount =>
      panes.where((pane) => pane.state == PaneState.starting || pane.state == PaneState.running).length;
}

/// The shells open for one conversation, in tabs. Held by the surface's controller, so hiding the panel or moving the surface to
/// the other one leaves every shell running with the screen it has.
class TerminalWorkspace extends ChangeNotifier implements TerminalWorkspaceHandle {
  TerminalWorkspace({required this.host, required this.cwd, this.shell, this.clipboard = const SystemTerminalClipboard()});

  final TerminalHost host;
  final String? cwd;

  /// The clipboard every shell here copies to and pastes from.
  final TerminalClipboard clipboard;

  /// The id of the shell each new tab starts, one the host listed; null for the host's own choice.
  final String? shell;
  final List<TerminalTab> tabs = [];
  TerminalTab? _active;
  int _made = 0;
  bool _released = false;
  bool _focusWished = false;
  bool _inWindow = false;

  /// How many shells each tab had running when listeners were last told.
  List<int> _told = const [];

  /// The most shells open at once in one conversation; the host holds 8 to a link.
  static const limit = TerminalWorkspaceHandle.limit;

  /// Whether the screens are drawn in a window of their own, which then holds the keyboard; the panel shows where they went. The
  /// shells are the host's and go on whatever draws them.
  bool get inWindow => _inWindow;

  set inWindow(bool value) {
    if (_inWindow == value) return;
    _inWindow = value;
    notifyListeners();
  }

  @override
  int get shells => [for (final tab in tabs) ...tab.panes].length;
  @override
  int get runningShells => tabs.fold(0, (sum, tab) => sum + tab.runningCount);
  @override
  bool get full => shells >= limit;
  @override
  bool get isEmpty => tabs.isEmpty;

  @override
  List<SurfaceTab> surfaceTabs() => [
    for (final tab in tabs)
      SurfaceTab(
        id: '${tab.id}',
        title: tab.name,
        badge: tab.runningCount > 0 ? '${tab.runningCount}' : null,
        selected: identical(tab, active),
        select: () => activate(tab),
        close: () => closeTab(tab),
        rename: (name) => rename(tab, name),
      ),
  ];

  @override
  bool openTab({String? shell}) => newTab(shell: shell) != null;

  @override
  void activateTab(Object tab) {
    if (tab is TerminalTab) activate(tab);
  }

  @override
  void type(String command) => focused?.type(command);

  @override
  Listenable get changes => Listenable.merge([
    this,
    for (final tab in tabs)
      for (final pane in tab.panes) pane,
  ]);

  @override
  void notifyListeners() {
    _told = _runningByTab();
    super.notifyListeners();
  }

  List<int> _runningByTab() => [for (final tab in tabs) tab.runningCount];

  /// A shell changed (its title, its output, its state): listeners hear of it only when a tab's count of running shells moved, so a
  /// shell's title changing does not rebuild what the counts are shown in.
  void _paneChanged() {
    if (!listEquals(_runningByTab(), _told)) notifyListeners();
  }

  TerminalTab? get active => _active ?? tabs.firstOrNull;

  /// The shell the keyboard is in.
  TerminalPane? get focused => active?.focused;

  /// Whether the person chose a shell since the last call (a new one, a split, another tab), which then takes the keyboard. The
  /// screen asks once it is built, since the tab chosen may not be drawn yet.
  bool takeFocusWish() {
    final wished = _focusWished;
    _focusWished = false;
    return wished;
  }

  TerminalPane _pane([String? own]) {
    final pane = TerminalPane(host: host, cwd: cwd, shell: own ?? shell, clipboard: clipboard);
    pane.addListener(_paneChanged);
    unawaited(pane.start());
    return pane;
  }

  /// A tab with a new shell, which becomes the one shown; null at [limit]. [shell] is the id of one the host listed for this tab
  /// alone; the workspace's own choice when null.
  TerminalTab? newTab({String? shell}) {
    if (_released || full) return null;
    final tab = TerminalTab(++_made, 'Shell $_made', _pane(shell));
    tabs.add(tab);
    _active = tab;
    _focusWished = true;
    notifyListeners();
    return tab;
  }

  void activate(TerminalTab tab) {
    if (!tabs.contains(tab)) return;
    _active = tab;
    _focusWished = true;
    notifyListeners();
  }

  void focus(TerminalTab tab, TerminalPane pane) {
    if (!tab.panes.contains(pane) || identical(tab.focused, pane)) return;
    tab.focused = pane;
    notifyListeners();
  }

  void rename(TerminalTab tab, String name) {
    final clean = name.trim();
    if (clean.isEmpty || clean == tab.name) return;
    tab.name = clean;
    notifyListeners();
  }

  /// Puts a second shell beside the tab's; false when it has two already or the limit is reached.
  bool split(TerminalTab tab) {
    if (_released || full || tab.panes.length >= 2 || !tabs.contains(tab)) return false;
    final pane = _pane();
    tab.panes.add(pane);
    tab.focused = pane;
    _focusWished = true;
    notifyListeners();
    return true;
  }

  /// Ends one shell of a tab; the tab goes with its last one.
  void closePane(TerminalTab tab, TerminalPane pane) {
    if (!tab.panes.remove(pane)) return;
    pane.removeListener(_paneChanged);
    unawaited(pane.close().whenComplete(pane.dispose));
    if (tab.panes.isEmpty) {
      final at = tabs.indexOf(tab);
      tabs.remove(tab);
      if (identical(_active, tab)) _active = tabs.isEmpty ? null : tabs[at.clamp(0, tabs.length - 1)];
    } else if (identical(tab.focused, pane)) {
      tab.focused = tab.panes.first;
    }
    _focusWished = tabs.isNotEmpty;
    notifyListeners();
  }

  void closeTab(TerminalTab tab) {
    for (final pane in [...tab.panes]) {
      closePane(tab, pane);
    }
  }

  /// Ends every shell: the conversation's surface was closed.
  @override
  Future<void> release() async {
    if (_released) return;
    _released = true;
    final panes = [for (final tab in tabs) ...tab.panes];
    tabs.clear();
    _active = null;
    for (final pane in panes) {
      pane.removeListener(_paneChanged);
    }
    await Future.wait([for (final pane in panes) pane.close()]);
    for (final pane in panes) {
      pane.dispose();
    }
  }
}

/// The shells of [surface] for [session] as the library that draws them knows them, made with a first one the first time; null where
/// the host offers none or the library is not in yet ([TerminalSurface.load]).
extension TerminalSurfaceShells on TerminalSurface {
  TerminalWorkspace? shellsFor(SurfaceController controller, ChatSession session, {String? firstShell}) =>
      workspaceFor(controller, session, firstShell: firstShell) as TerminalWorkspace?;
}

/// The shells already opened on [controller]'s Terminal surface, or null if no shell has been opened yet.
TerminalWorkspace? terminalShellsOf(SurfaceController controller) => TerminalSurface.openWorkspace(controller) as TerminalWorkspace?;
