// The hosting dialog against a host it cannot tell from the real one: a key is paired or removed only by the person's
// click on a dialog that shows the whole id, an agent added by hand reaches canoa.cfg, and a PIN is shown until it is used.
import 'dart:async';
import 'dart:io' show Directory;

import 'package:canoa/config/canoa_config.dart';
import 'package:canoa/desktop/host_supervisor.dart';
import 'package:canoa/desktop/host_tool.dart';
import 'package:canoa/desktop/hosting_panel.dart';
import 'package:canoa/loadout/loadout_controller.dart' show FindProgram;
import 'package:canoa/providers/provider_catalog.dart' show providerCatalog;
import 'package:canoa/providers/source_settings.dart';
import 'package:guatiao_flutter/guatiao_flutter.dart' show FormProse;
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fixtures/fake_host.dart';
import 'fixtures/providers_fixture.dart';
import 'fixtures/store_fixtures.dart' show PlatformTolerant;
import 'fixtures/guatiao_fixture.dart';

const _waiting = 'sha256:1111111111111111111111111111111111111111111111111111111111111111';
const _paired = 'sha256:2222222222222222222222222222222222222222222222222222222222222222';

/// A method as the dialog shows it beside a host id.
final _methodShown = RegExp(r'^ \(\w+\)$');

/// The panel as it is, or in a scrolling page for a screen shorter than it.
Widget _scrolling(bool scroll, Widget panel) => scroll ? SingleChildScrollView(child: panel) : panel;

final class _Harness {
  final tool = FakeTool();
  late final supervisor = HostSupervisor(tool);
  final saved = <CanoaConfig>[];
  String? refuseWith;

  /// What the host answers when the dialog asks for the settings of a source file; null is a host that cannot be asked.
  ReadSourceSettings? readSource;

  /// Whether the host says the paired key is one of the person's own devices.
  bool pairedIsOwn = false;

  _Harness() {
    tool.answer = (args) => switch (args.first) {
      'peers' => HostOutput(
        0,
        '{"peer":"$_waiting","state":"waiting","source":"127.0.0.1:50000"}\n'
            '{"peer":"$_paired","state":"accepted","source":null,"own":$pairedIsOwn}\n',
        '',
      ),
      _ => const HostOutput(0, '', ''),
    };
  }

  Future<void> show(WidgetTester tester, {CanoaConfig config = const CanoaConfig(), FindProgram? findProgram, VoidCallback? onStore, Size size = const Size(900, 1600), bool scroll = false, bool? browserAsksRunning}) async {
    await tester.binding.setSurfaceSize(size);
    addTearDown(() => tester.binding.setSurfaceSize(null));
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: _scrolling(scroll, HostingPanel(
            supervisor: supervisor,
            config: config,
            onSave: (changed) async {
              if (refuseWith != null) return refuseWith;
              saved.add(changed);
              return null;
            },
            freePort: () async => 7811,
            findProgram: findProgram,
            onStore: onStore,
            readSourceSettings: readSource,
            browserAsksRunning: browserAsksRunning,
          )),
        ),
      ),
    );
    await tester.pumpAndSettle();
  }

  List<List<String>> ranWith(String command) => tool.ran.where((args) => args.first == command).toList();
}

void main() {
  setUpAll(() => goldenFileComparator = PlatformTolerant(Uri.file('${Directory.current.path}/test/hosting_panel_test.dart')));

  testForm('every agent the host providers describe is listed, hosted or not, with its program found or not, and hosted in one action', (tester) async {
    listBundledProviders();
    final host = _Harness();
    var opened = 0;
    final config = const CanoaConfig().withHostAgent(name: 'Claude', listen: '127.0.0.1:7001', more: {'harness': 'claude'});
    unawaited(host.supervisor.apply(configPath: '/c/canoa.cfg'));
    await host.show(tester, size: const Size(900, 2600), config: config, onStore: () => opened++, findProgram: (program) async => program == 'Claude Code' ? '/bin/claude' : null);
    host.tool.children.single.out.add('{"name":"Claude","kind":"agent","url":"ws://127.0.0.1:7001","peer":"$_paired"}');
    await tester.pumpAndSettle();
    for (final agent in bundledProviders()) {
      expect(find.byKey(Key('hosting-agent-${agent.id}')), findsOneWidget, reason: '${agent.id} has a row');
    }
    expect(find.descendant(of: find.byKey(const Key('hosting-agent-claude')), matching: find.textContaining('Hosted on this computer')), findsOneWidget);
    expect(find.descendant(of: find.byKey(const Key('hosting-agent-claude')), matching: find.textContaining('Installed: /bin/claude')), findsOneWidget);
    expect(find.byKey(const Key('hosting-host-claude')), findsNothing, reason: 'it is hosted already');
    expect(find.byKey(const Key('hosting-install-claude')), findsNothing);
    expect(find.descendant(of: find.byKey(const Key('hosting-agent-pi')), matching: find.textContaining('Not hosted on this computer')), findsOneWidget);
    expect(find.descendant(of: find.byKey(const Key('hosting-agent-pi')), matching: find.textContaining('Not installed')), findsOneWidget);
    await tester.ensureVisible(find.byKey(const Key('hosting-install-pi')));
    await tester.tap(find.byKey(const Key('hosting-install-pi')));
    expect(opened, 1, reason: 'Install opens the Store');
    await tester.ensureVisible(find.byKey(const Key('hosting-host-pi')));
    await tester.tap(find.byKey(const Key('hosting-host-pi')));
    await tester.pumpAndSettle();
    final agents = host.saved.single.host!['agents'] as Map;
    expect(agents['Pi'], {'harness': 'pi', 'listen': '127.0.0.1:7811'}, reason: 'one entry that runs the harness, on a free loopback port');
    expect(find.byKey(const Key('hosting-host-pi')), findsNothing, reason: 'now it is hosted');
  });

  testWidgets('a waiting key is paired only after the person compares its whole id and says so', (tester) async {
    final host = _Harness();
    await host.show(tester);
    expect(find.text(_waiting), findsOneWidget);
    expect(find.text('Waiting (from 127.0.0.1:50000)'), findsOneWidget);

    await tester.tap(find.text('Pair…'));
    await tester.pumpAndSettle();
    expect(find.text('Pair this key?'), findsOneWidget);
    expect(find.text(_waiting), findsNWidgets(2), reason: 'the dialog shows the whole id to compare');
    expect(host.ranWith('accept'), isEmpty, reason: 'nothing is accepted by opening the dialog');
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(host.ranWith('accept'), isEmpty);

    await tester.tap(find.text('Pair…'));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(FilledButton, 'Pair'));
    await tester.pumpAndSettle();
    expect(host.ranWith('accept'), [
      ['accept', '--own', '--', _waiting],
    ], reason: 'pairing at this computer pairs your own device unless they say otherwise');
  });

  testWidgets('a key is paired as one that is not your own when the person unticks it', (tester) async {
    final host = _Harness();
    await host.show(tester);
    await tester.tap(find.text('Pair…'));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('hosting-own-device')));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(FilledButton, 'Pair'));
    await tester.pumpAndSettle();
    expect(host.ranWith('accept'), [
      ['accept', '--', _waiting],
    ]);
  });

  testWidgets('removing a key shows its id and waits for the person', (tester) async {
    final host = _Harness();
    await host.show(tester);
    await tester.tap(find.byTooltip('Remove this key'));
    await tester.pumpAndSettle();
    expect(find.text('Remove this key?'), findsOneWidget);
    expect(find.text(_paired), findsNWidgets(2));
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(host.ranWith('revoke'), isEmpty);
    await tester.tap(find.byTooltip('Remove this key'));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(FilledButton, 'Remove'));
    await tester.pumpAndSettle();
    expect(host.ranWith('revoke'), [
      ['revoke', '--', _paired],
    ]);
  });

  /// Opens Add an agent, which the host's description of an entry draws, and types [values] into its boxes by member name.
  Future<void> addDialog(WidgetTester tester, Map<String, String> values) async {
    await tester.tap(find.text('Add an agent'));
    await tester.pumpAndSettle();
    for (final MapEntry(:key, :value) in values.entries) {
      final box = find.byKey(Key('form-field-$key'));
      await tester.ensureVisible(box);
      await tester.enterText(box, value);
    }
  }

  Future<void> addIt(WidgetTester tester) async {
    await tester.ensureVisible(find.text('Add').last);
    await tester.tap(find.text('Add').last);
    await tester.pumpAndSettle();
  }

  testForm('an agent added by hand goes to canoa.cfg on a loopback port of its own, with the keys the host says an entry takes', (tester) async {
    final host = _Harness();
    await host.show(tester);
    await addDialog(tester, {'name': 'bad name', 'program': 'node', 'args': 'my agent.mjs\n--flag'});
    // What an entry's name may hold is the host's to say, and its words are shown.
    host.refuseWith = 'an entry name has 1 to 64 letters, digits, hyphens or underscores';
    await addIt(tester);
    expect(find.text('an entry name has 1 to 64 letters, digits, hyphens or underscores'), findsOneWidget);
    expect(host.saved, isEmpty);
    host.refuseWith = null;

    await addDialog(tester, {'name': 'mine', 'program': 'node', 'args': 'my agent.mjs\n--flag', 'working_roots': 'relative/dir'});
    await addIt(tester);
    expect(find.text('The workspace must be a whole path.'), findsOneWidget);
    await tester.enterText(find.byKey(const Key('form-field-working_roots')), '/home/me/src');
    await addIt(tester);

    final entry = (host.saved.single.host!['agents'] as Map)['mine'] as Map;
    expect(entry, {
      'program': 'node',
      'args': ['my agent.mjs', '--flag'],
      'listen': '127.0.0.1:7811',
      'working_roots': ['/home/me/src'],
    });
    expect(find.text('mine'), findsOneWidget);
  });

  testForm('what the host describes of an entry is what the dialog offers: a name is needed, and a program or a harness', (tester) async {
    final host = _Harness();
    await host.show(tester);
    await addDialog(tester, {});
    expect(find.text('What it runs'), findsOneWidget, reason: "the host's sections are drawn");
    expect(find.text('Where it works'), findsOneWidget);
    for (final member in ['name', 'program', 'args', 'working_roots', 'accounts', 'profiles']) {
      expect(find.byKey(Key('form-field-$member')), findsOneWidget, reason: member);
    }
    expect(find.byKey(const Key('form-field-harness')), findsOneWidget, reason: 'a choice of the harnesses the host lists');
    expect(find.byType(ExpansionTile), findsWidgets, reason: 'the rarer keys are folded');
    await addIt(tester);
    expect(tester.widget<Text>(find.byKey(const Key('form-problem-name'))).data, 'This is needed.', reason: 'said at the member');
    expect(find.byKey(const Key('agent-problem')), findsOneWidget, reason: 'and above the form');
    await tester.enterText(find.byKey(const Key('form-field-name')), 'mine');
    await addIt(tester);
    expect(find.text('Name a program or a harness.'), findsOneWidget);
    expect(host.saved, isEmpty);

    // A harness the host lists is chosen and written under its own key, with what an entry that runs one takes.
    await tester.tap(find.byKey(const Key('form-field-harness')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Codex').last);
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const Key('form-field-accounts')), 'work\nhome');
    await addIt(tester);
    final entry = (host.saved.single.host!['agents'] as Map)['mine'] as Map;
    expect(entry, {'harness': 'codex', 'accounts': ['work', 'home'], 'listen': '127.0.0.1:7811'});
  });

  const sourceSchema = <String, Object?>{
    'type': 'object',
    'properties': {
      'isolation': {'type': 'string', 'title': 'Isolation', 'default': 'isolated'},
      'workers': {'type': 'integer', 'title': 'Workers'},
    },
  };

  /// Opens Add an agent with a program, then names [source], which sits among the advanced keys.
  Future<void> nameSource(WidgetTester tester, String source) async {
    await addDialog(tester, {'name': 'mine', 'program': 'node'});
    await _openFolded(tester);
    final box = find.byKey(const Key('form-field-source'));
    await tester.ensureVisible(box);
    await tester.enterText(box, source);
    // The host is asked once the person stops typing.
    await tester.pump(const Duration(milliseconds: 500));
    await tester.pumpAndSettle();
  }

  testForm('a source file named in Add an agent has its settings form drawn from what the host reads of the file, and the rule that refuses a value is said under it', (tester) async {
    final host = _Harness();
    final asked = <(String, Map<String, Object?>)>[];
    host.readSource = (file, settings) async {
      asked.add((file, settings));
      return SourceSettingsRead(sourceSchema, [
        if (settings['isolation'] == 'inherit')
          const SourceSettingSaid(path: 'isolation', text: 'policy mine refuses it: host.agents.mine.source_settings: source setting isolation (rule source.isolation expects isolated)', refused: true),
        if (settings['workers'] == 9) const SourceSettingSaid(path: 'workers', text: 'source setting workers (policy mine, rule source.workers expects at most 4)', refused: false),
      ]);
    };
    await host.show(tester);
    await nameSource(tester, 's.dll');
    expect(asked.single.$1, 's.dll', reason: 'the file is read once');
    expect(asked.single.$2, isEmpty, reason: 'with nothing entered yet');
    expect(find.text('Settings of the source file'), findsOneWidget);
    for (final member in ['isolation', 'workers']) {
      expect(find.byKey(Key('form-field-$member')), findsOneWidget, reason: member);
    }
    expect(find.byKey(const Key('form-said-isolation')), findsNothing, reason: 'a rule that says nothing leaves the field alone');
    expect(find.byKey(const Key('form-problem-isolation')), findsNothing);

    // A value a rule reports is said under its field, and the entry can still be added.
    await tester.enterText(find.byKey(const Key('form-field-workers')), '9');
    await tester.pump(const Duration(milliseconds: 500));
    await tester.pumpAndSettle();
    expect(asked.last.$1, 's.dll');
    expect(asked.last.$2, {'workers': 9});
    expect(tester.widget<FormProse>(find.byKey(const Key('form-said-workers'))).text, contains('expects at most 4'));

    // A value a rule refuses is said, and the entry is not added with it.
    await tester.enterText(find.byKey(const Key('form-field-isolation')), 'inherit');
    await tester.pump(const Duration(milliseconds: 500));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('form-problem-isolation')), findsOneWidget, reason: 'a refusal is said at the field, in the colour of a problem');
    await addIt(tester);
    expect(find.byKey(const Key('agent-problem')), findsOneWidget);
    expect(find.textContaining('policy mine refuses it'), findsWidgets);
    expect(host.saved, isEmpty);

    await tester.enterText(find.byKey(const Key('form-field-isolation')), 'isolated');
    await tester.pump(const Duration(milliseconds: 500));
    await tester.pumpAndSettle();
    await addIt(tester);
    final entry = (host.saved.single.host!['agents'] as Map)['mine'] as Map;
    expect(entry['source'], 's.dll');
    expect(entry['source_settings'], {'isolation': 'isolated', 'workers': 9});
  });

  testForm('a source file the host cannot read as a source says why and the entry is left to the host to refuse', (tester) async {
    final host = _Harness();
    host.readSource = (file, settings) async => throw const SourceSettingsFailed('s.dll is not a source file');
    await host.show(tester);
    await nameSource(tester, 's.dll');
    expect(find.byKey(const Key('source-settings-unreadable')), findsOneWidget);
    expect(find.textContaining('s.dll is not a source file'), findsOneWidget);
    expect(find.text('Settings of the source file'), findsNothing);
    await addIt(tester);
    final entry = (host.saved.single.host!['agents'] as Map)['mine'] as Map;
    expect(entry.containsKey('source_settings'), isFalse);
  });

  testForm('with no way to ask the host for a source file\'s settings, naming one draws no settings form', (tester) async {
    final host = _Harness();
    await host.show(tester);
    await nameSource(tester, 's.dll');
    expect(find.text('Settings of the source file'), findsNothing);
    expect(find.byKey(const Key('source-settings-unreadable')), findsNothing);
  });

  testForm('a host that has not described an entry cannot have one added, and says so', (tester) async {
    addTearDown(providerCatalog.clear);
    providerCatalog.clear();
    final host = _Harness();
    await host.show(tester);
    await tester.tap(find.text('Add an agent'));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('agent-entry-unknown')), findsOneWidget);
    expect(tester.widget<FilledButton>(find.widgetWithText(FilledButton, 'Add').last).onPressed, isNull);
  });

  testForm('an agent is given the reader of its quota from the ones the host offers', (tester) async {
    addTearDown(listBundledProviders);
    final answer = bundledProvidersJson();
    providerCatalog.adopt({
      ...answer,
      'usage_readers': [
        {'id': 'antigravity', 'origin': 'bundled'},
        {'id': 'team_meter', 'origin': 'team_ext'},
      ],
    });
    final host = _Harness();
    await host.show(tester);
    await addDialog(tester, {'name': 'mine', 'program': 'node', 'args': 'agent.mjs'});
    await _openFolded(tester);
    await tester.ensureVisible(find.byKey(const Key('form-field-usage')));
    await tester.tap(find.byKey(const Key('form-field-usage')));
    await tester.pumpAndSettle();
    expect(find.text('As its command says'), findsWidgets);
    expect(find.text('antigravity'), findsOneWidget);
    await tester.tap(find.text('team_meter (team_ext)').last);
    await tester.pumpAndSettle();
    await addIt(tester);
    final entry = (host.saved.single.host!['agents'] as Map)['mine'] as Map;
    expect(entry['usage'], 'team_meter');
  });

  testForm('an agent may be kept to a folder on a share, but not to a device or a bare server', (tester) async {
    final host = _Harness();
    await host.show(tester);
    await addDialog(tester, {'name': 'mine', 'program': 'node', 'args': 'agent.mjs'});
    for (final refused in [r'\\.\pipe\x', r'\\fileserver']) {
      final box = find.byKey(const Key('form-field-working_roots'));
      await tester.ensureVisible(box);
      await tester.enterText(box, refused);
      await addIt(tester);
      expect(find.text('The workspace must be a whole path.'), findsOneWidget, reason: refused);
      expect(host.saved, isEmpty);
    }
    await tester.enterText(find.byKey(const Key('form-field-working_roots')), r'\\fileserver\projects\app');
    await addIt(tester);
    final entry = (host.saved.single.host!['agents'] as Map)['mine'] as Map;
    expect(entry['working_roots'], [r'\\fileserver\projects\app']);
  });

  testForm('what canoa finds wrong with a change is shown, and nothing is listed as hosted', (tester) async {
    final host = _Harness()..refuseWith = 'host entry mine: program not found';
    await host.show(tester);
    await addDialog(tester, {'name': 'mine', 'program': 'nothing-here'});
    await addIt(tester);
    expect(find.text('host entry mine: program not found'), findsOneWidget);
    expect(find.textContaining('Hosted on this computer'), findsNothing, reason: 'nothing was saved, so nothing is hosted');
    expect(host.saved, isEmpty);
  });

  testWidgets('stopping hosting an entry asks first, then saves canoa.cfg without it', (tester) async {
    final host = _Harness();
    final config = const CanoaConfig().withHostAgent(name: 'claude', program: 'npx', listen: '127.0.0.1:7801');
    await host.show(tester, config: config);
    await tester.tap(find.byTooltip('Stop hosting claude'));
    await tester.pumpAndSettle();
    expect(host.saved, isEmpty);
    await tester.tap(find.widgetWithText(FilledButton, 'Stop hosting'));
    await tester.pumpAndSettle();
    expect(host.saved.single.hostEntries, isEmpty);
  });

  testWidgets('a PIN is shown until a program uses it, then who paired', (tester) async {
    final host = _Harness();
    await host.show(tester);
    await tester.tap(find.text('Show a PIN'));
    await tester.pump();
    host.tool.children.single.out.add('{"pin":"482913","peer":"sha256:host","url":"ws://127.0.0.1:9100"}');
    // The waiting spinner never settles.
    await tester.pump();
    await tester.pump();
    expect(find.text('482913'), findsOneWidget);
    expect(find.text('Dial ws://127.0.0.1:9100'), findsOneWidget);
    expect(find.textContaining(_methodShown), findsNothing, reason: 'a host that does not say its method shows none');
    host.tool.children.single.out.add('{"paired":"$_paired"}');
    await tester.pump();
    await tester.pump();
    expect(find.text('482913'), findsNothing);
    expect(find.text('Paired:'), findsOneWidget);
  });

  testWidgets('a PIN for the browser extension says where to type it and gives no address to dial', (tester) async {
    final host = _Harness();
    await host.show(tester);
    await tester.tap(find.text('Pair the browser extension'));
    await tester.pump();
    expect(host.tool.started.single, ['pair', '--native', '--until-stdin-closes']);
    host.tool.children.single.out.add('{"pin":"482913","peer":"sha256:host","method":"noise","native":true}');
    await tester.pump();
    await tester.pump();
    expect(find.text('482913'), findsOneWidget);
    expect(find.text('Type it in the Canoa extension, in your browser'), findsOneWidget);
    expect(find.textContaining('Dial '), findsNothing);
    host.tool.children.single.out.add('{"paired":"$_paired"}');
    await tester.pump();
    await tester.pump();
    expect(find.text('Paired:'), findsOneWidget);
  });

  testWidgets('closing the dialog ends a PIN still showing', (tester) async {
    final host = _Harness();
    await host.show(tester);
    await tester.tap(find.text('Show a PIN'));
    await tester.pump();
    host.tool.children.single.out.add('{"pin":"482913","peer":"sha256:host","url":"ws://127.0.0.1:9100"}');
    // The waiting spinner never settles.
    await tester.pump();
    await tester.pump();
    await tester.pumpWidget(const SizedBox());
    expect(host.tool.children.single.killed, isTrue);
  });

  testForm('the host id a browser pins is shown once the host says it', (tester) async {
    final host = _Harness();
    unawaited(host.supervisor.apply(configPath: '/c/canoa.cfg'));
    await host.show(tester);
    host.tool.children.single.out.add('{"name":"claude","kind":"agent","url":"ws://127.0.0.1:7801","peer":"$_paired"}');
    await tester.pumpAndSettle();
    expect(find.text('Hosting, on this computer only.'), findsOneWidget);
    expect(find.text(_paired), findsNWidgets(2), reason: 'the host id, and the same key listed as paired');
    expect(find.textContaining(_methodShown), findsNothing, reason: 'a host that does not say its method shows none');
  });

  testForm('with nothing to host the host is still up, and its id is shown', (tester) async {
    final host = _Harness();
    unawaited(host.supervisor.apply(configPath: '/c/canoa.cfg'));
    await host.show(tester);
    host.tool.children.single.out.add('{"ready":true,"peer":"$_paired","method":"noise"}');
    await tester.pumpAndSettle();
    expect(find.text('Nothing to host: add an agent.'), findsOneWidget);
    expect(find.text('A browser pins this host as:'), findsOneWidget);
  });

  testWidgets('another host on this home is said in its words, with a way to try again', (tester) async {
    final host = _Harness();
    unawaited(host.supervisor.apply(configPath: '/c/canoa.cfg'));
    await host.show(tester);
    host.tool.children.single
      ..err.add('canoa: canoa (process 12) already hosts this home, /h: stop it')
      ..end(statusHeld);
    await tester.pumpAndSettle();
    expect(find.textContaining('canoa (process 12) already hosts this home'), findsOneWidget);
    await tester.tap(find.text('Try again'));
    await tester.pumpAndSettle();
    expect(host.tool.started, hasLength(2));
  });

  testForm('the method the host proves by is shown beside its id', (tester) async {
    final host = _Harness();
    unawaited(host.supervisor.apply(configPath: '/c/canoa.cfg'));
    await host.show(tester);
    host.tool.children.single.out.add(
      '{"name":"claude","kind":"agent","url":"ws://127.0.0.1:7801","peer":"$_paired","method":"noise"}',
    );
    await tester.pumpAndSettle();
    expect(host.supervisor.peerMethod, 'noise');
    expect(find.text(' (noise)'), findsOneWidget);
  });

  testWidgets('a PIN shows the method the host proves by', (tester) async {
    final host = _Harness();
    await host.show(tester);
    await tester.tap(find.text('Show a PIN'));
    await tester.pump();
    host.tool.children.single.out.add(
      '{"pin":"482913","peer":"sha256:host","method":"webcrypto","url":"ws://127.0.0.1:9100"}',
    );
    // The waiting spinner never settles.
    await tester.pump();
    await tester.pump();
    expect(find.text('sha256:host'), findsOneWidget);
    expect(find.text(' (webcrypto)'), findsOneWidget);
  });

  testWidgets('the browser asks switch defaults to off and writes [host.native] asks', (tester) async {
    final host = _Harness();
    await host.show(tester);
    final tile = find.byKey(const Key('hosting-browser-asks'));
    expect(tile, findsOneWidget);
    expect(tester.widget<SwitchListTile>(tile).value, isFalse);

    await tester.ensureVisible(tile);
    await tester.tap(tile);
    await tester.pumpAndSettle();
    expect(host.saved, hasLength(1));
    expect(host.saved.single.browserAsks, isTrue);
    expect(host.saved.single.host!['native'], {'asks': true}, reason: 'the one key, and no list of grants');

    await tester.tap(tile);
    await tester.pumpAndSettle();
    expect(host.saved, hasLength(2));
    expect(host.saved.last.browserAsks, isFalse);
    expect(host.saved.last.host?['native'], isNull, reason: 'turning off restores the default');
  });

  testWidgets('the browser asks switch reflects services.setup wider grant', (tester) async {
    final host = _Harness();
    const config = CanoaConfig(host: {
      'native': {
        'control': ['services.setup'],
      },
    });
    await host.show(tester, config: config);
    final tile = find.byKey(const Key('hosting-browser-asks'));
    expect(tile, findsOneWidget);
    final sw = tester.widget<SwitchListTile>(tile);
    expect(sw.value, isTrue, reason: 'services.setup grants asks access even without asks=true');
    expect(sw.onChanged, isNull, reason: 'cannot be turned off here while services.setup grants it');
    expect(find.textContaining('services.setup'), findsOneWidget, reason: 'the switch says why');
  });

  testWidgets('the browser asks switch says when what was saved waits for a restart', (tester) async {
    final host = _Harness();
    await host.show(tester, browserAsksRunning: false);
    final tile = find.byKey(const Key('hosting-browser-asks'));
    final waits = find.textContaining('takes effect when the host restarts');
    expect(waits, findsNothing);

    await tester.ensureVisible(tile);
    await tester.tap(tile);
    await tester.pumpAndSettle();
    expect(waits, findsOneWidget);

    await tester.tap(tile);
    await tester.pumpAndSettle();
    expect(waits, findsNothing, reason: 'back to what the running host has');
  });

  group('goldens', () {
    testWidgets('the paired keys, one of them the person\'s own device, at desktop width', (tester) async {
      final host = _Harness()..pairedIsOwn = true;
      await host.show(tester, size: const Size(900, 2200));
      expect(find.text('Paired: your own device'), findsOneWidget);
      await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/hosting_own_desktop.png'));
    });

    testWidgets('the paired keys, one of them the person\'s own device, at phone width', (tester) async {
      final host = _Harness()..pairedIsOwn = true;
      await host.show(tester, size: const Size(390, 2600));
      await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/hosting_own_phone.png'));
    });

    testWidgets('the Pair dialog with its own-device box ticked, at desktop width', (tester) async {
      final host = _Harness();
      await host.show(tester, size: const Size(900, 900), scroll: true);
      await tester.ensureVisible(find.text('Pair…'));
      await tester.tap(find.text('Pair…'));
      await tester.pumpAndSettle();
      await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/hosting_pair_own_desktop.png'));
    });

    testWidgets('the Pair dialog with its own-device box ticked, at phone width', (tester) async {
      final host = _Harness();
      await host.show(tester, size: const Size(390, 844), scroll: true);
      await tester.ensureVisible(find.text('Pair…'));
      await tester.tap(find.text('Pair…'));
      await tester.pumpAndSettle();
      await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/hosting_pair_own_phone.png'));
    });
  });
}

/// Opens each fold of the open dialog: the form folds the rarer members of each of its sections.
Future<void> _openFolded(WidgetTester tester) async {
  final folds = find.byType(ExpansionTile);
  for (var at = 0; at < folds.evaluate().length; at++) {
    await tester.ensureVisible(folds.at(at));
    await tester.tap(folds.at(at));
    await tester.pumpAndSettle();
  }
}
