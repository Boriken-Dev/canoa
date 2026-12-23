// The windows of the web app as a bare Flutter page for a browser test: the session list, the Files panel and a terminal's shells of
// the real app, over two conversations answered by an agent in the page ("echo: TEXT") and a shell that runs what is typed ("ran:
// LINE"). A conversation, a file and a terminal each open in a browser window of their own, a view of this one page, and so does the
// conversation's right panel with the files in it, through the app's frame. Built beside the app with
//   flutter build web --release --no-web-resources-cdn -t tool/windows_page.dart -o <dir>
// and driven by `clients/browser/chromium/e2e/web_windows.mjs`, which reads what the page holds through `canoaWindows*`.
import 'dart:async';
import 'dart:convert';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';

import 'package:caney/caney.dart' show AppWindows, AppWindowsScope, pickFiles;
import 'package:caney/shell.dart' show PanelSlot, ShellFrameController;
import 'package:canoa/chat/conversation_panels.dart';
import 'package:canoa/acp/client.dart';
import 'package:canoa/chat/attach_drop.dart';
import 'package:canoa/chat/clipboard.dart' show SystemClipboard;
import 'package:canoa/chat/composer.dart' show ComposerKit, SessionComposer;
import 'package:canoa/popout/item_windows.dart' show ItemWindows;
import 'package:canoa/popout/platform.dart' as platform;
import 'package:canoa/popout/popout_hub.dart';
import 'package:canoa/rail/session_rail.dart';
import 'package:canoa/served/host_files.dart';
import 'package:canoa/l10n/app_text.dart' show AppTextHost;
import 'package:canoa/session_store.dart';
import 'package:canoa/settings/shell_settings.dart' show HostShell;
import 'package:canoa/shell/app_palette.dart' show ConversationHandle;
import 'package:canoa/shell/canoa_layout.dart';
import 'package:canoa/shell/shell.dart';
import 'package:canoa/shell/surface.dart';
import 'package:canoa/store/links.dart' show LinkField;
import 'package:canoa/surfaces/files_surface.dart';
import 'package:canoa/surfaces/terminal_controller.dart';
import 'package:canoa/surfaces/terminal_surface.dart';
import 'package:canoa/theme/look.dart';
import 'package:flutter/rendering.dart' show RenderBox;
import 'package:flutter/scheduler.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';
import 'package:xterm2/xterm.dart' show TerminalView;

/// An agent in the page: it answers a prompt with `echo: TEXT` and ends the turn.
final class _Echo {
  _Echo(this.id);

  final String id;
  final incoming = StreamController<String>();
  late VerifiedAgent client;

  Future<ChatSession> start(SessionStore store, String title) async {
    client = VerifiedAgent.fromChild(
      label: 'Echo',
      messages: incoming.stream,
      decider: store.askPermission,
      close: () async {},
      send: (line) async {
        final message = jsonDecode(line) as Map<String, dynamic>;
        final method = message['method'];
        if (method == 'initialize') {
          _reply(message['id'], {'protocolVersion': 1, 'agentCapabilities': {'promptCapabilities': {'image': true, 'embeddedContext': true}}});
        } else if (method == 'session/new') {
          _reply(message['id'], {'sessionId': id});
        } else if (method == 'session/prompt') {
          final text = ((message['params'] as Map)['prompt'] as List).map((part) => (part as Map)['text'] ?? '').join();
          incoming.add(jsonEncode({
            'jsonrpc': '2.0',
            'method': 'session/update',
            'params': {'sessionId': id, 'update': {'sessionUpdate': 'agent_message_chunk', 'content': {'type': 'text', 'text': 'echo: $text'}}},
          }));
          _reply(message['id'], {'stopReason': 'end_turn'});
        } else if (message['id'] != null && method != null) {
          _reply(message['id'], <String, Object?>{});
        }
      },
    );
    await client.initialize();
    final opened = await client.openSession(cwd: '/ws');
    final session = store.addProviderSession(title: title, agent: 'Echo', peerId: client.peerId, remoteSessionId: opened.id, cwd: '/ws');
    store.attachVerifiedClient(session.id, client);
    return session;
  }

  void _reply(Object? id, Object? result) => incoming.add(jsonEncode({'jsonrpc': '2.0', 'id': id, 'result': result}));
}

/// A folder of two files on a host that holds nothing else.
final class _Files implements WorkspaceFiles {
  final reads = <String>[];

  static const _texts = {'/ws/notes.txt': 'notes of the host', '/ws/todo.txt': 'todo of the host'};

  @override
  Future<HostFolderListing> listFolders({String? path, bool hidden = false, bool files = false}) async => HostFolderListing(
    path: '/ws',
    parent: null,
    entries: [for (final entry in _texts.keys) HostFolderEntry(name: entry.substring(4), path: entry, isFolder: false)],
    more: false,
  );

  @override
  Future<HostFileRead> readFile(String path, {int? maxBytes}) async {
    reads.add(path);
    final bytes = Uint8List.fromList(utf8.encode(_texts[path] ?? ''));
    return HostFileRead(path: path, name: path.substring(4), size: bytes.length, kind: 'text', truncated: false, bytes: bytes);
  }
}

/// A shell that echoes what is typed and runs a line when Enter comes: `ran: LINE`.
final class _Shell implements RemoteTerminal {
  _Shell() : serial = ++_made;

  static var _made = 0;

  /// Which shell this is, in the order they were started.
  final int serial;
  final _out = StreamController<List<int>>();
  final writes = <String>[];
  var _line = '';

  /// Output the shell prints on its own, as a program running in it would.
  void print(String text) => _out.add(utf8.encode(text));

  @override
  String get folder => '/ws';
  @override
  String get shell => 'page-shell';
  @override
  Stream<List<int>> get output => _out.stream;
  @override
  Future<int?> get exited => Completer<int?>().future;
  @override
  Future<void> write(String text) async {
    writes.add(text);
    for (final rune in text.runes) {
      final char = String.fromCharCode(rune);
      if (char == '\r') {
        _out.add(utf8.encode('\r\nran: $_line\r\n'));
        _line = '';
      } else {
        _line += char;
        _out.add(utf8.encode(char));
      }
    }
  }

  @override
  Future<void> resize(int cols, int rows) async {}
  @override
  Future<void> close() async {}
}

final class _Host implements TerminalHost {
  _Host(this.shells$);

  final List<_Shell> shells$;

  @override
  Future<RemoteTerminal> open({String? cwd, String? shell, required int cols, required int rows}) async {
    final made = _Shell();
    shells$.add(made);
    return made;
  }

  @override
  Future<List<HostShell>> shells() async => const [];
}

/// A conversation's composer and the place a file can be dropped on, as the app draws them, for the checks of attaching a file.
class _AttachPane extends StatefulWidget {
  const _AttachPane({required this.store, required this.session});

  final SessionStore store;
  final ChatSession session;

  @override
  State<_AttachPane> createState() => _AttachPaneState();
}

class _AttachPaneState extends State<_AttachPane> {
  final _input = TextEditingController();
  final _kit = ComposerKit(pickFiles: pickFiles, clipboard: const SystemClipboard());

  @override
  void dispose() {
    _input.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    body: AttachDrop(
      store: widget.store,
      session: widget.session,
      kit: _kit,
      child: Column(children: [
        const Expanded(child: Center(child: Text('drop files here'))),
        SessionComposer(store: widget.store, session: widget.session, controller: _input, kit: _kit, onSend: () {}, simple: true),
      ]),
    ),
  );
}

/// Two conversations as the tabs of one window, built as the tabbed window builds them: each under an `Offstage`, the one not shown
/// hidden and still alive.
class _AttachTabs extends StatelessWidget {
  const _AttachTabs({required this.store, required this.sessions, required this.shown});

  final SessionStore store;
  final List<ChatSession> sessions;
  final ValueNotifier<int> shown;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: shown,
    builder: (context, _) => Stack(fit: StackFit.expand, children: [
      for (final (at, session) in sessions.indexed)
        Offstage(
          key: ValueKey('tab-${session.id}'),
          offstage: at != shown.value,
          child: TickerMode(enabled: at == shown.value, child: _AttachPane(store: store, session: session)),
        ),
    ]),
  );
}

/// What the framework holds of the focus and of the text field that has it, in whichever window: the view it is drawn in, and the
/// field's text, selection and composing range, which only the framework knows (the browser's own input may have moved on).
String _focusState() {
  final primary = FocusManager.instance.primaryFocus;
  final context = primary?.context;
  final field = context?.findAncestorStateOfType<EditableTextState>();
  final value = field?.widget.controller.value;
  return jsonEncode({
    'view': context == null ? null : View.maybeOf(context)?.viewId,
    'field': value == null ? null : {'text': value.text, 'selection': [value.selection.start, value.selection.end], 'composing': [value.composing.start, value.composing.end]},
  });
}

int _frames = 0;
final _keys = <String>[];

Future<void> main(List<String> args) async {
  WidgetsFlutterBinding.ensureInitialized();
  // What the checks of the keyboard and of the frames read: the keys the framework heard, and how many frames it drew.
  HardwareKeyboard.instance.addHandler((event) {
    _keys.add('${event is KeyDownEvent ? 'down' : event is KeyUpEvent ? 'up' : 'repeat'}:${event.logicalKey.keyLabel}${HardwareKeyboard.instance.isControlPressed ? '+ctrl' : ''}');
    if (_keys.length > 60) _keys.removeAt(0);
    return false;
  });
  SchedulerBinding.instance.addPersistentFrameCallback((_) => _frames++);

  final store = SessionStore();
  final first = await _Echo('s1').start(store, 'Fix calc');
  await _Echo('s2').start(store, 'Plan docs');
  store.select(first.id);
  // The windows are the app root's: they are known once the page is built, and the driver reads them after that.
  late final AppWindows windows;
  late final PopoutHub hub;
  late final ItemWindows items;
  var bound = false;
  final shells = <_Shell>[];
  final files = _Files();
  final controller = SurfaceController(TerminalSurface.surfaceId);
  final terminal = TerminalSurface((session) => TerminalOnHost(_Host(shells)));
  final home = GlobalKey();
  final layout = CanoaLayout();
  final setting = ValueNotifier('this_window');
  // A terminal of the page's own view, for the second conversation: a shell of its own beside the one the windows draw.
  final pageTerminalShown = ValueNotifier(false);
  final pageTerminalController = SurfaceController(TerminalSurface.surfaceId);
  // A composer of the page's own view, for the second conversation: attachments there beside the window's.
  final pageAttachShown = ValueNotifier(false);

  // Settings, Appearance, Open in: what main.dart does with `[appearance] open_in`.
  void openIn(String value) {
    hub.openInNewWindows = value == 'new_windows';
    items.openInNewWindows = value == 'new_windows';
    setting.value = value;
  }

  String describe() => jsonEncode({
    'selected': store.sessions.where((session) => session.id == store.selectedId).firstOrNull?.title,
    'sessions': [
      for (final session in store.sessions) {'title': session.title, 'poppedOut': hub.isPoppedOut(session), 'messages': [for (final message in session.messages) message.text]},
    ],
    'windows': [for (final window in windows.windows) window.title.replaceFirst(RegExp(r' - [^-]+$'), '')],
    'attended': windows.attended.value,
    'attachments': {
      for (final session in store.sessions) session.title: [for (final attachment in session.attachments) attachment.name],
    },
    'items': items.keys,
    'filesRead': files.reads,
    'openInNewWindows': items.openInNewWindows,
    'shellsOpened': shells.length,
    'shellWrites': [for (final shell in shells) shell.writes.join()],
    'shellWriteLists': [for (final shell in shells) shell.writes],
    'panel': layout.panelOpen(PanelSlot.right) ? (layout.panelPlacement(PanelSlot.right)?.name ?? 'beside') : 'closed',
    'shellScreen': terminal.shellsFor(controller, store.sessions.first)?.focused?.terminal.buffer.getText() ?? '',
  });

  globalContext['canoaWindowsFocus'] = (() => _focusState().toJS).toJS;
  globalContext['canoaWindowsFrames'] = (() => _frames.toJS).toJS;
  globalContext['canoaWindowsKeys'] = (() => jsonEncode(_keys).toJS).toJS;
  globalContext['canoaWindowsKeysReset'] = (_keys.clear).toJS;
  globalContext['canoaWindowsOpenIn'] = ((JSString value) => openIn(value.toDart)).toJS;
  globalContext['canoaWindowsState'] = (() => describe().toJS).toJS;
  globalContext['canoaWindowsShowPageTerminal'] = ((JSBoolean shown) => pageTerminalShown.value = shown.toDart).toJS;
  globalContext['canoaWindowsShowPageAttach'] = ((JSBoolean shown) => pageAttachShown.value = shown.toDart).toJS;
  globalContext['canoaWindowsOpenAttach'] = (() {
    unawaited(items.show(key: 'attach', session: first.id, title: 'Attach', builder: (_) => _AttachPane(store: store, session: first)));
  }).toJS;
  final attachTab = ValueNotifier(0);
  globalContext['canoaWindowsOpenAttachTabs'] = (() {
    attachTab.value = 0;
    unawaited(items.show(key: 'attach-tabs', session: first.id, title: 'Attach tabs', builder: (_) => _AttachTabs(store: store, sessions: store.sessions.toList(), shown: attachTab)));
  }).toJS;
  // A link of the app (a Store page's address) in a window of its own, to the address the driver names.
  globalContext['canoaWindowsOpenLink'] = ((JSString address) {
    final uri = Uri.parse(address.toDart);
    unawaited(items.show(key: 'link', session: first.id, title: 'Link', builder: (_) => Scaffold(
      body: Center(child: LinkField(label: 'Home page', uri: uri, shown: 'open the linked page')),
    )));
  }).toJS;
  globalContext['canoaWindowsShowAttachTab'] = ((JSNumber at) => attachTab.value = at.toDartInt).toJS;
  globalContext['canoaWindowsOpenSession'] =((JSString title) {
    final session = store.sessions.firstWhere((each) => each.title == title.toDart);
    unawaited(hub.moveToNewWindow(session));
  }).toJS;
  globalContext['canoaWindowsOpenTerminal'] = (() {
    unawaited(terminal.openInWindow(home.currentContext!, first, controller));
  }).toJS;

  final filesSurface = FilesSurface((session) => files);
  final filesController = SurfaceController(FilesSurface.surfaceId);
  // The conversation's panels, with the files and a terminal of its own (a shell of the panel, apart from the page's) in the app's frame.
  final frame = ShellFrameController();
  final panelShells = <_Shell>[];
  final panelTerminal = TerminalSurface((session) => TerminalOnHost(_Host(panelShells)));
  final panels = ConversationPanels(store: store, surfaces: WorkSurfaces([filesSurface, panelTerminal]), layout: layout, handle: ConversationHandle());
  globalContext['canoaWindowsPanelOut'] = (() {
    store.select(first.id);
    panels.surfaces.of(first.id).openSurface(filesSurface);
    layout.setPanelOpen(PanelSlot.right, true);
    frame.frame!.openWindow(PanelSlot.right);
  }).toJS;
  PanelSlot slotNamed(String name) => name == 'bottom' ? PanelSlot.bottom : PanelSlot.right;
  // A surface in a panel, as a click on its tab would: the terminal's library first, then the surface in [slot].
  globalContext['canoaWindowsPanelShow'] = ((JSString slot, JSString surface) {
    store.select(first.id);
    final panel = slotNamed(slot.toDart);
    if (surface.toDart == 'terminal') {
      unawaited(TerminalSurface.load().then((_) {
        panels.surfaces.of(first.id).openSurface(panelTerminal, ConversationPanels.slotOf(panel));
        layout.showPanel(panel);
      }));
    } else {
      panels.surfaces.of(first.id).openSurface(filesSurface, ConversationPanels.slotOf(panel));
      layout.showPanel(panel);
    }
  }).toJS;
  globalContext['canoaWindowsPanelFile'] = ((JSString path) => panels.openInFiles(first, path.toDart)).toJS;
  globalContext['canoaWindowsPanelWindow'] = ((JSString slot) => frame.frame!.openWindow(slotNamed(slot.toDart))).toJS;
  // The panels as they were before: nothing open, no shell (closing the terminal's surface ends its shell).
  globalContext['canoaWindowsPanelReset'] = (() {
    final mine = panels.surfaces.of(first.id);
    for (final id in [for (final each in mine.open) each.surface.id]) {
      mine.close(id);
    }
    layout.setPanelOpen(PanelSlot.right, false);
    layout.setPanelOpen(PanelSlot.bottom, false);
    panelShells.clear();
  }).toJS;
  TerminalPane? panelPane() {
    final open = panels.surfaces.of(first.id).find(TerminalSurface.surfaceId);
    return open == null ? null : terminalShellsOf(open.controller)?.focused;
  }

  // The panel's shell prints [count] lines, as a program would.
  globalContext['canoaWindowsPanelPrint'] = ((JSNumber count) {
    for (var line = 1; line <= count.toDartInt; line++) {
      panelShells.last.print('scroll line $line\r\n');
    }
  }).toJS;
  // The panel's terminal where it is drawn, in the coordinates of the view it is in: its middle, and where its scroll stands.
  globalContext['canoaWindowsPanelTerminal'] = (() {
    final pane = panelPane();
    if (pane == null) return 'null'.toJS;
    Element? view;
    void find(Element element) {
      if (view != null) return;
      if (element.widget is TerminalView && (element.widget as TerminalView).terminal == pane.terminal) {
        view = element;
        return;
      }
      element.visitChildren(find);
    }

    WidgetsBinding.instance.rootElement!.visitChildren(find);
    final found = view;
    if (found == null) return 'null'.toJS;
    final box = found.renderObject as RenderBox;
    final middle = box.localToGlobal(box.size.center(Offset.zero));
    ScrollPosition? position;
    void scrollable(Element element) {
      if (position != null) return;
      if (element is StatefulElement && element.state is ScrollableState) {
        position = (element.state as ScrollableState).position;
        return;
      }
      element.visitChildren(scrollable);
    }

    found.visitChildren(scrollable);
    return jsonEncode({
      'x': middle.dx,
      'y': middle.dy,
      'view': View.of(found).viewId,
      'pixels': position?.pixels,
      'max': position?.maxScrollExtent,
      'focused': pane.focusNode.hasPrimaryFocus,
    }).toJS;
  }).toJS;
  String panelState() {
    final pane = panelPane();
    return jsonEncode({
      'right': layout.panelOpen(PanelSlot.right) ? (layout.panelPlacement(PanelSlot.right)?.name ?? 'beside') : 'closed',
      'bottom': layout.panelOpen(PanelSlot.bottom) ? (layout.panelPlacement(PanelSlot.bottom)?.name ?? 'beside') : 'closed',
      'shells': panelShells.length,
      'writes': [for (final shell in panelShells) shell.writes.join()],
      'screen': pane?.terminal.buffer.getText() ?? '',
      'pane': pane == null ? null : identityHashCode(pane),
      'shellSerial': panelShells.isEmpty ? null : panelShells.last.serial,
      'filesRead': [...files.reads],
    });
  }

  globalContext['canoaWindowsPanelState'] = (() => panelState().toJS).toJS;
  platform.startApp(Builder(builder: (root) {
    if (!bound) {
      windows = root.getInheritedWidgetOfExactType<AppWindowsScope>()!.windows;
      hub = PopoutHub(store, windows, kit: () => ComposerKit(pickFiles: pickFiles, clipboard: const SystemClipboard()));
      items = ItemWindows(windows, store: store);
      bound = true;
    }
    return MaterialApp(
    debugShowCheckedModeBanner: false,
    theme: themeFor(LookId.canoa, Brightness.dark),
    builder: (context, child) => AppTextHost(language: 'en', child: child!),
    home: Builder(builder: (context) => CanoaFrame(
      layout: layout,
      controller: frame,
      offers: panels.offers,
      sections: [
        canoaSection(
          id: CanoaLayout.conversations,
          label: 'Conversations',
          symbol: 'conversations',
          right: panels.panel(context, PanelSlot.right),
          bottom: panels.panel(context, PanelSlot.bottom),
          main: ListenableBuilder(
      listenable: Listenable.merge([store, hub, items, setting, pageTerminalShown, pageAttachShown]),
      builder: (context, _) => Scaffold(
        body: SurfaceEnvironment(
          store: store,
          onComment: (_) {},
          onOpenChild: () {},
          windows: items,
          child: Builder(
            key: home,
            builder: (context) => Row(children: [
              SizedBox(
                width: 320,
                child: SessionRail(
                  store: store,
                  onNewSession: () {},
                  onSearch: () {},
                  onClose: store.close,
                  onOpenWindow: hub.moveToNewWindow,
                  opensInWindow: hub.openInNewWindows,
                ),
              ),
              Expanded(
                child: Column(children: [
                  // A text field of the page's own view, for the checks of the focus between the page and its windows.
                  const Padding(padding: EdgeInsets.all(8), child: TextField(decoration: InputDecoration(labelText: 'opener field'))),
                  Expanded(child: filesSurface.build(context, first, filesController)),
                  if (pageTerminalShown.value)
                    SizedBox(height: 220, child: terminal.build(context, store.sessions.last, pageTerminalController)),
                  if (pageAttachShown.value) SizedBox(height: 260, child: _AttachPane(store: store, session: store.sessions.firstWhere((each) => each.title == 'Plan docs'))),
                ]),
              ),
            ]),
          ),
        ),
      ),
    ),
        ),
      ],
    )),
    );
  }));
}
