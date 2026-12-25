// The panel's tab strip as caney draws it: every surface chosen from elsewhere is drawn, whatever the width, the tabs are named to a
// screen reader in both languages, the middle button closes, a surface that is hidden in the +N menu keeps its State, a drag over the
// strip selects no text, and the strip is as high as a pointer or a finger needs.
import 'package:caney/shell.dart' show PanelSlot, TabStrip;
import 'package:canoa/session_store.dart';
import 'package:canoa/shell/surface.dart';
import 'package:canoa/tabs/session_tab_strip.dart';
import 'package:flutter/foundation.dart' show TargetPlatform, debugDefaultTargetPlatformOverride;
import 'package:flutter/gestures.dart' show PointerDeviceKind, kPrimaryButton, kTertiaryButton;
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'fixtures/conversation_frame.dart';
import 'fixtures/work_panel_fixture.dart';

/// The States built, in order: one for each surface that was ever shown.
final _built = <String>[];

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
  Widget build(BuildContext context, ChatSession session, SurfaceController controller) => _Held(id);
}

class _Held extends StatefulWidget {
  const _Held(this.id);

  final String id;

  @override
  State<_Held> createState() => _HeldState();
}

class _HeldState extends State<_Held> {
  @override
  void initState() {
    super.initState();
    _built.add(widget.id);
  }

  @override
  Widget build(BuildContext context) => Center(child: Text('page of ${widget.id}'));
}

const _six = [
  _Probe('details', 'Details', Icons.info_outline),
  _Probe('changes', 'Changes', Icons.difference_outlined, count: '3'),
  _Probe('files', 'Files', Icons.folder_outlined),
  _Probe('subagents', 'Subagents', Icons.account_tree_outlined, count: '2'),
  _Probe('browser', 'Browser', Icons.public),
  _Probe('notes', 'Notes', Icons.sticky_note_2_outlined),
];

/// Fourteen surfaces, which no panel is wide enough for.
const _icons = [
  Icons.home, Icons.star, Icons.favorite, Icons.settings, Icons.search, Icons.build, Icons.cloud, Icons.map, Icons.mail, Icons.bolt, Icons.camera, Icons.event, Icons.lock, Icons.pets,
];
final _many = [for (var i = 0; i < 14; i++) _Probe('page$i', 'Page number $i', _icons[i])];

typedef _Rig = ({ConversationFrame frame, ChatSession session, SessionSurfaces open});

/// The conversation with the six surfaces open in the right panel, [panel] wide, [selected] chosen.
Future<_Rig> _rig(WidgetTester tester, {required double panel, double window = 1400, String language = 'en', int selected = 0, List<WorkSurface> surfaces = _six}) async {
  _built.clear();
  await tester.binding.setSurfaceSize(Size(window, 700));
  addTearDown(() => tester.binding.setSurfaceSize(null));
  final frame = ConversationFrame(WorkSurfaces(surfaces));
  addTearDown(frame.dispose);
  final session = frame.store.addProviderSession(title: 'Fix the build', agent: 'Claude Code', peerId: 'local:claude', remoteSessionId: 'r-1')
    ..status = SessionStatus.connected;
  frame.show(session);
  frame.layout
    ..setPanelOpen(PanelSlot.right, true)
    ..setPanelSize(PanelSlot.right, panel);
  final open = frame.surfaces.of(session.id);
  for (final each in surfaces) {
    open.openSurface(each, SurfaceSlot.right);
  }
  open.activate(surfaces[selected].id);
  await tester.pumpWidget(frame.app(language: language));
  await tester.pumpAndSettle();
  addTearDown(() => tester.pumpWidget(const SizedBox()));
  return (frame: frame, session: session, open: open);
}

void main() {
  for (final width in [320.0, 420.0, 700.0]) {
    testWidgets('a surface chosen from elsewhere is drawn in a panel ${width.round()} wide, with its whole label', (tester) async {
      final (:frame, :session, :open) = await _rig(tester, panel: width);
      final strip = tester.getRect(find.byType(TabStrip));
      expect(strip.width, closeTo(width, 2));
      for (final each in _six) {
        open.activate(each.id);
        await tester.pumpAndSettle();
        expect(tester.takeException(), isNull);
        expect(stripTab(each.id), findsOneWidget, reason: '${each.title} is drawn when it is chosen');
        expect(find.descendant(of: stripTab(each.id), matching: find.text(each.title)), findsOneWidget, reason: 'with its label');
        final tab = tester.getRect(stripTab(each.id));
        expect(tab.left, greaterThanOrEqualTo(strip.left - 0.5));
        expect(tab.right, lessThanOrEqualTo(strip.right + 0.5), reason: 'inside the strip, which never scrolls');
        expect(find.descendant(of: find.byType(TabStrip), matching: find.byType(Scrollable)), findsNothing);
      }
    });
  }

  testWidgets('a tab is named to a screen reader with its place, in English and in Spanish', (tester) async {
    final semantics = tester.ensureSemantics();
    await _rig(tester, panel: 700);
    expect(tester.getSemantics(stripTab('details')).label, contains('Details'));
    expect(tester.getSemantics(stripTab('details')).label, contains('tab 1 of 6'));
    expect(tester.getSemantics(stripTab('changes')).label, contains('3'));
    expect(find.byTooltip('New tab'), findsOneWidget);
    await tester.pumpWidget(const SizedBox());

    await _rig(tester, panel: 700, language: 'es');
    expect(tester.getSemantics(stripTab('details')).label, contains('pestaña 1 de 6'));
    expect(find.byTooltip('Pestaña nueva'), findsOneWidget);
    expect(find.byTooltip('Menú del panel'), findsOneWidget);
    semantics.dispose();
  });

  testWidgets('the middle button closes a tab, which ends its surface', (tester) async {
    final (:frame, :session, :open) = await _rig(tester, panel: 700);
    await tester.tap(stripTab('files'), buttons: kTertiaryButton);
    await tester.pumpAndSettle();
    expect(open.find('files'), isNull);
    expect(stripTab('files'), findsNothing);
    expect(open.find('details'), isNotNull);
  });

  testWidgets('a surface hidden in the +N menu keeps its State when it is shown again', (tester) async {
    final (:frame, :session, :open) = await _rig(tester, panel: 420, surfaces: _many);
    expect(find.textContaining('+'), findsWidgets, reason: 'fourteen tabs do not fit 420');
    final hidden = [for (final each in _many) if (stripTab(each.id).evaluate().isEmpty) each];
    expect(hidden, isNotEmpty);
    // Choosing a surface from the menu shows it; choosing another and coming back builds nothing again.
    final target = hidden.first;
    await tester.tap(find.textContaining('+').first);
    await tester.pumpAndSettle();
    await tester.tap(find.text(target.title).last);
    await tester.pumpAndSettle();
    expect(open.activeIn(SurfaceSlot.right)!.surface.id, target.id);
    final built = List.of(_built);
    open.activate('details');
    await tester.pumpAndSettle();
    open.activate(target.id);
    await tester.pumpAndSettle();
    expect(_built, built, reason: 'no surface was built a second time');
  });

  testWidgets('a drag over the strip selects no text of its tabs', (tester) async {
    await tester.binding.setSurfaceSize(const Size(700, 300));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    var selected = '';
    final store = SessionStore();
    addTearDown(store.dispose);
    final sessions = [
      for (final title in ['Alpha', 'Beta']) store.addProviderSession(title: title, agent: 'Claude Code', peerId: 'local:claude', remoteSessionId: title),
    ];
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SelectionArea(
            onSelectionChanged: (content) => selected = content?.plainText ?? '',
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
              const Text('Words that can be selected'),
              const SizedBox(height: 60),
              SessionTabStrip(sessions: sessions, current: sessions.first.id, onSelect: (_) {}, onReorder: (_, _) {}, actions: (_) => const []),
              const Text('Words after the tabs'),
            ]),
          ),
        ),
      ),
    );
    final start = tester.getTopLeft(find.text('Words that can be selected')) + const Offset(2, 6);
    final drag = await tester.startGesture(start, kind: PointerDeviceKind.mouse, buttons: kPrimaryButton);
    await drag.moveTo(tester.getCenter(find.text('Alpha')));
    await drag.moveTo(tester.getCenter(find.text('Beta')));
    await drag.moveTo(tester.getCenter(find.text('Words after the tabs')));
    await drag.up();
    await tester.pump();
    expect(selected, contains('Words'), reason: 'the drag selected what is selectable');
    expect(selected, isNot(contains('Alpha')));
    expect(selected, isNot(contains('Beta')));
  });

  testWidgets('the strip is 35 high for a pointer and 44 for a finger', (tester) async {
    addTearDown(() => debugDefaultTargetPlatformOverride = null);
    for (final (platform, height) in [(TargetPlatform.windows, 35.0), (TargetPlatform.linux, 35.0), (TargetPlatform.android, 44.0), (TargetPlatform.iOS, 44.0)]) {
      debugDefaultTargetPlatformOverride = platform;
      await _rig(tester, panel: 420);
      expect(tester.getSize(find.byType(TabStrip)).height, height, reason: '$platform');
      await tester.pumpWidget(const SizedBox());
    }
  });
}
