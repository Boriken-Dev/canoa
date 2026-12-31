// The Store's jobs in the app: the list the host keeps (one it did not start included), the order they run in, Stop and Cancel, a list
// that is read again after the link ends, the install dialog's Minimize, and the tasks area that holds what is minimized. The host
// is scripted (test/fixtures/store_link.dart); the real one's jobs are in crates/canoa-host's store_control test.
// With CANOA_SAMPLES_DIR set the scenes are written there with real fonts instead of compared.
@Timeout(Duration(minutes: 2))
library;

import 'dart:async';
import 'dart:io';

import 'package:canoa/desktop/control_client.dart';
import 'package:canoa/store/programs.dart';
import 'package:canoa/store/programs_view.dart';
import 'package:canoa/store/store_jobs.dart';
import 'package:canoa/store/tasks_area.dart';
import 'package:canoa/theme/look.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'fixtures/see_first.dart';
import 'fixtures/store_fixtures.dart' show PlatformTolerant;
import 'fixtures/store_link.dart';

/// A host with two programs that can each be installed; an install waits for its gate (the first call's, then the second's) so a
/// test holds one job running while another waits behind it.
FakeStoreHost _host({List<Completer<void>>? gates}) {
  final host = FakeStoreHost([
    claudeLike(latest: '1.0.0', plan: {'install': planOf('install', '1.0.0')}),
    FakeStore(
      'two_store',
      title: 'Program Two',
      serves: [
        {'provider': 'stdio', 'when': {'harness': 'two'}},
      ],
      latest: '2.0.0',
      plan: {'install': planOf('install', '2.0.0')},
    ),
  ]);
  var next = 0;
  if (gates != null) {
    host.onApply = (apply) async {
      final gate = next < gates.length ? gates[next++] : null;
      apply.progress('Downloading', 0.5);
      await Future.any([?gate?.future, apply.cancelled]);
      return {'applied': true, 'version': apply.job.version, 'dir': '/programs/x'};
    };
  }
  return host;
}

Future<StoreJobs> _jobs(FakeStoreHost host) async {
  final shared = host.client();
  final jobs = StoreJobs(open: () async => host.client(), control: () async => shared, retryAfter: const Duration(milliseconds: 50));
  addTearDown(() {
    jobs.dispose();
    shared.close();
  });
  return jobs;
}

/// Pumps real time until [done]: the fake host's links answer on microtasks and timers, and a test of the list alone has no frames.
Future<void> _until(bool Function() done, {String? why}) async {
  for (var i = 0; i < 200 && !done(); i++) {
    await Future<void>.delayed(const Duration(milliseconds: 10));
  }
  expect(done(), isTrue, reason: why);
}

Future<void> _pumpUntil(WidgetTester tester, bool Function() done) async {
  for (var i = 0; i < 80 && !done(); i++) {
    await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 10)));
    await tester.pump(const Duration(milliseconds: 20));
  }
  expect(done(), isTrue);
}

Future<void> _until2(WidgetTester tester, Finder finder) => _pumpUntil(tester, () => finder.evaluate().isNotEmpty);

void main() {
  setUpAll(() => goldenFileComparator = PlatformTolerant(Uri.file('${Directory.current.path}/test/store_jobs_test.dart')));

  group('the host\'s list of jobs', () {
    test('lists the jobs of another client, in the order they were queued, one running and the rest waiting', () async {
      final gates = [Completer<void>(), Completer<void>()];
      final host = _host(gates: gates);
      final other = host.programs();
      final jobs = await _jobs(host)
        ..start();
      await _until(() => host.watching == 1);
      final first = await other.queue(await other.plan('one_store', 'install'));
      final second = await other.queue(await other.plan('two_store', 'install'));
      await _until(() => jobs.jobs.length == 2, why: 'a job another client queued is listed');
      expect([for (final job in jobs.jobs) job.id], [first, second]);
      await _until(() => jobs.job(first)?.running == true);
      expect(jobs.job(second)!.queued, isTrue, reason: 'one at a time: the second waits for the first');
      expect(jobs.active.map((job) => job.id), [first, second], reason: 'the running first, then the waiting');
      expect(jobs.job(first)!.fraction, 0.5);
      gates[0].complete();
      await _until(() => jobs.job(first)?.state == 'done');
      await _until(() => jobs.job(second)?.running == true);
      gates[1].complete();
      await _until(() => jobs.active.isEmpty);
      expect(jobs.job(second)!.result!['version'], '2.0.0');
      expect(jobs.ended.map((job) => job.id), [second, first], reason: 'the newest ended first');
      other.dispose();
    });

    test('a stop drops a waiting job and stops a running one', () async {
      final gates = [Completer<void>(), Completer<void>()];
      final host = _host(gates: gates);
      final other = host.programs();
      final jobs = await _jobs(host)
        ..start();
      await _until(() => host.watching == 1);
      final first = await other.queue(await other.plan('one_store', 'install'));
      final second = await other.queue(await other.plan('two_store', 'install'));
      await _until(() => jobs.job(first)?.running == true && jobs.job(second)?.queued == true);
      await jobs.cancel(second);
      expect(jobs.job(second)!.state, 'cancelled', reason: 'a waiting job is dropped at once');
      await jobs.cancel(first);
      await _until(() => jobs.job(first)?.state == 'cancelled', why: 'a running one ends when its install does');
      expect(jobs.active, isEmpty);
      await expectLater(jobs.cancel(first), throwsA(isA<ControlFailed>()), reason: 'an ended job is refused');
      other.dispose();
    });

    test('is read again when its link ends: a job made meanwhile is there, and one that ended is told once', () async {
      final host = _host();
      final other = host.programs();
      final jobs = await _jobs(host)
        ..start();
      final ended = <String>[];
      jobs.onEnded((job) => ended.add(job.id));
      await _until(() => host.watching == 1);
      await host.dropWatchers();
      final made = await other.queue(await other.plan('one_store', 'install'));
      await _until(() => host.watching == 1 && jobs.job(made) != null, why: 'it listens again and reads the host\'s list');
      await _until(() => jobs.job(made)?.state == 'done');
      expect(ended, [made], reason: 'a job nobody here followed ended once, told to whoever shows what it changed');
      other.dispose();
    });

    test('a key the host does not let ask is told nothing and not asked again', () async {
      final host = _host()..failures['store/jobs'] = const ControlFailed(-32001, 'denied');
      final jobs = await _jobs(host)
        ..start();
      await _until(() => jobs.denied);
      expect(jobs.jobs, isEmpty);
      await Future<void>.delayed(const Duration(milliseconds: 200));
      expect(host.params['store/jobs'], hasLength(1), reason: 'denied is final');
    });
  });

  group('the dialog and the tasks area', () {
    Future<StoreJobs> mount(WidgetTester tester, FakeStoreHost host, {ProgramStores? programs, Size size = const Size(1000, 1400)}) async {
      tester.view.physicalSize = size;
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      final shared = host.client();
      late final StoreJobs jobs;
      jobs = StoreJobs(open: () async => host.client(), control: () async => shared, retryAfter: const Duration(milliseconds: 50));
      final held = programs ?? ProgramStores(control: () async => shared, open: () async => host.client(), jobs: jobs);
      addTearDown(() async {
        await tester.runAsync(() async {
          jobs.dispose();
          await shared.close();
        });
      });
      await tester.pumpWidget(MaterialApp(
        theme: canoaLook.theme(Brightness.dark),
        home: Scaffold(
          body: Row(children: [
            SizedBox(width: 56, child: Column(children: [const Spacer(), TasksButton(jobs: jobs)])),
            Expanded(child: SingleChildScrollView(child: ProgramsSection(programs: held))),
          ]),
        ),
      ));
      await tester.pumpAndSettle();
      return jobs;
    }

    testWidgets('the button is not there while the host has no job, and counts what runs or waits', (tester) async {
      final gates = [Completer<void>(), Completer<void>()];
      final host = _host(gates: gates);
      final other = host.programs();
      final jobs = await mount(tester, host);
      expect(find.byKey(const Key('tasks-button')), findsNothing);
      await tester.runAsync(() async {
        await other.queue(await other.plan('one_store', 'install'));
        await other.queue(await other.plan('two_store', 'install'));
      });
      await _until2(tester, find.byKey(const Key('tasks-button')));
      await _pumpUntil(tester, () => jobs.active.length == 2);
      expect(find.descendant(of: find.byKey(const Key('tasks-count')), matching: find.text('2')), findsOneWidget);
      expect(find.byKey(const Key('tasks-bar')), findsOneWidget, reason: 'a thin bar for the one running');
      gates[0].complete();
      gates[1].complete();
      await _pumpUntil(tester, () => jobs.active.isEmpty);
      await tester.pump();
      expect(find.byKey(const Key('tasks-button')), findsOneWidget, reason: 'what ended stays to be read, until dismissed');
      expect(find.descendant(of: find.byKey(const Key('tasks-count')), matching: find.text('2')), findsNothing);
      other.dispose();
    });

    testWidgets('the panel lists the running and the waiting with their state and progress, and Cancel and Stop end them', (tester) async {
      final gates = [Completer<void>(), Completer<void>()];
      final host = _host(gates: gates)..namesWaitingJobs = true;
      final other = host.programs();
      final jobs = await mount(tester, host);
      late String first, second;
      await tester.runAsync(() async {
        first = await other.queue(await other.plan('one_store', 'install'));
        second = await other.queue(await other.plan('two_store', 'install'));
      });
      await _pumpUntil(tester, () => jobs.job(first)?.running == true && jobs.job(second)?.queued == true);
      await _until2(tester, find.byKey(const Key('tasks-button')));
      await tester.tap(find.byKey(const Key('tasks-button')));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('tasks-panel')), findsOneWidget);
      expect(find.text('Install Program One'), findsOneWidget);
      expect(find.text('Install Program Two'), findsOneWidget);
      expect(tester.widget<Text>(find.byKey(Key('task-state-$first'))).data, 'Running · Downloading');
      expect(tester.widget<Text>(find.byKey(Key('task-state-$second'))).data, 'Waiting for Program One');
      expect(find.byKey(Key('task-bar-$first')), findsOneWidget);
      expect(find.byKey(Key('task-bar-$second')), findsNothing);
      expect(find.descendant(of: find.byKey(Key('task-stop-$first')), matching: find.text('Stop')), findsOneWidget);
      expect(find.descendant(of: find.byKey(Key('task-stop-$second')), matching: find.text('Cancel')), findsOneWidget);

      await tester.tap(find.byKey(Key('task-stop-$second')));
      await _pumpUntil(tester, () => jobs.job(second)?.state == 'cancelled');
      await tester.pump();
      expect(tester.widget<Text>(find.byKey(Key('task-state-$second'))).data, 'Cancelled');
      expect(find.byKey(Key('task-dismiss-$second')), findsOneWidget);
      await tester.tap(find.byKey(Key('task-stop-$first')));
      await _pumpUntil(tester, () => jobs.job(first)?.state == 'cancelled');
      expect(jobs.active, isEmpty);
      await tester.tap(find.byKey(Key('task-dismiss-$second')));
      await tester.pump();
      expect(find.byKey(Key('task-$second')), findsNothing);
      await tester.tap(find.byKey(const Key('tasks-clear')));
      await tester.pump();
      expect(find.byKey(const Key('tasks-empty')), findsOneWidget);
      other.dispose();
    });

    testWidgets('a job another client started opens into what the host says of it, with Stop', (tester) async {
      final gates = [Completer<void>()];
      final host = _host(gates: gates);
      host.onApply = (apply) async {
        apply.say('Fetching one-1.0.0.bin');
        apply.progress('Downloading', 0.4);
        await Future.any([gates[0].future, apply.cancelled]);
        return {'applied': true, 'version': '1.0.0', 'dir': '/programs/one'};
      };
      final other = host.programs();
      final jobs = await mount(tester, host);
      late String id;
      await tester.runAsync(() async => id = await other.queue(await other.plan('one_store', 'install')));
      await _pumpUntil(tester, () => jobs.job(id)?.lines.isNotEmpty == true);
      await _until2(tester, find.byKey(const Key('tasks-button')));
      await tester.tap(find.byKey(const Key('tasks-button')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(Key('task-open-$id')));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('job-dialog')), findsOneWidget);
      expect(find.text('Fetching one-1.0.0.bin'), findsOneWidget);
      await tester.tap(find.byKey(const Key('job-stop')));
      await _until2(tester, find.byKey(const Key('job-cancelled')));
      expect(find.byKey(const Key('job-close')), findsOneWidget);
      other.dispose();
    });

    testWidgets('a job that asks waits with its question, the button says so in the attention colour, an answer resumes it and a cancel ends it', (tester) async {
      final host = _host();
      final answers = <Map<String, Object?>>[];
      host.onApply = (apply) async {
        final answer = await apply.ask('Sign in to continue', {
          'type': 'object',
          'properties': {
            'token': {'type': 'string', 'title': 'Token', 'writeOnly': true},
          },
        });
        if (answer['cancelled'] == true) throw const ControlFailed(-32002, 'cancelled');
        answers.add(answer);
        return {'applied': true, 'version': apply.job.version, 'dir': '/programs/x'};
      };
      final other = host.programs();
      final jobs = await mount(tester, host);
      late String first, second;
      await tester.runAsync(() async {
        first = await other.queue(await other.plan('one_store', 'install'));
        second = await other.queue(await other.plan('two_store', 'install'));
      });
      await _pumpUntil(tester, () => jobs.job(first)?.waiting == true);
      expect(jobs.job(first)!.question!.title, 'Sign in to continue');
      expect(jobs.job(second)!.queued, isTrue, reason: 'the one behind waits for the one that waits');
      final badge = tester.widget<Badge>(find.byKey(const Key('tasks-count')));
      expect(badge.backgroundColor, Theme.of(tester.element(find.byKey(const Key('tasks-count')))).colorScheme.error);

      await tester.tap(find.byKey(const Key('tasks-button')));
      await tester.pumpAndSettle();
      expect(tester.widget<Text>(find.byKey(Key('task-state-$first'))).data, 'Needs your answer');
      await tester.tap(find.byKey(Key('task-open-$first')));
      await _until2(tester, find.byKey(const ValueKey('secret-token')));
      expect(find.byKey(const Key('job-dialog')), findsOneWidget);
      await tester.enterText(find.byKey(const ValueKey('secret-token')), 's3cret');
      await tester.pump();
      await tester.tap(find.text('Send sealed'));
      await _pumpUntil(tester, () => jobs.job(first)?.state == 'done');
      expect(answers, [
        {'values': <String, Object?>{}, 'secrets': {'token': 's3cret'}},
      ]);
      // The second asks too: a cancel while it waits ends it.
      await _pumpUntil(tester, () => jobs.job(second)?.waiting == true);
      await tester.tap(find.byKey(const Key('job-close')));
      await tester.pumpAndSettle();
      await jobs.cancel(second);
      await _pumpUntil(tester, () => jobs.job(second)?.state == 'cancelled');
      other.dispose();
    });

    testWidgets('Minimize leaves the install to the host, the tasks area holds it, and opening it again is the same dialog', (tester) async {
      final gate = Completer<void>();
      final host = _host(gates: [gate]);
      host.afterApply = (store, plan) => store.copies = [copyOf(plan['version'] as String)];
      final jobs = await mount(tester, host);
      await seeFirstOf(tester, find.byKey(const Key('program-install-one_store')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('plan-confirm')));
      await _until2(tester, find.byKey(const Key('program-minimize')));
      await _pumpUntil(tester, () => tester.any(find.byKey(const Key('program-bar'))) && jobs.active.length == 1);
      final id = jobs.active.single.id;

      await tester.tap(find.byKey(const Key('program-minimize')));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('program-progress')), findsNothing, reason: 'the dialog is gone');
      expect(jobs.job(id)!.state, 'running', reason: 'and the install goes on');
      expect(host.params['store/job_cancel'], isNull, reason: 'closing the dialog stops nothing');
      expect(find.byKey(const Key('tasks-button')), findsOneWidget);

      await tester.tap(find.byKey(const Key('tasks-button')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(Key('task-open-$id')));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('program-progress')), findsOneWidget, reason: 'the install this app follows reopens as its own dialog');
      gate.complete();
      await _until2(tester, find.byKey(const Key('program-done')));
      await tester.tap(find.byKey(const Key('program-close')));
      await tester.pumpAndSettle();
      expect(jobs.job(id)!.state, 'done');
      await _pumpUntil(tester, () => tester.any(find.text('Version 1.0.0 · installed by Canoa')));
    });

    testWidgets('a queued install says it waits in its dialog, and Cancel there drops it', (tester) async {
      final gates = [Completer<void>(), Completer<void>()];
      final host = _host(gates: gates);
      final other = host.programs();
      final jobs = await mount(tester, host);
      await tester.runAsync(() async => other.queue(await other.plan('two_store', 'install')));
      await _pumpUntil(tester, () => jobs.active.length == 1 && jobs.active.single.running);
      await seeFirstOf(tester, find.byKey(const Key('program-install-one_store')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('plan-confirm')));
      await _until2(tester, find.byKey(const Key('program-queued')));
      expect(find.descendant(of: find.byKey(const Key('program-cancel')), matching: find.text('Cancel')), findsOneWidget);
      await tester.tap(find.byKey(const Key('program-cancel')));
      await _until2(tester, find.byKey(const Key('program-cancelled')));
      expect(jobs.active.map((job) => job.title), ['Program Two'], reason: 'only the first is still going');
      await tester.tap(find.byKey(const Key('program-close')));
      await tester.pumpAndSettle();
      gates[0].complete();
      await _pumpUntil(tester, () => jobs.active.isEmpty);
      other.dispose();
    });

    for (final (label, size) in [('phone', const Size(390, 844)), ('desktop', const Size(1280, 800))]) {
      testWidgets('the tasks area draws at $label width: the button with its count, the panel with a running and a waiting install', (tester) async {
        final gates = [Completer<void>(), Completer<void>()];
        final host = _host(gates: gates);
        final other = host.programs();
        final jobs = await mount(tester, host, size: size);
        late String first;
        await tester.runAsync(() async {
          first = await other.queue(await other.plan('one_store', 'install'));
          await other.queue(await other.plan('two_store', 'install'));
        });
        await _pumpUntil(tester, () => jobs.active.length == 2 && jobs.job(first)?.running == true);
        await tester.pumpAndSettle();
        expect(tester.takeException(), isNull);
        await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/tasks_button_$label.png'));
        await tester.tap(find.byKey(const Key('tasks-button')));
        await tester.pumpAndSettle();
        expect(tester.takeException(), isNull);
        await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/tasks_panel_$label.png'));
        other.dispose();
      });
    }

    for (final (label, size) in [('phone', const Size(390, 844)), ('desktop', const Size(1280, 800))]) {
      testWidgets('a waiting job draws at $label width: the attention badge, and its question in the panel', (tester) async {
        final host = _host();
        host.onApply = (apply) async {
          final answer = await apply.ask('Sign in to the registry', {
            'type': 'object',
            'properties': {
              'user': {'type': 'string', 'title': 'User'},
              'token': {'type': 'string', 'title': 'Token', 'writeOnly': true},
            },
          });
          if (answer['cancelled'] == true) throw const ControlFailed(-32002, 'cancelled');
          return {'applied': true, 'version': apply.job.version, 'dir': '/programs/x'};
        };
        final other = host.programs();
        final jobs = await mount(tester, host, size: size);
        late String first;
        await tester.runAsync(() async {
          first = await other.queue(await other.plan('one_store', 'install'));
          await other.queue(await other.plan('two_store', 'install'));
        });
        await _pumpUntil(tester, () => jobs.job(first)?.waiting == true);
        await tester.pumpAndSettle();
        await tester.tap(find.byKey(const Key('tasks-button')));
        await tester.pumpAndSettle();
        await tester.tap(find.byKey(Key('task-open-$first')));
        await _until2(tester, find.byKey(const ValueKey('secret-token')));
        await tester.pump(const Duration(milliseconds: 300));
        expect(tester.takeException(), isNull);
        await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/tasks_question_$label.png'));
        await tester.tap(find.byKey(const Key('job-close')));
        await tester.pumpAndSettle();
        await jobs.cancel(first);
        other.dispose();
      });
    }
  });
}
