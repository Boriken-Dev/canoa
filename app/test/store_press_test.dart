// A press on Install, Update or Update all is the yes: the work starts with it, no dialog stands between, and the plan is shown first
// only from the menu beside the button, for a removal, and for the first install of a file nothing checks. The host is scripted
// (test/fixtures/store_link.dart).
@Timeout(Duration(minutes: 2))
library;

import 'dart:async';

import 'package:canoa/store/programs_view.dart';
import 'package:canoa/store/split_action.dart';
import 'package:canoa/store/store_update_all.dart';
import 'package:canoa/store/store_update_all_view.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'fixtures/see_first.dart';
import 'fixtures/store_link.dart';

Future<void> _page(WidgetTester tester, FakeStoreHost host, {Size size = const Size(1000, 1600)}) async {
  tester.view.physicalSize = size;
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(MaterialApp(home: Scaffold(body: SingleChildScrollView(child: ProgramsSection(programs: host.programs())))));
  await tester.pumpAndSettle();
}

int _count(FakeStoreHost host, String method) => host.calls.where((call) => call.startsWith(method)).length;

/// A candidate planned in [plan] and run in [work], each as a wait the test's clock ends; the ids that start are written in [log].
UpdateCandidate _timed(String id, List<String> log, Duration plan, Duration work) => UpdateCandidate(
  id: id,
  title: 'Item $id',
  plan: () async {
    await Future<void>.delayed(plan);
    return UpdateItem(
      run: (run) async {
        log.add(id);
        await Future<void>.delayed(work);
      },
    );
  },
);

void main() {
  group('a press on a program\'s button', () {
    testWidgets('Install plans and applies at once, with no plan dialog and no second press', (tester) async {
      final host = FakeStoreHost([claudeLike(latest: '2.0.0', plan: {'install': planOf('install', '2.0.0', bytes: 1024)})]);
      await _page(tester, host);
      await tester.tap(find.byKey(const Key('program-install-one_store')));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('plan-dialog')), findsNothing);
      expect(_count(host, 'store/plan'), 1);
      expect(_count(host, 'store/apply'), 1);
      expect(find.byKey(const Key('program-done')), findsOneWidget);
    });

    testWidgets('Update does the same, and says what the plan said instead of asking about it', (tester) async {
      final host = FakeStoreHost([
        claudeLike(
          copies: [copyOf('1.0.0')],
          latest: '2.0.0',
          plan: {
            'update': planOf(
              'update',
              '2.0.0',
              from: '1.0.0',
              downloads: [
                {'uri': 'https://example.test/one.zip', 'bytes': 10, 'check': {'kind': 'unverified', 'why': 'nothing is published'}},
              ],
              changes: [
                {'kind': 'user_path', 'target': '~/bin', 'detail': 'adds a directory to PATH', 'undone_by_uninstall': true},
              ],
              notices: ['Program One restarts when this is applied.'],
            ),
          },
        ),
      ]);
      await _page(tester, host);
      await tester.tap(find.byKey(const Key('program-update-one_store')));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('plan-dialog')), findsNothing, reason: 'an update of what is installed does not ask again');
      expect(_count(host, 'store/apply'), 1);
      final said = [for (var i = 0; i < 3; i++) tester.widget<Text>(find.byKey(Key('program-note-$i'))).data];
      expect(said[0], contains('~/bin'));
      expect(said[1], contains('https://example.test/one.zip'));
      expect(said[2], 'Program One restarts when this is applied.');
    });

    testWidgets('the first install of a file nothing checks asks once; its update does not', (tester) async {
      final unverified = [
        {'uri': 'https://example.test/one.zip', 'bytes': 10, 'check': {'kind': 'unverified', 'why': 'nothing is published'}},
      ];
      final host = FakeStoreHost([claudeLike(latest: '2.0.0', plan: {'install': planOf('install', '2.0.0', downloads: unverified)})]);
      await _page(tester, host);
      await tester.tap(find.byKey(const Key('program-install-one_store')));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('plan-unverified-0')), findsOneWidget);
      expect(_count(host, 'store/apply'), 0, reason: 'nothing is fetched before the yes');
      await tester.tap(find.byKey(const Key('plan-confirm')));
      await tester.pumpAndSettle();
      expect(_count(host, 'store/apply'), 1);
    });

    testWidgets('the menu shows the plan and changes nothing until its own button', (tester) async {
      final host = FakeStoreHost([claudeLike(latest: '2.0.0', plan: {'install': planOf('install', '2.0.0', bytes: 1024)})]);
      await _page(tester, host);
      await seeFirstOf(tester, find.byKey(const Key('program-install-one_store')));
      expect(find.byKey(const Key('plan-dialog')), findsOneWidget);
      expect(_count(host, 'store/apply'), 0);
      await tester.tap(find.byKey(const Key('plan-confirm')));
      await tester.pumpAndSettle();
      expect(_count(host, 'store/apply'), 1);
    });

    testWidgets('something is on screen with the press, before the host has a plan, and a second press starts nothing', (tester) async {
      final host = FakeStoreHost([claudeLike(latest: '2.0.0', plan: {'install': planOf('install', '2.0.0', bytes: 1024)})])..planGate = Completer<void>();
      await _page(tester, host);
      final at = tester.getCenter(find.byKey(const Key('program-install-one_store')));
      await tester.tapAt(at);
      await tester.pump();
      expect(find.byKey(const Key('program-preparing')), findsOneWidget);
      expect(find.text('Getting it ready…'), findsOneWidget);
      await tester.pump(const Duration(seconds: 1));
      await tester.tapAt(at);
      await tester.pump(const Duration(seconds: 1));
      expect(find.byKey(const Key('program-preparing')), findsOneWidget, reason: 'a press beside the dialog does not close it');
      host.planGate!.complete();
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('program-done')), findsOneWidget, reason: 'the same dialog follows the install');
      expect(_count(host, 'store/plan'), 1);
      expect(_count(host, 'store/apply'), 1);
    });

    testWidgets('Cancel before there is a plan drops it: nothing is installed when it comes', (tester) async {
      final host = FakeStoreHost([claudeLike(latest: '2.0.0', plan: {'install': planOf('install', '2.0.0', bytes: 1024)})])..planGate = Completer<void>();
      await _page(tester, host);
      await tester.tap(find.byKey(const Key('program-install-one_store')));
      await tester.pump(const Duration(seconds: 1));
      await tester.tap(find.byKey(const Key('program-preparing-cancel')));
      await tester.pump(const Duration(seconds: 1));
      host.planGate!.complete();
      await tester.pumpAndSettle();
      expect(find.byType(AlertDialog), findsNothing);
      expect(_count(host, 'store/apply'), 0);
    });

    testWidgets('a removal still asks', (tester) async {
      final host = FakeStoreHost([claudeLike(copies: [copyOf('1.0.0')], latest: '1.0.0', plan: {'uninstall': planOf('uninstall', '1.0.0')})]);
      await _page(tester, host);
      await tester.tap(find.byKey(const Key('program-remove-one_store')));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('plan-dialog')), findsOneWidget);
      expect(_count(host, 'store/apply'), 0);
    });
  });

  group('the split button', () {
    testWidgets('has two targets, each with a name for a screen reader, and a touch size of 44 on a phone', (tester) async {
      final handle = tester.ensureSemantics();
      final host = FakeStoreHost([claudeLike(latest: '2.0.0', plan: {'install': planOf('install', '2.0.0')})]);
      await _page(tester, host, size: const Size(400, 900));
      expect(find.byTooltip('More options for Program One'), findsOneWidget, reason: 'the arrow has a name of its own');
      final data = tester.getSemantics(find.byKey(const Key('see-first-arrow'))).getSemanticsData();
      expect('${data.label} ${data.tooltip}', contains('More options for Program One'));
      expect(find.bySemanticsLabel(RegExp('Install')), findsWidgets, reason: 'and so has the button');
      expect(tester.getSize(find.byKey(const Key('see-first-arrow'))).shortestSide, greaterThanOrEqualTo(touchTarget));
      handle.dispose();
    });

    testWidgets('is reached with the keyboard: the button first, then the arrow, whose menu opens with Enter', (tester) async {
      final host = FakeStoreHost([claudeLike(latest: '2.0.0', plan: {'install': planOf('install', '2.0.0')})]);
      await _page(tester, host);
      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      // The first stop is the page's refresh button, then Install, then its arrow.
      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('see-first')), findsOneWidget);
    });
  });

  group('Update all', () {
    testWidgets('starts with the press: the list is on screen with each item\'s state before any plan is there', (tester) async {
      final log = <String>[];
      final gate = Completer<void>();
      final candidates = [
        for (final id in ['a', 'b'])
          UpdateCandidate(
            id: id,
            title: 'Item $id',
            plan: () async {
              await gate.future;
              return UpdateItem(run: (run) async => log.add('run $id'));
            },
          ),
      ];
      tester.view.physicalSize = const Size(900, 900);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(MaterialApp(
        home: Builder(
          builder: (context) => TextButton(key: const Key('open'), onPressed: () => unawaited(showUpdateAll(context, candidates)), child: const Text('open')),
        ),
      ));
      await tester.tap(find.byKey(const Key('open')));
      await tester.pump();
      expect(find.byKey(const Key('update-all-bar')), findsOneWidget);
      expect(find.byKey(const Key('update-all-title-a')), findsOneWidget);
      expect(find.byKey(const Key('update-all-title-b')), findsOneWidget);
      expect(find.byKey(const Key('update-all-confirm')), findsNothing);
      expect(find.textContaining('Nothing is changed yet'), findsNothing);
      gate.complete();
      await tester.pumpAndSettle();
      expect(log, ['run a', 'run b']);
    });

    testWidgets('closing the screen lets the run go on', (tester) async {
      final gate = Completer<void>();
      final log = <String>[];
      final candidate = UpdateCandidate(
        id: 'a',
        title: 'Item a',
        plan: () async => UpdateItem(
          run: (run) async {
            log.add('start');
            await gate.future;
            log.add('end');
          },
        ),
      );
      UpdateAllRun? run;
      tester.view.physicalSize = const Size(900, 900);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(MaterialApp(
        home: Builder(
          builder: (context) => TextButton(key: const Key('open'), onPressed: () => unawaited(showUpdateAll(context, [candidate]).then((each) => run = each)), child: const Text('open')),
        ),
      ));
      await tester.tap(find.byKey(const Key('open')));
      await tester.pump(const Duration(milliseconds: 100));
      expect(log, ['start']);
      await tester.tapAt(const Offset(2, 2));
      await tester.pump(const Duration(milliseconds: 400));
      expect(find.byKey(const Key('update-all')), findsNothing, reason: 'the screen is closed');
      expect(run!.phase, UpdatePhase.running);
      gate.complete();
      await tester.pump(const Duration(milliseconds: 100));
      expect(log, ['start', 'end']);
      expect(run!.phase, UpdatePhase.ended);
    });

    test('the next item is planned while the one before it works', () async {
      final log = <String>[];
      final gate = Completer<void>();
      final run = UpdateAllRun([
        UpdateCandidate(
          id: 'a',
          title: 'A',
          plan: () async => UpdateItem(run: (run) async {
            log.add('run a');
            await gate.future;
          }),
        ),
        UpdateCandidate(
          id: 'b',
          title: 'B',
          plan: () async {
            log.add('plan b');
            return UpdateItem(run: (run) async => log.add('run b'));
          },
        ),
      ]);
      final done = run.go();
      await Future<void>.delayed(const Duration(milliseconds: 20));
      expect(log, unorderedEquals(['run a', 'plan b']), reason: 'b is planned while a still works, and runs after it');
      gate.complete();
      await done;
      expect(log.last, 'run b');
      expect(log.indexOf('run a'), lessThan(log.indexOf('run b')));
      expect(run.updated, 2);
    });

    test('an error in one plan does not stop the others, and is that item\'s reason', () async {
      final log = <String>[];
      UpdateCandidate ok(String id) => UpdateCandidate(id: id, title: id, plan: () async => UpdateItem(run: (run) async => log.add('run $id')));
      final run = UpdateAllRun([
        ok('a'),
        UpdateCandidate(id: 'b', title: 'b', plan: () async => throw StateError('the source could not be read')),
        ok('c'),
      ]);
      await run.go();
      expect(log, ['run a', 'run c']);
      expect(run.updated, 2);
      expect(run.failed.single.reason, contains('the source could not be read'));
    });

    testWidgets('from the press to the first change and to the end, five items of one second of plan and two of download', (tester) async {
      Future<(int, int)> measure(Future<void> Function(UpdateAllRun run) start) async {
        final log = <String>[];
        final run = UpdateAllRun([for (final id in ['a', 'b', 'c', 'd', 'e']) _timed(id, log, const Duration(seconds: 1), const Duration(seconds: 2))]);
        unawaited(start(run));
        // The clock is the test's own: each pump moves it a tenth of a second, and the times are read from the pumps.
        var now = 0, first = -1, end = -1;
        for (var i = 0; i < 400 && end < 0; i++) {
          await tester.pump(const Duration(milliseconds: 100));
          now += 100;
          if (first < 0 && log.isNotEmpty) first = now;
          if (run.phase == UpdatePhase.ended) end = now;
        }
        return (first, end);
      }

      // Before: every item is planned (five seconds), the person says yes at once, then each is applied (two seconds each).
      final before = await measure((run) async {
        await run.plan();
        await run.start();
      });
      // After: each item is planned and applied as one step, the next planned while the one before works.
      final after = await measure((run) => run.go());
      expect(before.$1, inInclusiveRange(5000, 5200), reason: 'the first change waits for every plan');
      expect(before.$2, inInclusiveRange(15000, 15300));
      expect(after.$1, inInclusiveRange(1000, 1200), reason: 'the first change is the first plan and no more');
      expect(after.$2, inInclusiveRange(11000, 11300));
    });
  });
}
