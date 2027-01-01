// A conversation popped out into a second window of the same engine, on a real desktop. The app runs with the platform's own windows
// (flutter_test's test binding replaces them with stand-ins that have no native window, so this is an app and a driver, as Flutter's
// own windowing tests are), and the driver asks it to act and to say what it sees.
//
//   flutter drive --driver=test_driver/popout_test.dart --target=integration_test/popout_test.dart -d windows   (or -d linux)
//
// The window draws the conversation the main window held, which is then a tab of that window and of no other (the main window
// shows its next tab). A request answered in the window is answered once, a message written there and one the app sends go to the
// one queue, and a reply arrives in the window. Closing the pop-out closes only it, and its tab goes back to the main window; closing
// the main window puts it away in the tray and leaves the pop-out where it is. A button in the pop-out is pressed by calling what it
// calls: a driver cannot reach a second window.
//
// After that, several windows at once: two sessions, a file's viewer and a terminal, each in a window of its own and each live: a
// message sent in a session's window reaches that session's agent, the file's text is drawn in its window, and a command typed in
// the terminal window runs in a real shell that goes on running when the window is closed.
//
// Then the right panel, with the file in it, goes out to a window of the engine through the frame's button and comes back: in that
// window the files offer no window of their own.
//
// Last, tabs: the two sessions as tabs of the main window (closing their windows sent them there), one moved to a window of its own
// through its tab's menu, a message sent in each, and the tab moved back, each step read from the strips and the chats on screen.
import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'package:flutter/gestures.dart' show PointerDeviceKind;
import 'package:flutter/services.dart' show HardwareKeyboard, TextEditingValue, TextInput, TextInputClient, TextInputConfiguration, TextInputControl, TextSelection;

import 'package:caney/caney.dart' show AppWindows, PickCancelled, WindowsHost;
import 'package:caney/shell.dart' show ItemTree, ShellFrame;
import 'package:canoa/brand.dart';
import 'package:canoa/chat/conversation_panels.dart' show ConversationPanels;
import 'package:canoa/config/canoa_config.dart';
import 'package:canoa/desktop/desktop_shell_io.dart';
import 'package:canoa/desktop/registration.dart' show registersWithComputer;
import 'package:canoa/main.dart';
import 'package:canoa/popout/hub_tabs.dart' show TabbedWindow;
import 'package:canoa/popout/popout_view.dart';
import 'package:canoa/chat/inspector_surfaces.dart' show builtInSurfaces;
import 'package:canoa/served/host_files.dart';
import 'package:canoa/session_store.dart';
import 'package:canoa/settings/shell_settings.dart' show HostShell;
import 'package:canoa/shell/canoa_layout.dart';
import 'package:canoa/shell/surface.dart';
import 'package:canoa/chat/conversation_view.dart' show ConversationView;
import 'package:canoa/surfaces/files_surface.dart';
import 'package:canoa/surfaces/terminal_controller.dart';
import 'package:canoa/surfaces/terminal_panel.dart';
import 'package:canoa/surfaces/terminal_surface.dart';
import 'package:canoa/tabs/session_tab_strip.dart';
import 'package:canoa/workspace/open_in.dart' show workspaceOpener;
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart' show ChatDensity;
import 'package:material_ui/material_ui.dart';
// ignore: depend_on_referenced_packages
import 'package:flutter_driver/driver_extension.dart';
// The text input's state is how the drive tells whether the platform's keyboard is attached to a terminal.
// ignore: implementation_imports
import 'package:xterm2/src/ui/custom_text_edit.dart' show CustomTextEditState;
import 'package:xterm2/xterm.dart' show TerminalView;

import '../test/fixtures/app_fixture.dart' show CountedWorktrees, FakeClipboard, scripted;
import '../test/fixtures/fake_host.dart' show defaultLocalSources, linkedHost;
import '../test/fixtures/open_host.dart';
import '../test/fixtures/scratch_host.dart';
import '../test/fixtures/scripted_agent.dart';
import '../test/fixtures/source_choices.dart' show FakeHost;
import 'windows_close.dart';
import 'windows_input.dart';

/// Every element of the whole tree, which spans the windows of this engine, that [test] accepts.
List<Element> _elements(bool Function(Element element) test) {
  final found = <Element>[];
  void visit(Element element) {
    if (test(element)) found.add(element);
    element.visitChildren(visit);
  }

  WidgetsBinding.instance.rootElement!.visitChildren(visit);
  return found;
}

/// The view of the main window, which the app made.
int? _mainView;

bool _inWindow(Element element) {
  var inside = false;
  element.visitAncestorElements((ancestor) {
    if (ancestor.widget is PopoutChat || ancestor.widget is TabbedWindow) inside = true;
    return !inside;
  });
  return inside;
}

PopoutChat? get _chat => _elements((e) => e.widget is PopoutChat).map((e) => e.widget as PopoutChat).firstOrNull;

/// How many files the folder has been asked for: a file shown again, not read again, leaves it where it was.
var _diskReads = 0;
final _readLog = <String>[];

/// The client the text input of the app is attached to, as the platform would deliver typed text to it.
class _TextInputCapture with TextInputControl {
  TextInputClient? client;

  @override
  void attach(TextInputClient client, TextInputConfiguration configuration) => this.client = client;

  @override
  void detach(TextInputClient client) {
    if (identical(this.client, client)) this.client = null;
  }
}

final _textInput = _TextInputCapture();

/// The keys the framework heard, newest last.
final _keyLog = <String>[];

/// A folder of this computer, as a host's files answer for it.
final class _Disk implements WorkspaceFiles {
  _Disk(this.home);

  final Directory home;

  @override
  Future<HostFolderListing> listFolders({String? path, bool hidden = false, bool files = false}) async {
    final dir = Directory(path ?? home.path);
    final entries = [
      for (final each in dir.listSync())
        if (each is Directory || files) HostFolderEntry(name: each.uri.pathSegments.where((part) => part.isNotEmpty).last, path: each.path, isFolder: each is Directory),
    ];
    final parent = dir.parent.path;
    return HostFolderListing(path: dir.path, parent: parent == dir.path ? null : parent, entries: entries, more: false);
  }

  @override
  Future<HostFileRead> readFile(String path, {int? maxBytes}) async {
    _diskReads++;
    _readLog.add(StackTrace.current.toString().split('\n').where((line) => line.contains('package:canoa')).take(5).map((line) => line.replaceAll(RegExp(r'^#\d+\s+'), '')).join(' <- '));
    final bytes = File(path).readAsBytesSync();
    return HostFileRead(path: path, name: path.split(RegExp(r'[\\/]')).last, size: bytes.length, kind: 'text', truncated: false, bytes: bytes);
  }
}

/// A shell that is a real program of this computer, with pipes for a terminal: what is typed is a line it runs.
final class _RealShell implements RemoteTerminal {
  _RealShell(this.process, this.folder) {
    process.stdout.listen(_out.add, onDone: () {});
    process.stderr.listen(_out.add, onDone: () {});
  }

  final Process process;
  final _out = StreamController<List<int>>();

  /// Everything the terminal sent the shell, as it was sent.
  final writes = <String>[];

  @override
  final String folder;

  @override
  String get shell => Platform.isWindows ? 'cmd' : 'sh';

  @override
  Stream<List<int>> get output => _out.stream;

  @override
  Future<int?> get exited => process.exitCode;

  @override
  Future<void> write(String text) async {
    writes.add(text);
    process.stdin.add(utf8.encode(text.replaceAll('\r', Platform.isWindows ? '\r\n' : '\n')));
    await process.stdin.flush();
  }

  @override
  Future<void> resize(int cols, int rows) async {}

  @override
  Future<void> close() async {
    process.kill();
  }
}

final class _RealShells implements TerminalHost {
  final opened = <_RealShell>[];

  @override
  Future<RemoteTerminal> open({String? cwd, String? shell, required int cols, required int rows}) async {
    final process = Platform.isWindows ? await Process.start('cmd.exe', ['/Q'], workingDirectory: cwd) : await Process.start('sh', const [], workingDirectory: cwd);
    final made = _RealShell(process, cwd ?? '');
    opened.add(made);
    return made;
  }

  @override
  Future<List<HostShell>> shells() async => const [];
}

final _shells = _RealShells();

/// The line that makes the shell print the product of [a] and [b].
String _multiply(int a, int b) => Platform.isWindows ? 'set /a $a*$b\r' : 'echo \$(($a*$b))\r';

Element? _first(bool Function(Element element) test) => _elements(test).firstOrNull;

/// What a press on the files tree's row named [name] presses: the tree draws its rows itself, each an ink well around its name.
InkWell? _treeRow(String name) {
  for (final text in _elements((e) => e.widget is Text && (e.widget as Text).data == name)) {
    InkWell? row;
    var inTree = false;
    text.visitAncestorElements((above) {
      final widget = above.widget;
      if (widget is InkWell && widget.onTap != null) row ??= widget;
      inTree = widget is ItemTree;
      return !inTree;
    });
    if (inTree && row != null) return row;
  }
  return null;
}

/// The window of the conversation [session] is shown in, as its chat.
PopoutChat? _chatOf(ChatSession session) => _elements((e) => e.widget is PopoutChat && identical((e.widget as PopoutChat).conversation.session, session.chat)).map((e) => e.widget as PopoutChat).firstOrNull;

/// Whether [element] has a drawn text that says [needle] somewhere below it.
bool _textBelow(Element element, String needle) {
  var found = false;
  void visit(Element each) {
    if (found) return;
    final widget = each.widget;
    if ((widget is RichText && widget.text.toPlainText().contains(needle)) || (widget is EditableText && widget.controller.text.contains(needle))) {
      found = true;
      return;
    }
    each.visitChildren(visit);
  }

  element.visitChildren(visit);
  return found;
}

bool _inChatOf(ChatSession session, Element element) {
  var inside = false;
  element.visitAncestorElements((ancestor) {
    final widget = ancestor.widget;
    if (widget is PopoutChat && identical(widget.conversation.session, session.chat)) inside = true;
    return !inside;
  });
  return inside;
}

/// How many drawn texts say [needle] in [session]'s window.
int _saidIn(ChatSession session, String needle) =>
    _elements((e) => e.widget is RichText && (e.widget as RichText).text.toPlainText().contains(needle) && _inChatOf(session, e)).length;

/// The tab strips on screen: the main window's and each window's own, as the titles of their tabs and the one shown.
List<Map<String, Object?>> _strips() => [
  for (final element in _elements((e) => e.widget is SessionTabStrip))
    {
      // The new-session page the app opens on is a tab too; the titles are of the conversations, in alphabetical order.
      'tabs': [for (final session in (element.widget as SessionTabStrip).sessions) if (!session.isDraft) session.title]..sort(),
      'current': (element.widget as SessionTabStrip).sessions.where((session) => session.id == (element.widget as SessionTabStrip).current).map((s) => s.title).firstOrNull,
      'inWindow': _inTabbedWindow(element),
    },
];

bool _inTabbedWindow(Element element) {
  var inside = false;
  element.visitAncestorElements((ancestor) {
    if (ancestor.widget is TabbedWindow) inside = true;
    return !inside;
  });
  return inside;
}

/// Opens the menu of [session]'s tab with the right button and presses its action [action], as a person would.
Future<void> _tabMenu(ChatSession session, Key action) async {
  bool holds(Element e) => e.widget is SessionTabStrip && (e.widget as SessionTabStrip).sessions.any((each) => each.id == session.id);
  final strip = _first(holds);
  if (strip == null) throw StateError('no strip holds the tab of ${session.title}');
  final label = (strip.widget as SessionTabStrip).actions(session).firstWhere((each) => each.key == action).label;
  final tab = _under(strip, (e) => e.widget is Text && (e.widget as Text).data == session.title);
  if (tab == null) throw StateError('the strip does not draw the tab of ${session.title}');
  GestureDetector? pressed;
  tab.visitAncestorElements((each) {
    if (each.widget case final GestureDetector found when found.onSecondaryTapUp != null) pressed = found;
    return pressed == null && each != strip;
  });
  if (pressed == null) throw StateError('the tab of ${session.title} has no menu');
  final box = tab.renderObject! as RenderBox;
  final center = box.size.center(Offset.zero);
  pressed!.onSecondaryTapUp!(TapUpDetails(kind: PointerDeviceKind.mouse, globalPosition: box.localToGlobal(center), localPosition: center));
  TextButton? item() {
    for (final button in _elements((e) => e.widget is TextButton)) {
      if (_under(button, (e) => e.widget is Text && (e.widget as Text).data == label) != null) return button.widget as TextButton;
    }
    return null;
  }

  final end = DateTime.now().add(const Duration(seconds: 10));
  while (item() == null) {
    if (DateTime.now().isAfter(end)) throw StateError('the menu did not offer "$label"');
    await Future<void>.delayed(const Duration(milliseconds: 100));
  }
  item()!.onPressed!();
}

/// The first element under [element] that [test] takes.
Element? _under(Element element, bool Function(Element element) test) {
  Element? found;
  void visit(Element each) {
    if (found != null) return;
    if (test(each)) {
      found = each;
      return;
    }
    each.visitChildren(visit);
  }

  element.visitChildren(visit);
  return found;
}

/// The element that draws [pane]'s screen, in whichever window it is.
Element? _terminalElement(TerminalPane pane) => _first((e) => e.widget is TerminalView && (e.widget as TerminalView).terminal == pane.terminal);

ScrollPosition? _scrollOf(Element element) {
  ScrollPosition? found;
  void visit(Element each) {
    if (found != null) return;
    if (each is StatefulElement && each.state is ScrollableState) {
      found = (each.state as ScrollableState).position;
      return;
    }
    each.visitChildren(visit);
  }

  element.visitChildren(visit);
  return found;
}

CustomTextEditState? _editOf(Element element) {
  CustomTextEditState? found;
  void visit(Element each) {
    if (found != null) return;
    if (each is StatefulElement && each.state is CustomTextEditState) {
      found = each.state as CustomTextEditState;
      return;
    }
    each.visitChildren(visit);
  }

  element.visitChildren(visit);
  return found;
}

bool _isPrompt(Map<String, dynamic> message) => message['method'] == 'session/prompt';

Future<void> main() async {
  // The tray's shell would otherwise set or remove the person's start-at-sign-in entry.
  registersWithComputer = false;
  final scene = Completer<_Scene>();
  enableFlutterDriverExtension(
    handler: (message) async {
      final ready = await scene.future;
      try {
        return jsonEncode(await ready.handle(message ?? 'state'));
      } on Object catch (error, stack) {
        return jsonEncode({'error': '$error', 'stack': '$stack'});
      }
    },
  );
  scene.complete(await _Scene.start());
}

final class _Scene {
  _Scene(this.store, this.agent, this.session, this.windows, this.shell, this.layout, this.folder, this.files, this.terminals);

  final SessionStore store;
  final ScriptedAgent agent;
  final ChatSession session;
  final AppWindows windows;
  final TrayShell shell;
  final CanoaLayout layout;
  final Directory folder;
  final FilesSurface files;
  final TerminalSurface terminals;

  /// What the steps after the pop-out report beyond [state].
  final Map<String, Object?> extra = {};

  /// The second conversation and its agent.
  late ChatSession second;
  late ScriptedAgent secondAgent;

  static Future<_Scene> start() async {
    final store = SessionStore();
    // The windows are the root's own, known once the app has built.
    late AppWindows windows;
    final shell = TrayShell();
    const config = CanoaConfig(agents: [scripted], density: ChatDensity.verbose);
    await shell.initialize(config, onSettings: () {}, onHosting: () {});
    // Nothing of the person's: a folder of its own for the config and for sessions, and a host that starts nothing.
    final dir = Directory.systemTemp.createTempSync('canoa-popout');
    File('${dir.path}/notes.txt').writeAsStringSync('the text of the notes file');
    workspaceOpener = await OpenHost().opener();
    final layout = CanoaLayout();
    // One folder object for every build, as a host has one: a new one each time would tell the panel its files changed and read them again.
    final disk = _Disk(dir);
    final files = FilesSurface((_) => disk);
    final terminals = TerminalSurface((_) => TerminalOnHost(_shells));
    TextInput.setInputControl(_textInput);
    HardwareKeyboard.instance.addHandler((event) {
      _keyLog.add('${event.runtimeType}:${event.logicalKey.keyLabel}:${event.character}');
      return false;
    });
    WindowsHost.run(
        Builder(builder: (context) {
          windows = AppWindows.of(context);
          _mainView = View.of(context).viewId;
          return CanoaApp(
          hostFolders: ScratchHost(dir.path, template: config.sessions.workspace),
          store: store,
          config: config,
          configPath: '${dir.path}/canoa.cfg',
          writeConfig: (_) async {},
          isGitRepository: (_) => false,
          folderExists: (_) => true,
          pickFolder: () async => '/work/repo',
          pickFiles: (_) async => const PickCancelled(),
          statFile: (_) async => null,
          clipboard: FakeClipboard(),
          worktrees: () => CountedWorktrees(),
          shell: shell,
          host: linkedHost((name) => throw StateError('nothing starts in this test: $name'), sources: () => [...defaultLocalSources, ('Scripted', null)]),
          askChoices: FakeHost().call,
          layout: layout,
          surfaces: [...builtInSurfaces(), files, terminals],
          );
        }),
      mainWindow: shell.mainWindow(config, background: false),
    );
    await Future<void>.delayed(const Duration(seconds: 1));
    final agent = ScriptedAgent();
    final session = await agent.start(store);
    // Under v1 a prompt answers when its turn ends, which this one never does.
    unawaited(store.sendText('Fix addNumbers'));
    agent.update({'sessionUpdate': 'agent_message_chunk', 'content': {'type': 'text', 'text': 'Reading calc.js.'}});
    agent.ask(5, 'Edit a.txt');
    agent.ask(6, 'Edit b.txt');
    final scene = _Scene(store, agent, session, windows, shell, layout, dir, files, terminals);
    await scene.until(() => session.pendingPermissions.length == 2, 'the agent\'s requests to be waiting');
    return scene;
  }

  Future<void> until(FutureOr<bool> Function() done, String what, {Duration within = const Duration(seconds: 30)}) async {
    final end = DateTime.now().add(within);
    while (!await done()) {
      if (DateTime.now().isAfter(end)) throw StateError('timed out waiting for $what');
      await Future<void>.delayed(const Duration(milliseconds: 100));
    }
  }

  /// How many drawn texts say [needle], in the pop-out window and elsewhere.
  Map<String, int> _said(String needle) {
    final texts = _elements((e) => e.widget is RichText && (e.widget as RichText).text.toPlainText().contains(needle));
    return {'window': texts.where(_inWindow).length, 'main': texts.where((e) => !_inWindow(e)).length};
  }

  Future<Map<String, Object?>> state() async => {
    'windows': [
      for (final window in windows.windows) {'id': window.id, 'title': _plain(window.title), 'width': window.size.width, 'height': window.size.height},
    ],
    'chats': _elements((e) => e.widget is PopoutChat).length,
    'pending': [for (final q in session.pendingPermissions) q.title],
    'settled': [for (final q in session.chat.settledPermissions) '${q.outcome?.by}'],
    'queue': [for (final m in session.queue) m.text],
    'clients': [for (final c in session.chat.clients) c.id],
    'status': session.status.name,
    'answers': agent.answers().map((m) => m['id']).toList(),
    'prompts': agent.sent.where((m) => m['method'] == 'session/prompt').length,
    'visible': windows.main!.shown.value,
    'tray': shell.hasTray,
    'extra': extra,
    'strips': _strips(),
    'said': {
      'Reading calc.js.': _said('Reading calc.js.'),
      'And it is fixed.': _said('And it is fixed.'),
      'Edit b.txt': _said('Edit b.txt'),
      'Edit c.txt': _said('Edit c.txt'),
      'Answered in Canoa.': _said('Answered in Canoa.'),
      '2 messages wait for this turn to end.': _said('2 messages wait for this turn to end.'),
    },
  };

  /// The keys the framework heard, for what a step says when the shell was sent nothing.
  List<String> get _heard => _keyLog;

  /// What the keyboard sent the shell before the round being driven began, so that a round reads only its own.
  var _writtenBefore = 0;

  String get _written => _shells.opened.single.writes.join().substring(_writtenBefore);

  /// What the panel's terminal is and holds, wherever it is drawn: the shell and its screen, where the window put it, its scroll,
  /// and whether the platform's keyboard is attached to it.
  Map<String, Object?> _terminalNow() {
    final workspace = terminalShellsOf(_panelSurfaces(store).find('terminal')!.controller)!;
    final pane = workspace.focused!;
    final element = _terminalElement(pane);
    final position = element == null ? null : _scrollOf(element);
    final view = element == null ? null : View.of(element).viewId;
    return {
      'shells': _shells.opened.length,
      'pane': identityHashCode(pane),
      'screen': pane.terminal.buffer.getText().trimRight(),
      'written': _written,
      'drawn': element != null,
      'view': view,
      'pixels': position?.pixels,
      'max': position?.maxScrollExtent,
      'focused': pane.focusNode.hasPrimaryFocus,
      'connected': element == null ? false : _editOf(element)?.hasInputConnection ?? false,
      'files in this view': [
        for (final each in _elements((e) => e.widget is FilesPanel && View.of(e).viewId == view))
          if (_textBelow(each, 'the text of the notes file')) View.of(each).viewId,
      ],
      'file reads': _diskReads,
      'read log': _readLog.length > 8 ? _readLog.sublist(_readLog.length - 8) : [..._readLog],
      'main view': _mainView,
    };
  }

  /// A click on the terminal in the window titled [title], posted to that window as Windows delivers one (no mouse, no clipboard,
  /// and the window is not brought forward).
  Future<void> _click(String title) async {
    final element = _terminalElement(terminalShellsOf(_panelSurfaces(store).find('terminal')!.controller)!.focused!)!;
    final box = element.renderObject! as RenderBox;
    final at = box.localToGlobal(box.size.center(Offset.zero)) * View.of(element).devicePixelRatio;
    await WindowsInput.ofThisProcess(WindowsInputMode.posted, titled: title).click(at.dx, at.dy);
    await Future<void>.delayed(const Duration(milliseconds: 400));
  }

  /// [text] typed key by key in the window titled [title], and waited for until the shell has been sent it.
  Future<void> _type(String title, String text) async {
    final before = _written;
    // The windows are not the ones with the keyboard, so Windows turns no key into a character for them: the characters are given to
    // the client the terminal attached to the text input, as the platform gives it what a person types.
    final client = _textInput.client;
    if (client == null) throw StateError('the terminal has no text input attached');
    for (final rune in text.runes) {
      final character = String.fromCharCode(rune);
      final value = client.currentTextEditingValue ?? TextEditingValue.empty;
      client.updateEditingValue(value.copyWith(text: value.text + character, selection: TextSelection.collapsed(offset: value.text.length + character.length)));
      await Future<void>.delayed(const Duration(milliseconds: 30));
    }
    await until(() => _written.length >= before.length + text.length, 'the shell to be sent "$text", with the keys the framework heard $_heard and the terminal ${_terminalNow()..remove('screen')}');
    await Future<void>.delayed(const Duration(milliseconds: 300));
  }

  /// One step of a panel with a terminal going out to a window and back: [message] is `SLOT STEP`.
  Future<void> _terminalStep(String message) async {
    final [slotName, step] = message.split(' ');
    final right = slotName == 'right';
    final slot = right ? SurfaceSlot.right : SurfaceSlot.bottom;
    final title = right ? 'Right panel' : 'Bottom panel';
    final inMain = Brand.name;
    final inWindow = title;
    final words = right ? ['one', 'two', 'three'] : ['four', 'five', 'six'];
    final surfaces = _panelSurfaces(store);
    TerminalPane pane() => terminalShellsOf(surfaces.find('terminal')!.controller)!.focused!;
    String key(String name) => 'pt $slotName $name';
    switch (step) {
      case 'prepare':
        // The file's own window reads that file too; this round counts the panel's reads only.
        while (windows.windows.any((w) => _plain(w.title) == 'notes.txt')) {
          if (!closeWindowTitled('notes.txt')) throw StateError('no window of the file to close among ${windowTitles()}');
          await until(() => !windows.windows.any((w) => _plain(w.title) == 'notes.txt'), 'the file\'s window to close');
        }
        if (right) {
          // The Files tab holds a file, which the terminal's tab must leave where it is.
          surfaces.openSurface(files, null, (controller) => controller.data[FilesSurface.revealKey] = FileReveal('${folder.path}/notes.txt'));
          layout.showPanel(PanelSlot.right);
          await until(() => _elements((e) => e.widget is FilesPanel && (e.widget as FilesPanel).onOpenWindow != null).any((e) => _textBelow(e, 'the text of the notes file')), 'the file shown in the Files tab');
        }
        surfaces.move('terminal', slot);
        surfaces.openSurface(terminals);
        layout.showPanel(ConversationPanels.panelOf(slot));
        await until(() => _terminalElement(pane()) != null, 'the terminal drawn in the $slotName panel');
        // A screenful of output, as a program running in the shell would print it.
        for (var line = 1; line <= 200; line++) {
          pane().terminal.write('scroll line $line\r\n');
        }
        await until(() => pane().terminal.buffer.getText().contains('scroll line 200'), 'the output on the screen');
        await Future<void>.delayed(const Duration(milliseconds: 600));
        _writtenBefore = _shells.opened.single.writes.join().length;
        extra[key('start')] = _terminalNow();
      case 'before':
        await _click(inMain);
        extra[key('clicked in the main window')] = _terminalNow();
        await _type(inMain, 'echo ${words[0]}');
        final position = _scrollOf(_terminalElement(pane())!)!;
        position.jumpTo(position.maxScrollExtent / 2);
        await Future<void>.delayed(const Duration(milliseconds: 600));
        extra[key('before it goes out')] = _terminalNow();
      case 'out':
        final view = _first((e) => e.widget is ConversationView && (e.widget as ConversationView).panels != null)!;
        ShellFrame.of(view).openWindow(ConversationPanels.panelOf(slot));
        await until(() => windows.windows.any((w) => _plain(w.title) == title), 'the $slotName panel\'s window');
        await until(() {
          final element = _terminalElement(pane());
          return element != null && View.of(element).viewId != _mainView;
        }, 'the terminal drawn in the window');
        await Future<void>.delayed(const Duration(milliseconds: 800));
        extra[key('in the window')] = _terminalNow();
      case 'inwindow':
        await _click(inWindow);
        extra[key('clicked in the window')] = _terminalNow();
        await _type(inWindow, words[1]);
        // Typing takes the screen to its end; the scroll is put back in the middle for the way back to carry.
        final position = _scrollOf(_terminalElement(pane())!)!;
        position.jumpTo(position.maxScrollExtent / 2);
        await Future<void>.delayed(const Duration(milliseconds: 600));
        extra[key('typed in the window')] = _terminalNow();
      case 'othertab':
        surfaces.openSurface(files);
        await Future<void>.delayed(const Duration(milliseconds: 600));
        extra[key('the files tab')] = _terminalNow();
        surfaces.openSurface(terminals);
        await Future<void>.delayed(const Duration(milliseconds: 600));
        extra[key('the terminal tab again')] = _terminalNow();
      case 'back':
        (_elements((e) => e.widget is IconButton && (e.widget as IconButton).tooltip == 'Back to the main window').single.widget as IconButton).onPressed!();
        await until(() => !windows.windows.any((w) => _plain(w.title) == title), 'the $slotName panel\'s window to close');
        await until(() {
          final element = _terminalElement(pane());
          return element != null && View.of(element).viewId == _mainView;
        }, 'the terminal drawn in the main window again');
        await Future<void>.delayed(const Duration(milliseconds: 800));
        extra[key('back')] = _terminalNow();
      case 'after':
        await _click(inMain);
        extra[key('clicked back in the main window')] = _terminalNow();
        await _type(inMain, words[2]);
        await WindowsInput.ofThisProcess(WindowsInputMode.posted, titled: inMain).key('enter');
        await until(() => pane().terminal.buffer.getText().contains(words.join()), 'the shell to print what was typed');
        await Future<void>.delayed(const Duration(milliseconds: 500));
        extra[key('end')] = _terminalNow();
      default:
        throw ArgumentError('unknown terminal step $message');
    }
  }

  Future<Map<String, Object?>> handle(String message) async {
    switch (message) {
      case 'state':
        break;
      case 'open':
        final button = _elements((e) => e.widget is IconButton && (e.widget as IconButton).tooltip == 'Open in new window').single.widget as IconButton;
        button.onPressed!();
        await until(() => windows.windows.length == 1 && _chat != null, 'the window to draw the conversation');
      case 'answer_in_window':
        final question = session.pendingPermissions.first;
        _chat!.conversation.choosePermission(question, question.options.first);
        await until(() => agent.answerTo(5) != null, 'the window\'s answer to reach the agent');
      case 'answer_in_main':
        store.choosePermission(session, session.pendingPermissions.first.options.first);
        await until(() => agent.answerTo(6) != null, 'the main window answer to reach the agent');
        await until(() => _said('Answered in Canoa.')['window']! > 0, 'the window to say where it was answered');
      case 'both_send':
        await Future.wait([store.sendTextTo(session, 'from the main window', attached: false), _chat!.conversation.send('from the window')]);
        await until(() => session.queue.length == 2, 'both messages to be queued');
        await until(() => _said('2 messages wait for this turn to end.')['window']! > 0, 'the window to show the queue');
      case 'reply':
        agent.update({'sessionUpdate': 'agent_message_chunk', 'content': {'type': 'text', 'text': ' And it is fixed.'}});
        agent.ask(7, 'Edit c.txt');
        await until(() => _said('And it is fixed.')['window']! > 0 && _said('Edit c.txt')['window']! > 0, 'the reply and the new request in the window');
      case 'close_popout':
        if (Platform.isWindows) {
          if (!closeWindowTitled('Fix calc - Canoa')) throw StateError('no window to close among ${windowTitles()}');
        } else {
          windows.windows.single.close();
        }
        await until(() => windows.windows.isEmpty && _chat == null, 'the window to close');
      case 'close_main':
        // Its own close button on Windows; elsewhere nothing but the person closes it, so it is hidden as closing hides it.
        if (Platform.isWindows) {
          if (!closeWindowTitled(Brand.name)) throw StateError('no main window to close among ${windowTitles()}');
        } else {
          windows.main!.hide();
        }
        if (shell.hasTray) await until(() => !windows.main!.shown.value, 'the main window to go to the tray');
        await Future<void>.delayed(const Duration(seconds: 1));
      case 'restore':
        await shell.open();
        await until(() => windows.main!.shown.value, 'the main window');
      case 'dock':
        final dock = _elements((e) => e.widget is IconButton && _inWindow(e) && (e.widget as IconButton).tooltip == 'Bring back to the main window').single.widget as IconButton;
        dock.onPressed!();
        await until(() => windows.windows.isEmpty, 'the window to dock back');
      case 'open_sessions':
        _header().onPressed!();
        await until(() => windows.windows.length == 1 && _chatOf(session) != null, 'the first session\'s window');
        secondAgent = ScriptedAgent();
        second = await secondAgent.start(store);
        second.title = 'Second';
        second.cwd = folder.path;
        await until(() => _elements((e) => e.widget is IconButton && (e.widget as IconButton).tooltip == 'Open in new window').length == 1, 'the second session to be shown');
        _header().onPressed!();
        await until(() => windows.windows.length == 2 && _chatOf(second) != null, 'the second session\'s window');
      case 'send_second':
        final chat = _chatOf(second)!;
        await chat.conversation.send('typed in the second window');
        await until(() => secondAgent.sent.any((m) => _isPrompt(m) && jsonEncode(m).contains('typed in the second window')), 'the message to reach the second agent');
        await until(() => _saidIn(second, 'typed in the second window') > 0, 'the second window to show it');
        extra['second prompts'] = secondAgent.sent.where(_isPrompt).length;
        extra['first prompts'] = agent.sent.where(_isPrompt).length;
        extra['shown in the first window'] = _saidIn(session, 'typed in the second window');
        secondAgent.ask(9, 'Edit z.txt');
        await until(() => second.pendingPermissions.length == 1 && _saidIn(second, 'Edit z.txt') > 0, 'the second agent\'s request in its window');
        extra['first window waits on z'] = _saidIn(session, 'Edit z.txt');
        final question = second.pendingPermissions.first;
        chat.conversation.choosePermission(question, question.options.first);
        await until(() => secondAgent.answerTo(9) != null, 'the answer given in the second window to reach its agent');
        extra['first agent was answered 9'] = agent.answerTo(9) != null;
        extra['z settled by'] = [for (final q in second.chat.settledPermissions) '${q.outcome?.by}'];
      case 'second_home':
        // The files panel is the main window's, and the main window shows only what is its own tab: the second session comes back.
        final back = _elements((e) => e.widget is IconButton && _inChatOf(second, e) && (e.widget as IconButton).tooltip == 'Bring back to the main window').single.widget as IconButton;
        back.onPressed!();
        await until(() => windows.windows.length == 1 && store.selectedId == second.id, 'the second session to be back in the main window');
      case 'open_file':
        final surfaces = _panelSurfaces(store);
        surfaces.openSurface(files, SurfaceSlot.right);
        layout.showPanel(PanelSlot.right);
        await until(() => _treeRow('notes.txt') != null, 'the folder to be listed');
        _treeRow('notes.txt')!.onTap!();
        await until(() => _first((e) => e.widget is IconButton && e.widget.key == const ValueKey('files window')) != null, 'the file to be previewed');
        (_first((e) => e.widget is IconButton && e.widget.key == const ValueKey('files window'))!.widget as IconButton).onPressed!();
        await until(() => windows.windows.any((w) => _plain(w.title) == 'notes.txt'), 'the file\'s window');
        // The window's panel is the one with no button for a window of its own.
        Element? windowPanel() => _first((e) => e.widget is FilesPanel && (e.widget as FilesPanel).onOpenWindow == null);
        await until(() => windowPanel() != null && _textBelow(windowPanel()!, 'the text of the notes file'), 'the file\'s text in its window');
        extra['files panels'] = _elements((e) => e.widget is FilesPanel).length;
      case 'open_terminal':
        final surfaces = _panelSurfaces(store);
        final open = surfaces.openSurface(terminals, SurfaceSlot.bottom);
        layout.showPanel(PanelSlot.bottom);
        await until(() => _first((e) => e.widget is TerminalPanel) != null, 'the terminal panel');
        await terminals.openInWindow(_first((e) => e.widget is TerminalPanel)!, second, open.controller);
        await until(() => windows.windows.any((w) => _plain(w.title) == 'Shell 1: Second'), 'the terminal\'s window');
        final workspace = terminalShellsOf(open.controller)!;
        await until(() => workspace.focused?.state == PaneState.running, 'the shell to start');
        await until(() => _elements((e) => e.widget is TerminalView).length == 1, 'one screen, the window\'s');
        await until(() => _first((e) => e.widget.key == const ValueKey('terminal in window')) != null, 'the panel to say where it went');
        extra['screens'] = _elements((e) => e.widget is TerminalView).length;
        extra['panel says it is in a window'] = _first((e) => e.widget.key == const ValueKey('terminal in window')) != null;
        workspace.focused!.terminal.textInput(_multiply(6, 7));
        await until(() => workspace.focused!.terminal.buffer.getText().contains('42'), 'the shell to print what was run in the window');
        extra['shells opened'] = _shells.opened.length;
      case 'close_terminal_window':
        final workspace = terminalShellsOf(_panelSurfaces(store).find('terminal')!.controller)!;
        if (Platform.isWindows) {
          if (!closeWindowTitled('Shell 1: Second - Canoa')) throw StateError('no terminal window to close among ${windowTitles()}');
        } else {
          windows.windows.firstWhere((w) => _plain(w.title) == 'Shell 1: Second').close();
        }
        await until(() => !windows.windows.any((w) => _plain(w.title) == 'Shell 1: Second') && !workspace.inWindow, 'the terminal\'s window to close');
        await until(() => _elements((e) => e.widget is TerminalView).length == 1 && _first((e) => e.widget.key == const ValueKey('terminal in window')) == null, 'the panel to draw the shell again');
        extra['shell state'] = workspace.focused!.state.name;
        extra['shells after'] = _shells.opened.length;
        workspace.focused!.terminal.textInput(_multiply(7, 8));
        await until(() => workspace.focused!.terminal.buffer.getText().contains('56'), 'the same shell to answer once more');
        extra['screen keeps the first answer'] = workspace.focused!.terminal.buffer.getText().contains('42');
      case 'panel_window':
        final view = _first((e) => e.widget is ConversationView && (e.widget as ConversationView).panels != null)!;
        layout.showPanel(PanelSlot.right);
        await until(() => _first((e) => e.widget is FilesPanel && (e.widget as FilesPanel).onOpenWindow != null) != null, 'the files in the panel');
        ShellFrame.of(view).openWindow(PanelSlot.right);
        await until(() => windows.windows.any((w) => _plain(w.title) == 'Right panel'), 'the panel\'s window');
        await until(() => _first((e) => e.widget is FilesPanel && (e.widget as FilesPanel).onOpenWindow != null) == null, 'the panel to leave the main window');
        extra['placement'] = layout.panelPlacement(PanelSlot.right)?.name;
        // The file's own window and the panel's window each draw a viewer, neither with a button for another window.
        extra['files panels in windows'] = _elements((e) => e.widget is FilesPanel && (e.widget as FilesPanel).onOpenWindow == null).length;
        extra['files panels offering a window'] = _elements((e) => e.widget is FilesPanel && (e.widget as FilesPanel).onOpenWindow != null).length;
        extra['back button'] = _elements((e) => e.widget is IconButton && (e.widget as IconButton).tooltip == 'Back to the main window').length;
      case 'panel_back':
        (_elements((e) => e.widget is IconButton && (e.widget as IconButton).tooltip == 'Back to the main window').single.widget as IconButton).onPressed!();
        await until(() => !windows.windows.any((w) => _plain(w.title) == 'Right panel'), 'the panel\'s window to close');
        await until(() => _first((e) => e.widget is FilesPanel && (e.widget as FilesPanel).onOpenWindow != null) != null, 'the files back in the main window');
        extra['placement'] = layout.panelPlacement(PanelSlot.right)?.name;
        extra['open'] = layout.panelOpen(PanelSlot.right);
      case final String step when step.startsWith('pt '):
        await _terminalStep(step.substring(3));
      case 'tabs_start':
        // Closing the windows of the two sessions sent their tabs to the main window.
        await until(() => _strips().any((strip) => strip['inWindow'] == false && (strip['tabs'] as List).length == 2), 'the two sessions to be tabs of the main window');
      case 'tabs_move':
        await _tabMenu(second, const Key('tab-move-new'));
        await until(() => windows.windows.length == 1 && _chatOf(second) != null, 'the window of the second session');
        await until(() => _strips().every((strip) => (strip['tabs'] as List).length != 2), 'the main window to lose the tab');
        extra['chat of the first in a window'] = _chatOf(session) != null;
      case 'tabs_send':
        await _chatOf(second)!.conversation.send('typed in the tab window');
        await store.sendText('typed in the main tab');
        await until(() => _saidIn(second, 'typed in the tab window') > 0 || second.queue.any((m) => m.text == 'typed in the tab window'), 'the second session to take its message');
        extra['second queue'] = [for (final m in second.queue) '${m.text} from ${m.from}'];
        extra['first queue'] = [for (final m in session.queue) '${m.text} from ${m.from}'];
        extra['second prompts'] = secondAgent.sent.where(_isPrompt).length;
        extra['first prompts'] = agent.sent.where(_isPrompt).length;
        await until(() => _saidIn(second, '1 message waits for this turn to end.') > 0, 'the window to show its queue');
        extra['window says one waits'] = _saidIn(second, '1 message waits for this turn to end.');
      case 'tabs_back':
        final dock = _elements((e) => e.widget is IconButton && _inWindow(e) && (e.widget as IconButton).tooltip == 'Bring back to the main window').single.widget as IconButton;
        dock.onPressed!();
        await until(() => windows.windows.isEmpty && _strips().any((strip) => (strip['tabs'] as List).length == 2), 'the tab to be back in the main window');
        extra['clients after'] = [for (final c in second.chat.clients) c.id];
      case 'finish':
        final surfaces = _panelSurfaces(store);
        for (final window in [...windows.windows]) {
          window.close();
        }
        surfaces.close('terminal');
        extra['shell ended with its terminal'] = await Future.any([_shells.opened.single.exited.then((_) => true), Future.delayed(const Duration(seconds: 10), () => false)]);
        folder.deleteSync(recursive: true);
      default:
        throw ArgumentError('unknown message $message');
    }
    return state();
  }
}

/// A window's title without the app's name, which follows it.
String _plain(String title) => title.endsWith(' - ${Brand.name}') ? title.substring(0, title.length - ' - ${Brand.name}'.length) : title;

/// The button that opens the conversation shown in a window of its own.
IconButton _header() => _elements((e) => e.widget is IconButton && (e.widget as IconButton).tooltip == 'Open in new window').single.widget as IconButton;

/// The surfaces of the conversation the main window shows, as its panels draw them.
SessionSurfaces _panelSurfaces(SessionStore store) {
  final view = _first((e) => e.widget is ConversationView && (e.widget as ConversationView).panels != null)!.widget as ConversationView;
  return view.surfaces.of(store.selectedId!);
}
