// Update all on the Store's Overlays page: Minimize when the host grants no program stores, one click over 40 overlays against a
// host that keeps 16 plans, re-planning a dropped plan (and refusing one whose target changed), follow-up updates in the same run,
// and a failed item showing its reason.
@Timeout(Duration(minutes: 3))
library;

import 'dart:async';

import 'package:canoa/config/canoa_config.dart';
import 'package:canoa/desktop/control_client.dart';
import 'package:canoa/profile/aos_support.dart';
import 'package:canoa/profile/overlays.dart';
import 'package:canoa/shell/canoa_layout.dart';
import 'package:canoa/shell/rail_foot.dart';
import 'package:canoa/shell/shell.dart';
import 'package:canoa/store/store_index_view.dart';
import 'package:canoa/store/store_jobs.dart';
import 'package:canoa/store/store_section.dart';
import 'package:canoa/store/store_selection.dart';
import 'package:canoa/theme/look.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'fixtures/see_first.dart';
import 'fixtures/catalog_standin.dart';
import 'fixtures/store_fixtures.dart';
import 'fixtures/store_link.dart';

/// Seeds [count] installed overlays (`ov-01` ..) in [overlays] with an upstream update waiting for each.
CanoaConfig _seedOverlays(MemoryOverlays overlays, int count, {String fromTag = 'v1', String toTag = 'v2'}) {
  final buf = StringBuffer('[store.overlays.catalogs]\nboriken = false\n[overlays]\n');
  for (var i = 1; i <= count; i++) {
    final name = 'ov-${i.toString().padLeft(2, '0')}';
    final repo = 'https://example.invalid/$name.git';
    final spec = 'git+$repo@main';
    overlays.put(repo, {
      'overlay.cfg': 'name = "$name"\n[about]\nsummary = "Overlay $name $fromTag"\n',
      'rules/rule.md': '# $name $fromTag\n',
    });
    final v1 = overlays.repos[repo]!;
    final tree1 = treeOfFiles(v1);
    final commit1 = '${tree1.digest.digest}'.substring(7, 47);
    overlays.records[name] = InstalledOverlay(
      name: name,
      source: spec,
      commit: commit1,
      digest: '${tree1.digest.digest}',
      files: const {'overlay.cfg': 'b1', 'rules/rule.md': 'b2'},
      catalog: 'main',
    );
    overlays.installedFiles[name] = v1;

    // Advance the upstream repo to [toTag].
    overlays.put(repo, {
      'overlay.cfg': 'name = "$name"\n[about]\nsummary = "Overlay $name $toTag"\n',
      'rules/rule.md': '# $name $toTag\n',
    });
    final tree2 = treeOfFiles(overlays.repos[repo]!);
    final commit2 = '${tree2.digest.digest}'.substring(7, 47);
    overlays.availability[name] = OverlayAvailability(state: 'available', installed: commit1, latest: commit2, follows: 'branch');
    buf.writeln('$name = { source = "$spec", pin = "${tree1.digest.digest}" }');
  }
  return CanoaConfig.parse(buf.toString());
}

Future<void> _tap(WidgetTester tester, String key) async {
  await tester.ensureVisible(find.byKey(Key(key)));
  await tester.pumpAndSettle();
  await tester.tap(find.byKey(Key(key)));
  await tester.pumpAndSettle();
}

void main() {
  group('Overlays Update all', () {
    Future<({MemoryOverlays overlays, List<CanoaConfig> saved, StoreJobs jobs})> openOverlays(
      WidgetTester tester, {
      required MemoryOverlays overlays,
      required CanoaConfig config,
      Size size = const Size(1280, 900),
    }) async {
      await tester.binding.setSurfaceSize(size);
      addTearDown(() => tester.binding.setSurfaceSize(null));
      final saved = <CanoaConfig>[];
      // A host that denies store/jobs (no store.programs grant, as on a portal host).
      final host = FakeStoreHost(const [])..failures['store/jobs'] = const ControlFailed(-32001, 'denied');
      final shared = host.client();
      final jobs = StoreJobs(open: () async => host.client(), control: () async => shared, retryAfter: const Duration(milliseconds: 50))..start();
      addTearDown(() async {
        await tester.runAsync(() async {
          jobs.dispose();
          await shared.close();
        });
      });
      final layout = CanoaLayout()..select('store');
      final selection = StoreSelection(layout: layout);
      final section = StoreSection(
        readAhead: false,
        embedded: true,
        selection: selection,
        config: config,
        home: MemoryHome(overlays),
        programs: null,
        index: standInIndex(overlays, () => saved.isEmpty ? config : saved.last),
        catalogTypes: standInCatalogTypes,
        agents: const ['Claude'],
        onSave: (changed) async {
          saved.add(changed);
          return changed;
        },
        readCatalog: standInCatalogRead(overlays, () => saved.isEmpty ? config : saved.last, registry: (uri) async => '{"servers": []}'),
      );
      await tester.pumpWidget(MaterialApp(
        debugShowCheckedModeBanner: false,
        theme: canoaLook.theme(Brightness.dark),
        home: CanoaFrame(
          layout: layout,
          railFoot: RailFoot(tasks: jobs),
          tasks: jobs,
          sections: [
            canoaSection(
              id: 'store',
              label: 'Store',
              icon: Icons.storefront_outlined,
              index: StoreIndex(selection: selection),
              ownsLayoutToggles: true,
              ownsMenuButton: true,
              main: section,
            ),
          ],
        ),
      ));
      await tester.pumpAndSettle();
      await _tap(tester, 'store-index-overlays');
      await _tap(tester, 'overlays-installed');
      return (overlays: overlays, saved: saved, jobs: jobs);
    }

    testWidgets('Minimize is offered and works on the overlays page with no program stores', (tester) async {
      final gate = Completer<void>();
      final overlays = MemoryOverlays()..applyGate = gate;
      final config = _seedOverlays(overlays, 1);
      final ctx = await openOverlays(tester, overlays: overlays, config: config);

      await seeFirstUpdateAll(tester);
      expect(find.byKey(const Key('update-all')), findsOneWidget);
      await tester.tap(find.byKey(const Key('update-all-confirm')));
      for (var i = 0; i < 10; i++) {
        await tester.pump(const Duration(milliseconds: 50));
      }

      expect(find.byKey(const Key('update-all-minimize')), findsOneWidget, reason: 'Minimize is offered on overlays even with no program stores');
      await tester.tap(find.byKey(const Key('update-all-minimize')));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 300));
      expect(find.byKey(const Key('update-all')), findsNothing);
      expect(find.byKey(const Key('tasks-button')), findsOneWidget);
      expect(find.byKey(const Key('tasks-bar')), findsOneWidget);

      await tester.tap(find.byKey(const Key('tasks-button')));
      await tester.pump(const Duration(milliseconds: 300));
      expect(find.byKey(const Key('task-update-all')), findsOneWidget);
      await tester.tap(find.byKey(const Key('task-update-all-open')));
      await tester.pump(const Duration(milliseconds: 300));
      expect(find.byKey(const Key('update-all')), findsOneWidget);

      gate.complete();
      await tester.pumpAndSettle();
      expect(find.text('All 1 are updated.'), findsOneWidget);
      await tester.tap(find.byKey(const Key('update-all-close')));
      await tester.pumpAndSettle();
      expect(ctx.jobs.minimizedUpdateAll, isNull);
      expect(find.byKey(const Key('tasks-button')), findsNothing, reason: 'leaves the tasks area when ended and closed');
    });

    testWidgets('one Update all over 40 overlays with a 16-plan host applies all 40 with one confirmation and leaves no update offered', (tester) async {
      final overlays = MemoryOverlays(maxPlans: 16);
      final config = _seedOverlays(overlays, 40);
      final ctx = await openOverlays(tester, overlays: overlays, config: config);

      expect(find.descendant(of: find.byKey(const Key('store-update-all')), matching: find.text('Update all (40)')), findsOneWidget);
      await seeFirstUpdateAll(tester);
      expect(find.byKey(const Key('update-all-review')), findsOneWidget);
      expect(find.descendant(of: find.byKey(const Key('update-all-confirm')), matching: find.text('Update all (40)')), findsOneWidget);

      await tester.tap(find.byKey(const Key('update-all-confirm')));
      await tester.pumpAndSettle();

      expect(find.text('All 40 are updated.'), findsOneWidget);
      for (var i = 1; i <= 40; i++) {
        final name = 'ov-${i.toString().padLeft(2, '0')}';
        expect(find.byKey(Key('update-all-reason-$name')), findsNothing, reason: '$name succeeded without plan refusal');
      }
      await tester.tap(find.byKey(const Key('update-all-close')));
      await tester.pumpAndSettle();

      expect(ctx.overlays.availability, isEmpty);
      expect(find.byKey(const Key('overlays-updates-badge')), findsNothing);
      expect(find.byKey(const Key('store-index-overlays-updates')), findsNothing);
      final button = tester.widget<FilledButton>(find.byKey(const Key('store-update-all')));
      expect(button.onPressed, isNull);
      expect(tester.widget<Tooltip>(find.byKey(const Key('store-update-all-reason'))).message, 'Nothing here has an update.');
    });

    testWidgets('when the host keeps fewer plans than a batch, dropped plans are re-planned and applied if unchanged', (tester) async {
      final overlays = MemoryOverlays(maxPlans: 4);
      final config = _seedOverlays(overlays, 10);
      await openOverlays(tester, overlays: overlays, config: config);

      await seeFirstUpdateAll(tester);
      await tester.tap(find.byKey(const Key('update-all-confirm')));
      await tester.pumpAndSettle();

      expect(find.text('All 10 are updated.'), findsOneWidget);
    });

    testWidgets('when a re-planned overlay moved to a different target after confirmation, it is shown as changed and not applied', (tester) async {
      final overlays = MemoryOverlays(maxPlans: 16);
      final config = _seedOverlays(overlays, 20);
      await openOverlays(tester, overlays: overlays, config: config);

      await seeFirstUpdateAll(tester);
      final beforeCommit = overlays.records['ov-01']!.commit;
      // After the user saw v2 in review, upstream for ov-01 moves to v3 before confirm.
      overlays.put('https://example.invalid/ov-01.git', {
        'overlay.cfg': 'name = "ov-01"\n[about]\nsummary = "Overlay ov-01 v3"\n',
        'rules/rule.md': '# ov-01 v3\n',
      });

      await tester.tap(find.byKey(const Key('update-all-confirm')));
      await tester.pumpAndSettle();

      expect(overlays.records['ov-01']!.commit, beforeCommit, reason: 'ov-01 changed after confirmation so it was not applied');
      expect(find.text('19 updated, 1 failed, 0 not run.'), findsOneWidget);
      expect(find.byKey(const Key('update-all-reason-ov-01')), findsOneWidget);
    });

    testWidgets('follow-up updates discovered after the run are applied in the same run, bounded, and a failed item shows its reason without re-offering', (tester) async {
      final overlays = MemoryOverlays(maxPlans: 16);
      final config = _seedOverlays(overlays, 3);
      // Initially only ov-01 and ov-03 are reported as available; applying ov-01 makes ov-02 available.
      final ov02Avail = overlays.availability.remove('ov-02')!;
      overlays.failApply['ov-03'] = 'the overlay could not be written';
      overlays.onApply = (update) {
        if (update.name == 'ov-01') {
          overlays.availability['ov-02'] = ov02Avail;
        }
      };
      await openOverlays(tester, overlays: overlays, config: config);

      expect(find.descendant(of: find.byKey(const Key('store-update-all')), matching: find.text('Update all (2)')), findsOneWidget);
      await seeFirstUpdateAll(tester);
      await tester.tap(find.byKey(const Key('update-all-confirm')));
      await tester.pumpAndSettle();

      expect(find.text('2 updated, 1 failed, 0 not run.'), findsOneWidget);
      expect(find.byKey(const Key('update-all-title-ov-02')), findsOneWidget, reason: 'ov-02 was discovered and applied in the same run');
      expect(tester.widget<Text>(find.byKey(const Key('update-all-reason-ov-03'))).data, 'the overlay could not be written');
    });

    testWidgets('follow-up updates loop is bounded so it cannot spin forever', (tester) async {
      final overlays = MemoryOverlays(maxPlans: 16);
      final config = _seedOverlays(overlays, 1);
      var version = 2;
      overlays.onApply = (update) {
        if (update.name == 'ov-01') {
          version++;
          overlays.put('https://example.invalid/ov-01.git', {
            'overlay.cfg': 'name = "ov-01"\n[about]\nsummary = "Overlay ov-01 v$version"\n',
            'rules/rule.md': '# ov-01 v$version\n',
          });
          final nextTree = treeOfFiles(overlays.repos['https://example.invalid/ov-01.git']!);
          final nextCommit = '${nextTree.digest.digest}'.substring(7, 47);
          overlays.availability['ov-01'] = OverlayAvailability(
            state: 'available',
            installed: update.commit,
            latest: nextCommit,
            follows: 'branch',
          );
        }
      };
      await openOverlays(tester, overlays: overlays, config: config);

      await seeFirstUpdateAll(tester);
      await tester.tap(find.byKey(const Key('update-all-confirm')));
      await tester.pumpAndSettle();

      expect(find.byKey(const Key('update-all-summary')), findsOneWidget);
      expect(version, greaterThan(3), reason: 'follow-up updates ran in the same pass');
      expect(version, lessThanOrEqualTo(10), reason: 'bounded so it stops');
    });
  });
}
