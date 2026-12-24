// Settings' Portal page over a scripted host: the people's hosts the portal runs, ended or removed after asking, and the settings that
// name its controller drawn from the form the controller describes and written back whole. A key that does not hold the portal has
// no page. Goldens are drawn in the test font; with CANOA_SAMPLES_DIR set the same scenes are written with real fonts for
// `ui/samples/canoa/`.
@Timeout(Duration(minutes: 3))
library;

import 'dart:io';

import 'package:canoa/desktop/control_client.dart' show ControlFailed;
import 'package:canoa/settings/portal_instances.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fixtures/settings_fixture.dart';
import 'fixtures/store_fixtures.dart';
import 'fixtures/guatiao_fixture.dart';

const _refusal = "this key has no portal grant: add it to this key's grants under [host.control] in canoa.cfg, or mark the key as your own device (Settings, Hosting, Paired keys, or `canoa own`)";

const _image = 'registry.example/canoa@sha256:0123';

const _instancesSchema = {
  'type': 'object',
  'required': ['controller'],
  'properties': {
    'controller': {'type': 'string', 'title': 'controller'},
    'library': {'type': ['string', 'null']},
    'storage': {'type': ['string', 'null'], 'enum': ['persistent', 'instance']},
    'storage_bytes': {'type': ['integer', 'null']},
    'map': {'type': ['string', 'null'], 'enum': ['required', 'when_possible', 'never']},
    'rights': {'type': ['string', 'null'], 'enum': ['root-alias', 'sudo']},
    'cpu_millis': {'type': ['integer', 'null']},
    'memory_bytes': {'type': ['integer', 'null']},
    'pids': {'type': ['integer', 'null']},
  },
};

const _portalSchema = {
  'type': 'object',
  'properties': {
    'idle_seconds': {'type': ['integer', 'null']},
    'start_seconds': {'type': ['integer', 'null']},
    'max_hosts': {'type': ['integer', 'null']},
    'max_relays_per_user': {'type': ['integer', 'null']},
  },
};

const _dockerSchema = {
  'type': 'object',
  'required': ['image'],
  'properties': {
    'image': {'type': 'string', 'title': 'Image'},
    'pull': {'type': ['string', 'null'], 'title': 'Pull', 'enum': ['never', 'missing', 'always']},
    'network': {'type': ['string', 'null'], 'title': 'Network'},
  },
};

const _systemSchema = {
  'type': 'object',
  'properties': {
    'socket_dir': {'type': ['string', 'null'], 'title': 'Socket folder'},
    'unit': {'type': ['string', 'null'], 'title': 'Unit'},
  },
};

/// A host that answers the five `portal/*` methods over the instances it keeps.
final class ScriptedPortal {
  ScriptedPortal({this.deny = false, this.configured = true, this.refuseSave, bool busy = true})
    : instances = [
        {
          'person': 'uid:1007',
          'name': 'ana',
          'slot': 7,
          'state': 'running',
          'storage': true,
          'storage_bytes': 734003200,
          'busy': busy,
          'idle_seconds': busy ? 0 : 1260,
          'holds': busy
              ? [
                  {'kind': 'turn', 'count': 1, 'detail': 'Claude'},
                  {'kind': 'terminal', 'count': 2},
                ]
              : <Object?>[],
          'since': 1767000000,
        },
        {'person': 'uid:1008', 'name': 'bob', 'slot': 8, 'state': 'absent', 'storage': true, 'holds': <Object?>[]},
        {'person': 'uid:1009', 'name': 'eva', 'slot': 9, 'state': 'exited', 'exit_code': 1, 'storage': false, 'holds': <Object?>[]},
      ];

  final bool deny, configured;

  /// What a write is refused with, when it is.
  final String? refuseSave;
  final List<Map<String, Object?>> instances;
  final calls = <(String, Map<String, Object?>)>[];
  Map<String, Object?> instancesValues = {'controller': 'docker', 'storage': 'persistent', 'cpu_millis': 2000};
  Map<String, Object?> portalValues = {'idle_seconds': 3600};
  Map<String, Object?> settings = {'image': _image, 'network': 'canoa'};

  List<(String, Map<String, Object?>)> callsTo(String method) => [for (final call in calls) if (call.$1 == method) call];

  Future<Object?> call(String method, Map<String, Object?> params) async {
    calls.add((method, params));
    if (deny) throw ControlFailed(-32001, _refusal);
    switch (method) {
      case 'portal/instances':
        return {
          'configured': configured,
          'controller': {
            'id': 'docker',
            'title': 'Docker',
            'detail': 'Runs each host in a container of a Docker or Podman engine.',
            'storage': ['persistent', 'instance'],
            'links': ['tcp'],
          },
          'limits': {'cpu_millis': 2000, 'memory_bytes': 2147483648, 'pids': 512},
          'instances': configured ? instances : <Object?>[],
        };
      case 'portal/stop':
        final person = instances.firstWhere((each) => each['name'] == params['name']);
        person['state'] = 'absent';
        person.remove('busy');
        person['holds'] = <Object?>[];
        return {'stopped': params['name']};
      case 'portal/remove':
        instances.removeWhere((each) => each['name'] == params['name']);
        return {'removed': params['name'], 'storage': true};
      case 'portal/settings':
        return {
          'configured': configured,
          'file': '/etc/canoa/canoa.cfg',
          'portal': {'schema': _portalSchema, 'values': portalValues},
          'instances': {'schema': _instancesSchema, 'values': instancesValues},
          'controllers': [
            {'id': 'docker', 'schema': _dockerSchema},
            {'id': 'system', 'schema': _systemSchema},
          ],
          'settings': settings,
        };
      case 'portal/settings_set':
        if (refuseSave != null) throw ControlFailed(-32602, refuseSave!);
        portalValues = (params['portal']! as Map).cast<String, Object?>();
        instancesValues = (params['instances']! as Map).cast<String, Object?>();
        settings = (params['settings']! as Map).cast<String, Object?>();
        return {'saved': true, 'file': '/etc/canoa/canoa.cfg', 'restart': true};
    }
    throw ControlFailed(-32601, 'no method $method');
  }
}

void main() {
  setUpAll(() => goldenFileComparator = PlatformTolerant(Uri.file('${Directory.current.path}/test/portal_instances_test.dart')));

  group('the controller', () {
    test('reads the people, the controller and the forms', () async {
      final host = ScriptedPortal();
      final portal = PortalInstances(host.call);
      await portal.load();
      expect(portal.configured, isTrue);
      expect(portal.instances.map((each) => (each.name, each.state)), [('ana', 'running'), ('bob', 'absent'), ('eva', 'exited')]);
      expect(portal.instances.first.holds.map((hold) => (hold.kind, hold.count)), [('turn', 1), ('terminal', 2)]);
      expect(portal.instances.first.up && !portal.instances[1].up, isTrue);
      expect(portal.controllerId, 'docker');
      expect(portal.kinds.map((kind) => kind.id), ['docker', 'system']);
      expect(portal.kind('docker')!.schema['required'], ['image']);
      expect(portal.controllerSettings, {'image': _image, 'network': 'canoa'});
      portal.dispose();
    });

    test('a key that does not hold the portal says so and lists nothing', () async {
      final portal = PortalInstances(ScriptedPortal(deny: true).call);
      await portal.load();
      expect(portal.loaded, isFalse);
      expect(portal.instances, isEmpty);
      expect(portal.problem, _refusal, reason: 'the host words, never a guess at who may');
      portal.dispose();
    });

    test('stop and remove come back with the host words when it refuses', () async {
      final portal = PortalInstances((method, params) async {
        if (method == 'portal/stop') throw const ControlFailed(-32003, 'nobody has no instance');
        return ScriptedPortal().call(method, params);
      });
      expect(await portal.stop('nobody'), 'nobody has no instance');
      portal.dispose();
    });
  });

  group('the page', () {
    Future<(ScriptedPortal, PortalInstances)> open(WidgetTester tester, {ScriptedPortal? host, Size size = const Size(1100, 3400), String? language}) async {
      final scripted = host ?? ScriptedPortal();
      final portal = PortalInstances(scripted.call);
      await openSettings(tester, section: 'portal', size: size, portalAdmin: portal, language: language);
      await tester.pumpAndSettle();
      return (scripted, portal);
    }

    testForm('lists each person with their state, what holds the host and their files', (tester) async {
      await open(tester);
      expect(find.byKey(const Key('portal-instance-ana')), findsOneWidget);
      expect(find.textContaining('Running · Busy: turns ×1, terminals ×2 · Files kept: 700 MiB'), findsOneWidget);
      expect(find.textContaining('Not running · Files kept · Slot 8'), findsOneWidget);
      expect(find.textContaining('Ended · status 1 · No files kept'), findsOneWidget);
      expect(tester.widget<OutlinedButton>(find.byKey(const Key('portal-stop-ana'))).onPressed, isNotNull);
      expect(tester.widget<OutlinedButton>(find.byKey(const Key('portal-stop-bob'))).onPressed, isNull, reason: 'there is no host to end');
      expect(find.text('Docker'), findsNothing);
      expect(find.textContaining('Runs each host in a container'), findsOneWidget);
      expect(find.textContaining('2 processors, 2.0 GiB of memory, 512 processes'), findsOneWidget);
    });

    testForm('an idle host says for how long', (tester) async {
      await open(tester, host: ScriptedPortal(busy: false));
      expect(find.textContaining('Running · Idle for 21 min'), findsOneWidget);
    });

    testForm('stop asks first, says a busy host is busy, and ends nothing on cancel', (tester) async {
      final (host, _) = await open(tester);
      await tester.tap(find.byKey(const Key('portal-stop-ana')));
      await tester.pumpAndSettle();
      expect(find.textContaining("Stop ana's host?"), findsOneWidget);
      expect(find.textContaining('Their host says it is busy'), findsOneWidget);
      await tester.tap(find.byKey(const Key('portal-stop-cancel')));
      await tester.pumpAndSettle();
      expect(host.callsTo('portal/stop'), isEmpty);
      await tester.tap(find.byKey(const Key('portal-stop-ana')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('portal-stop-confirm')));
      await tester.pumpAndSettle();
      expect(host.callsTo('portal/stop').single.$2, {'name': 'ana'});
      expect(find.textContaining('Not running · Files kept: 700 MiB · Slot 7'), findsOneWidget, reason: 'the list is read again');
    });

    testForm('remove says their files go, and deletes them only once confirmed', (tester) async {
      final (host, _) = await open(tester);
      await tester.tap(find.byKey(const Key('portal-remove-bob')));
      await tester.pumpAndSettle();
      expect(find.textContaining("Remove bob's host and files?"), findsOneWidget);
      expect(find.textContaining('their files cannot be got back'), findsOneWidget);
      await tester.tap(find.byKey(const Key('portal-remove-cancel')));
      await tester.pumpAndSettle();
      expect(host.callsTo('portal/remove'), isEmpty);
      await tester.tap(find.byKey(const Key('portal-remove-bob')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('portal-remove-confirm')));
      await tester.pumpAndSettle();
      expect(host.callsTo('portal/remove').single.$2, {'name': 'bob'});
      expect(find.byKey(const Key('portal-instance-bob')), findsNothing);
    });

    testForm('a refusal of stop is shown in the host words', (tester) async {
      final host = ScriptedPortal();
      final portal = PortalInstances((method, params) async {
        if (method == 'portal/stop') throw const ControlFailed(-32002, 'the engine cannot be reached');
        return host.call(method, params);
      });
      await openSettings(tester, section: 'portal', size: const Size(1100, 3400), portalAdmin: portal);
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('portal-stop-ana')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('portal-stop-confirm')));
      await tester.pumpAndSettle();
      expect(find.text('the engine cannot be reached'), findsOneWidget);
    });

    testForm('the settings are drawn from the controller the file names and written back whole', (tester) async {
      final (host, portal) = await open(tester);
      expect(find.byKey(const Key('form-field-image')), findsOneWidget);
      expect(find.byKey(const Key('form-field-socket_dir')), findsNothing, reason: 'the system controller has other settings');
      expect(find.byKey(const Key('form-field-idle_seconds')), findsOneWidget);
      expect(tester.widget<TextField>(find.byKey(const Key('form-field-idle_seconds'))).controller!.text, '3600');
      await tester.enterText(find.byKey(const Key('form-field-idle_seconds')), '900');
      await tester.pump();
      await tester.ensureVisible(find.byKey(const Key('portal-save')));
      await tester.tap(find.byKey(const Key('portal-save')));
      await tester.pumpAndSettle();
      final sent = host.callsTo('portal/settings_set').single.$2;
      expect((sent['portal']! as Map)['idle_seconds'], 900);
      expect((sent['instances']! as Map)['controller'], 'docker');
      expect((sent['instances']! as Map)['storage'], 'persistent');
      expect((sent['settings']! as Map)['image'], _image);
      expect(find.byKey(const Key('portal-restart-note')), findsOneWidget);
      expect(portal.restartPending, isTrue);
      expect(find.byKey(const Key('portal-note')), findsOneWidget);
    });

    testForm('another controller shows its own form and takes the old one\'s settings away', (tester) async {
      final (host, _) = await open(tester);
      await tester.tap(find.byKey(const Key('portal-controller-pick')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('system').last);
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('form-field-image')), findsNothing);
      expect(find.byKey(const Key('form-field-socket_dir')), findsOneWidget);
      await tester.ensureVisible(find.byKey(const Key('portal-save')));
      await tester.tap(find.byKey(const Key('portal-save')));
      await tester.pumpAndSettle();
      final sent = host.callsTo('portal/settings_set').single.$2;
      expect((sent['instances']! as Map)['controller'], 'system');
      expect(sent['settings'], isEmpty);
    });

    testForm('a form the host refuses is not said saved, and its words are shown', (tester) async {
      await open(tester, host: ScriptedPortal(refuseSave: 'not taken: instances.settings: pull: not one of never, missing, always'));
      await tester.ensureVisible(find.byKey(const Key('portal-save')));
      await tester.tap(find.byKey(const Key('portal-save')));
      await tester.pumpAndSettle();
      expect(find.textContaining('not taken: instances.settings: pull'), findsOneWidget);
      expect(find.byKey(const Key('portal-restart-note')), findsNothing);
    });

    testForm('a required setting left empty is asked for before the host is', (tester) async {
      final (host, _) = await open(tester, host: ScriptedPortal()..settings = {});
      await tester.ensureVisible(find.byKey(const Key('portal-save')));
      await tester.tap(find.byKey(const Key('portal-save')));
      await tester.pumpAndSettle();
      expect(host.callsTo('portal/settings_set'), isEmpty);
      expect(tester.widget<Text>(find.byKey(const Key('form-problem-image'))).data, 'This is needed.', reason: 'said at the setting');
      expect(find.byKey(const Key('portal-note')), findsOneWidget, reason: 'and above the save button');
    });

    testForm('a host with no portal says so and still offers the settings', (tester) async {
      await open(tester, host: ScriptedPortal(configured: false));
      expect(find.text('No portal is set up here'), findsOneWidget);
      expect(find.textContaining('Saving the settings below makes one in /etc/canoa/canoa.cfg.'), findsOneWidget);
      expect(find.byKey(const Key('portal-save')), findsOneWidget);
    });

    testForm('a key that does not hold the portal has no Portal page', (tester) async {
      await openSettings(tester, size: const Size(1100, 1800));
      expect(find.byKey(const Key('settings-nav-portal')), findsNothing);
      expect(find.byKey(const Key('settings-nav-advanced')), findsNothing, reason: 'only with its own host to write the tables');
      final portal = PortalInstances(ScriptedPortal().call);
      await openSettings(tester, size: const Size(1100, 1800), portalAdmin: portal);
      expect(find.byKey(const Key('settings-nav-portal')), findsOneWidget);
      expect(find.text('Advanced'), findsWidgets, reason: 'the group the page is in');
    });

    testForm('speaks Spanish', (tester) async {
      await open(tester, language: 'es');
      expect(find.textContaining('En ejecución · Ocupado: turnos ×1, terminales ×2'), findsOneWidget);
      expect(find.text('Detener'), findsWidgets);
      await tester.tap(find.byKey(const Key('portal-remove-bob')));
      await tester.pumpAndSettle();
      expect(find.textContaining('¿Quitar el anfitrión y los archivos de bob?'), findsOneWidget);
    });
  });

  for (final (label, size) in [('desktop', const Size(1280, 2100)), ('phone', const Size(390, 3700))]) {
    testForm('golden at $label width', (tester) async {
      final portal = PortalInstances(ScriptedPortal().call);
      await openSettings(tester, section: 'portal', size: size, portalAdmin: portal);
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
      await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/portal_instances_$label.png'));
    });
  }

  testForm('golden in Spanish at desktop width', (tester) async {
    final portal = PortalInstances(ScriptedPortal().call);
    await openSettings(tester, section: 'portal', size: const Size(1280, 2100), portalAdmin: portal, language: 'es');
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/portal_instances_es_desktop.png'));
  });
}
