// The right and bottom panels: layout toggles and a Layout menu on one state with the frame, a launcher and tabs, panels that keep
// their surfaces and sizes while hidden, a surface that keeps its State when moved between panels, and a window that is too narrow
// for beside.
import 'dart:io' show Directory;

import 'package:caney/shell.dart' show PanelFocus, PanelPlacement, ResizeDivider, ShellFrame, ShellFrameControl;
import 'package:canoa/popout/item_windows.dart';
import 'package:canoa/session_store.dart';
import 'package:canoa/shell/canoa_layout.dart';
import 'package:canoa/shell/surface.dart';
import 'package:canoa/shell/work_panel.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fixtures/work_panel_fixture.dart';

import 'fixtures/conversation_frame.dart';
import 'fixtures/popout_windows.dart';
import 'fixtures/store_fixtures.dart' show PlatformTolerant;

/// The State a probe surface had, in the order they were made.
final _made = <_ProbeState>[];

class _Probe extends WorkSurface {
  const _Probe(this.id, this.title, {this.placements = const [SurfaceSlot.right], this.fails = false, this.shown = true});

  @override
  final String id;
  @override
  final String title;
  @override
  final List<SurfaceSlot> placements;
  final bool fails, shown;

  @override
  IconData get icon => Icons.extension_outlined;

  @override
  bool available(ChatSession session) => shown;

  @override
  Widget build(BuildContext context, ChatSession session, SurfaceController controller) {
    if (fails) throw StateError('no page');
    return _ProbeView(label: title);
  }
}

class _Scrolling extends WorkSurface {
  const _Scrolling();

  @override
  String get id => 'list';
  @override
  String get title => 'List';
  @override
  IconData get icon => Icons.list;
  @override
  List<SurfaceSlot> get placements => const [SurfaceSlot.right];

  @override
  bool available(ChatSession session) => true;

  @override
  Widget build(BuildContext context, ChatSession session, SurfaceController controller) =>
      ListView(children: [for (var i = 0; i < 40; i++) ListTile(title: Text('row $i'))]);
}

/// Says whether it would offer a window of its own: what a file or a terminal reads to offer one.
class _OwnWindow extends WorkSurface {
  const _OwnWindow();

  @override
  String get id => 'own';
  @override
  String get title => 'Own';
  @override
  IconData get icon => Icons.open_in_new;
  @override
  List<SurfaceSlot> get placements => const [SurfaceSlot.right];

  @override
  bool available(ChatSession session) => true;

  @override
  Widget build(BuildContext context, ChatSession session, SurfaceController controller) =>
      Text(SurfaceEnvironment.of(context).windows == null ? 'no window of its own' : 'a window of its own');
}

class _ProbeView extends StatefulWidget {
  const _ProbeView({required this.label});
  final String label;

  @override
  State<_ProbeView> createState() => _ProbeState();
}

class _ProbeState extends State<_ProbeView> {
  int taps = 0;

  @override
  void initState() {
    super.initState();
    _made.add(this);
  }

  @override
  Widget build(BuildContext context) => Center(
    child: TextButton(key: ValueKey('probe ${widget.label}'), onPressed: () => setState(() => taps++), child: Text('${widget.label} $taps')),
  );
}

class _Rig extends ConversationFrame {
  _Rig(List<WorkSurface> registry, {super.layout}) : super(WorkSurfaces(registry)) {
    first = _open('One');
    second = _open('Two');
    show(first);
  }

  late final ChatSession first, second;

  ChatSession _open(String title) => store.addProviderSession(
    title: title, agent: 'Claude Code', peerId: 'local:claude', remoteSessionId: 'r-$title',
  )..status = SessionStatus.connected;
}

Future<_Rig> _show(
  WidgetTester tester,
  List<WorkSurface> registry, {
  Size size = const Size(1200, 800),
  CanoaLayout? layout,
  String language = 'en',
  FakeWindows? windows,
}) async {
  await tester.binding.setSurfaceSize(size);
  addTearDown(() => tester.binding.setSurfaceSize(null));
  _made.clear();
  final rig = _Rig(registry, layout: layout);
  addTearDown(rig.dispose);
  if (windows != null) rig.handle.windows = ItemWindows(windows, store: rig.store);
  await tester.pumpWidget(rig.app(language: language, windows: windows));
  await tester.pump();
  return rig;
}

const _both = [
  _Probe('files', 'Files'),
  _Probe('terminal', 'Terminal', placements: [SurfaceSlot.bottom, SurfaceSlot.right]),
];

Finder _key(String key) => find.byKey(ValueKey(key));

Finder _body(SurfaceSlot slot) => find.byWidgetPredicate((widget) => widget is WorkPanelBody && widget.slot == slot);

double _rightWidth(WidgetTester tester) => tester.getSize(_body(SurfaceSlot.right)).width;

Finder _divider(String label) => find.byWidgetPredicate((widget) => widget is ResizeDivider && widget.label == label);

ShellFrameControl _frame(WidgetTester tester) => ShellFrame.of(tester.element(find.byKey(const ValueKey('conversation'))));

void main() {
  setUpAll(() => goldenFileComparator = PlatformTolerant(Uri.file('${Directory.current.path}/test/work_panel_test.dart')));

  group('the controls', () {
    testWidgets('a toggle shows only where its region has a surface for this view', (tester) async {
      await _show(tester, const [_Probe('files', 'Files')]);
      expect(_key('layout-left'), findsOneWidget);
      expect(_key('layout-right'), findsOneWidget);
      expect(_key('layout-bottom'), findsNothing, reason: 'nothing offers the bottom panel');
      await tester.pumpWidget(const SizedBox());
      final none = await _show(tester, const [_Probe('hidden', 'Hidden', shown: false)]);
      expect(_key('layout-right'), findsNothing);
      expect(_key('layout-bottom'), findsNothing);
      expect(none.layout.panelOpen(PanelSlot.right), isFalse);
    });

    testWidgets('a panel with nothing to show is not drawn though it stays open, and comes back once it has', (tester) async {
      final rig = await _show(tester, const [_Probe('files', 'Files')]);
      rig.layout.setPanelOpen(PanelSlot.right, true);
      await tester.pump();
      expect(_body(SurfaceSlot.right).hitTestable(), findsOneWidget);
      // Without an agent a new session's start screen is no conversation yet.
      rig.panels.noAgent = true;
      final draft = rig.store.addProviderSession(title: 'Draft', agent: 'Claude Code', peerId: 'local:claude', remoteSessionId: 'r-d')
        ..status = SessionStatus.draft;
      rig.show(draft);
      await tester.pump();
      expect(_divider('Resize the right panel'), findsNothing, reason: 'no empty panel beside the conversation');
      rig.show(rig.first);
      await tester.pump();
      expect(_body(SurfaceSlot.right).hitTestable(), findsOneWidget);
    });

    testWidgets('each has a tooltip with its shortcut and is pressed while its region shows', (tester) async {
      final rig = await _show(tester, _both);
      expect(find.byTooltip('Toggle section index (Ctrl+B)'), findsOneWidget);
      expect(find.byTooltip('Toggle bottom panel (Ctrl+`)'), findsOneWidget);
      expect(find.byTooltip('Toggle right panel (Ctrl+Alt+B)'), findsOneWidget);
      expect(tester.widget<IconButton>(_key('layout-right')).isSelected, isFalse);
      await tester.tap(_key('layout-right'));
      await tester.pump();
      expect(rig.layout.panelOpen(PanelSlot.right), isTrue);
      expect(tester.widget<IconButton>(_key('layout-right')).isSelected, isTrue);
      expect(tester.widget<IconButton>(_key('layout-left')).isSelected, isTrue);
      await tester.tap(_key('layout-left'));
      await tester.pump();
      expect(rig.layout.sideCollapsed(CanoaLayout.conversations), isTrue);
      expect(tester.widget<IconButton>(_key('layout-left')).isSelected, isFalse);
    });

    testWidgets('the Layout menu and the toggles act on one state: Focus main view hides the panels, Restore layout brings them back', (tester) async {
      final rig = await _show(tester, _both);
      await tester.tap(_key('layout-right'));
      await tester.tap(_key('layout-bottom'));
      await tester.pump();
      expect(rig.layout.panelOpen(PanelSlot.right) && rig.layout.panelOpen(PanelSlot.bottom), isTrue);
      await tester.tap(_key('layout-menu'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Focus main view'));
      await tester.pumpAndSettle();
      expect(_frame(tester).focus, PanelFocus.main);
      expect(find.byType(WorkPanelBody).hitTestable(), findsNothing, reason: 'the panels are out of sight');
      expect(tester.widget<IconButton>(_key('layout-right')).isSelected, isFalse);
      expect(_key('layout-restore'), findsOneWidget);
      await tester.tap(_key('layout-restore'));
      await tester.pumpAndSettle();
      expect(_frame(tester).focus, PanelFocus.none);
      expect(find.byType(WorkPanelBody).hitTestable(), findsNWidgets(2));
      expect(tester.widget<IconButton>(_key('layout-right')).isSelected, isTrue);
    });

    testWidgets('Reset layout shows the index, hides both panels and sets every size back', (tester) async {
      final rig = await _show(tester, _both);
      rig.layout
        ..toggleSide(CanoaLayout.conversations)
        ..setPanelOpen(PanelSlot.right, true)
        ..setPanelOpen(PanelSlot.bottom, true)
        ..setPanelSize(PanelSlot.right, 500)
        ..setPanelSize(PanelSlot.bottom, 300);
      await tester.pump();
      await tester.tap(_key('layout-menu'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Reset layout'));
      await tester.pumpAndSettle();
      expect(rig.layout.sideCollapsed(CanoaLayout.conversations), isFalse);
      expect((rig.layout.panelOpen(PanelSlot.right), rig.layout.panelOpen(PanelSlot.bottom)), (false, false));
      expect((rig.layout.panelSize(PanelSlot.right), rig.layout.panelSize(PanelSlot.bottom)), (null, null));
    });

    testWidgets('Reset layout puts a panel back at its first size after a drag', (tester) async {
      final rig = await _show(tester, _both);
      rig.layout.setPanelOpen(PanelSlot.right, true);
      await tester.pump();
      final firstRight = _rightWidth(tester);
      await tester.drag(_divider('Resize the right panel'), const Offset(-100, 0));
      await tester.pumpAndSettle();
      expect(_rightWidth(tester), firstRight + 100);
      // The menu's command and the panel opened again before a frame is drawn: the panel stays, its size is cleared.
      rig.layout
        ..reset()
        ..setPanelOpen(PanelSlot.right, true);
      await tester.pumpAndSettle();
      expect(rig.layout.panelSize(PanelSlot.right), isNull);
      expect(_rightWidth(tester), firstRight, reason: 'the panel is drawn at its first size, not the dragged one');
    });

    testWidgets('a toggle pressed while the main view is alone ends that and shows its panel', (tester) async {
      final rig = await _show(tester, _both);
      rig.layout.setPanelOpen(PanelSlot.right, true);
      await tester.pump();
      _frame(tester).setFocus(PanelFocus.main);
      await tester.pump();
      await tester.tap(_key('layout-right'));
      await tester.pumpAndSettle();
      expect(_frame(tester).focus, PanelFocus.none);
      expect(rig.layout.panelOpen(PanelSlot.right), isTrue);
      expect(find.byType(WorkPanelBody).hitTestable(), findsOneWidget);
    });
  });

  group('the right panel', () {
    testWidgets('empty it offers the surfaces in a launcher, and opening one leaves a tab and a + menu for the rest', (tester) async {
      final rig = await _show(tester, _both);
      await tester.tap(_key('layout-right'));
      await tester.pump();
      expect(find.text('Open a surface'), findsOneWidget);
      expect(_key('launch files'), findsOneWidget);
      expect(stripAdd, findsNothing, reason: 'the launcher is the menu while there is nothing open');
      await tester.tap(_key('launch files'));
      await tester.pump();
      expect(find.text('Open a surface'), findsNothing);
      expect(stripTab('files'), findsOneWidget);
      expect(find.byTooltip('New tab'), findsOneWidget);
      await tester.tap(stripAdd);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Terminal'));
      await tester.pumpAndSettle();
      expect(rig.surfaces.of(rig.first.id).inSlot(SurfaceSlot.right).map((each) => each.surface.id), ['files', 'terminal']);
      expect(rig.surfaces.of(rig.first.id).activeIn(SurfaceSlot.right)!.surface.id, 'terminal');
    });

    testWidgets('switching tabs keeps every surface as it was, and closing one ends it', (tester) async {
      final rig = await _show(tester, _both);
      rig.layout
        ..setPanelOpen(PanelSlot.right, true)
        ..setPanelSize(PanelSlot.right, 520);
      final mine = rig.surfaces.of(rig.first.id)
        ..openSurface(_both[0])
        ..openSurface(_both[1], SurfaceSlot.right);
      await tester.pump();
      await tester.tap(_key('probe Terminal'));
      await tester.pump();
      expect(find.text('Terminal 1'), findsOneWidget);
      await tester.tap(stripTab('files'));
      await tester.pump();
      expect(find.text('Terminal 1').hitTestable(), findsNothing, reason: 'it is out of sight');
      expect(_made, hasLength(2), reason: 'neither was built again');
      await tester.tap(stripTab('terminal'));
      await tester.pump();
      expect(find.text('Terminal 1'), findsOneWidget);
      await tester.tap(stripClose('terminal'));
      await tester.pump();
      expect(mine.find('terminal'), isNull);
      expect(stripTab('terminal'), findsNothing);
      expect(mine.activeIn(SurfaceSlot.right)!.surface.id, 'files');
    });

    testWidgets('hiding it keeps its surfaces and its size, and showing it finds them as they were', (tester) async {
      final rig = await _show(tester, _both);
      rig.surfaces.of(rig.first.id).openSurface(_both[0]);
      rig.layout
        ..setPanelOpen(PanelSlot.right, true)
        ..setPanelSize(PanelSlot.right, 500);
      await tester.pump();
      expect(_rightWidth(tester), 500);
      await tester.tap(_key('probe Files'));
      await tester.pump();
      final state = _made.single;
      await tester.tap(_key('layout-right'));
      await tester.pump();
      expect(find.byType(WorkPanelBody).hitTestable(), findsNothing, reason: 'hidden');
      expect(_rightWidth(tester), 500, reason: 'kept at its size out of sight');
      expect(rig.layout.panelSize(PanelSlot.right), 500);
      await tester.tap(_key('layout-right'));
      await tester.pump();
      expect(_rightWidth(tester), 500);
      expect(_made, hasLength(1));
      expect(identical(_made.single, state) && state.taps == 1, isTrue, reason: 'the same State, its count intact');
    });

    testWidgets('hiding it with a surface that scrolls, with a screen reader on', (tester) async {
      final rig = await _show(tester, const [_Scrolling()]);
      rig.surfaces.of(rig.first.id).openSurface(rig.surfaces.registry.single);
      rig.layout.setPanelOpen(PanelSlot.right, true);
      await tester.pump();
      expect(find.text('row 0'), findsOneWidget);
      rig.layout.setPanelOpen(PanelSlot.right, false);
      await tester.pumpAndSettle();
      expect(find.text('row 0').hitTestable(), findsNothing);
    });

    testWidgets('it is resized by a drag within 320 and half the window, and set back by a double click', (tester) async {
      final rig = await _show(tester, _both);
      rig.layout.setPanelOpen(PanelSlot.right, true);
      await tester.pump();
      expect(_rightWidth(tester), 420);
      final divider = _divider('Resize the right panel');
      await tester.drag(divider, const Offset(-60, 0));
      await tester.pump();
      expect(_rightWidth(tester), 480);
      await tester.drag(divider, const Offset(-900, 0));
      await tester.pump();
      expect(_rightWidth(tester), 600, reason: 'half of 1200');
      await tester.drag(divider, const Offset(900, 0));
      await tester.pump();
      expect(_rightWidth(tester), CanoaLayout.rightMin);
      await tester.tap(divider);
      await tester.pump(const Duration(milliseconds: 50));
      await tester.tap(divider);
      await tester.pump(const Duration(milliseconds: 500));
      expect(_rightWidth(tester), 420);
      expect(rig.layout.panelSize(PanelSlot.right) ?? CanoaLayout.rightDefault, CanoaLayout.rightDefault);
    });

    testWidgets('Fill the work area gives it the work area and Restore returns to the arrangement it left', (tester) async {
      final rig = await _show(tester, _both);
      rig.layout
        ..setPanelOpen(PanelSlot.right, true)
        ..setPanelSize(PanelSlot.right, 500);
      await tester.pump();
      await tester.tap(find.byTooltip('Fill the work area'));
      await tester.pumpAndSettle();
      expect(_frame(tester).focus, PanelFocus.right);
      expect(_rightWidth(tester), 1200 - 57, reason: 'the window less the rail and its border');
      expect(find.text('conversation of One').hitTestable(), findsNothing);
      await tester.tap(find.byTooltip('Restore the layout'));
      await tester.pumpAndSettle();
      expect(_frame(tester).focus, PanelFocus.none);
      expect(_rightWidth(tester), 500);
      expect(find.text('conversation of One'), findsOneWidget);
    });

    testWidgets('a surface that cannot be built says so in its place, and the conversation and the other surface go on', (tester) async {
      final rig = await _show(tester, const [_Probe('files', 'Files'), _Probe('broken', 'Broken', fails: true)]);
      rig.layout.setPanelOpen(PanelSlot.right, true);
      rig.surfaces.of(rig.first.id)
        ..openSurface(rig.surfaces.registry[1])
        ..openSurface(rig.surfaces.registry[0]);
      await tester.pump();
      expect(tester.takeException(), isNull);
      expect(find.text('conversation of One'), findsOneWidget);
      expect(_key('probe Files'), findsOneWidget);
      await tester.tap(stripTab('broken'));
      await tester.pump();
      expect(find.textContaining('Broken could not be shown'), findsOneWidget);
    });
  });

  group('moving a surface', () {
    testWidgets('between the right and the bottom panel keeps the same State, the same controller and what was typed in it', (tester) async {
      final rig = await _show(tester, _both);
      final mine = rig.surfaces.of(rig.first.id);
      final opened = mine.openSurface(_both[1], SurfaceSlot.right);
      rig.layout.setPanelOpen(PanelSlot.right, true);
      await tester.pump();
      await tester.tap(_key('probe Terminal'));
      await tester.tap(_key('probe Terminal'));
      await tester.pump();
      final state = _made.single;
      expect(state.taps, 2);
      await tester.tap(frameMenu);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Move to the bottom panel'));
      await tester.pumpAndSettle();
      expect(opened.slot, SurfaceSlot.bottom);
      expect(rig.layout.panelOpen(PanelSlot.bottom), isTrue, reason: 'the panel it went to shows it');
      expect(_made, hasLength(1), reason: 'not built again');
      expect(identical(_made.single, state), isTrue);
      expect(find.text('Terminal 2'), findsOneWidget);
      expect(identical(mine.find('terminal')!.controller, opened.controller), isTrue);
      expect(mine.inSlot(SurfaceSlot.right), isEmpty);
      // And back, from the bottom panel's menu.
      await tester.tap(find.descendant(of: find.byWidgetPredicate((widget) => widget is WorkPanelBar && widget.slot == SurfaceSlot.bottom), matching: frameMenu));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Move to the right panel'));
      await tester.pumpAndSettle();
      expect(opened.slot, SurfaceSlot.right);
      expect(_made, hasLength(1));
      expect(find.text('Terminal 2'), findsOneWidget);
    });

    test('a surface is moved only where it may be shown', () {
      final mine = SessionSurfaces();
      mine.openSurface(_both[0]);
      expect(mine.move('files', SurfaceSlot.bottom), isFalse);
      expect(mine.find('files')!.slot, SurfaceSlot.right);
      mine.openSurface(_both[1]);
      expect(mine.find('terminal')!.slot, SurfaceSlot.bottom, reason: 'it opens where its first placement is');
      expect(mine.move('terminal', SurfaceSlot.right), isTrue);
    });
  });

  group('a panel in a window of its own', () {
    testWidgets('goes out in Canoa\'s words, its surfaces offering no window of their own, and comes back', (tester) async {
      final windows = FakeWindows(draw: true);
      final rig = await _show(tester, const [_OwnWindow()], size: const Size(1800, 800), language: 'es', windows: windows);
      rig.surfaces.of(rig.first.id).openSurface(rig.surfaces.registry.single);
      rig.layout.setPanelOpen(PanelSlot.right, true);
      await tester.pump();
      expect(find.text('a window of its own'), findsOneWidget, reason: 'in the main window a file or a terminal can go to one');
      await tester.tap(frameMenu);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Abrir en una ventana'));
      await tester.pumpAndSettle();
      expect(windows.opened.single.title, 'Panel derecho');
      expect(rig.layout.panelPlacement(PanelSlot.right), PanelPlacement.window);
      final window = _key('window-0');
      expect(find.descendant(of: window, matching: find.text('no window of its own')), findsOneWidget,
          reason: 'it is in a window already: one way out for a person, the whole panel');
      expect(find.descendant(of: window, matching: stripTab('own')), findsOneWidget, reason: 'Canoa\'s tabs in its bar');
      expect(find.descendant(of: window, matching: find.byTooltip('Pestaña nueva')), findsOneWidget, reason: 'the bar in the app\'s language');
      expect(find.text('a window of its own'), findsNothing, reason: 'not in the main window too');
      await tester.tap(find.descendant(of: window, matching: find.byTooltip('Volver a la ventana principal')));
      await tester.pumpAndSettle();
      expect(windows.opened.single.isClosed, isTrue);
      expect(_key('window-0'), findsNothing);
      expect(rig.layout.panelPlacement(PanelSlot.right), isNull, reason: 'placed as before, by the width');
      expect(find.text('a window of its own'), findsOneWidget, reason: 'back beside the conversation');
    });
  });

  group('the bottom panel', () {
    testWidgets('has a toggle only once a surface offers it, then a height set by a drag within 140 and 60% of the window', (tester) async {
      final rig = await _show(tester, _both);
      expect(_key('layout-bottom'), findsOneWidget);
      rig.layout.setPanelOpen(PanelSlot.bottom, true);
      await tester.pump();
      double height() => tester.getSize(_body(SurfaceSlot.bottom)).height + tester.getSize(find.byType(WorkPanelBar)).height + 1;
      expect(height(), 260);
      final divider = _divider('Resize the bottom panel');
      await tester.drag(divider, const Offset(0, -60));
      await tester.pump();
      expect(height(), 320);
      await tester.drag(divider, const Offset(0, -900));
      await tester.pump();
      expect(height(), 480, reason: '60% of 800');
      await tester.drag(divider, const Offset(0, 900));
      await tester.pump();
      expect(height(), CanoaLayout.bottomMin);
      await tester.pump(const Duration(milliseconds: 500));
      await tester.tap(_key('layout-bottom'));
      await tester.pump();
      expect(find.byType(WorkPanelBody).hitTestable(), findsNothing);
      expect(rig.layout.panelSize(PanelSlot.bottom), CanoaLayout.bottomMin);
    });
  });

  group('sessions', () {
    testWidgets('each has its own surfaces, restored when it is shown again', (tester) async {
      final rig = await _show(tester, _both);
      rig.layout.setPanelOpen(PanelSlot.right, true);
      rig.surfaces.of(rig.first.id).openSurface(_both[0]);
      await tester.pump();
      expect(stripTab('files'), findsOneWidget);
      rig.show(rig.second);
      await tester.pump();
      expect(stripTab('files'), findsNothing);
      expect(find.text('Open a surface'), findsOneWidget, reason: 'the second session has opened nothing');
      expect(find.text('conversation of Two'), findsOneWidget);
      rig.show(rig.first);
      await tester.pump();
      expect(stripTab('files'), findsOneWidget);
      expect(rig.surfaces.of(rig.first.id).open.single.controller, isNotNull);
    });
  });

  group('a narrow window', () {
    testWidgets('shows one panel across it with a way back to the conversation', (tester) async {
      final rig = await _show(tester, _both, size: const Size(390, 800));
      rig.layout.setPanelOpen(PanelSlot.right, true);
      rig.surfaces.of(rig.first.id).openSurface(_both[0]);
      await tester.pump();
      expect(_rightWidth(tester), 390);
      expect(find.text('conversation of One').hitTestable(), findsNothing);
      await tester.tap(_key('panel-back'));
      await tester.pumpAndSettle();
      expect(find.byType(WorkPanelBody).hitTestable(), findsNothing);
      expect(find.text('conversation of One'), findsOneWidget);
      expect(_key('probe Files').hitTestable(), findsNothing);
    });
  });

  group('persistence', () {
    test('panel flags and sizes come back', () async {
      final backend = MemoryLayoutStore();
      final first = CanoaLayout(store: backend)
        ..setPanelOpen(PanelSlot.right, true)
        ..setPanelSize(PanelSlot.right, 512, keep: true)
        ..setPanelSize(PanelSlot.bottom, 300, keep: true);
      await first.flush();
      final again = CanoaLayout(store: backend);
      await again.load();
      expect((again.panelOpen(PanelSlot.right), again.panelOpen(PanelSlot.bottom)), (true, false));
      expect((again.panelSize(PanelSlot.right), again.panelSize(PanelSlot.bottom)), (512, 300));
    });
  });

  group('goldens', () {
    testWidgets('the right panel with its launcher, at desktop width', (tester) async {
      final rig = await _show(tester, _both);
      rig.layout.setPanelOpen(PanelSlot.right, true);
      await tester.pump();
      await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/work_panel_launcher_desktop.png'));
    });

    testWidgets('the right and bottom panels with tabs, at desktop width', (tester) async {
      final rig = await _show(tester, _both);
      rig.layout
        ..setPanelOpen(PanelSlot.right, true)
        ..setPanelOpen(PanelSlot.bottom, true);
      rig.surfaces.of(rig.first.id)
        ..openSurface(_both[0])
        ..openSurface(_both[1], SurfaceSlot.bottom);
      await tester.pump();
      await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/work_panel_desktop.png'));
    });

    testWidgets('a panel across a phone, with its way back', (tester) async {
      final rig = await _show(tester, _both, size: const Size(390, 800));
      rig.layout.setPanelOpen(PanelSlot.right, true);
      rig.surfaces.of(rig.first.id).openSurface(_both[0]);
      await tester.pump();
      await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/work_panel_phone.png'));
    });
  });
}
