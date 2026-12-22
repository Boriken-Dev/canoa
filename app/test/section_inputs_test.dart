// A collection's kind that takes a file of the person's own device and something confidential: both are drawn in place in the row's
// form, handed to the host apart from the row's values (never in the write of them), kept after the host refuses one, and cleared once
// it takes them.
import 'dart:typed_data';

import 'package:canoa/desktop/control_client.dart' show ControlFailed;
import 'package:canoa/settings/host_sections.dart';
import 'package:canoa/settings/local_file.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'fixtures/sections_fixture.dart';
import 'fixtures/settings_fixture.dart';

const _canary = 'Passphrase-canary-4d2e';

/// A section whose kind of row, an identity, takes a file and a passphrase beside its form.
Map<String, Object?> _vaultSection() => {
  'id': 'vault',
  'title': 'Vault',
  'help': 'Identities for the tunnel.',
  'icon': 'lock',
  'group': 'Agents',
  'under': null,
  'keywords': 'identity tunnel',
  'origin': 'bundled',
  'stored': 'provider',
  'schema': null,
  'form': null,
  'collection': {
    'list': 'vault/list',
    'add': 'vault/add',
    'edit': 'vault/edit',
    'remove': 'vault/remove',
    'input': 'vault/input',
    'items': 'items',
    'kinds': 'kinds',
    'kind_member': 'kind',
    'add_label': 'Add identity',
    'empty': 'No identity',
  },
};

/// What the host answers for the vault: the rows, and what it was asked, in order.
final class _Vault {
  final calls = <(String, Map<String, Object?>)>[];
  final rows = <Map<String, Object?>>[];

  /// When set, the host refuses a passphrase in these words.
  String? refusePassphrase;

  Future<Object?> call(String method, Map<String, Object?> params) async {
    calls.add((method, params));
    switch (method) {
      case 'settings/sections':
        return {'sections': [...builtInSectionsJson(), _vaultSection()]};
      case 'vault/list':
        return {
          'items': rows,
          'kinds': [
            {
              'id': 'identity',
              'title': 'Identity',
              'schema': {
                'type': 'object',
                'properties': {
                  'host': {'type': 'string', 'title': 'Host'},
                },
              },
              'form': {},
              'inputs': [
                {'id': 'identity_file', 'title': 'Identity file', 'control': 'file', 'required': true},
                {'id': 'passphrase', 'title': 'Passphrase', 'control': 'secret', 'detail': 'Opens the identity file.'},
              ],
            },
          ],
        };
      case 'vault/add':
        rows.add({'name': params['name'], 'kind': 'identity', 'state': 'waiting for its passphrase'});
        return {};
      case 'vault/edit':
        return {};
      case 'settings/section_input':
        if (params['input'] == 'passphrase' && refusePassphrase != null) throw ControlFailed(-32002, refusePassphrase!);
        return {};
    }
    throw ControlFailed(-32601, 'no method $method');
  }

  List<Map<String, Object?>> called(String method) => [for (final (name, params) in calls) if (name == method) params];

  HostSections sections() => HostSections(call, slow: call)..adopt({'sections': [...builtInSectionsJson(), _vaultSection()]});
}

void main() {
  late Future<PickedFile?> Function(BuildContext context) before;
  setUp(() {
    before = localFilePicker;
    localFilePicker = (_) async => (name: 'office.pem', bytes: Uint8List.fromList([1, 2, 3]));
  });
  tearDown(() => localFilePicker = before);

  Future<void> open(WidgetTester tester, _Vault host) async {
    await openSettings(tester, section: 'vault', hostSections: host.sections());
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('section-vault-add')));
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const Key('section-vault-name')), 'office');
    await tester.enterText(find.byKey(const Key('section-vault-field-host')), 'tunnel.example.test');
  }

  testWidgets('the kind\'s inputs are drawn in the row\'s form: the file picks, the passphrase hides what is typed', (tester) async {
    await open(tester, _Vault());
    expect(find.byKey(const Key('section-vault-input-identity_file-pick')), findsOneWidget);
    expect(find.text('No file chosen'), findsOneWidget);
    await tester.tap(find.byKey(const Key('section-vault-input-identity_file-pick')));
    await tester.pumpAndSettle();
    expect(find.text('office.pem'), findsOneWidget);
    expect(tester.widget<TextField>(find.byKey(const Key('section-vault-input-passphrase'))).obscureText, isTrue);
    expect(find.text('Opens the identity file.'), findsOneWidget);
  });

  testWidgets('the row is written without the inputs, and each input goes to the host apart, named by its row and kind', (tester) async {
    final host = _Vault();
    await open(tester, host);
    await tester.tap(find.byKey(const Key('section-vault-input-identity_file-pick')));
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const Key('section-vault-input-passphrase')), _canary);
    await tester.tap(find.byKey(const Key('section-vault-add-submit')));
    await tester.pumpAndSettle();

    final written = host.called('vault/add').single;
    expect(written, {'name': 'office', 'kind': 'identity', 'host': 'tunnel.example.test'});
    expect('$written', isNot(contains(_canary)));
    expect('$written', isNot(contains('AQID')), reason: 'no file in the write of the settings');
    final given = host.called('settings/section_input');
    expect(given, [
      {'id': 'vault', 'name': 'office', 'kind': 'identity', 'input': 'identity_file', 'value': 'AQID'},
      {'id': 'vault', 'name': 'office', 'kind': 'identity', 'input': 'passphrase', 'value': _canary},
    ]);
    // The row is written before its inputs, which need it.
    final order = [for (final (name, _) in host.calls) name];
    expect(order.indexOf('vault/add'), lessThan(order.indexOf('settings/section_input')));
    expect(find.byKey(const Key('section-vault-add-dialog')), findsNothing, reason: 'the dialog closed');
    expect(find.byKey(const Key('section-vault-row office')), findsOneWidget);
  });

  testWidgets('what the host refuses is shown in its words and kept: the file, the passphrase and the row stay for another try', (tester) async {
    final host = _Vault()..refusePassphrase = 'the passphrase does not open the identity';
    await open(tester, host);
    await tester.tap(find.byKey(const Key('section-vault-input-identity_file-pick')));
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const Key('section-vault-input-passphrase')), _canary);
    await tester.tap(find.byKey(const Key('section-vault-add-submit')));
    await tester.pumpAndSettle();

    expect(find.text('the passphrase does not open the identity'), findsOneWidget);
    expect(find.byKey(const Key('section-vault-add-dialog')), findsOneWidget, reason: 'the dialog stays');
    expect(tester.widget<TextField>(find.byKey(const Key('section-vault-input-passphrase'))).controller!.text, _canary);
    expect(tester.widget<TextField>(find.byKey(const Key('section-vault-name'))).readOnly, isTrue, reason: 'the row exists now');
    expect(host.called('vault/add'), hasLength(1));

    // Another try: the row is not added again and the file the host took is not sent again.
    host.refusePassphrase = null;
    await tester.tap(find.byKey(const Key('section-vault-add-submit')));
    await tester.pumpAndSettle();
    expect(host.called('vault/add'), hasLength(1));
    final given = host.called('settings/section_input');
    expect([for (final each in given) each['input']], ['identity_file', 'passphrase', 'passphrase']);
    expect(find.byKey(const Key('section-vault-add-dialog')), findsNothing);
  });

  testWidgets('what a kind needs besides its form is asked for before the host is', (tester) async {
    final host = _Vault();
    await open(tester, host);
    await tester.tap(find.byKey(const Key('section-vault-add-submit')));
    await tester.pumpAndSettle();
    expect(find.text('Identity file is needed'), findsOneWidget);
    expect(host.called('vault/add'), isEmpty);
    expect(host.called('settings/section_input'), isEmpty);
  });
}
