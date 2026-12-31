import 'dart:convert';
import 'dart:io';

import 'package:caney/appearance.dart' show AppWordsScope;
import 'package:canoa/config/canoa_config.dart';
import 'package:canoa/forms/draft_form.dart';
import 'package:canoa/l10n/app_text.dart';
import 'package:canoa/profile/profile_editor.dart';
import 'package:canoa/profile/profile_items.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';
import 'fixtures/guatiao_fixture.dart';
import 'fixtures/sample_render.dart' show loadSampleFonts;

/// The network item as the host lists it (`profile_items/list`), written by canoa-host's own test from what the build answers.
Object? _networkAnswer() => jsonDecode(File('test/fixtures/profile_items_network.json').readAsStringSync());

/// What a stand-in host answers to `network/client_certificates`: one certificate that is good for years, one that has expired.
Map<String, Object?> _certificatesAnswer() => {
  'certificates': [
    {
      'thumbprint': 'a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90',
      'subject': 'CN=ana, O=Example',
      'issuer': 'CN=Boriken Dev Staff CA',
      'not_after': 1893456000, // 2030-01-01
      'source': 'Windows certificate store',
    },
    {
      'thumbprint': '0f9e8d7c6b5a49382716a5b4c3d2e1f00f9e8d7c6b5a49382716a5b4c3d2e1f0',
      'subject': 'CN=Build service',
      'issuer': 'CN=Boriken Dev Staff CA',
      'not_after': 1577836800, // 2020-01-01
      'source': 'PKCS#11 token',
    },
  ],
};

const _good = 'a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90';
const _old = '0f9e8d7c6b5a49382716a5b4c3d2e1f00f9e8d7c6b5a49382716a5b4c3d2e1f0';

const hostsPath = 'client_certificate_hosts';

/// The control of [member] in the row at [row] of the list of hosts.
String _cell(int row, String member) => 'form-field-$hostsPath[$row].$member';

Preset _held(List<Map<String, Object?>> hosts) => Preset(items: {'network': {'client_certificate_hosts': hosts}});

Future<List<(String, Preset)>> _pump(
  WidgetTester tester,
  Preset preset, {
  Object? certificates,
  Size size = const Size(900, 2600),
}) async {
  await tester.binding.setSurfaceSize(size);
  addTearDown(() => tester.binding.setSurfaceSize(null));
  final catalog = ProfileItemCatalog()..adopt(_networkAnswer());
  final listed = ClientCertificateChoices()..adopt(certificates ?? _certificatesAnswer(), now: DateTime.utc(2026, 11, 19));
  final saved = <(String, Preset)>[];
  await tester.pumpWidget(
    MaterialApp(
      home: Scaffold(
        body: SingleChildScrollView(
          child: ProfileEditor(
            original: 'Work',
            preset: preset,
            taken: const {'default', 'Work'},
            sources: const ['Claude'],
            loadouts: const [],
            catalog: catalog,
            certificates: listed,
            onSave: (name, made) async {
              saved.add((name, made));
              return null;
            },
            onCancel: () {},
          ),
        ),
      ),
    ),
  );
  await tester.pump();
  return saved;
}

Future<void> _save(WidgetTester tester) async {
  await tester.ensureVisible(find.byKey(const Key('profile-edit-save')));
  await tester.tap(find.byKey(const Key('profile-edit-save')));
  await tester.pump();
}

Future<void> _choose(WidgetTester tester, String control, String label) async {
  await tester.ensureVisible(find.byKey(Key(control)));
  await tester.tap(find.byKey(Key(control)));
  await tester.pumpAndSettle();
  await tester.tap(find.text(label).last);
  await tester.pumpAndSettle();
}

List<Object?> _hosts(Preset preset) => preset.items['network']!['client_certificate_hosts']! as List<Object?>;

void main() {
  test('the host\'s own answer names each route by a pick from the host\'s routes, and the catalog knows to fetch the list', () {
    final catalog = ProfileItemCatalog()..adopt(_networkAnswer());
    expect(catalog.byId('network')!.asksForNetworkRoute, isTrue);
    expect(catalog.asksForNetworkRoute, isTrue);
    expect(ProfileItemCatalog().asksForNetworkRoute, isFalse);
  });

  testForm('a route of the profile is picked from the host\'s routes and kept as its name, with the destinations it is for', (tester) async {
    await tester.binding.setSurfaceSize(const Size(900, 2600));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final catalog = ProfileItemCatalog()..adopt(_networkAnswer());
    final routes = NetworkRouteChoices()
      ..adopt({
        'routes': [
          {'name': 'system', 'title': 'System', 'default': true},
          {'name': 'corp', 'title': 'Manual proxy'},
        ],
      });
    final saved = <(String, Preset)>[];
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SingleChildScrollView(
            child: ProfileEditor(
              original: 'Work',
              preset: Preset(items: {
                'network': {
                  'routes': [
                    {'route': 'corp', 'hosts': ['*.internal.example']},
                  ],
                },
              }),
              taken: const {'default', 'Work'},
              sources: const ['Claude'],
              loadouts: const [],
              catalog: catalog,
              certificates: ClientCertificateChoices(),
              routes: routes,
              onSave: (name, made) async {
                saved.add((name, made));
                return null;
              },
              onCancel: () {},
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await _choose(tester, 'form-field-routes[0].route', 'system');
    await _save(tester);
    expect(saved.single.$2.items['network']!['routes'], [
      {'route': 'system', 'hosts': ['*.internal.example']},
    ]);
  });

  test('the host\'s own answer asks for rows whose certificate is a pick, and the catalog knows to fetch the list', () {
    final catalog = ProfileItemCatalog()..adopt(_networkAnswer());
    final proxy = catalog.byId('network')!;
    expect(proxy.asksForClientCertificate, isTrue);
    expect(catalog.asksForClientCertificate, isTrue);
    expect(ProfileItemCatalog().asksForClientCertificate, isFalse);
    expect(formHasWidget(proxy.form, 'client_certificate'), isTrue);
    expect(formHasWidget(proxy.form, 'something_else'), isFalse);
  });

  test('the choices are the keystores\' own, then each certificate by thumbprint; a refusal leaves only the first', () {
    final listed = ClientCertificateChoices();
    expect([for (final each in listed.choices) each.value], ['system'], reason: 'nothing asked yet');
    listed.adopt(_certificatesAnswer(), now: DateTime.utc(2026, 11, 19));
    expect([for (final each in listed.choices) each.value], ['system', _good, _old]);
    expect(listed.choices.first.label, 'System (default)');
    final good = listed.choices[1];
    expect(good.label, 'CN=ana, O=Example');
    expect(good.detail, contains('CN=Boriken Dev Staff CA'));
    expect(good.detail, contains('expires 2030-01-01'));
    expect(good.detail, contains('Windows certificate store'));
    expect(good.detail, contains(_good.substring(0, 16)));
    expect(listed.choices[2].detail, contains('expired 2020-01-01'));
    listed.failed();
    expect([for (final each in listed.choices) each.value], ['system']);
  });

  testForm('rows are kept in their order, a row nobody filled is dropped and a row without its required member is a problem', (tester) async {
    final proxy = (ProfileItemCatalog()..adopt(_networkAnswer())).byId('network')!;
    Future<FormDraft> draw(List<Object?> rows) async {
      final controller = FormDraft();
      await tester.pumpWidget(
        MaterialApp(
          home: AppWordsScope(
            words: AppText(language: 'en'),
            child: Scaffold(
              body: SingleChildScrollView(
                child: DraftForm(key: UniqueKey(), draft: controller, schema: proxy.schema, form: proxy.form, values: {'client_certificate_hosts': rows}),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      return controller;
    }

    final controller = await draw([
      {'pattern': 'a[.]example', 'identity': _good},
      {'identity': 'system'},
      {'pattern': '.*', 'identity': 'system'},
    ]);
    expect(controller.values(), {
      'client_certificate_hosts': [
        {'pattern': 'a[.]example', 'identity': _good},
        {'pattern': '.*', 'identity': 'system'},
      ],
    });
    expect(controller.check(), isTrue, reason: 'a row with nothing but its default is not an entry');
    final missing = await draw([
      {'identity': _good},
    ]);
    expect(missing.check(), isFalse, reason: 'a row with an identity and no hosts');
  });

  testForm('the network item draws a row for each entry, and a pattern edited and a certificate picked read back as pattern and identity', (tester) async {
    final saved = await _pump(
      tester,
      _held([
        {'pattern': 'api[.]example[.]com', 'identity': 'system'},
        {'pattern': '.*', 'identity': 'system'},
      ]),
    );
    expect(find.byKey(Key(_cell(0, 'pattern'))), findsOneWidget);
    expect(find.byKey(Key(_cell(1, 'pattern'))), findsOneWidget);
    expect(find.byKey(Key(_cell(2, 'pattern'))), findsNothing);
    expect(tester.widget<TextField>(find.byKey(Key(_cell(0, 'pattern')))).controller!.text, 'api[.]example[.]com');
    expect(find.text('System (default)'), findsNWidgets(2), reason: 'each row shows its identity as the pick');

    await tester.enterText(find.byKey(Key(_cell(0, 'pattern'))), '(api|auth)[.]example[.]com');
    await _choose(tester, _cell(1, 'identity'), 'CN=ana, O=Example');
    await _save(tester);
    expect(_hosts(saved.single.$2), [
      {'pattern': '(api|auth)[.]example[.]com', 'identity': 'system'},
      {'pattern': '.*', 'identity': _good},
    ]);
    final written = CanoaConfig.parse('').withPresets({'Work': saved.single.$2}).encode();
    final read = CanoaConfig.parse(written).presets['Work']!;
    expect(_hosts(read), _hosts(saved.single.$2), reason: 'the rows round-trip through canoa.cfg');
  });

  testForm('a row is added, moved, and removed, and the order is the one saved', (tester) async {
    final saved = await _pump(tester, _held([
      {'pattern': 'first', 'identity': 'system'},
      {'pattern': 'second', 'identity': _good},
    ]));
    await tester.ensureVisible(find.byKey(Key('form-add-$hostsPath')));
    await tester.tap(find.byKey(Key('form-add-$hostsPath')));
    await tester.pump();
    expect(find.byKey(Key(_cell(2, 'pattern'))), findsOneWidget);
    await tester.enterText(find.byKey(Key(_cell(2, 'pattern'))), 'third');

    await tester.ensureVisible(find.byKey(Key('form-up-$hostsPath-1')));
    await tester.tap(find.byKey(Key('form-up-$hostsPath-1')));
    await tester.pump();
    expect(tester.widget<TextField>(find.byKey(Key(_cell(0, 'pattern')))).controller!.text, 'second', reason: 'the row moved with what it held');
    expect(tester.widget<IconButton>(find.byKey(Key('form-up-$hostsPath-0'))).onPressed, isNull, reason: 'nothing above the first');
    expect(tester.widget<IconButton>(find.byKey(Key('form-down-$hostsPath-2'))).onPressed, isNull, reason: 'nothing below the last');
    await _save(tester);
    expect(_hosts(saved.single.$2), [
      {'pattern': 'second', 'identity': _good},
      {'pattern': 'first', 'identity': 'system'},
      {'pattern': 'third'},
    ]);

    await tester.ensureVisible(_removeButton);
    await tester.tap(_removeButton);
    await tester.pump();
    expect(find.byKey(Key(_cell(2, 'pattern'))), findsNothing);
    await _save(tester);
    expect(_hosts(saved.last.$2), [
      {'pattern': 'first', 'identity': 'system'},
      {'pattern': 'third'},
    ]);
    await tester.tap(_removeButton);
    await tester.tap(_removeButton);
    await tester.pump();
    await _save(tester);
    expect(saved.last.$2.items, isEmpty, reason: 'a list with no entries leaves the item unset');
  });

  testForm('a thumbprint the host no longer lists stays chosen and says it is not available; a refusal leaves only System', (tester) async {
    const gone = 'ffeeddccbbaa99887766554433221100ffeeddccbbaa99887766554433221100';
    final saved = await _pump(tester, _held([
      {'pattern': 'corp', 'identity': gone},
    ]));
    expect(find.text('$gone (not offered now)'), findsOneWidget);
    await _save(tester);
    expect(_hosts(saved.single.$2), [
      {'pattern': 'corp', 'identity': gone},
    ], reason: 'saving does not swap it for another');

    await _pump(tester, _held([
      {'pattern': 'corp', 'identity': 'system'},
    ]), certificates: 'refused');
    await tester.ensureVisible(find.byKey(Key(_cell(0, 'identity'))));
    await tester.tap(find.byKey(Key(_cell(0, 'identity'))));
    await tester.pumpAndSettle();
    expect(find.text('CN=ana, O=Example'), findsNothing);
    expect(find.text('System (default)'), findsWidgets, reason: 'the only choice there is');
  });

  testForm('the network item\'s rows, drawn from the host\'s own answer', (tester) async {
    final schema = (((_networkAnswer()! as Map)['items']! as List).first as Map)['schema']! as Map;
    final help = (((schema['properties']! as Map)[hostsPath]! as Map)['description']! as String).trim();
    expect(RegExp(r'\.(?:\s|$)').allMatches(help).length, inInclusiveRange(1, 4));
    await _pump(
      tester,
      _held([
        {'pattern': 'api[.]example[.]com', 'identity': _good},
        {'pattern': '(corp|intranet)[.]example[.]com', 'identity': 'system'},
        {'pattern': '.*', 'identity': _old},
      ]),
      size: const Size(900, 1700),
    );
    final pattern = find.byKey(Key(_cell(0, 'pattern')));
    final identity = find.byKey(Key(_cell(0, 'identity')));
    expect(tester.getCenter(pattern).dy, closeTo(tester.getCenter(identity).dy, 4));
    await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/profile_certificate_rows_desktop.png'));
  });

  testForm('the first certificate rule fits in the network section at phone width', (tester) async {
    // The test font is a full square a letter and wraps the helps far sooner than a phone does, so this measures in the app's own.
    await tester.runAsync(loadSampleFonts);
    await _pump(tester, _held([
      {'pattern': 'api[.]example[.]com', 'identity': 'system'},
    ]), size: const Size(390, 844));
    await tester.ensureVisible(find.byKey(const Key('item-section-network')));
    await tester.pumpAndSettle();
    expect(tester.getRect(find.byKey(Key(_cell(0, 'identity')))).bottom, lessThanOrEqualTo(844));
  });
}

/// The button that takes the first row out: the form words it by the row's name.
final _removeButton = find.byWidgetPredicate((widget) => widget is IconButton && (widget.tooltip ?? '').startsWith('Remove ')).first;
