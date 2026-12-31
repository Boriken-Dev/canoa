// What an API key spent through the host: the Usage page and the account's row in Accounts say today and the last 30 days, in
// dollars, or in tokens where a turn had no price, with no bar and no share since no limit is known. Goldens are drawn in the test
// font; with CANOA_SAMPLES_DIR set the same scenes are written with real fonts.
@Timeout(Duration(minutes: 2))
library;

import 'dart:io';

import 'package:canoa/accounts/accounts_controller.dart';
import 'package:canoa/accounts/accounts_section.dart';
import 'package:canoa/config/canoa_config.dart';
import 'package:canoa/desktop/control_client.dart' show ControlFailed;
import 'package:canoa/l10n/app_text.dart';
import 'package:canoa/theme/look.dart';
import 'package:canoa/usage/key_spending.dart';
import 'package:canoa/usage/usage_model.dart';
import 'package:canoa/usage/usage_section.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fixtures/fake_accounts.dart';
import 'fixtures/store_fixtures.dart' show PlatformTolerant;

// A Wednesday noon in the local zone.
final _noon = DateTime(2026, 11, 11, 12).millisecondsSinceEpoch ~/ 1000;

/// A host that lists [heard] from sessions and answers each account's read with the row given for its name, or fails it.
final class _Host implements UsageSource, UsageReader {
  final rows = <String, Object?>{};
  List<Object?> heard = const [];

  @override
  String get name => 'Laptop';

  @override
  Future<List<Object?>> limits() async => heard;

  @override
  Future<Object?> summary(Map<String, Object?> params) async => const {};

  @override
  Future<Object?> read(String name, {String? harness, bool refresh = false}) async {
    final row = rows[name];
    if (row is Exception) throw row;
    return row;
  }
}

const _billedByUse = 'an API key or gateway token is billed by use and has no plan limits';

/// A key's row as the host answers it: the provider offers no allowance, and `through_canoa` says what went through the host.
Map<String, Object?> _key({Map<String, Object?> today = const {}, Map<String, Object?> month = const {}, List<Object?> buckets = const []}) => {
  'supported': buckets.isNotEmpty,
  if (buckets.isEmpty) 'unsupported_because': _billedByUse,
  'buckets': buckets,
  'through_canoa': {'today_utc': today, 'last_30_days': month},
};

Map<String, Object?> _recorded(String id, String label, int tokens) => {'id': id, 'label': label, 'unit': 'tokens', 'used': tokens, 'status': 'ok', 'source': 'recorded', 'observed_at': _noon};

Future<UsageController> _controller(_Host host, List<String> keys) async {
  final accounts = AccountsController(
    host: FakeAccountsHost(accounts: [for (final name in keys) account(name, id: 'id-$name')]),
    config: () => const CanoaConfig(),
    change: (_) async {},
  );
  await accounts.refresh();
  final usage = UsageController(sources: [host], accounts: accounts, now: () => _noon);
  await usage.refresh();
  return usage;
}

Future<void> _pump(WidgetTester tester, UsageController usage, {Size size = const Size(1280, 800), bool index = true, String? language}) async {
  tester.view
    ..physicalSize = size
    ..devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(MaterialApp(
    theme: canoaLook.theme(Brightness.dark),
    debugShowCheckedModeBanner: false,
    builder: language == null ? null : (context, child) => AppTextHost(language: language, child: child!),
    home: Scaffold(
      body: Row(children: [
        if (index) SizedBox(width: 260, child: UsageIndex(controller: usage)),
        Expanded(child: UsagePage(controller: usage, warnPermille: 800, onWarnChanged: (_) {})),
      ]),
    ),
  ));
  await tester.pumpAndSettle();
}

Finder _in(String id, Finder matching) => find.descendant(of: find.byKey(Key('usage-account id-$id')), matching: matching);

String _value(WidgetTester tester, String id, String window) => tester.widget<Text>(_in(id, find.byKey(Key('key-spent $window')))).data!;

/// The scene of the goldens: a key with both kinds of figure, one whose turns had no price, and one nothing was spent on.
_Host _scene() => _Host()
  ..rows['metered'] = _key(today: {'cost_micro_usd': 1250000}, month: {'cost_micro_usd': 18400000, 'unpriced_tokens': 1240500})
  ..rows['unpriced'] = _key(month: {'unpriced_tokens': 48200})
  ..rows['unused'] = _key();

void main() {
  setUpAll(() => goldenFileComparator = PlatformTolerant(Uri.file('${Directory.current.path}/test/usage_key_spending_test.dart')));

  test('the row\'s figures are read, and a row without them has none', () {
    final spent = KeySpending.parse({'today_utc': <String, Object?>{}, 'last_30_days': {'cost_micro_usd': 5, 'unpriced_tokens': 7}})!;
    expect(spent.today.isEmpty, isTrue);
    expect((spent.last30Days.costMicroUsd, spent.last30Days.unpricedTokens), (5, 7));
    expect(spent.isEmpty, isFalse);
    expect(KeySpending.parse(null), isNull);
  });

  testWidgets('a key with no window says what it spent today and in 30 days, in dollars, with no bar or share', (tester) async {
    final host = _Host()..rows['metered'] = _key(today: {'cost_micro_usd': 1250000}, month: {'cost_micro_usd': 18400000});
    await _pump(tester, await _controller(host, ['metered']));
    expect(_value(tester, 'metered', 'today'), r'$1.25');
    expect(_value(tester, 'metered', 'month'), r'$18.40');
    expect(_in('metered', find.text('Spent through this app')), findsOneWidget);
    expect(_in('metered', find.text('Not all the key has spent: it may be used elsewhere too.')), findsOneWidget);
    expect(_in('metered', find.byType(LinearProgressIndicator)), findsNothing);
    expect(_in('metered', find.textContaining('%')), findsNothing);
    // What the provider says of a key's plan limits, and that nothing was reported, are not said over the figures.
    expect(find.text('Not offered'), findsNothing);
    expect(find.text(_billedByUse), findsNothing);
    expect(find.text('Reported by Laptop'), findsOneWidget);
  });

  testWidgets('turns with no price are counted in tokens, and both are said when there are both', (tester) async {
    final host = _Host()
      ..rows['unpriced'] = _key(today: {'unpriced_tokens': 12000}, month: {'unpriced_tokens': 48200})
      ..rows['metered'] = _key(month: {'cost_micro_usd': 2000000, 'unpriced_tokens': 1240500});
    await _pump(tester, await _controller(host, ['unpriced', 'metered']));
    expect(_value(tester, 'unpriced', 'today'), '12,000 tokens');
    expect(_value(tester, 'unpriced', 'month'), '48,200 tokens');
    expect(_value(tester, 'metered', 'month'), '\$2.00\n+ 1,240,500 unpriced tokens');
    // A window with nothing in it says so beside one that has something.
    expect(_value(tester, 'metered', 'today'), 'Nothing');
  });

  testWidgets('a key nothing was spent on says so, as no error and no empty place, and stays under its host\'s filter', (tester) async {
    final usage = await _controller(_Host()..rows['unused'] = _key(), ['unused']);
    await _pump(tester, usage);
    expect(_in('unused', find.text('Nothing spent yet')), findsOneWidget);
    expect(_in('unused', find.byKey(const Key('key-spent note'))), findsOneWidget);
    expect(find.byKey(const Key('usage-note id-unused')), findsNothing);
    expect(find.byKey(const Key('account-usage-empty')), findsNothing);
    usage.selectHost('Laptop');
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('usage-account id-unused')), findsOneWidget);
  });

  testWidgets('the host\'s token totals for the same days are not said a second time, and a model\'s tokens stay', (tester) async {
    final host = _Host()
      ..rows['metered'] = _key(today: {'cost_micro_usd': 10000}, month: {'cost_micro_usd': 10000}, buckets: [
        _recorded('recorded_today', 'Recorded today (UTC)', 350),
        _recorded('recorded_30_days', 'Recorded, last 30 days', 350),
        _recorded('recorded_model_opus', 'Recorded, opus, last 30 days', 350),
      ]);
    await _pump(tester, await _controller(host, ['metered']));
    expect(find.byKey(const Key('account-usage recorded_today')), findsNothing);
    expect(find.byKey(const Key('account-usage recorded_30_days')), findsNothing);
    expect(find.byKey(const Key('account-usage recorded_model_opus')), findsOneWidget);
    expect(_value(tester, 'metered', 'today'), r'$0.01');
    expect(find.byType(LinearProgressIndicator), findsNothing);
  });

  testWidgets('a rate window a session heard stays beside the spending, with no failure said of it', (tester) async {
    final host = _Host()
      ..rows['metered'] = _key(today: {'cost_micro_usd': 1000000}, month: {'cost_micro_usd': 1000000})
      ..heard = [
        {
          'account': 'id-metered',
          'observed_at': _noon - 60,
          'buckets': [
            {'id': 'requests', 'label': 'Requests', 'unit': 'requests', 'used': 10, 'limit': 100, 'status': 'ok', 'source': 'response_headers', 'observed_at': _noon - 60},
          ],
        },
      ];
    await _pump(tester, await _controller(host, ['metered']));
    expect(_value(tester, 'metered', 'today'), r'$1.00');
    expect(find.byKey(const Key('account-usage requests')), findsOneWidget);
    expect(find.byKey(const Key('usage-failed id-metered')), findsNothing);
  });

  testWidgets('a read that fails after keeps the figures and says why', (tester) async {
    final host = _Host()..rows['metered'] = _key(today: {'cost_micro_usd': 1000000}, month: {'cost_micro_usd': 1000000});
    final usage = await _controller(host, ['metered']);
    await _pump(tester, usage);
    host.rows['metered'] = const ControlFailed(-32002, 'the key was refused');
    await usage.refresh();
    await tester.pumpAndSettle();
    expect(_value(tester, 'metered', 'today'), r'$1.00');
    expect(find.byKey(const Key('usage-failed id-metered')), findsOneWidget);
    expect(find.textContaining('the key was refused'), findsOneWidget);
  });

  testWidgets('the words are in Spanish when the app is', (tester) async {
    final host = _Host()..rows['metered'] = _key(month: {'cost_micro_usd': 2000000, 'unpriced_tokens': 500});
    await _pump(tester, await _controller(host, ['metered']), language: 'es');
    expect(find.text('Gastado a través de esta aplicación'), findsOneWidget);
    expect(find.text('Hoy (UTC)'), findsOneWidget);
    expect(find.text('Nada'), findsOneWidget);
    expect(_value(tester, 'metered', 'month'), '\$2.00\n+ 500 tokens sin precio');
  });

  group('the account\'s row in Accounts', () {
    /// Accounts with the key kind marked as one, as a host marks it, and a plan login beside it.
    Future<FakeAccountsHost> open(WidgetTester tester, void Function(FakeAccountsHost host) setUp) async {
      final host = FakeAccountsHost(accounts: [account('metered', id: 'id-metered'), account('work', kind: 'claude-login', id: 'id-work')]);
      final catalog = {...claudeCatalog};
      catalog['kinds'] = [
        for (final kind in claudeCatalog['kinds']! as List<Map<String, Object?>>) {...kind, if (kind['id'] == 'anthropic-api-key') 'key': true},
      ];
      host.catalogs['claude'] = catalog;
      setUp(host);
      final controller = AccountsController(host: host, config: () => const CanoaConfig(), change: (_) async {});
      tester.view
        ..physicalSize = const Size(900, 1400)
        ..devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(MaterialApp(home: Scaffold(body: SingleChildScrollView(child: AccountsSection(controller: controller)))));
      await tester.pumpAndSettle();
      return host;
    }

    Future<void> toggle(WidgetTester tester, String name) async {
      await tester.tap(find.byKey(Key('account-usage-toggle $name')));
      await tester.pumpAndSettle();
    }

    testWidgets('opened, a key says what it spent, and is asked of the host only then', (tester) async {
      final host = await open(tester, (host) => host.spending['metered'] = {'today_utc': {'cost_micro_usd': 250000}, 'last_30_days': {'unpriced_tokens': 900}});
      expect(host.spentAsked, isEmpty);
      await toggle(tester, 'metered');
      expect(host.spentAsked, ['metered']);
      expect(tester.widget<Text>(find.byKey(const Key('key-spent today'))).data, r'$0.25');
      expect(tester.widget<Text>(find.byKey(const Key('key-spent month'))).data, '900 tokens');
      expect(find.byKey(const Key('account-usage-empty')), findsNothing);
      // Closing asks nothing; opening again reads the figures anew.
      await toggle(tester, 'metered');
      host.spending['metered'] = {'today_utc': {'cost_micro_usd': 500000}, 'last_30_days': {'cost_micro_usd': 500000}};
      await toggle(tester, 'metered');
      expect(host.spentAsked, ['metered', 'metered']);
      expect(tester.widget<Text>(find.byKey(const Key('key-spent today'))).data, r'$0.50');
    });

    testWidgets('a key nothing was spent on says so, not that usage waits for a session', (tester) async {
      await open(tester, (host) => host.spending['metered'] = {'today_utc': <String, Object?>{}, 'last_30_days': <String, Object?>{}});
      await toggle(tester, 'metered');
      expect(find.text('Nothing spent yet'), findsOneWidget);
      expect(find.byKey(const Key('account-usage-empty')), findsNothing);
    });

    testWidgets('a plan login is not asked and says what it did before', (tester) async {
      final host = await open(tester, (_) {});
      await toggle(tester, 'work');
      expect(host.spentAsked, isEmpty);
      expect(find.byKey(const Key('account-usage-empty')), findsOneWidget);
    });

    testWidgets('a key whose read fails says why', (tester) async {
      await open(tester, (host) => host.spending['metered'] = const ControlFailed(-32001, 'this key may not read usage'));
      await toggle(tester, 'metered');
      expect(tester.widget<Text>(find.byKey(const Key('account-spent-failed metered'))).data, 'What it spent could not be read: this key may not read usage');
      expect(find.byKey(const Key('account-usage-empty')), findsNothing);
    });
  });

  testWidgets('golden: keys on the Usage page on the desktop', (tester) async {
    await _pump(tester, await _controller(_scene(), ['metered', 'unpriced', 'unused']), size: const Size(1280, 900));
    expect(tester.takeException(), isNull);
    await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/usage_key_spending_desktop.png'));
  });

  testWidgets('golden: keys on the Usage page on a phone', (tester) async {
    await _pump(tester, await _controller(_scene(), ['metered', 'unpriced', 'unused']), size: const Size(390, 844), index: false);
    expect(tester.takeException(), isNull);
    await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/usage_key_spending_phone.png'));
  });
}
