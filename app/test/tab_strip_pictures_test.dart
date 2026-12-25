// Pictures of the tab strips as a person sees them, written only with CANOA_SAMPLES_DIR set (real letters, both looks): the right
// panel at three widths with six tabs, the shells of the terminal, the conversations' tabs with 3 and with 14, and a phone's width.
@TestOn('vm')
library;

import 'dart:async';
import 'dart:convert';

import 'package:canoa/popout/hub_tabs.dart';
import 'package:canoa/popout/popout_hub.dart';
import 'package:canoa/session_store.dart';
import 'package:canoa/settings/shell_settings.dart' show HostShell;
import 'package:canoa/shell/canoa_layout.dart';
import 'package:canoa/shell/surface.dart';
import 'package:canoa/surfaces/terminal_controller.dart';
import 'package:canoa/surfaces/terminal_panel.dart';
import 'package:canoa/surfaces/terminal_surface.dart';
import 'package:canoa/theme/look.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'fixtures/conversation_frame.dart';
import 'fixtures/popout_windows.dart';
import 'fixtures/sample_render.dart' show samplesSkip;
import 'fixtures/scripted_agent.dart';

class _Probe extends WorkSurface {
  const _Probe(this.id, this.title, this.icon, {this.count});

  @override
  final String id;
  @override
  final String title;
  @override
  final IconData icon;
  final String? count;

  @override
  List<SurfaceSlot> get placements => const [SurfaceSlot.right];
  @override
  bool available(ChatSession session) => true;
  @override
  String? badge(ChatSession session, SurfaceController controller) => count;
  @override
  Widget build(BuildContext context, ChatSession session, SurfaceController controller) => Center(child: Text(title));
}

const _six = [
  _Probe('details', 'Details', Icons.info_outline),
  _Probe('changes', 'Changes', Icons.difference_outlined, count: '3'),
  _Probe('files', 'Files', Icons.folder_outlined),
  _Probe('subagents', 'Subagents', Icons.account_tree_outlined, count: '2'),
  _Probe('browser', 'Browser', Icons.public),
  _Probe('notes', 'Notes', Icons.sticky_note_2_outlined),
];

const _looks = [Brightness.light, Brightness.dark];

final class _Shell implements RemoteTerminal {
  @override
  String get folder => '/home';
  @override
  String get shell => 'test-shell';
  final _out = StreamController<List<int>>();
  final _exit = Completer<int?>();

  @override
  Stream<List<int>> get output => _out.stream;
  @override
  Future<int?> get exited => _exit.future;
  @override
  Future<void> write(String text) async {}
  @override
  Future<void> resize(int cols, int rows) async {}
  @override
  Future<void> close() async {
    if (!_exit.isCompleted) _exit.complete(null);
    await _out.close();
  }

  void print(String text) => _out.add(utf8.encode(text));
}

final class _Host implements TerminalHost {
  final opened = <_Shell>[];

  @override
  Future<RemoteTerminal> open({String? cwd, String? shell, required int cols, required int rows}) async {
    final shell = _Shell();
    opened.add(shell);
    return shell;
  }

  @override
  Future<List<HostShell>> shells() async => const [];
}

Future<void> _settle(WidgetTester tester) async {
  await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 30)));
  await tester.pump(const Duration(milliseconds: 80));
}

String _name(String scene, Brightness look) => 'tab_strip_${scene}_${look.name}.png';

Future<void> _panel(WidgetTester tester, String scene, {required double size, required double panel, List<WorkSurface> registry = _six, int selected = 2, bool phone = false}) async {
  for (final look in _looks) {
    await tester.binding.setSurfaceSize(Size(size, phone ? 760 : 560));
    final frame = ConversationFrame(WorkSurfaces(registry));
    final session = frame.store.addProviderSession(title: 'Fix the build', agent: 'Claude Code', peerId: 'local:claude', remoteSessionId: 'r-1')
      ..status = SessionStatus.connected;
    frame.show(session);
    frame.layout
      ..setPanelOpen(PanelSlot.right, true)
      ..setPanelSize(PanelSlot.right, panel);
    final open = frame.surfaces.of(session.id);
    for (final each in registry) {
      open.openSurface(each, SurfaceSlot.right);
    }
    open.activate(registry[selected].id);
    await tester.pumpWidget(frame.app(brightness: look));
    await _settle(tester);
    await expectLater(find.byType(MaterialApp), matchesGoldenFile(_name(scene, look)));
    await tester.pumpWidget(const SizedBox());
    frame.dispose();
  }
  await tester.binding.setSurfaceSize(null);
}

Future<void> _sessionTabs(WidgetTester tester, String scene, {required int count, required double width, int current = 0}) async {
  for (final look in _looks) {
    await tester.binding.setSurfaceSize(Size(width, 200));
    final store = SessionStore();
    final windows = FakeWindows(draw: true);
    final hub = PopoutHub(store, windows);
    final sessions = <ChatSession>[];
    final titles = ['Fix the build', 'Review the pull request', 'Notes', 'Release', 'Tests', 'Account', 'Spanish', 'Planning', 'Ideas', 'Docs', 'Cleanup', 'A long title that says a good deal', 'Mail', 'Done'];
    for (var i = 0; i < count; i++) {
      final agent = ScriptedAgent();
      final session = await tester.runAsync(() => agent.start(store)) as ChatSession;
      store.rename(session, titles[i % titles.length]);
      sessions.add(session);
    }
    store.select(sessions[current].id);
    await tester.pumpWidget(
      windows.host(
        MaterialApp(
          debugShowCheckedModeBanner: false,
          theme: themeFor(LookId.canoa, look),
          home: Scaffold(body: Column(children: [HubTabStrip(hub: hub, windowKey: PopoutHub.mainKey), const Expanded(child: SizedBox())])),
        ),
      ),
    );
    await _settle(tester);
    await expectLater(find.byType(MaterialApp), matchesGoldenFile(_name(scene, look)));
    await tester.pumpWidget(const SizedBox());
    hub.dispose();
    store.dispose();
  }
  await tester.binding.setSurfaceSize(null);
}

void main() {
  final skip = samplesSkip;
  setUpAll(TerminalSurface.load);

  for (final width in [320.0, 420.0, 700.0]) {
    testWidgets('the right panel at ${width.round()} with six tabs', (tester) async {
      await _panel(tester, 'panel_${width.round()}', size: width + 700, panel: width);
    }, skip: skip);
  }

  testWidgets('the right panel on a phone', (tester) async {
    await _panel(tester, 'panel_phone', size: 390, panel: 390, phone: true);
  }, skip: skip);

  testWidgets('the conversations\' tabs: three, fourteen, and on a phone', (tester) async {
    await _sessionTabs(tester, 'sessions_3', count: 3, width: 900);
    await _sessionTabs(tester, 'sessions_14', count: 14, width: 900, current: 9);
    await _sessionTabs(tester, 'sessions_phone', count: 5, width: 390, current: 1);
  }, skip: skip);

  testWidgets('the terminal\'s shells in the panel and in the Terminal section', (tester) async {
    for (final look in _looks) {
      final host = _Host();
      final terminal = TerminalSurface((_) => TerminalOnHost(host));
      await tester.binding.setSurfaceSize(const Size(1120, 560));
      final frame = ConversationFrame(WorkSurfaces([terminal]));
      final session = frame.store.addProviderSession(title: 'Fix the build', agent: 'Claude Code', peerId: 'local:claude', remoteSessionId: 'r-1')
        ..status = SessionStatus.connected;
      frame.show(session);
      frame.layout
        ..setPanelOpen(PanelSlot.right, true)
        ..setPanelSize(PanelSlot.right, 420);
      final open = frame.surfaces.of(session.id).openSurface(terminal, SurfaceSlot.right, (controller) => terminal.workspaceFor(controller, session));
      final shells = terminal.shellsFor(open.controller, session)!
        ..newTab()
        ..newTab()
        ..newTab()
        ..rename(terminal.shellsFor(open.controller, session)!.tabs[0], 'build');
      await tester.pumpWidget(frame.app(brightness: look));
      await _settle(tester);
      await expectLater(find.byType(MaterialApp), matchesGoldenFile(_name('terminal_panel', look)));
      await tester.pumpWidget(const SizedBox());
      await tester.runAsync(shells.release);
      frame.dispose();

      final workspace = TerminalWorkspace(host: host, cwd: '/home')
        ..newTab()
        ..newTab()
        ..newTab();
      await tester.binding.setSurfaceSize(const Size(420, 300));
      await tester.pumpWidget(MaterialApp(debugShowCheckedModeBanner: false, theme: themeFor(LookId.canoa, look), home: Scaffold(body: TerminalPanel(workspace: workspace))));
      await _settle(tester);
      await expectLater(find.byType(MaterialApp), matchesGoldenFile(_name('terminal_section', look)));
      await tester.pumpWidget(const SizedBox());
      await tester.runAsync(workspace.release);
    }
    await tester.binding.setSurfaceSize(null);
  }, skip: skip);
}
