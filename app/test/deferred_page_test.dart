import 'dart:async';

import 'package:canoa/shell/deferred_page.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

Widget _app(DeferredPage page) => MaterialApp(home: Scaffold(body: page));

void main() {
  testWidgets('a page whose library is at hand is drawn once the load finishes, with no spinner', (tester) async {
    await tester.pumpWidget(_app(DeferredPage(load: () async {}, build: () => const Text('the page'))));
    expect(find.text('the page'), findsNothing);
    await tester.pump();
    expect(find.text('the page'), findsOneWidget);
    expect(find.byKey(const Key('deferred-page-busy')), findsNothing);
    await tester.pump(const Duration(seconds: 1));
    expect(find.byKey(const Key('deferred-page-busy')), findsNothing);
  });

  testWidgets('a load that takes a moment shows a spinner after a quiet start and the page when it arrives', (tester) async {
    final loading = Completer<void>();
    await tester.pumpWidget(_app(DeferredPage(load: () => loading.future, build: () => const Text('the page'))));
    await tester.pump(const Duration(milliseconds: 100));
    expect(find.byKey(const Key('deferred-page-busy')), findsNothing);
    await tester.pump(const Duration(milliseconds: 200));
    expect(find.byKey(const Key('deferred-page-busy')), findsOneWidget);
    loading.complete();
    await tester.pump();
    expect(find.text('the page'), findsOneWidget);
    expect(find.byKey(const Key('deferred-page-busy')), findsNothing);
  });

  testWidgets('a load that fails says so and loads again when asked', (tester) async {
    var attempts = 0;
    await tester.pumpWidget(
      _app(
        DeferredPage(
          load: () async {
            attempts += 1;
            if (attempts == 1) throw StateError('offline');
          },
          build: () => const Text('the page'),
        ),
      ),
    );
    await tester.pump();
    expect(find.text('This page could not be loaded'), findsOneWidget);
    expect(find.text('the page'), findsNothing);
    await tester.tap(find.byKey(const Key('deferred-page-retry')));
    await tester.pump();
    await tester.pump();
    expect(attempts, 2);
    expect(find.text('the page'), findsOneWidget);
  });

  testWidgets('the page is built again whenever the app rebuilds it, so it follows what the app holds', (tester) async {
    var shown = 'one';
    late StateSetter change;
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: StatefulBuilder(
            builder: (context, setState) {
              change = setState;
              return DeferredPage(load: () async {}, build: () => Text(shown));
            },
          ),
        ),
      ),
    );
    await tester.pump();
    expect(find.text('one'), findsOneWidget);
    change(() => shown = 'two');
    await tester.pump();
    expect(find.text('two'), findsOneWidget);
  });
}
