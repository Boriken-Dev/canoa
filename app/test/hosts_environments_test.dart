// The Hosts section over a scripted host that lists environments: two groups (the Canoa hosts, where Canoa runs, and the environments,
// where agents work), an environment added as one `environments/set` call from the form its provider describes, one that waits for
// its operator shown with the host's words on how, a shell opened in one that offers it, one an agent runs in refused removal, and
// the same words in Spanish.
@Timeout(Duration(minutes: 3))
library;

import 'dart:io' show Directory;

import 'package:canoa/config/canoa_config.dart';
import 'package:canoa/config/connection.dart';
import 'package:canoa/desktop/control_client.dart' show ControlFailed;
import 'package:canoa/l10n/app_text.dart';
import 'package:canoa/shell/hosts/environments.dart';
import 'package:canoa/shell/hosts/host_status.dart';
import 'package:canoa/shell/hosts/hosts_controller.dart';
import 'package:canoa/shell/hosts/hosts_section.dart';
import 'package:canoa/shell/canoa_layout.dart';
import 'package:canoa/shell/window_notices.dart';
import 'package:canoa/theme/look.dart';
import 'package:flutter/services.dart' show SystemChannels;
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'fixtures/sample_render.dart' show sampleBrightness;
import 'fixtures/store_fixtures.dart' show PlatformTolerant;

final _desk = Connection(name: 'Desk', kind: ConnectionKind.canoa, address: 'https://desk.example:7800/', peer: 'sha256:${'a' * 64}', method: 'noise');

const _local = HostSummary(state: 'Running', peer: 'sha256:cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc', method: 'noise', agents: ['Claude'], capabilities: ['Session list']);

const _approve = 'Run `bohio peer approve ID` on the node, then check again.';
const _clientId = 'sha256:2222222222222222222222222222222222222222222222222222222222222222';
const _command = 'bohio peer approve $_clientId --allow exec,terminal';
const _approval = {'client': _clientId, 'allow': ['exec', 'terminal'], 'command': _command};

/// A host with this computer, a Bohío node that answers, one that waits for its operator, and the two kinds a library adds.
final class ScriptedEnvironments {
  ScriptedEnvironments({this.refuse, this.withApproval = true});

  String? refuse;

  /// Whether the waiting environment says what approves this host, as one whose provider does not would not.
  final bool withApproval;
  final calls = <(String, Map<String, Object?>)>[];
  final made = <String, (String, Map<String, Object?>)>{};

  static const _node = {
    'type': 'object',
    'required': ['endpoint'],
    'properties': {
      'endpoint': {'type': 'string', 'title': 'Endpoint'},
      'server': {'type': 'string', 'title': 'Node id'},
    },
  };

  Map<String, Object?> _row(String name, String kind, String state, {String? detail, List<String> offers = const [], List<String> agents = const [], Map<String, Object?>? settings, bool active = true, Map<String, Object?>? approval}) => {
    'name': name,
    'kind': kind,
    'title': kind == 'local' ? 'this computer' : 'Bohío node',
    'state': state,
    'detail': ?detail,
    'here': name == 'here',
    'local': name == 'here',
    'os': name == 'here' ? 'windows' : 'linux',
    'arch': name == 'here' ? 'aarch64' : 'x86_64',
    'offers': offers,
    'settings': ?settings,
    'agents': agents,
    'active': active,
    'approval': ?approval,
  };

  Future<Object?> call(String method, Map<String, Object?> params) async {
    calls.add((method, params));
    switch (method) {
      case 'environments/list':
        return {
          'environments': [
            _row('here', 'local', 'ready', offers: ['exec', 'terminal', 'fs.read', 'fs.write', 'fs.list']),
            _row('build-box', 'bohio', 'ready', offers: ['exec', 'terminal', 'fs.read', 'snapshot'], agents: ['worker'], settings: {'endpoint': 'tcp://10.0.0.5:7000'}),
            _row('lab', 'bohio', 'waiting', detail: _approve, settings: {'endpoint': 'tcp://10.0.0.6:7000'}, approval: withApproval ? _approval : null),
            for (final MapEntry(:key, :value) in made.entries) _row(key, value.$1, 'down', detail: 'not served yet', settings: value.$2, active: false),
          ],
        };
      case 'environments/offers':
        return {
          'offers': [
            {'kind': 'local', 'title': 'This computer', 'origin': 'built-in', 'schema': <String, Object?>{}, 'form': <String, Object?>{}},
            {'kind': 'bohio', 'title': 'Bohío node', 'origin': 'built-in', 'schema': _node, 'form': <String, Object?>{}},
          ],
        };
      case 'environments/set':
        if (refuse != null) throw ControlFailed(-32000, refuse!);
        made['${params['name']}'] = ('${params['kind']}', {...(params['settings']! as Map).cast<String, Object?>()});
        return {'name': params['name'], 'kind': params['kind'], 'restart': true};
      case 'environments/remove':
        if ('${params['name']}' == 'build-box') throw const ControlFailed(-32000, 'the agent worker runs in build-box');
        made.remove('${params['name']}');
        return {'removed': true, 'restart': true};
    }
    throw ControlFailed(-32601, 'no $method');
  }
}

Future<(HostsController, ScriptedEnvironments, List<EnvironmentRow>)> _show(
  WidgetTester tester, {
  ScriptedEnvironments? host,
  String? language,
  Size size = const Size(1100, 800),
}) async {
  await tester.binding.setSurfaceSize(size);
  addTearDown(() => tester.binding.setSurfaceSize(null));
  final scripted = host ?? ScriptedEnvironments();
  final shells = <EnvironmentRow>[];
  final controller = HostsController(
    layout: CanoaLayout(store: MemoryLayoutStore()),
    save: (changed) async {},
    sessions: () => const [],
    probe: (connection) async => HostStatus(HostState.online, peer: connection.peer, method: connection.method),
    local: () => _local,
    environments: HostEnvironments(scripted.call),
    openEnvironmentShell: shells.add,
  )..adopt(const CanoaConfig().withConnection(_desk));
  addTearDown(controller.dispose);
  await tester.pumpWidget(AppTextHost(
    language: language,
    child: MaterialApp(
      debugShowCheckedModeBanner: false,
      theme: themeFor(LookId.canoa, sampleBrightness),
      builder: (context, child) => WindowNotices(child: child!),
      home: Scaffold(
        body: Row(children: [
          SizedBox(width: 320, child: HostsIndex(controller: controller)),
          Expanded(child: HostsOverview(controller: controller)),
        ]),
      ),
    ),
  ));
  await tester.pumpAndSettle();
  return (controller, scripted, shells);
}

void main() {
  setUpAll(() => goldenFileComparator = PlatformTolerant(Uri.file('${Directory.current.path}/test/hosts_environments_test.dart')));

  testWidgets('the index has two groups: the hosts, then the environments with where each stands', (tester) async {
    await _show(tester);
    expect(find.byKey(const ValueKey('hosts-group-hosts')), findsOneWidget);
    expect(find.byKey(const ValueKey('hosts-group-environments')), findsOneWidget);
    expect(find.text('Environments'), findsOneWidget);
    // The hosts come first: Local and the saved connection, then this computer as the place agents work, then the others.
    final order = [for (final key in ['host-row local', 'host-row connection:Desk', 'host-row environment:here', 'host-row environment:build-box', 'host-row environment:lab']) tester.getTopLeft(find.byKey(ValueKey(key))).dy];
    expect(order, [...order]..sort());
    expect(find.byTooltip('Ready'), findsWidgets);
    expect(find.byTooltip('Waiting for approval'), findsOneWidget);
  });

  testWidgets('an environment that offers a shell shows what it offers and the agents that run in it, and opens a shell', (tester) async {
    final (controller, _, shells) = await _show(tester);
    await tester.tap(find.byKey(const ValueKey('host-row environment:build-box')));
    await tester.pumpAndSettle();
    expect(find.text('Run programs'), findsOneWidget);
    expect(find.text('Read files'), findsOneWidget);
    expect(find.text('snapshot'), findsOneWidget, reason: 'a capability of its own is named as it names itself');
    expect(find.text('worker'), findsOneWidget, reason: 'the agent entry that runs in it');
    expect(find.text('linux x86_64'), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('host-environment-shell')));
    expect(shells.map((row) => row.name), ['build-box']);
    expect(controller.selected?.id, 'environment:build-box');
  });

  testWidgets('one that waits for its operator shows the id, the command with a copy button and who runs it, and offers no shell', (tester) async {
    String? copied;
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == 'Clipboard.setData') copied = (call.arguments as Map)['text'] as String?;
      return null;
    });
    addTearDown(() => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, null));
    await _show(tester);
    await tester.tap(find.byKey(const ValueKey('host-row environment:lab')));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('host-approve')), findsOneWidget);
    expect(find.text(_clientId), findsOneWidget);
    expect(find.text(_command), findsOneWidget);
    expect(find.textContaining('Whoever runs that machine runs the command below there'), findsOneWidget);
    expect(find.text('It asks the environment to allow: exec, terminal'), findsOneWidget);
    expect(find.text(_approve), findsNothing, reason: 'the id and command replace the host\'s line');
    expect(find.byKey(const ValueKey('host-environment-shell')), findsNothing);
    expect(find.text('Nothing yet: it does not answer or offers nothing.'), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('host-approve-copy')));
    await tester.pump();
    expect(copied, _command);
  });

  testWidgets('one that waits and gives no approval shows the host\'s own words as before', (tester) async {
    await _show(tester, host: ScriptedEnvironments(withApproval: false));
    await tester.tap(find.byKey(const ValueKey('host-row environment:lab')));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('host-approve')), findsOneWidget);
    expect(find.text(_approve), findsOneWidget);
    expect(find.byKey(const ValueKey('host-approve-copy')), findsNothing);
  });

  testWidgets('an environment is made from its kind\'s form as one environments/set call and shown as not served yet', (tester) async {
    final (_, host, _) = await _show(tester);
    await tester.tap(find.byKey(const ValueKey('hosts-add-environment')));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('environment-dialog')), findsOneWidget);
    await tester.enterText(find.byKey(const Key('environment-name')), 'edge');
    // The kind is the node: this computer is every host's own and is not offered again.
    expect(find.byKey(const Key('environment-form-field-endpoint')), findsOneWidget);
    await tester.enterText(find.byKey(const Key('environment-form-field-endpoint')), 'tcp://10.0.0.9:7000');
    await tester.tap(find.byKey(const Key('environment-save')));
    await tester.pumpAndSettle();
    final set = host.calls.where((call) => call.$1 == 'environments/set').single.$2;
    expect(set, {'name': 'edge', 'kind': 'bohio', 'settings': {'endpoint': 'tcp://10.0.0.9:7000'}});
    await tester.tap(find.byKey(const ValueKey('host-row environment:edge')));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('host-pending')), findsOneWidget);
  });

  testWidgets('a settings problem the host finds is shown in its own words and nothing is added', (tester) async {
    final (_, host, _) = await _show(tester, host: ScriptedEnvironments(refuse: 'endpoint: not an address'));
    await tester.tap(find.byKey(const ValueKey('hosts-add-environment')));
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const Key('environment-name')), 'edge');
    await tester.enterText(find.byKey(const Key('environment-form-field-endpoint')), 'nowhere');
    await tester.tap(find.byKey(const Key('environment-save')));
    await tester.pumpAndSettle();
    expect(find.text('endpoint: not an address'), findsOneWidget);
    expect(host.made, isEmpty);
  });

  testWidgets('removing one an agent runs in is refused in the host\'s words, and one nobody uses goes after asking', (tester) async {
    final (_, host, _) = await _show(tester);
    await tester.tap(find.byKey(const ValueKey('host-row environment:build-box')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('host-remove')));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('remove-agents')), findsOneWidget, reason: 'the dialog names the agents that run in it');
    await tester.tap(find.byKey(const ValueKey('remove-confirm')));
    await tester.pumpAndSettle();
    expect(find.text('the agent worker runs in build-box'), findsOneWidget);
    expect(host.calls.where((call) => call.$1 == 'environments/remove').map((call) => call.$2), [
      {'name': 'build-box'},
    ]);
  });

  testWidgets('the same section reads in Spanish', (tester) async {
    await _show(tester, language: 'es');
    expect(find.text('Entornos'), findsOneWidget);
    expect(find.byTooltip('Esperando aprobación'), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('host-row environment:lab')));
    await tester.pumpAndSettle();
    expect(find.textContaining('Todavía no ha aprobado este host'), findsOneWidget);
    expect(find.text('Comando que se ejecuta en esa máquina'), findsOneWidget);
    expect(find.byTooltip('Copiar el comando'), findsOneWidget);
    expect(find.text('Comprobar de nuevo'), findsOneWidget);
  });

  testWidgets('a host that lists none shows no groups: the index is as it was', (tester) async {
    await tester.binding.setSurfaceSize(const Size(1100, 800));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final controller = HostsController(layout: CanoaLayout(store: MemoryLayoutStore()), save: (_) async {}, sessions: () => const [], local: () => _local)..adopt(const CanoaConfig());
    addTearDown(controller.dispose);
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: SizedBox(width: 320, child: HostsIndex(controller: controller)))));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('hosts-group-environments')), findsNothing);
    expect(find.byKey(const ValueKey('hosts-add-environment')), findsNothing);
  });

  group('goldens', () {
    testWidgets('an environment that waits, at desktop width', (tester) async {
      await _show(tester);
      await tester.tap(find.byKey(const ValueKey('host-row environment:lab')));
      await tester.pumpAndSettle();
      await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/hosts_environment_waiting_desktop.png'));
    });

    testWidgets('an environment that answers, at desktop width', (tester) async {
      await _show(tester);
      await tester.tap(find.byKey(const ValueKey('host-row environment:build-box')));
      await tester.pumpAndSettle();
      await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/hosts_environment_ready_desktop.png'));
    });
  });
}
