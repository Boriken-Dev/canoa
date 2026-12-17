// What Settings and the new-session picker say of an agent endpoint a host serves: each shown once whichever lists name it, and told
// apart as running from a copy the Store manages, running from one it does not, missing, or not yet looked at.
import 'package:canoa/acp/agent_commands.dart';
import 'package:canoa/config/canoa_config.dart';
import 'package:canoa/settings/agent_sections.dart';
import 'package:canoa/settings/settings_controller.dart';
import 'package:canoa/sources/readiness.dart';
import 'package:canoa/sources/sources.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'fixtures/app_fixture.dart';
import 'fixtures/store_link.dart';

const _claude = AgentSource.hosted('Claude', harness: 'claude', local: true);

Future<void> _show(WidgetTester tester, Widget child) async {
  tester.view.physicalSize = const Size(900, 1400);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(MaterialApp(home: Scaffold(body: SingleChildScrollView(child: child))));
  await tester.pump();
  await tester.pump();
}

void main() {
  group('each endpoint once', () {
    test('a name a preset, an own command and the host\'s served entries all give is one row, the preset\'s', () {
      final rows = reconcileRows(
        presets: const [_claude],
        agents: const [AgentCommand(label: 'Claude', program: 'claude'), scripted],
        hosted: const ['Claude', 'Scripted', 'team'],
      );
      expect([for (final preset in rows.presets) preset.label], ['Claude']);
      expect([for (final agent in rows.agents) agent.label], ['Scripted']);
      expect(rows.hosted, ['team']);
    });

    testWidgets('Settings draws the live agent under its preset and not again as a served endpoint', (tester) async {
      final settings = SettingsController(config: const CanoaConfig(), apply: (config) async => config);
      await _show(tester, SourcesSection(controller: settings, presets: const [_claude], hosted: const ['Claude', 'team']));
      expect(find.text('Claude'), findsOneWidget);
      expect(find.text('team'), findsOneWidget);
    });
  });

  group('where a source stands', () {
    test('not checked until the lookup answers, then missing, runnable or Store-managed', () {
      expect(SourceCheck.stateOf(null), SourceState.notChecked);
      expect(SourceCheck.stateOf(const SourceCheck(missing: ['claude'])), SourceState.missing);
      expect(SourceCheck.stateOf(const SourceCheck(problem: 'not served')), SourceState.missing);
      expect(SourceCheck.stateOf(const SourceCheck()), SourceState.runnable);
      expect(SourceCheck.stateOf(SourceCheck.fromStore(store: 's', title: 'Claude', installed: true, managed: true)), SourceState.storeManaged);
    });

    test('a program the host runs from outside the Store is ready, with no install suggested', () async {
      final host = FakeStoreHost([claudeLike()]);
      final programs = host.programs();
      const source = AgentSource.hosted('One', harness: 'one', local: true);
      final store = (await storeReadiness(programs, source))!;
      expect(store.ready, isFalse, reason: 'the Store lists no copy of it');
      expect(store.describe('One'), contains('is not installed'));

      final running = reconcileCheck(store, const []);
      expect(running.ready, isTrue);
      expect(running.describe('One'), isNull, reason: 'nothing to install: it is running');
      expect(SourceCheck.stateOf(running), SourceState.runnable);

      expect(reconcileCheck(store, const ['one']).ready, isFalse, reason: 'the host did not find it either');
    });

    test('a copy the Store installed is Store-managed and one it only found is not', () async {
      const source = AgentSource.hosted('One', harness: 'one', local: true);
      final managed = await storeReadiness(FakeStoreHost([claudeLike(copies: [copyOf('1.0.0')])]).programs(), source);
      expect(SourceCheck.stateOf(managed), SourceState.storeManaged);
      final found = await storeReadiness(FakeStoreHost([claudeLike(copies: [copyOf('1.0.0', managed: false, path: '/usr/bin/one')])]).programs(), source);
      expect(SourceCheck.stateOf(found), SourceState.runnable);
    });
  });
}
