// Update all while the host restarts: the restart an update asks for waits until the host has no job left, a link that ends is not a
// failed update, and a job the host lost in a restart is judged by where the program is now. The host is scripted (test/fixtures/store_link.dart).
@Timeout(Duration(minutes: 2))
library;

import 'dart:async';

import 'package:canoa/desktop/control_client.dart';
import 'package:canoa/store/programs.dart';
import 'package:canoa/store/store_jobs.dart';
import 'package:canoa/store/store_update_all.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fixtures/store_link.dart';

FakeStoreHost _host() => FakeStoreHost([
  for (final (provider, title, to) in [('one_store', 'Program One', '1.1.0'), ('two_store', 'Program Two', '2.1.0')])
    FakeStore(
      provider,
      title: title,
      serves: [{'provider': 'stdio', 'when': {'harness': provider}}],
      copies: [copyOf(to == '1.1.0' ? '1.0.0' : '2.0.0')],
      latest: to,
      plan: {'update': planOf('update', to)},
    ),
]);

/// What the app holds of the host: its jobs, and the programs that count a restart for each change.
final class _App {
  _App(this.host, {this.afterChange}) {
    shared = host.client();
    jobs = StoreJobs(open: () async => host.client(), control: () async => shared, retryAfter: const Duration(milliseconds: 50))..start();
    programs = ProgramStores(control: () async => shared, open: () async => host.client(), jobs: jobs, afterChange: afterChange);
  }

  final FakeStoreHost host;
  final Future<void> Function()? afterChange;
  late final ControlClient shared;
  late final StoreJobs jobs;
  late final ProgramStores programs;

  UpdateCandidate candidate(String provider, {Future<String?> Function()? settle}) => UpdateCandidate(
    id: provider,
    title: provider,
    plan: () async {
      final plan = await programs.plan(provider, 'update');
      return UpdateItem(to: plan.version, queue: () => programs.queue(plan), settle: settle);
    },
  );

  void dispose() {
    jobs.dispose();
    programs.dispose();
    shared.close();
  }
}

Future<void> _until(bool Function() done, {String? why}) async {
  for (var i = 0; i < 300 && !done(); i++) {
    await Future<void>.delayed(const Duration(milliseconds: 10));
  }
  expect(done(), isTrue, reason: why);
}

void main() {
  test('the host is not restarted for the first update while the second is still to run', () async {
    final gates = [Completer<void>(), Completer<void>()];
    var next = 0;
    final host = _host()..onApply = (apply) async {
      await gates[next++].future;
      return {'applied': true, 'version': apply.job.version, 'dir': '/programs/x'};
    };
    var restarts = 0;
    final app = _App(host, afterChange: () async => restarts++);
    addTearDown(app.dispose);
    await app.programs.refresh();
    final run = UpdateAllRun([app.candidate('one_store'), app.candidate('two_store')], jobs: app.jobs);
    await run.plan();
    final over = run.start();
    await _until(() => app.jobs.jobs.length == 2 && app.jobs.jobs.first.running);
    gates[0].complete();
    await _until(() => app.jobs.jobs.first.state == 'done');
    await Future<void>.delayed(const Duration(milliseconds: 100));
    expect(restarts, 0, reason: 'a restart now would end the second job before it ran');
    await _until(() => app.jobs.jobs.last.running);
    gates[1].complete();
    await over;
    await _until(() => restarts == 1, why: 'once, when the host has nothing left to run');
    expect(run.updated, 2);
  });

  test('a link that ends while an item is planned is tried again, and the item is updated', () async {
    var tries = 0;
    final run = UpdateAllRun(
      [
        UpdateCandidate(
          id: 'a',
          title: 'A',
          plan: () async {
            if (tries++ < 2) throw StateError('the link to the host has ended');
            return UpdateItem(run: (run) async {});
          },
        ),
      ],
      linkPause: const Duration(milliseconds: 5),
    );
    await run.plan();
    expect(run.failed, isEmpty, reason: 'the link ending is not a plan that cannot be made');
    await run.start();
    expect(run.updated, 1);
  });

  test('a plan that cannot be made says why, in the host\'s words', () async {
    final run = UpdateAllRun([UpdateCandidate(id: 'a', title: 'A', plan: () async => throw StateError('no newer version'))]);
    await run.plan();
    expect(run.failed.single.reason, 'no newer version');
  });

  group('a job the host no longer lists after it restarted', () {
    Future<UpdateAllRun> restarted(WidgetTester? _, Future<String?> Function() settle) async {
      final gate = Completer<void>();
      final host = _host()..onApply = (apply) async {
        await gate.future;
        return {'applied': true, 'version': apply.job.version, 'dir': '/programs/x'};
      };
      final app = _App(host);
      addTearDown(() {
        gate.complete();
        app.dispose();
      });
      await app.programs.refresh();
      final run = UpdateAllRun([app.candidate('one_store', settle: settle)], jobs: app.jobs);
      await run.plan();
      final over = run.start();
      await _until(() => app.jobs.jobs.isNotEmpty && app.jobs.jobs.first.running);
      // The host ends: its jobs are gone, and the links with them.
      host.jobs.clear();
      await host.dropWatchers();
      await over;
      return run;
    }

    test('is updated when the program is now at the new version', () async {
      final run = await restarted(null, () async => null);
      expect(run.updated, 1);
      expect(run.failed, isEmpty);
    });

    test('is failed with the reason when it is not, never with the link', () async {
      final run = await restarted(null, () async => 'still at 1.0.0');
      expect(run.failed.single.reason, 'still at 1.0.0');
    });
  });
}
