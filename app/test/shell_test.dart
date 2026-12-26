// The shell is caney's frame as Canoa draws it: a rail of icons, the selected section's index and its main view; a button hides
// only the index, the divider is dragged or moved with the keys, the layout comes back after a restart, a narrow window and a phone
// have the rail beside the index in a drawer, and the frame mirrors for right-to-left and speaks Spanish.
import 'dart:convert';
import 'dart:io' show FileSystemException;

import 'package:canoa/l10n/app_text.dart';
import 'package:canoa/shell/canoa_layout.dart';
import 'package:canoa/shell/shell.dart';
import 'package:canoa/theme/look.dart';
import 'package:caney/shell.dart' show ResizeDivider, SectionRail;
import 'package:material_ui/material_ui.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

const _toggle = ValueKey('layout-left');
final _divider = find.byType(ResizeDivider);

/// Two sections with an index and one without; the first's main view holds a text field whose text must outlive a visit elsewhere.
Widget _app(CanoaLayout layout, {String language = 'en', TextDirection? direction}) => MaterialApp(
  theme: themeFor(LookId.canoa, Brightness.dark),
  builder: (context, child) => AppTextHost(
    language: language,
    child: direction == null ? child! : Directionality(textDirection: direction, child: child!),
  ),
  home: CanoaFrame(
    layout: layout,
    sections: [
      canoaSection(
        id: 'chats',
        label: 'Chats',
        icon: Icons.chat_bubble_outline,
        index: const Material(child: Center(child: Text('chats index'))),
        main: const Material(child: TextField(key: Key('draft'))),
      ),
      canoaSection(
        id: 'tools',
        label: 'Tools',
        icon: Icons.tune,
        index: const Material(child: Center(child: Text('tools index'))),
        main: const Material(child: Center(child: Text('tools main'))),
      ),
      canoaSection(id: 'settings', label: 'Settings', icon: Icons.settings_outlined, main: const Material(child: Center(child: Text('settings main'))), atFoot: true),
    ],
  ),
);

Future<void> _show(WidgetTester tester, CanoaLayout layout, {Size size = const Size(1100, 700), String language = 'en', TextDirection? direction}) async {
  await tester.binding.setSurfaceSize(size);
  addTearDown(() => tester.binding.setSurfaceSize(null));
  await tester.pumpWidget(_app(layout, language: language, direction: direction));
  await tester.pump();
}

Rect _rect(WidgetTester tester, Finder finder) => tester.getRect(find.ancestor(of: finder, matching: find.byType(Material)).first);

double _indexWidth(WidgetTester tester) => _rect(tester, find.text('chats index')).width;

/// A [Tooltip] that says [message].
Finder _tip(String message) => find.byWidgetPredicate((widget) => widget is Tooltip && widget.message == message);

/// A [Semantics] widget whose label is [label].
Finder _labelled(String label) => find.byWidgetPredicate((widget) => widget is Semantics && widget.properties.label == label);

Future<void> _openDrawer(WidgetTester tester) async {
  tester.state<ScaffoldState>(find.byType(Scaffold).first).openDrawer();
  await tester.pumpAndSettle();
}

void main() {
  group('the selector', () {
    testWidgets('names each section in a tooltip and for a screen reader, with Settings at its foot', (tester) async {
      await _show(tester, CanoaLayout());
      for (final name in const ['Chats', 'Tools', 'Settings']) {
        expect(_tip(name), findsOneWidget);
        expect(_labelled(name), findsOneWidget);
      }
      final settings = tester.getTopLeft(find.byKey(const ValueKey('section settings'))).dy;
      expect(settings, greaterThan(tester.getTopLeft(find.byKey(const ValueKey('section tools'))).dy));
      expect(settings, greaterThan(500), reason: 'at the foot');
      expect(tester.getSize(find.byType(SectionRail)).width, 56, reason: 'icons alone, however wide the window');
      await tester.binding.setSurfaceSize(const Size(1900, 900));
      await tester.pump();
      expect(tester.getSize(find.byType(SectionRail)).width, 56);
    });

    testWidgets('a screen reader hears the rail and the index', (tester) async {
      final semantics = tester.ensureSemantics();
      await _show(tester, CanoaLayout());
      expect(find.bySemanticsLabel('Chats'), findsOneWidget);
      expect(find.bySemanticsLabel('Resize the section index'), findsOneWidget);
      expect(find.text('chats index'), findsOneWidget);
      expect(find.bySemanticsLabel('chats index'), findsOneWidget);
      semantics.dispose();
    });

    testWidgets('choosing a section shows its index and its main view; one with no index shows only the main view', (tester) async {
      final layout = CanoaLayout();
      await _show(tester, layout);
      expect(find.text('chats index'), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('section tools')));
      await tester.pump();
      expect(find.text('tools index'), findsOneWidget);
      expect(find.text('tools main'), findsOneWidget);
      expect(find.text('chats index'), findsNothing);
      await tester.tap(find.byKey(const ValueKey('section settings')));
      await tester.pump();
      expect(find.text('settings main'), findsOneWidget);
      expect(find.textContaining('index'), findsNothing);
      expect(find.byKey(_toggle).hitTestable(), findsNothing, reason: 'nothing to hide');
    });

    testWidgets('a section left keeps its main view as it was, a draft included', (tester) async {
      await _show(tester, CanoaLayout());
      await tester.enterText(find.byKey(const Key('draft')), 'half a thought');
      await tester.tap(find.byKey(const ValueKey('section tools')));
      await tester.pump();
      expect(find.byKey(const Key('draft')).hitTestable(), findsNothing);
      await tester.tap(find.byKey(const ValueKey('section chats')));
      await tester.pump();
      expect(find.text('half a thought'), findsOneWidget);
    });
  });

  group('the index', () {
    testWidgets('the button hides only the index, says so in its tooltip, is pressed while the index shows, and brings it back at its old width', (tester) async {
      final layout = CanoaLayout()..setSideWidth('chats', 340);
      await _show(tester, layout);
      expect(_indexWidth(tester), 340);
      final before = tester.getSize(find.byKey(const Key('draft'))).width;
      expect(find.byTooltip('Toggle section index (Ctrl+B)'), findsOneWidget);
      expect(tester.widget<IconButton>(find.byKey(_toggle)).isSelected, isTrue);
      await tester.tap(find.byKey(_toggle));
      await tester.pump();
      expect(layout.sideCollapsed('chats'), isTrue);
      expect(find.text('chats index'), findsNothing);
      expect(find.byType(SectionRail), findsOneWidget, reason: 'the selector stays');
      expect(tester.widget<IconButton>(find.byKey(_toggle)).isSelected, isFalse, reason: 'a way back stays');
      expect(tester.getSize(find.byKey(const Key('draft'))).width, greaterThan(before), reason: 'the main view takes the room');
      await tester.tap(find.byKey(_toggle));
      await tester.pump();
      expect(_indexWidth(tester), 340);
    });

    testWidgets('hiding one section\'s index leaves another\'s alone, and the draft survives the move', (tester) async {
      final layout = CanoaLayout();
      await _show(tester, layout);
      await tester.enterText(find.byKey(const Key('draft')), 'kept');
      await tester.tap(find.byKey(_toggle));
      await tester.pump();
      expect(find.text('kept'), findsOneWidget, reason: 'the field moved in the tree and kept its text');
      await tester.tap(find.byKey(const ValueKey('section tools')));
      await tester.pump();
      expect(find.text('tools index'), findsOneWidget);
    });

    testWidgets('a drag resizes within 200 and 480 pixels, and a screen reader hears what it resizes', (tester) async {
      final layout = CanoaLayout();
      await _show(tester, layout);
      expect(_indexWidth(tester), 260);
      expect(tester.widget<ResizeDivider>(_divider).label, 'Resize the section index');
      await tester.drag(_divider, const Offset(60, 0));
      await tester.pump();
      expect(_indexWidth(tester), 320);
      await tester.drag(_divider, const Offset(400, 0));
      await tester.pump();
      expect(_indexWidth(tester), CanoaLayout.maxIndex);
      await tester.drag(_divider, const Offset(-900, 0));
      await tester.pump();
      expect(_indexWidth(tester), CanoaLayout.minIndex);
      await tester.tap(_divider);
      await tester.pump(const Duration(milliseconds: 500));
      await tester.sendKeyEvent(LogicalKeyboardKey.home);
      await tester.pump();
      expect(_indexWidth(tester), 260, reason: "Home goes back to the look's own width");
    });

    testWidgets('Reset layout puts the index back at its first width right after a drag', (tester) async {
      final layout = CanoaLayout();
      await _show(tester, layout);
      await tester.drag(_divider, const Offset(60, 0));
      await tester.pumpAndSettle();
      expect(_indexWidth(tester), 320);
      layout.reset();
      await tester.pumpAndSettle();
      expect(_indexWidth(tester), 260, reason: 'drawn at its first width, not the dragged one');
    });
  });
  group('kept across runs', () {
    testWidgets('the section, each width, the hidden index, the item and the scroll come back', (tester) async {
      final backend = MemoryLayoutStore();
      final first = CanoaLayout(store: backend)
        ..setSideWidth('chats', 300, keep: true)
        ..toggleSide('tools')
        ..setItem('chats', 'local-3')
        ..setScroll('chats', 120)
        ..select('tools');
      await first.flush();
      final again = CanoaLayout(store: backend);
      await again.load();
      expect(again.section, 'tools');
      expect(again.indexWidth('chats', 260), 300);
      expect(again.sideCollapsed('tools'), isTrue);
      expect(again.sideCollapsed('chats'), isFalse);
      expect(again.item('chats'), 'local-3');
      expect(again.scroll('chats'), 120);
      await _show(tester, again);
      expect(find.text('tools main'), findsOneWidget);
      expect(find.text('tools index'), findsNothing, reason: 'its index was hidden');
    });

    test('a file that is not a layout leaves the defaults, and is written over by the next change', () async {
      final backend = MemoryLayoutStore()..kept = '{"section": "tools", "sections": [1, 2';
      final layout = CanoaLayout(store: EarlierLayoutStore(backend));
      await layout.load();
      expect(layout.section, CanoaLayout.conversations);
      expect(layout.indexWidth('x', 260), 260);
      layout.select('tools');
      await layout.flush();
      expect(jsonDecode(backend.kept!), {'section': 'tools', 'sections': <String, Object?>{}, 'panels': <String, Object?>{}});
    });

    test('a store that cannot be read or written is told to the log, and the layout goes on', () async {
      final told = <String>[];
      final print = debugPrint;
      debugPrint = (message, {wrapWidth}) => told.add(message ?? '');
      addTearDown(() => debugPrint = print);
      final layout = CanoaLayout(store: _Failing());
      await layout.load();
      layout.select('tools');
      await layout.flush();
      expect(layout.section, 'tools');
      expect(told, isNotEmpty);
      expect(told, everyElement(contains('no disk')));
    });

    test('a width is held within the bounds however it was written', () async {
      final backend = MemoryLayoutStore()..kept = '{"sections": {"chats": {"width": 9000}}}';
      final layout = CanoaLayout(store: backend);
      await layout.load();
      expect(layout.indexWidth('chats', 260), CanoaLayout.maxIndex);
    });

    // A layout.json as Canoa wrote it before caney kept the layout.
    const earlier = '{"section":"tools","panels":{"rightOpen":true,"rightWidth":520.0,"bottomHeight":260.0},'
        '"sections":{"chats":{"indexWidth":300.0,"item":"local-3","scroll":40.0},"tools":{"collapsed":true,"item":"type:piper"}}}';

    testWidgets('a file an earlier version wrote comes back whole, and is written again in the new form', (tester) async {
      final backend = MemoryLayoutStore()..kept = earlier;
      final layout = CanoaLayout(store: EarlierLayoutStore(backend));
      await layout.load();
      expect(layout.section, 'tools');
      expect(layout.indexWidth('chats', 260), 300);
      expect(layout.item('chats'), 'local-3');
      expect(layout.scroll('chats'), 40);
      expect(layout.sideCollapsed('tools'), isTrue);
      expect(layout.item('tools'), 'type:piper');
      expect(layout.panelOpen(PanelSlot.right), isTrue);
      expect(layout.panelOpen(PanelSlot.bottom), isFalse);
      expect(layout.panelSize(PanelSlot.right), 520);
      expect(layout.panelSize(PanelSlot.bottom), isNull, reason: 'the default it always wrote is no choice of the person');
      expect(backend.kept, earlier, reason: 'reading writes nothing');

      layout.select('chats');
      await layout.flush();
      expect(jsonDecode(backend.kept!), {
        'section': 'chats',
        'sections': {
          'chats': {'width': 300.0, 'item': 'local-3', 'scroll': 40.0},
          'tools': {'collapsed': true, 'item': 'type:piper'},
        },
        'panels': {
          'right': {'open': true, 'size': 520.0},
        },
      });
      await _show(tester, layout);
      expect(_indexWidth(tester), 300);
    });

    testWidgets('a section this version does not have shows the first one, and its width is kept for it', (tester) async {
      final backend = MemoryLayoutStore()..kept = '{"section":"mail","panels":{},"sections":{"mail":{"indexWidth":250.0}}}';
      final layout = CanoaLayout(store: EarlierLayoutStore(backend));
      await layout.load();
      expect(layout.sideWidth('mail'), 250);
      await _show(tester, layout);
      expect(find.text('chats index'), findsOneWidget);
      expect(find.byKey(const Key('draft')).hitTestable(), findsOneWidget);
    });

    test('a file in the new form is read as it is', () {
      const now = '{"section":"tools","sections":{"chats":{"width":300}},"panels":{"right":{"open":true}}}';
      expect(upgradeLayout(now), now);
      expect(upgradeLayout('not json'), 'not json');
      expect(upgradeLayout(null), isNull);
    });
  });

  group('a narrow window', () {
    testWidgets('has the rail beside the index in a drawer, and shows only the main view', (tester) async {
      final layout = CanoaLayout();
      await _show(tester, layout, size: const Size(500, 800));
      expect(find.byType(SectionRail), findsNothing);
      expect(find.text('chats index'), findsNothing);
      expect(find.byKey(_toggle), findsNothing, reason: 'the index is in the drawer, not hidden');
      await _openDrawer(tester);
      final rail = tester.getRect(find.byType(SectionRail));
      final index = _rect(tester, find.text('chats index'));
      expect(rail.width, 56, reason: 'icons alone, as on a wide window');
      expect(index.left, greaterThanOrEqualTo(rail.right), reason: 'the index beside the rail');
      expect(index.height, greaterThan(700), reason: 'the index has the whole height');
      expect(index.right, 360, reason: 'the drawer is as wide as the rail and the index were');
      await tester.tap(find.byKey(const ValueKey('section settings')));
      await tester.pumpAndSettle();
      expect(find.text('settings main'), findsOneWidget);
      expect(find.byType(SectionRail), findsNothing, reason: 'a section with no index closes the drawer');
    });

    testWidgets('a phone has the same drawer and no bar of sections at the bottom', (tester) async {
      await _show(tester, CanoaLayout(), size: const Size(390, 844));
      expect(find.byType(SectionRail), findsNothing);
      expect(find.text('More'), findsNothing, reason: 'no phone bar');
      expect(tester.getSize(find.byKey(const Key('draft'))).width, 390, reason: 'the main view has the whole width');
      await _openDrawer(tester);
      expect(tester.getSize(find.byType(SectionRail)).width, 56);
      final index = _rect(tester, find.text('chats index'));
      expect(index.right, closeTo(390 * .85, .01), reason: 'the drawer leaves a strip of the page to close it by');
    });
  });

  testWidgets('right to left puts the rail at the right and the index between it and the main view', (tester) async {
    await _show(tester, CanoaLayout(), direction: TextDirection.rtl);
    final rail = tester.getRect(find.byType(SectionRail));
    final index = _rect(tester, find.text('chats index'));
    final main = tester.getRect(find.byKey(const Key('draft')));
    expect(rail.right, 1100);
    expect(index.right, lessThanOrEqualTo(rail.left));
    expect(main.right, lessThanOrEqualTo(index.left));
    expect(tester.getTopLeft(find.byKey(_toggle)).dx, lessThan(100), reason: 'the toggle at the top end, which is the left');
  });

  testWidgets('in Spanish the frame and its controls speak Spanish', (tester) async {
    await _show(tester, CanoaLayout(), language: 'es');
    expect(tester.widget<ResizeDivider>(_divider).label, 'Cambiar el ancho del índice de la sección');
    expect(find.byTooltip(RegExp(r'^Mostrar u ocultar el índice')), findsOneWidget);
    await tester.binding.setSurfaceSize(const Size(500, 800));
    await tester.pump();
    await _openDrawer(tester);
    expect(_labelled('Secciones'), findsOneWidget);
  });

  testWidgets('a menu opened in a section closes with Escape', (tester) async {
    await tester.binding.setSurfaceSize(const Size(1100, 700));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    await tester.pumpWidget(MaterialApp(
      theme: themeFor(LookId.canoa, Brightness.dark),
      home: CanoaFrame(layout: CanoaLayout(), railFoot: const SizedBox(), sections: [
        canoaSection(
          id: 'chats',
          label: 'Chats',
          icon: Icons.chat_bubble_outline,
          main: Material(
            child: Center(
              child: PopupMenuButton<int>(key: const Key('menu'), itemBuilder: (_) => const [PopupMenuItem(value: 1, child: Text('one'))]),
            ),
          ),
        ),
      ]),
    ));
    await tester.tap(find.byKey(const Key('menu')));
    await tester.pumpAndSettle();
    expect(find.text('one'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.text('one'), findsNothing);
  });
}

/// A store whose disk is gone.
final class _Failing implements LayoutStore {
  @override
  Future<String?> read() async => throw const FileSystemException('no disk');
  @override
  Future<void> write(String text) async => throw const FileSystemException('no disk');
}
