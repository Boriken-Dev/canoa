// Refresh on the Usage page reads the provider of every account again: the new reading replaces what a session heard days ago,
// and an account whose provider cannot be read says so beside the figures it still shows from an earlier reading.
import 'dart:async';

import 'package:canoa/accounts/accounts_controller.dart';
import 'package:canoa/config/canoa_config.dart';
import 'package:canoa/desktop/control_client.dart' show ControlFailed;
import 'package:canoa/usage/usage_model.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fixtures/fake_accounts.dart';

const _now = 1800000000;
const _twoDaysAgo = _now - 2 * 86400;

Map<String, Object?> _row(String id, int used, int at) => {
  'account': id,
  'supported': true,
  'observed_at': at,
  'buckets': [
    {
      'id': 'five_hour',
      'label': 'Session',
      'unit': 'permille',
      'used': used,
      'limit': 1000,
      'refill': {'kind': 'fixed_window', 'length': [18000, 0], 'resets_at': _now + 3600},
      'status': 'ok',
      'observed_at': at,
      'source': 'reported',
    },
  ],
};

final class _Host implements UsageSource, UsageReader {
  /// What sessions last heard, by identity: two days old.
  final heard = <String, Map<String, Object?>>{
    'id-a': _row('id-a', 100, _twoDaysAgo),
    'id-b': _row('id-b', 200, _twoDaysAgo),
  };

  /// What each provider says when read now, by name; an exception is a read that failed.
  final providers = <String, Object?>{};
  final refreshes = <bool>[];

  /// What a read waits for before it answers.
  Future<void>? held;

  @override
  String get name => 'Laptop';

  @override
  Future<List<Object?>> limits() async => heard.values.toList();

  @override
  Future<Object?> summary(Map<String, Object?> params) async => const {};

  @override
  Future<Object?> read(String name, {String? harness, bool refresh = false}) async {
    refreshes.add(refresh);
    await held;
    final answer = providers[name];
    if (answer is Exception) throw answer;
    return answer;
  }
}

int? _used(UsageController usage, String id) => usage.all.firstWhere((each) => each.id == id).report.buckets.first.used;

Future<(UsageController, _Host)> _open() async {
  final host = _Host();
  final accounts = AccountsController(
    host: FakeAccountsHost(accounts: [
      account('a', kind: 'claude-login', id: 'id-a'),
      account('b', kind: 'claude-login', id: 'id-b'),
    ]),
    config: () => const CanoaConfig(),
    change: (_) async {},
  );
  await accounts.refresh();
  return (UsageController(sources: [host], accounts: accounts, now: () => _now), host);
}

void main() {
  test('an account listed after the page asked is read once, as on a host that has just started', () async {
    final host = _Host()..heard.clear();
    host.providers['a'] = _row('id-a', 300, _now);
    final held = Completer<void>();
    host.held = held.future;
    final accounts = AccountsController(
      host: FakeAccountsHost(accounts: [account('a', kind: 'claude-login', id: 'id-a')]),
      config: () => const CanoaConfig(),
      change: (_) async {},
    );
    final usage = UsageController(sources: [host], accounts: accounts, now: () => _now);
    await usage.refresh(fresh: false);
    expect(usage.all, isEmpty);

    await accounts.refresh();
    expect(usage.all.single.asking, isTrue);
    held.complete();
    await pumpEventQueue();
    expect(_used(usage, 'id-a'), 300);
    expect(usage.all.single.asking, isFalse);
    expect(usage.loading, isFalse);

    await accounts.refresh();
    await pumpEventQueue();
    expect(host.refreshes, [false]);
  });

  test('refresh reads every account again and each new figure replaces the one from two days ago', () async {
    final (usage, host) = await _open();
    host.providers['a'] = _row('id-a', 300, _now);
    host.providers['b'] = _row('id-b', 400, _now);
    await usage.refresh();
    expect(_used(usage, 'id-a'), 300);
    expect(_used(usage, 'id-b'), 400);
    expect(host.refreshes, [true, true], reason: 'a refresh asks each provider anew, not the host\'s held answer');

    host.providers['a'] = _row('id-a', 350, _now + 60);
    host.providers['b'] = _row('id-b', 450, _now + 60);
    await usage.refresh();
    expect(_used(usage, 'id-a'), 350);
    expect(_used(usage, 'id-b'), 450);
    expect(host.refreshes.length, 4);
  });

  test('a reading of the same second as a session\'s report stands over it', () async {
    final (usage, host) = await _open();
    host.heard['id-a'] = _row('id-a', 100, _now);
    host.providers['a'] = _row('id-a', 300, _now);
    host.providers['b'] = _row('id-b', 400, _now);
    await usage.refresh();
    expect(_used(usage, 'id-a'), 300);
  });

  test('an account whose provider cannot be read says why and keeps the old figures marked with when they were read', () async {
    final (usage, host) = await _open();
    host.providers['a'] = _row('id-a', 300, _now);
    host.providers['b'] = const ControlFailed(-32002, 'Claude refused the login (status 401): renew it, then read again');
    await usage.refresh();
    final a = usage.all.firstWhere((each) => each.id == 'id-a');
    final b = usage.all.firstWhere((each) => each.id == 'id-b');
    expect(a.readFailure, isNull);
    expect(a.readAt, _now);
    expect(b.readFailure, contains('401'));
    expect(b.readAt, _twoDaysAgo, reason: 'the figures that show are the old ones, and say when they were read');
    expect(_used(usage, 'id-b'), 200);
  });

  test('opening the page lets the host answer from a reading a moment old, and only a refresh asks again', () async {
    final (usage, host) = await _open();
    host.providers['a'] = _row('id-a', 300, _now);
    host.providers['b'] = _row('id-b', 400, _now);
    await usage.refresh(fresh: false);
    expect(host.refreshes, [false, false]);
  });

  test('a provider that answers with no figures does not leave the old ones standing as current', () async {
    final (usage, host) = await _open();
    host.providers['a'] = _row('id-a', 300, _now);
    host.providers['b'] = {'supported': true, 'buckets': <Object?>[]};
    await usage.refresh();
    final b = usage.all.firstWhere((each) => each.id == 'id-b');
    expect(b.readFailure, isNotNull);
    expect(b.readAt, _twoDaysAgo);
    expect(usage.all.firstWhere((each) => each.id == 'id-a').readFailure, isNull);
  });
}
