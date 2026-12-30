import 'dart:async';

import 'package:caney/shell.dart' show DeferredPart, DeferredView;
import 'package:canoa/session_store.dart';
import 'package:canoa/settings/shell_settings.dart' show HostShell;
import 'package:canoa/shell/surface.dart';
import 'package:canoa/surfaces/terminal_controller.dart';
import 'package:canoa/surfaces/terminal_panel.dart';
import 'package:canoa/surfaces/terminal_surface.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

/// A host whose shells never start, which is all these tests need of one.
final class _Host implements TerminalHost {
  @override
  Future<RemoteTerminal> open({String? cwd, String? shell, required int cols, required int rows}) => Completer<RemoteTerminal>().future;

  @override
  Future<List<HostShell>> shells() async => const [];
}

Widget _view(TerminalSurface surface, ChatSession session, SurfaceController controller) =>
    MaterialApp(home: Scaffold(body: Builder(builder: (context) => surface.build(context, session, controller))));

void main() {
  // A test that ends while a load started under its clock is pending leaves that load for good; the next starts over.
  tearDown(TerminalSurface.forget);

  testWidgets('a loaded deferred page uses the latest app builder on each rebuild', (tester) async {
    var loads = 0;
    final part = DeferredPart(() async { loads++; });
    Widget page(String title) => MaterialApp(home: DeferredView(part: part, builder: (_) => Text(title)));

    await tester.pumpWidget(page('First'));
    await tester.pumpAndSettle();
    expect(find.text('First'), findsOneWidget);
    await tester.pumpWidget(page('Second'));
    expect(find.text('Second'), findsOneWidget);
    expect(find.text('First'), findsNothing);
    expect(loads, 1);
  });

  testWidgets('until the terminal is loaded the surface offers nothing and draws the page\'s loading state', (tester) async {
    TerminalSurface.forget();
    final store = SessionStore();
    addTearDown(store.dispose);
    final session = store.addProviderSession(title: 'T', agent: 'Claude Code', peerId: 'local:claude', remoteSessionId: 'r-t', cwd: '/work');
    final surface = TerminalSurface((_) => TerminalOnHost(_Host()));
    final controller = SurfaceController(TerminalSurface.surfaceId);

    expect(TerminalSurface.isLoaded, isFalse);
    expect(surface.workspaceFor(controller, session), isNull);
    expect(surface.tabs(session, controller), isEmpty);
    expect(surface.badge(session, controller), isNull);

    await tester.pumpWidget(_view(surface, session, controller));
    expect(find.byType(DeferredView), findsOneWidget);
    expect(find.byType(TerminalPanel), findsNothing);
    // The load finishes on the test's clock, and the terminal replaces the loading state.
    await tester.pump(const Duration(milliseconds: 1));
    await tester.pump(const Duration(milliseconds: 1));
    expect(TerminalSurface.isLoaded, isTrue);
    expect(find.byType(DeferredView), findsOneWidget);
    expect(find.byType(TerminalPanel), findsOneWidget);
    await tester.pumpWidget(const SizedBox());
    await tester.runAsync(controller.release);
  });

  testWidgets('once the terminal is loaded the surface draws it at once, with no loading state, and lists its shells as tabs', (tester) async {
    TerminalSurface.forget();
    await tester.runAsync(TerminalSurface.load);
    expect(TerminalSurface.isLoaded, isTrue);
    final store = SessionStore();
    addTearDown(store.dispose);
    final session = store.addProviderSession(title: 'T', agent: 'Claude Code', peerId: 'local:claude', remoteSessionId: 'r-t', cwd: '/work');
    final surface = TerminalSurface((_) => TerminalOnHost(_Host()));
    final controller = SurfaceController(TerminalSurface.surfaceId);
    addTearDown(() => tester.runAsync(controller.release));

    await tester.pumpWidget(_view(surface, session, controller));
    expect(find.byType(DeferredView), findsNothing);
    expect(find.byType(TerminalPanel), findsOneWidget);
    expect(TerminalSurface.openWorkspace(controller)?.shells, 1);
    expect(surface.tabs(session, controller), hasLength(1));
  });

  test('loading twice asks for the library once and answers the same thing', () async {
    TerminalSurface.forget();
    final first = TerminalSurface.load();
    final second = TerminalSurface.load();
    expect(await first, same(await second));
    expect(TerminalSurface.isLoaded, isTrue);
  });
}
