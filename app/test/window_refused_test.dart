// A window that did not open is said once, in the shell's own words, in both languages: for a conversation, a file, a terminal and a
// panel, with a button to ask again where a browser blocked it.
@TestOn('vm')
library;

import 'dart:async';

import 'package:caney/caney.dart' show AppWindowsScope, WindowRefusal;
import 'package:caney/shell.dart' show AppSection, PanelSlot, ShellFrame, ShellLayout, ShellPanel;
import 'package:canoa/l10n/app_text.dart';
import 'package:canoa/popout/hub_tabs.dart' show tabActions;
import 'package:canoa/popout/item_windows.dart';
import 'package:canoa/popout/popout_hub.dart';
import 'package:canoa/session_store.dart';
import 'package:canoa/shell/window_notices.dart';
import 'package:canoa/theme/look.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'fixtures/popout_windows.dart';

const _blocked = 'The browser blocked the window. Allow pop-ups for this page, then try again.';
const _unavailable = 'A window cannot be opened here.';

Widget _app(Widget child, {String? language}) => MaterialApp(
  debugShowCheckedModeBanner: false,
  theme: themeFor(LookId.canoa, Brightness.dark),
  builder: (context, home) => AppTextHost(language: language, child: WindowNotices(child: home!)),
  home: Scaffold(body: child),
);

ChatSession _session(SessionStore store) =>
    store.addProviderSession(title: 'Fix calc', agent: 'Claude Code', peerId: 'local:claude', remoteSessionId: 'r-1', cwd: '/ws');

/// Nothing but the notice says it: the old words of this failure are nowhere.
void _saidOnce(String words) {
  expect(find.text(words), findsOneWidget);
  expect(find.textContaining('Could not open a window'), findsNothing);
}

void main() {
  group('a conversation', () {
    testWidgets('blocked: said once with Try again, which asks in its click and, now allowed, opens it', (tester) async {
      final store = SessionStore();
      addTearDown(store.dispose);
      final session = _session(store);
      final windows = FakeWindows(refusal: WindowRefusal.blocked);
      final hub = PopoutHub(store, windows);
      addTearDown(hub.dispose);
      late List<dynamic> actions;
      await tester.pumpWidget(
        _app(
          Builder(
            builder: (context) {
              actions = tabActions(context, hub, PopoutHub.mainKey, session);
              return const SizedBox();
            },
          ),
        ),
      );
      final move = actions.firstWhere((each) => each.key == const Key('tab-move-new'));
      move.run();
      await tester.pump();
      await tester.pump();
      _saidOnce(_blocked);
      expect(find.text('Try again'), findsOneWidget);

      windows.refusal = null;
      await tester.tap(find.text('Try again'));
      await tester.pump();
      await tester.pump();
      expect(windows.opened, hasLength(1));
      expect(find.text(_blocked), findsNothing);
    });

    testWidgets('unavailable: said once, with nothing to try again', (tester) async {
      final store = SessionStore();
      addTearDown(store.dispose);
      final session = _session(store);
      final windows = FakeWindows(refusal: WindowRefusal.unavailable);
      final hub = PopoutHub(store, windows);
      addTearDown(hub.dispose);
      late List<dynamic> actions;
      await tester.pumpWidget(
        _app(
          Builder(
            builder: (context) {
              actions = tabActions(context, hub, PopoutHub.mainKey, session);
              return const SizedBox();
            },
          ),
        ),
      );
      actions.firstWhere((each) => each.key == const Key('tab-move-new')).run();
      await tester.pump();
      await tester.pump();
      _saidOnce(_unavailable);
      expect(find.text('Try again'), findsNothing);
    });

    testWidgets('in Spanish', (tester) async {
      final store = SessionStore();
      addTearDown(store.dispose);
      final session = _session(store);
      final hub = PopoutHub(store, FakeWindows(refusal: WindowRefusal.blocked));
      addTearDown(hub.dispose);
      late List<dynamic> actions;
      await tester.pumpWidget(
        _app(
          language: 'es',
          Builder(
            builder: (context) {
              actions = tabActions(context, hub, PopoutHub.mainKey, session);
              return const SizedBox();
            },
          ),
        ),
      );
      actions.firstWhere((each) => each.key == const Key('tab-move-new')).run();
      await tester.pump();
      await tester.pump();
      expect(find.text('El navegador bloqueó la ventana. Permite las ventanas emergentes de esta página y vuelve a intentarlo.'), findsOneWidget);
      expect(find.text('Volver a intentarlo'), findsOneWidget);
    });
  });

  for (final (name, key) in [('a file', 'file:s:/ws/notes.txt'), ('a terminal', 'terminal:s')]) {
    testWidgets('$name: blocked, said once with Try again that asks in its click', (tester) async {
      final store = SessionStore();
      addTearDown(store.dispose);
      final windows = FakeWindows(refusal: WindowRefusal.blocked);
      final items = ItemWindows(windows, store: store);
      addTearDown(items.dispose);
      await tester.pumpWidget(
        _app(
          Builder(
            builder: (context) => TextButton(
              onPressed: () => unawaited(showItemWindow(context, items, key: key, session: 's', title: 'x', builder: (_) => const Text('x'))),
              child: const Text('go'),
            ),
          ),
        ),
      );
      await tester.tap(find.text('go'));
      await tester.pump();
      await tester.pump();
      _saidOnce(_blocked);

      windows.refusal = null;
      await tester.tap(find.text('Try again'));
      await tester.pump();
      await tester.pump();
      expect(windows.opened, hasLength(1));
      expect(items.isOpen(key), isTrue);
    });
  }

  testWidgets('a panel: the frame says it once, in the app\'s words, and ours is not beside it', (tester) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(1000, 800);
    addTearDown(tester.view.reset);
    final windows = FakeWindows(refusal: WindowRefusal.blocked);
    final layout = ShellLayout()..setPanelOpen(PanelSlot.right, true);
    addTearDown(layout.dispose);
    await tester.pumpWidget(
      AppWindowsScope(
        windows: windows,
        child: _frameApp(
          ShellFrame(
            sections: [AppSection(id: 'a', label: 'A', icon: Icons.home, main: (_) => const Text('main'))],
            layout: layout,
            right: ShellPanel(title: 'Right panel', size: 320, windowTitle: 'Window', body: (_) => const Text('body')),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byIcon(Icons.more_horiz));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Open in a window'));
    await tester.pumpAndSettle();
    _saidOnce(_blocked);
    expect(find.text('Try again'), findsOneWidget);
  });

  testWidgets('a panel: unavailable, once and in Spanish, with nothing to try again', (tester) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(1000, 800);
    addTearDown(tester.view.reset);
    final windows = FakeWindows(refusal: WindowRefusal.unavailable);
    final layout = ShellLayout()..setPanelOpen(PanelSlot.right, true);
    addTearDown(layout.dispose);
    await tester.pumpWidget(
      AppWindowsScope(
        windows: windows,
        child: _frameApp(
          ShellFrame(
            sections: [AppSection(id: 'a', label: 'A', icon: Icons.home, main: (_) => const Text('main'))],
            layout: layout,
            right: ShellPanel(title: 'Right panel', size: 320, windowTitle: 'Window', body: (_) => const Text('body')),
          ),
          language: 'es',
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byIcon(Icons.more_horiz));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Abrir en una ventana'));
    await tester.pumpAndSettle();
    expect(find.text('Aquí no se puede abrir una ventana.'), findsOneWidget);
    expect(find.textContaining('Could not open a window'), findsNothing);
    expect(find.text('Volver a intentarlo'), findsNothing);
  });
}

Widget _frameApp(Widget frame, {String? language}) => MaterialApp(
  debugShowCheckedModeBanner: false,
  theme: themeFor(LookId.canoa, Brightness.dark),
  builder: (context, home) => AppTextHost(language: language, child: home!),
  home: frame,
);
