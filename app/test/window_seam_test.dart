// The windowing seam: caney is the one package that reaches Flutter's multi-window API, which marks every class `@internal` and promises
// to break in any release. This checks that no file of the app does, and that the app's use of caney's windows holds over the test
// binding's own windowing owner, which makes real controllers and views without a native window.
import 'dart:io';

import 'package:caney/caney.dart';
import 'package:canoa/popout/popout_window.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

/// What a window draws: a window has no app above it to give it a reading direction.
Widget _words(String text) => Directionality(textDirection: TextDirection.ltr, child: Text(text));

WindowRequest _request(String title, String words, {Size size = popoutSize}) =>
    popoutRequest(title: title, look: 'canoa', density: 'normal', size: size, builder: (_) => _words(words));

void main() {
  test('no file of the app imports Flutter\'s windowing API: caney owns it', () {
    final importers = <String>[];
    for (final root in ['lib', 'test', 'integration_test', 'tool', 'test_driver']) {
      for (final entity in Directory(root).listSync(recursive: true)) {
        if (entity is! File || !entity.path.endsWith('.dart')) continue;
        final path = entity.path.replaceAll(r'\', '/');
        // This file names what it looks for.
        if (path == 'test/window_seam_test.dart') continue;
        if (RegExp(r'''import\s+['"]package:flutter/src/(widgets/_window|foundation/_features)''').hasMatch(entity.readAsStringSync())) {
          importers.add(path);
        }
      }
    }
    expect(importers, isEmpty);
  });

  test('the app has no window code of its own: no file names the native or the browser window classes', () {
    final owners = <String>[];
    for (final entity in Directory('lib').listSync(recursive: true)) {
      if (entity is! File || !entity.path.endsWith('.dart')) continue;
      final text = entity.readAsStringSync();
      if (RegExp(r'\b(WindowController|WindowRegistry|WindowingOwner|WindowControllerDelegate)\b').hasMatch(text) || text.contains('popup=yes')) {
        owners.add(entity.path.replaceAll(r'\', '/'));
      }
    }
    expect(owners, isEmpty);
  });

  group('over the test binding\'s windows', () {
    late AppWindows windows;

    Widget app(Widget content) => WindowsHost.wrap(
      Directionality(
        textDirection: TextDirection.ltr,
        child: Builder(
          builder: (context) {
            windows = AppWindows.of(context);
            return content;
          },
        ),
      ),
    );

    testWidgets('is available where the build has windowing on, and a request with a builder opens a window', (tester) async {
      await tester.pumpWidget(app(const Text('main')));
      expect(windows.available, isTrue, reason: 'flutter test runs with the windowing feature on');
      expect(windows.drawsWidgets, isTrue);
      final window = await openWindow(windows, _request('A', 'a'));
      expect(window.isClosed, isFalse);
    });

    testWidgets('a window is listed with its title and size, and what its builder gives is drawn beside the app', (tester) async {
      await tester.pumpWidget(app(const Text('main')));
      final seen = <int>[];
      windows.addListener(() => seen.add(windows.windows.length));

      final window = await openWindow(windows, _request('Fix calc', 'in the window', size: const Size(400, 500)));
      await tester.pump();

      expect(windows.windows, [window]);
      expect(seen, [1]);
      expect(window.link, isNull, reason: 'a window of the engine draws the conversation itself');
      expect(window.title, 'Fix calc');
      expect(window.size, const Size(400, 500));
      expect(find.text('main'), findsOneWidget);
      expect(find.text('in the window'), findsOneWidget);
      expect(tester.viewOf(find.text('in the window')).viewId, isNot(tester.viewOf(find.text('main')).viewId), reason: 'its own view');
    });

    testWidgets('several windows are listed in the order they opened, each with its own id', (tester) async {
      await tester.pumpWidget(app(const Text('main')));
      final a = await openWindow(windows, _request('A', 'a'));
      final b = await openWindow(windows, _request('B', 'b'));
      await tester.pump();
      expect(windows.windows, [a, b]);
      expect(a.id, isNot(b.id));
      expect(find.text('a'), findsOneWidget);
      expect(find.text('b'), findsOneWidget);
    });

    testWidgets('title and size are set, and focus and close go to the window', (tester) async {
      await tester.pumpWidget(app(const Text('main')));
      final window = await openWindow(windows, _request('A', 'a'));
      await tester.pump();

      window.setTitle('B');
      expect(window.title, 'B');
      window.setSize(const Size(300, 300));
      expect(window.size, const Size(300, 300));
      window.activate();

      window.close();
      await tester.pump();
      await window.closed;
      expect(windows.windows, isEmpty);
      expect(find.text('a'), findsNothing);
      expect(window.size, Size.zero);
      // Asking a window that is gone is not an error.
      window.setTitle('C');
      window.setSize(const Size(10, 10));
      window.activate();
      window.close();
    });

    testWidgets('closing one window leaves the app and the other windows as they were, and says so to what asked', (tester) async {
      await tester.pumpWidget(app(const Text('main')));
      var told = 0;
      final a = await openWindow(
        windows,
        popoutRequest(title: 'A', look: 'canoa', density: 'normal', builder: (_) => _words('a'), onClosed: () => told++),
      );
      final b = await openWindow(windows, _request('B', 'b'));
      await tester.pump();

      a.close();
      await tester.pump();
      expect(windows.windows, [b]);
      expect(told, 1, reason: 'the request\'s own callback runs once');
      expect(find.text('main'), findsOneWidget);
      expect(find.text('b'), findsOneWidget);
      expect(find.text('a'), findsNothing);
    });
  });

  test('a platform with no windows offers none, says why, and its host is the app itself', () async {
    final none = InlineWindows();
    expect(none.available, isFalse);
    expect(none.windows, isEmpty);
    const app = SizedBox();
    expect(none.host(app), same(app));
    expect(none.open(popoutRequest(title: 'T', look: 'canoa', density: 'normal')), isNull);
    expect(none.lastRefusal, WindowRefusal.unavailable);
    await expectLater(openWindow(none, popoutRequest(title: 'T', look: 'canoa', density: 'normal')), throwsStateError);
  });

  test('a window that cannot open says why in words the person reads', () async {
    final blocked = InlineWindows(reason: WindowRefusal.blocked);
    await expectLater(
      openWindow(blocked, popoutRequest(title: 'T', look: 'canoa', density: 'normal')),
      throwsA(isA<StateError>().having((error) => error.message, 'message', contains('allow pop-ups'))),
    );
  });
}
