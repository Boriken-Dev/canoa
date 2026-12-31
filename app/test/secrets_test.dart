// The Secrets section against a host that holds what the test says: the table, the value that is shown only when asked for, forgetting,
// the time left, and setting one by hand. A made-up value stands for a secret, and the page is checked never to hold it unasked.

import 'dart:async';

import 'package:caney/appearance.dart' show AppWordsScope;
import 'package:canoa/desktop/control_client.dart';
import 'package:canoa/secrets/secrets_controller.dart';
import 'package:canoa/secrets/secrets_host.dart';
import 'package:canoa/secrets/secrets_index.dart';
import 'package:canoa/secrets/secrets_section.dart';
import 'package:canoa/forms/form_types.dart' show SecretSource;
import 'package:canoa/l10n/app_text.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';
import 'fixtures/guatiao_fixture.dart';
import 'fixtures/removal.dart';

const _value = 'zq9-not-a-real-secret-7f3a';

class _FakeSecrets implements SecretsHost {
  _FakeSecrets(this.rows);

  List<SecretRow> rows;
  final revealed = <String>[];
  final forgotten = <String>[];
  final sets = <SecretSet>[];
  final configured = <({String name, String provider, Map<String, Object?> settings, Map<String, SecretSource> from})>[];
  final removed = <String>[];
  Object? failWith;
  Map<String, String> unread = const {};
  String? configureFails;

  @override
  Future<SecretsListing> list() async {
    if (failWith case final error?) throw error;
    return SecretsListing(rows: List.of(rows), keeps: const [SecretKeep('session', 'This session')], unread: unread);
  }

  @override
  Future<List<SecretEntry>> entries() async => [
    const SecretEntry(name: 'form', provider: 'form', title: 'Form', canStore: false, canList: false, needsPerson: true),
    SecretEntry(name: 'system', provider: 'system', title: 'System store', canStore: true, canList: true, needsPerson: false, lock: lock),
    const SecretEntry(
      name: 'work',
      provider: 'bitwarden',
      title: 'Bitwarden',
      canStore: false,
      canList: true,
      needsPerson: false,
      settings: {'command': 'bw'},
      from: {'session': SecretSource('form', 'bw_session')},
      knownAs: 'sha256:1f2e',
    ),
    ...layered,
  ];

  @override
  Future<List<SecretProviderInfo>> providers() async => [
    const SecretProviderInfo(id: 'form', title: 'Form', description: null, origin: 'built-in', canStore: false, needsPerson: true, schema: {}, form: {}),
    SecretProviderInfo(
      id: 'bitwarden',
      title: 'Bitwarden',
      description: 'Your Bitwarden vault, read through its bw command.',
      origin: 'built-in',
      canStore: false,
      needsPerson: false,
      schema: {
        'type': 'object',
        'properties': {
          'command': {'type': 'string', 'default': 'bw', 'title': 'Command', 'x-section': 'vault'},
          'session': {
            'type': 'string',
            'writeOnly': true,
            'x-sensitive': true,
            'x-from-secret': true,
            'title': 'Session key',
            'x-section': 'vault',
          },
          'part': {'type': 'string', 'enum': ['password', 'username'], 'default': 'password', 'title': 'Part of an item', 'x-section': 'vault'},
        },
      },
      form: {
        'sections': [{'id': 'vault', 'title': 'Bitwarden'}],
        'fields': {'command': {'placeholder': 'bw'}},
      },
    ),
    if (far case final nearby?)
      SecretProviderInfo(
        id: 'far',
        title: 'Vaults of another machine',
        description: null,
        origin: 'built-in',
        canStore: true,
        needsPerson: false,
        nearby: nearby,
        schema: const {
          'type': 'object',
          'properties': {
            'address': {'type': 'string', 'title': 'Address'},
            'peer': {'type': 'string', 'title': 'Id'},
          },
        },
        form: const {},
      ),
  ];

  @override
  Future<void> configure({required String name, required String provider, Map<String, Object?> settings = const {}, Map<String, SecretSource> from = const {}}) async {
    if (configureFails case final why?) throw ControlFailed(-32002, why);
    configured.add((name: name, provider: provider, settings: settings, from: from));
  }

  @override
  Future<void> removeEntry(String name) async => removed.add(name);

  /// Entries other layers of canoa.cfg give, listed after the three every test has.
  List<SecretEntry> layered = [];
  final switched = <String>[];

  @override
  Future<void> switchEntry(String name, {required bool on}) async {
    switched.add('$name ${on ? 'on' : 'off'}');
    layered = [
      for (final each in layered)
        each.name != name
            ? each
            : SecretEntry(name: name, provider: each.provider, title: each.title, canStore: each.canStore, canList: each.canList, needsPerson: each.needsPerson, layer: each.layer, off: !on),
    ];
  }

  /// How the provider of another machine's vaults looks for them; null offers no such provider.
  LooksNearby? far;
  List<NearbyVault> near = const [];
  String? nearFails;
  int looks = 0;
  final always = <bool>[];

  @override
  Future<List<NearbyVault>> nearby() async {
    looks++;
    if (nearFails case final why?) throw ControlFailed(-32002, why);
    return near;
  }

  @override
  Future<void> lookNearby({required bool always}) async {
    if (nearFails case final why?) throw ControlFailed(-32002, why);
    this.always.add(always);
  }

  @override
  Future<String> reveal(String provider, String name) async {
    revealed.add('$provider/$name');
    return _value;
  }

  @override
  Future<bool> forget(String provider, String name) async {
    forgotten.add('$provider/$name');
    rows = [for (final row in rows) if (!(row.provider == provider && row.name == name)) row];
    return true;
  }

  @override
  SecretSet set({required String provider, required String name}) {
    final run = SecretSet(provider: provider, name: name);
    sets.add(run);
    return run;
  }

  /// The scopes each secret is shared with, by id, as the host holds them.
  final shared = <String, List<String>>{};
  String? shareFails;

  @override
  Future<Map<String, List<String>>> shares() async => {for (final each in shared.entries) each.key: List.of(each.value)};

  @override
  Future<void> share(String id, List<String> scopes) async {
    if (shareFails case final why?) throw ControlFailed(-32002, why);
    if (scopes.isEmpty) {
      shared.remove(id);
    } else {
      shared[id] = scopes;
    }
  }

  /// What the host says of the lock of the entry `locked`, when a test gives it one.
  SecretLock? lock;
  final unlocks = <SecretSet>[];

  @override
  SecretSet unlock({required String provider}) {
    final run = SecretSet(provider: provider, name: '');
    unlocks.add(run);
    return run;
  }
}

Future<(SecretsController, _FakeSecrets)> _page(WidgetTester tester, List<SecretRow> rows, {SecretLock? lock, String? language}) async {
  final host = _FakeSecrets(rows)..lock = lock;
  final controller = SecretsController(host: host);
  await tester.binding.setSurfaceSize(const Size(1200, 700));
  addTearDown(() => tester.binding.setSurfaceSize(null));
  final page = Row(children: [SizedBox(width: 260, child: SecretsIndex(controller: controller)), Expanded(child: SecretsPage(controller: controller, refreshEvery: null))]);
  // The text scope is above the navigator, as the app's is, so a dialog speaks the page's language too.
  await tester.pumpWidget(MaterialApp(builder: language == null ? null : (_, child) => AppWordsScope(words: AppText(language: language), child: child!), home: Scaffold(body: page)));
  await tester.pump();
  await tester.pump();
  return (controller, host);
}

/// A host that answers nothing until it is told to, and says what it was asked.
final class _SlowSecrets extends _FakeSecrets {
  _SlowSecrets() : super(const []);

  final asked = <String>{};
  final answers = Completer<void>();

  Future<T> _late<T>(String what, Future<T> Function() answer) async {
    asked.add(what);
    await answers.future;
    return answer();
  }

  @override
  Future<SecretsListing> list() => _late('list', super.list);
  @override
  Future<List<SecretEntry>> entries() => _late('entries', super.entries);
  @override
  Future<List<SecretProviderInfo>> providers() => _late('providers', super.providers);
  @override
  Future<Map<String, List<String>>> shares() => _late('shares', super.shares);
}

void main() {
  testForm('a provider is set up from the form the host describes, and a secret setting is a choice of where it comes from, never a box to type it in', (tester) async {
    final (_, host) = await _page(tester, const []);
    await tester.tap(find.byKey(const Key('secret-add-vault')));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('secret-provider-dialog')), findsOneWidget);
    expect(find.byKey(const Key('form-field-command')), findsOneWidget);
    expect(find.byKey(const Key('form-field-session')), findsNothing, reason: 'the key is taken from a provider, never typed here');
    expect(find.byKey(const Key('form-from-session')), findsOneWidget);
    await tester.enterText(find.byKey(const Key('secret-provider-name')), 'vault');
    await tester.enterText(find.byKey(const Key('form-field-command')), r'C:\tools\bw.exe');
    await tester.tap(find.byKey(const Key('form-from-session')));
    await tester.pumpAndSettle();
    await tester.tap(find.textContaining('form: you type it when asked').last);
    await tester.pumpAndSettle();
    expect(tester.widget<TextField>(find.byKey(const Key('form-from-name-session'))).controller!.text, 'vault_session');
    await tester.enterText(find.byKey(const Key('form-from-name-session')), 'bw_session');
    await tester.ensureVisible(find.widgetWithText(FilledButton, 'Add'));
    await tester.tap(find.widgetWithText(FilledButton, 'Add'));
    await tester.pumpAndSettle();
    expect(host.configured, hasLength(1));
    final saved = host.configured.single;
    expect((saved.name, saved.provider), ('vault', 'bitwarden'));
    expect(saved.settings, {'command': r'C:\tools\bw.exe'});
    expect(saved.from, {'session': const SecretSource('form', 'bw_session')});
    // The key is typed by the person, so the form that asks for it opens, on the name the setup waits for.
    expect(find.byKey(const Key('secret-set-dialog')), findsOneWidget);
    expect(tester.widget<TextField>(find.byKey(const Key('secret-set-name'))).controller!.text, 'bw_session');
  });

  /// The dialog that sets up a vault of another machine, whose host hears [near] and looks as [far] says.
  Future<_FakeSecrets> setUpFar(WidgetTester tester, LooksNearby far, {List<NearbyVault> near = const [], String? fails}) async {
    await tester.binding.setSurfaceSize(const Size(1200, 1400));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final (controller, host) = await _page(tester, const []);
    host
      ..far = far
      ..near = near
      ..nearFails = fails;
    await controller.refresh();
    await tester.tap(find.byKey(const Key('secret-add-vault')));
    await tester.pumpAndSettle();
    return host;
  }

  Future<void> choose(WidgetTester tester, String title) async {
    await tester.tap(find.byKey(const Key('secret-provider-choice')));
    await tester.pumpAndSettle();
    await tester.tap(find.text(title).last);
    await tester.pumpAndSettle();
  }

  const desk = NearbyVault(provider: 'far', name: 'desk', settings: {'address': 'tcp://192.0.2.7:7722'});
  const other = NearbyVault(provider: 'elsewhere', name: 'not for this one', settings: {'address': 'tcp://192.0.2.9:7722'});

  testForm('machines of the network are looked for when the person says so, and one that is chosen fills in its address alone', (tester) async {
    final host = await setUpFar(tester, LooksNearby.asked, near: const [desk, other]);
    await choose(tester, 'Bitwarden');
    expect(find.byKey(const Key('secrets-nearby')), findsNothing, reason: 'it asks no machine');
    await choose(tester, 'Vaults of another machine');
    expect(host.looks, 0, reason: 'nothing is looked for unasked');
    await tester.enterText(find.byKey(const Key('form-field-peer')), 'sha256:1f2e');
    await tester.tap(find.byKey(const Key('secrets-nearby-look')));
    await tester.pumpAndSettle();
    expect(host.looks, 1);
    expect(find.text('not for this one'), findsNothing);
    await tester.tap(find.byKey(const Key('secrets-nearby tcp://192.0.2.7:7722')));
    await tester.pumpAndSettle();
    expect(tester.widget<TextField>(find.byKey(const Key('form-field-address'))).controller!.text, 'tcp://192.0.2.7:7722');
    expect(host.configured, isEmpty, reason: 'nothing is set up until it is saved');
    await tester.ensureVisible(find.widgetWithText(FilledButton, 'Add'));
    await tester.tap(find.widgetWithText(FilledButton, 'Add'));
    await tester.pumpAndSettle();
    expect(host.configured.single.settings, {'address': 'tcp://192.0.2.7:7722', 'peer': 'sha256:1f2e'});
  });

  testForm('with the setting on the form looks as it opens, and the switch that turns it off is told to the host', (tester) async {
    final host = await setUpFar(tester, LooksNearby.always);
    expect(host.looks, 1);
    expect(find.byKey(const Key('secrets-nearby-none')), findsOneWidget);
    await tester.tap(find.byKey(const Key('secrets-nearby-always')));
    await tester.pumpAndSettle();
    expect(host.always, [false]);
    expect(tester.widget<SwitchListTile>(find.byKey(const Key('secrets-nearby-always'))).value, isFalse);
  });

  testForm('why the network could not be looked at is said, and a switch the host refuses stays as it was', (tester) async {
    await setUpFar(tester, LooksNearby.asked, fails: 'no route');
    await tester.tap(find.byKey(const Key('secrets-nearby-look')));
    await tester.pumpAndSettle();
    expect(find.text('no route'), findsOneWidget);
    expect(find.byKey(const Key('secrets-nearby-none')), findsNothing);
    await tester.tap(find.byKey(const Key('secrets-nearby-always')));
    await tester.pumpAndSettle();
    expect(tester.widget<SwitchListTile>(find.byKey(const Key('secrets-nearby-always'))).value, isFalse);
  });

  test('what the page shows is asked of the host together, so that a vault that does not answer is waited for once', () async {
    final host = _SlowSecrets();
    final controller = SecretsController(host: host);
    final refreshed = controller.refresh();
    await Future<void>.delayed(Duration.zero);
    expect(host.asked, {'list', 'entries', 'providers', 'shares'});
    host.answers.complete();
    await refreshed;
    expect(controller.problem, isNull);
    expect(controller.entries, hasLength(3));
    controller.dispose();
  });

  testForm('a refusal of the host is shown in the form and the dialog stays', (tester) async {
    final (_, host) = await _page(tester, const []);
    host.configureFails = 'those settings cannot be used: nope';
    await tester.tap(find.byKey(const Key('secret-add-vault')));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.widgetWithText(FilledButton, 'Add'));
    await tester.tap(find.widgetWithText(FilledButton, 'Add'));
    await tester.pumpAndSettle();
    expect(find.textContaining('nope'), findsOneWidget);
    expect(find.byKey(const Key('secret-provider-dialog')), findsOneWidget);
  });

  testForm('a setup that was made is listed, changed from what it holds, and removed after a yes', (tester) async {
    final (_, host) = await _page(tester, const []);
    expect(find.byKey(const Key('secret-provider work')), findsNothing, reason: 'a vault is changed from its own page');
    await tester.tap(find.byKey(const Key('secrets-index vault form')));
    await tester.pump();
    expect(find.byKey(const Key('secret-provider form')), findsNothing, reason: 'the form and the system store are there without being set up');
    expect(find.text('Built in: nothing to set up.'), findsOneWidget);
    await tester.tap(find.byKey(const Key('secrets-index vault work')));
    await tester.pump();
    expect(find.byKey(const Key('secrets-vault-setting work command: bw')), findsOneWidget);
    await tester.tap(find.byKey(const Key('secret-provider work')));
    await tester.pumpAndSettle();
    expect(tester.widget<TextField>(find.byKey(const Key('form-field-command'))).controller!.text, 'bw');
    expect(tester.widget<TextField>(find.byKey(const Key('form-from-name-session'))).controller!.text, 'bw_session');
    await tester.tap(find.byKey(const Key('secret-provider-cancel')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('secret-vault-remove work')));
    await tester.pumpAndSettle();
    await agreeToRemove(tester);
    await tester.pumpAndSettle();
    expect(host.removed, ['work']);
  });

  testWidgets('the table lists each secret by provider and name with its value hidden and how long it is kept, and holds no value', (tester) async {
    final (_, host) = await _page(tester, const [
      SecretRow(provider: 'form', name: 'api_key', kept: 'process'),
      SecretRow(provider: 'form', name: 'short', kept: 'process', expiresIn: 840),
      SecretRow(provider: 'system', name: 'deploy', kept: 'stored'),
      SecretRow(provider: 'form', name: 'mine', kept: 'session', session: 's1'),
    ]);
    expect(find.byKey(const Key('secrets-table')), findsOneWidget);
    expect(find.text('Vault'), findsOneWidget, reason: 'All vaults names the vault of each secret');
    expect(find.byKey(const Key('secret-name form/api_key')), findsOneWidget);
    expect(find.text('Until Canoa closes'), findsOneWidget);
    expect(find.text('14 min left'), findsOneWidget);
    expect(find.text('Stored'), findsOneWidget);
    expect(find.text('This conversation'), findsOneWidget);
    expect(find.byKey(const Key('secret-hidden')), findsNWidgets(4));
    expect(find.textContaining(_value), findsNothing, reason: 'a value is read only when the person asks');
    expect(host.revealed, isEmpty);
  });

  testWidgets('a secret the host names by id is shared with scopes in a dialog, in the language of the page, and the value is never asked for', (tester) async {
    final (_, host) = await _page(tester, const [
      SecretRow(provider: 'system', name: 'accounts/secret:work-key', kept: 'stored'),
      SecretRow(provider: 'form', name: 'api_key', kept: 'process'),
    ], language: 'es');
    await tester.binding.setSurfaceSize(const Size(1800, 700));
    await tester.pump();
    expect(find.byKey(const Key('secret-share form/api_key')), findsNothing, reason: 'only a secret the host names by id can be read by an extension');
    await tester.tap(find.byKey(const Key('secret-share system/accounts/secret:work-key')));
    await tester.pumpAndSettle();
    expect(find.text('Quién puede leer work-key'), findsOneWidget);
    await tester.enterText(find.byKey(const Key('secret-share-with')), 'account:work, session:*');
    await tester.tap(find.byKey(const Key('secret-share-save')));
    await tester.pumpAndSettle();
    expect(host.shared, {'work-key': ['account:work', 'session:*']});
    expect(find.byKey(const Key('secret-shared system/accounts/secret:work-key')), findsOneWidget);
    expect(find.textContaining('account:work, session:*'), findsOneWidget);
    await tester.tap(find.byKey(const Key('secret-share system/accounts/secret:work-key')));
    await tester.pumpAndSettle();
    expect(tester.widget<TextField>(find.byKey(const Key('secret-share-with'))).controller!.text, 'account:work, session:*');
    await tester.enterText(find.byKey(const Key('secret-share-with')), '');
    await tester.tap(find.byKey(const Key('secret-share-save')));
    await tester.pumpAndSettle();
    expect(host.shared, isEmpty);
    expect(host.revealed, isEmpty);
  });

  testWidgets('a refusal of a share by the host is shown in its own words and the dialog stays', (tester) async {
    final (_, host) = await _page(tester, const [SecretRow(provider: 'system', name: 'accounts/secret:work-key', kept: 'stored')]);
    host.shareFails = 'share_with names everyone, which is none of host';
    await tester.tap(find.byKey(const Key('secret-share system/accounts/secret:work-key')));
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const Key('secret-share-with')), 'everyone');
    await tester.tap(find.byKey(const Key('secret-share-save')));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('secret-share-problem')), findsOneWidget);
    expect(find.byKey(const Key('secret-share-dialog')), findsOneWidget);
    expect(host.shared, isEmpty);
  });

  testWidgets('the value is asked of the host when the person shows it, shown beside its row, and gone when hidden again', (tester) async {
    final (controller, host) = await _page(tester, const [SecretRow(provider: 'form', name: 'api_key', kept: 'process')]);
    await tester.tap(find.byKey(const Key('secret-show form/api_key')));
    await tester.pump();
    await tester.pump();
    expect(host.revealed, ['form/api_key']);
    expect(find.byKey(const Key('secret-value form/api_key')), findsOneWidget);
    expect(find.textContaining(_value), findsOneWidget);
    expect(find.byKey(const Key('secret-hidden')), findsNothing);
    await tester.tap(find.byKey(const Key('secret-show form/api_key')));
    await tester.pump();
    expect(find.textContaining(_value), findsNothing);
    expect(find.byKey(const Key('secret-hidden')), findsOneWidget);
    expect(controller.shown(controller.rows.single), isNull, reason: 'the controller does not keep what is hidden');
    expect(host.revealed, hasLength(1), reason: 'hiding asks the host nothing');
  });

  testWidgets('forgetting asks first, then the host forgets it and the row goes with the value that was shown', (tester) async {
    final (controller, host) = await _page(tester, const [
      SecretRow(provider: 'form', name: 'api_key', kept: 'process'),
      SecretRow(provider: 'system', name: 'deploy', kept: 'stored'),
    ]);
    await tester.tap(find.byKey(const Key('secret-show form/api_key')));
    await tester.pump();
    await tester.pump();
    await tester.tap(find.byKey(const Key('secret-forget form/api_key')));
    await tester.pumpAndSettle();
    expect(removalDialog, findsOneWidget);
    await tester.tap(find.text('Keep it'));
    await tester.pumpAndSettle();
    expect(host.forgotten, isEmpty, reason: 'a refused confirmation forgets nothing');
    await tester.tap(find.byKey(const Key('secret-forget form/api_key')));
    await tester.pumpAndSettle();
    await agreeToRemove(tester);
    await tester.pumpAndSettle();
    expect(host.forgotten, ['form/api_key']);
    expect(find.byKey(const Key('secret-name form/api_key')), findsNothing);
    expect(find.byKey(const Key('secret-name system/deploy')), findsOneWidget);
    expect(find.textContaining(_value), findsNothing);
    expect(controller.rows.map((row) => row.name), ['deploy']);
  });

  testWidgets('with nothing kept the page says so, and a host that refuses says why in its own words', (tester) async {
    final (controller, host) = await _page(tester, const []);
    expect(find.byKey(const Key('secrets-empty')), findsOneWidget);
    host.failWith = const ControlFailed(-32001, 'this key has no secrets grant');
    await controller.refresh();
    await tester.pump();
    expect(find.text('this key has no secrets grant'), findsOneWidget);
    expect(find.byKey(const Key('secrets-empty')), findsNothing);
  });

  testWidgets('a secret is set by choosing a provider that takes values and a name, then the host asks for the value', (tester) async {
    final (controller, host) = await _page(tester, const []);
    await tester.tap(find.byKey(const Key('secret-set')));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('secret-set-dialog')), findsOneWidget);
    // Only entries that keep what they are given, or that are asked in the app, take a value by hand: not a vault that is read only.
    await tester.tap(find.byKey(const Key('secret-set-provider')));
    await tester.pumpAndSettle();
    expect(find.textContaining('work (Bitwarden)'), findsNothing);
    expect(find.textContaining('system (System store)'), findsWidgets);
    await tester.tap(find.textContaining('system (System store)').last);
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const Key('secret-set-name')), 'deploy_token');
    await tester.tap(find.byKey(const Key('secret-set-continue')));
    await tester.pump();
    expect(host.sets.single.provider, 'system');
    expect(host.sets.single.name, 'deploy_token');
    expect(find.text('Waiting for the host'), findsOneWidget);
    // The host kept it; the table is read again when the run ends.
    host.rows = const [SecretRow(provider: 'system', name: 'deploy_token', kept: 'stored')];
    host.sets.single.complete();
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('secret-set-done')), findsOneWidget);
    await tester.tap(find.byKey(const Key('secret-set-close')));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('secret-name system/deploy_token')), findsOneWidget);
    expect(controller.rows.single.name, 'deploy_token');
  });

  testWidgets('a set that is cancelled sets nothing, and one the host refuses says why', (tester) async {
    final (_, host) = await _page(tester, const []);
    await tester.tap(find.byKey(const Key('secret-set')));
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const Key('secret-set-name')), 'x');
    await tester.tap(find.byKey(const Key('secret-set-continue')));
    await tester.pump();
    host.sets.single.fail('the person declined');
    await tester.pump();
    expect(find.text('It was not set: the person declined'), findsOneWidget);
    await tester.tap(find.byKey(const Key('secret-set-close')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('secret-set')));
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const Key('secret-set-name')), 'y');
    await tester.tap(find.byKey(const Key('secret-set-continue')));
    await tester.pump();
    await tester.tap(find.byKey(const Key('secret-set-cancel')));
    await tester.pumpAndSettle();
    expect(host.sets.last.cancelled, isTrue);
    expect(find.byKey(const Key('secret-set-dialog')), findsNothing);
  });

  testWidgets('the index lists All vaults and each vault with its count, and choosing one shows only its secrets', (tester) async {
    await _page(tester, const [
      SecretRow(provider: 'form', name: 'api_key', kept: 'process'),
      SecretRow(provider: 'system', name: 'deploy', kept: 'stored'),
      SecretRow(provider: 'system', name: 'other', kept: 'stored'),
    ]);
    expect(find.text('All vaults'), findsNWidgets(2), reason: 'the index row and the page title');
    expect(find.descendant(of: find.byKey(const Key('secrets-index all')), matching: find.text('3 secrets')), findsOneWidget);
    expect(find.descendant(of: find.byKey(const Key('secrets-index vault form')), matching: find.text('Form · 1 secret')), findsOneWidget);
    expect(find.descendant(of: find.byKey(const Key('secrets-index vault system')), matching: find.text('System store · 2 secrets')), findsOneWidget);
    expect(find.descendant(of: find.byKey(const Key('secrets-index vault work')), matching: find.text('Bitwarden · 0 secrets')), findsOneWidget);
    expect(find.byKey(const Key('secret-add-vault')), findsOneWidget);
    expect(find.byKey(const Key('secret-name system/deploy')), findsOneWidget);
    expect(find.byKey(const Key('secret-name form/api_key')), findsOneWidget);

    await tester.tap(find.byKey(const Key('secrets-index vault system')));
    await tester.pump();
    expect(tester.widget<Text>(find.byKey(const Key('secrets-title'))).data, 'system');
    expect(find.byKey(const Key('secret-name system/deploy')), findsOneWidget);
    expect(find.byKey(const Key('secret-name system/other')), findsOneWidget);
    expect(find.byKey(const Key('secret-name form/api_key')), findsNothing);
    expect(find.text('Vault'), findsNothing, reason: 'inside a vault the column would repeat its name');

    await tester.tap(find.byKey(const Key('secrets-index vault work')));
    await tester.pump();
    expect(find.byKey(const Key('secrets-empty')), findsOneWidget);
    expect(find.text('Nothing is kept in this vault.'), findsOneWidget);
    expect(find.byKey(const Key('secret-set')), findsNothing, reason: 'a vault that is only read takes no value by hand');

    await tester.tap(find.byKey(const Key('secrets-index all')));
    await tester.pump();
    expect(find.byKey(const Key('secret-name form/api_key')), findsOneWidget);
  });

  testWidgets('a vault another layer of canoa.cfg gives names that layer, and its switch turns it off and on', (tester) async {
    final (controller, host) = await _page(tester, []);
    host.layered = [const SecretEntry(name: 'shared', provider: 'bitwarden', title: 'Bitwarden', canStore: true, canList: true, needsPerson: false, layer: '/etc/canoa.cfg')];
    await controller.refresh();
    await tester.pump();
    await tester.tap(find.byKey(const Key('secrets-index vault shared')));
    await tester.pump();
    expect(find.text('From /etc/canoa.cfg'), findsOneWidget);
    expect(find.byKey(const Key('secret-vault-remove shared')), findsNothing);
    expect(find.byKey(const Key('secret-provider shared')), findsOneWidget);

    await tester.tap(find.byKey(const Key('secret-vault-switch shared')));
    await tester.pumpAndSettle();
    expect(host.switched, ['shared off']);
    expect(controller.settable.map((each) => each.name), isNot(contains('shared')));
    expect(find.byKey(const Key('secret-provider shared')), findsNothing);

    await tester.tap(find.byKey(const Key('secret-vault-switch shared')));
    await tester.pumpAndSettle();
    expect(host.switched, ['shared off', 'shared on']);
    expect(controller.settable.map((each) => each.name), contains('shared'));
  });

  testWidgets("the person's own vault over another layer's says so, and Reset takes theirs out", (tester) async {
    final (controller, host) = await _page(tester, []);
    host.layered = [const SecretEntry(name: 'mine', provider: 'bitwarden', title: 'Bitwarden', canStore: false, canList: true, needsPerson: false, overrides: '/etc/canoa.cfg')];
    await controller.refresh();
    await tester.pump();
    await tester.tap(find.byKey(const Key('secrets-index vault mine')));
    await tester.pump();
    expect(find.text('Overrides /etc/canoa.cfg'), findsOneWidget);
    expect(find.byKey(const Key('secret-vault-remove mine')), findsNothing);
    await tester.tap(find.byKey(const Key('setting-reset')));
    await tester.pumpAndSettle();
    expect(host.removed, ['mine']);
  });

  testWidgets('a secret set from a vault page starts on that vault and stays there when it is kept', (tester) async {
    final (controller, host) = await _page(tester, const [SecretRow(provider: 'form', name: 'api_key', kept: 'process')]);
    await tester.tap(find.byKey(const Key('secrets-index vault system')));
    await tester.pump();
    await tester.tap(find.byKey(const Key('secret-set')));
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const Key('secret-set-name')), 'deploy_token');
    await tester.tap(find.byKey(const Key('secret-set-continue')));
    await tester.pump();
    expect(host.sets.single.provider, 'system', reason: 'the dialog opened on the chosen vault');
    host.rows = [...host.rows, const SecretRow(provider: 'system', name: 'deploy_token', kept: 'stored')];
    host.sets.single.complete();
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('secret-set-close')));
    await tester.pumpAndSettle();
    expect(controller.vault, 'system');
    expect(find.byKey(const Key('secret-name system/deploy_token')), findsOneWidget);
    expect(find.byKey(const Key('secret-name form/api_key')), findsNothing);
  });

  testWidgets('a credential another program keeps is marked, is read on request, and forgetting it asks in words that say whose it is', (tester) async {
    final (_, host) = await _page(tester, const [
      SecretRow(provider: 'system', name: 'deploy', kept: 'stored'),
      SecretRow(provider: 'system', name: 'git:https://example.test', kept: 'stored', foreign: true, summary: 'alice'),
      SecretRow(provider: 'system', name: 'Wifi', kept: 'stored', foreign: true),
    ]);
    await tester.tap(find.byKey(const Key('secrets-index vault system')));
    await tester.pump();
    expect(find.byKey(const Key('secret-foreign system/deploy')), findsNothing, reason: "Canoa's own is not marked");
    expect(find.text("Another program's, for alice"), findsOneWidget);
    expect(find.byKey(const Key('secret-foreign system/Wifi')), findsOneWidget);
    await tester.tap(find.byKey(const Key('secret-show system/Wifi')));
    await tester.pump();
    await tester.pump();
    expect(host.revealed, ['system/Wifi']);
    await tester.tap(find.byKey(const Key('secret-forget system/Wifi')));
    await tester.pumpAndSettle();
    expect(find.textContaining('another program keeps'), findsOneWidget);
    await tester.tap(find.text('Keep it'));
    await tester.pumpAndSettle();
    expect(host.forgotten, isEmpty);
  });

  testWidgets('what a vault that only reads lists is shown by name, and offers no Forget where it is kept', (tester) async {
    final (_, host) = await _page(tester, const [
      SecretRow(provider: 'work', name: 'github', kept: 'stored', canForget: false),
      SecretRow(provider: 'work', name: 'npm', kept: 'process', canForget: true),
      SecretRow(provider: 'system', name: 'deploy', kept: 'stored'),
    ]);
    await tester.tap(find.byKey(const Key('secrets-index vault work')));
    await tester.pump();
    expect(find.byKey(const Key('secret-name work/github')), findsOneWidget);
    expect(find.byKey(const Key('secret-forget work/github')), findsNothing, reason: 'the vault keeps it, and this app cannot forget it there');
    expect(find.byKey(const Key('secret-forget work/npm')), findsOneWidget, reason: 'what the host cached of a read is its own to drop');
    await tester.tap(find.byKey(const Key('secrets-index vault system')));
    await tester.pump();
    expect(find.byKey(const Key('secret-forget system/deploy')), findsOneWidget, reason: 'a vault that keeps has its ordinary actions');
    expect(host.forgotten, isEmpty);
  });

  testWidgets('a name of a vault that another entry has with other content is marked as a copy', (tester) async {
    await _page(tester, const [
      SecretRow(provider: 'work', name: 'home/mail', kept: 'stored', copy: true),
      SecretRow(provider: 'work', name: 'office/mail', kept: 'stored'),
    ]);
    await tester.tap(find.byKey(const Key('secrets-index vault work')));
    await tester.pump();
    expect(find.text('A copy: another vault here has it with other content'), findsOneWidget);
    expect(find.byKey(const Key('secret-copy work/home/mail')), findsOneWidget);
    expect(find.byKey(const Key('secret-copy work/office/mail')), findsNothing);
  });

  testWidgets("a secret set under the name of another program's credential asks first, and goes on only after a yes", (tester) async {
    final (_, host) = await _page(tester, const [SecretRow(provider: 'system', name: 'Wifi', kept: 'stored', foreign: true)]);
    await tester.tap(find.byKey(const Key('secrets-index vault system')));
    await tester.pump();
    await tester.tap(find.byKey(const Key('secret-set')));
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const Key('secret-set-name')), 'Wifi');
    await tester.tap(find.byKey(const Key('secret-set-continue')));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('secret-set-shadow-confirm')), findsOneWidget);
    expect(host.sets, isEmpty);
    await tester.tap(find.byKey(const Key('secret-set-shadow-yes')));
    await tester.pump();
    expect(host.sets.single.name, 'Wifi');
    await tester.tap(find.byKey(const Key('secret-set-cancel')));
    await tester.pumpAndSettle();
  });

  test('a row is read from what the host lists, and one that is not a row is left out', () {
    final row = SecretRow.parse({'provider': 'form', 'name': 'a', 'kept': 'process', 'session': null, 'expires_in': 5})!;
    expect((row.key, row.expiresIn, row.session), ('form/a', 5, null));
    expect(SecretRow.parse({'provider': 'form'}), isNull);
    expect(SecretRow.parse('x'), isNull);
    expect(secretKeptText(row), '5 s left');
    expect(row.foreign, isFalse);
    final other = SecretRow.parse({'provider': 'system', 'name': 'Wifi', 'kept': 'stored', 'foreign': true, 'summary': 'alice'})!;
    expect((other.foreign, other.summary), (true, 'alice'));
    expect(other.canForget, isTrue, reason: 'a row says nothing of it unless the host does');
    expect(SecretRow.parse({'provider': 'work', 'name': 'a', 'kept': 'stored', 'can_forget': false})!.canForget, isFalse);
    expect((other.copy, SecretRow.parse({'provider': 'work', 'name': 'a', 'kept': 'stored', 'copy': true})!.copy), (false, true));
  });

  testWidgets('a vault that could not be read says why, among all of them and on its own page, and is not called empty', (tester) async {
    final (controller, host) = await _page(tester, const []);
    host.unread = const {'system': 'the vault cannot be reached: nobody answers there'};
    await controller.refresh();
    await tester.pump();
    const said = 'system could not be read: the vault cannot be reached: nobody answers there';
    expect(find.text(said), findsOneWidget);
    expect(find.byKey(const Key('secrets-empty')), findsNothing);
    await tester.tap(find.byKey(const Key('secrets-index vault system')));
    await tester.pump();
    expect(find.text(said), findsOneWidget);
    await tester.tap(find.byKey(const Key('secrets-index vault form')));
    await tester.pump();
    expect(find.byKey(const Key('secrets-unread system')), findsNothing);
    expect(find.byKey(const Key('secrets-empty')), findsOneWidget);
    // One that is locked says it once, where its lock is.
    host.lock = const SecretLock(state: 'locked', takesSecret: true);
    await controller.refresh();
    controller.select('system');
    await tester.pump();
    expect(find.byKey(const Key('secrets-unread system')), findsNothing);
  });

  group('a vault that can be locked', () {
    const locked = SecretLock(state: 'locked', why: 'the operating system\'s credential store is locked: unlock it first', takesSecret: true);

    testWidgets('says it is locked in the index and on its page, and offers Unlock; one that is open offers none', (tester) async {
      final (_, host) = await _page(tester, const [], lock: locked);
      expect(find.descendant(of: find.byKey(const Key('secrets-index vault system')), matching: find.textContaining('Locked')), findsOneWidget);
      expect(find.descendant(of: find.byKey(const Key('secrets-index vault form')), matching: find.textContaining('Locked')), findsNothing);
      await tester.tap(find.byKey(const Key('secrets-index vault system')));
      await tester.pump();
      expect(find.byKey(const Key('secrets-lock-state system locked')), findsOneWidget);
      expect(find.text('Locked'), findsWidgets);
      expect(find.descendant(of: find.byKey(const Key('secrets-lock system')), matching: find.text(locked.why!)), findsOneWidget);
      expect(find.byKey(const Key('secret-unlock system')), findsOneWidget);
      // A vault whose provider cannot be locked says nothing of locks.
      await tester.tap(find.byKey(const Key('secrets-index vault form')));
      await tester.pump();
      expect(find.byKey(const Key('secrets-lock form')), findsNothing);
      expect(host.unlocks, isEmpty);

      host.lock = const SecretLock(state: 'unlocked');
      await tester.tap(find.byKey(const Key('secrets-refresh')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('secrets-index vault system')));
      await tester.pump();
      expect(find.byKey(const Key('secrets-lock-state system unlocked')), findsOneWidget);
      expect(find.byKey(const Key('secret-unlock system')), findsNothing);
    });

    testWidgets('says why one is not available and offers no Unlock, and names the secret that unlocks one by itself', (tester) async {
      final (controller, host) = await _page(tester, const [], lock: const SecretLock(state: 'unavailable', why: 'this host has no operating system credential store to use (no session bus)'));
      await tester.tap(find.byKey(const Key('secrets-index vault system')));
      await tester.pump();
      expect(find.byKey(const Key('secrets-lock-state system unavailable')), findsOneWidget);
      expect(find.textContaining('no session bus'), findsOneWidget);
      expect(find.byKey(const Key('secret-unlock system')), findsNothing);
      host.lock = const SecretLock(state: 'locked', takesSecret: true, unlockWith: 'work:keyring-password');
      await controller.refresh();
      await tester.pump();
      expect(find.text('Unlocks itself with the secret keyring-password of work.'), findsOneWidget);
    });

    testWidgets('Unlock starts the host unlocking, shows what ends it and reads the list again', (tester) async {
      final (_, host) = await _page(tester, const [], lock: locked);
      await tester.tap(find.byKey(const Key('secrets-index vault system')));
      await tester.pump();
      await tester.tap(find.byKey(const Key('secret-unlock system')));
      await tester.pump();
      expect(find.byKey(const Key('secret-unlock-dialog')), findsOneWidget);
      expect(find.text('Unlock system'), findsOneWidget);
      expect(host.unlocks.single.provider, 'system');
      expect(find.text('Waiting for the host'), findsOneWidget);
      host.lock = const SecretLock(state: 'unlocked');
      host.unlocks.single.complete();
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('secret-unlock-done')), findsOneWidget);
      await tester.tap(find.byKey(const Key('secret-unlock-close')));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('secret-unlock-dialog')), findsNothing);
      expect(find.byKey(const Key('secrets-lock-state system unlocked')), findsOneWidget);
      expect(find.byKey(const Key('secret-unlock system')), findsNothing);
    });

    testWidgets('one that is not made yet says so and is made by choosing its password', (tester) async {
      const notMade = SecretLock(state: 'locked', why: 'there is no vault here yet', takesSecret: true, makesStore: true);
      final (_, host) = await _page(tester, const [], lock: notMade);
      expect(find.descendant(of: find.byKey(const Key('secrets-index vault system')), matching: find.textContaining('Not made yet')), findsOneWidget);
      await tester.tap(find.byKey(const Key('secrets-index vault system')));
      await tester.pump();
      expect(find.byKey(const Key('secrets-lock-state system not_made')), findsOneWidget);
      expect(find.text('Choose its password'), findsOneWidget);
      await tester.tap(find.byKey(const Key('secret-unlock system')));
      await tester.pump();
      expect(find.text('Make the vault system'), findsOneWidget);
      expect(host.unlocks.single.provider, 'system');
      await tester.tap(find.byKey(const Key('secret-unlock-cancel')));
      await tester.pumpAndSettle();
      expect(SecretLock.parse({'state': 'locked', 'takes_secret': true, 'makes_store': true})!.makesStore, isTrue);
    });

    testWidgets('a password the host refuses is shown in the host\'s words and the vault stays locked', (tester) async {
      final (_, host) = await _page(tester, const [], lock: locked);
      await tester.tap(find.byKey(const Key('secrets-index vault system')));
      await tester.pump();
      await tester.tap(find.byKey(const Key('secret-unlock system')));
      await tester.pump();
      host.unlocks.single.fail('that is not the password of the system store: it is still locked');
      await tester.pumpAndSettle();
      expect(find.textContaining('It was not unlocked: that is not the password of the system store'), findsOneWidget);
      await tester.tap(find.byKey(const Key('secret-unlock-close')));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('secrets-lock-state system locked')), findsOneWidget);
    });

    testWidgets('giving up cancels what the host is doing', (tester) async {
      final (_, host) = await _page(tester, const [], lock: locked);
      await tester.tap(find.byKey(const Key('secrets-index vault system')));
      await tester.pump();
      await tester.tap(find.byKey(const Key('secret-unlock system')));
      await tester.pump();
      await tester.tap(find.byKey(const Key('secret-unlock-cancel')));
      await tester.pumpAndSettle();
      expect(host.unlocks.single.cancelled, isTrue);
      expect(find.byKey(const Key('secret-unlock-dialog')), findsNothing);
    });

    testWidgets('speaks Spanish when the app does', (tester) async {
      await _page(tester, const [], lock: locked, language: 'es');
      expect(find.descendant(of: find.byKey(const Key('secrets-index vault system')), matching: find.textContaining('Bloqueado')), findsOneWidget);
      await tester.tap(find.byKey(const Key('secrets-index vault system')));
      await tester.pump();
      expect(find.text('Desbloquear'), findsOneWidget);
      await tester.tap(find.byKey(const Key('secret-unlock system')));
      await tester.pump();
      expect(find.text('Desbloquear system'), findsOneWidget);
      expect(find.text('Esperando al anfitrión'), findsOneWidget);
      await tester.tap(find.byKey(const Key('secret-unlock-cancel')));
      await tester.pumpAndSettle();
    });

    testWidgets('a vault of another machine shows the id this host is let in by there', (tester) async {
      await _page(tester, const []);
      await tester.tap(find.byKey(const Key('secrets-index vault work')));
      await tester.pump();
      expect(find.text('That machine knows this host as sha256:1f2e. It answers once it lets that id in.'), findsOneWidget);
      expect(find.byTooltip('Copy the id'), findsOneWidget);
      await tester.tap(find.byKey(const Key('secrets-index vault system')));
      await tester.pump();
      expect(find.byTooltip('Copy the id'), findsNothing);
    });

    test('what the host says of a lock is read, and what is not a lock is left out', () {
      final lock = SecretLock.parse({'state': 'locked', 'why': 'shut', 'takes_secret': true, 'unlock_with': 'work:pw'})!;
      expect((lock.locked, lock.unavailable, lock.why, lock.takesSecret, lock.unlockWith), (true, false, 'shut', true, 'work:pw'));
      expect(SecretLock.parse({'state': 'unavailable'})!.unavailable, isTrue);
      expect(SecretLock.parse(null), isNull);
      expect(SecretLock.parse({'why': 'x'}), isNull);
    });
  });
}
