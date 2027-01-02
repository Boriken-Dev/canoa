import 'dart:async';
import 'dart:convert';

import 'package:canoa_client/accounts/account_models.dart';
import 'package:canoa_client/accounts/accounts_control.dart';
import 'package:canoa_client/control/control_client.dart';
import 'package:canoa_client/control/host_link.dart';
import 'package:canoa_client/roles/role_models.dart';
import 'package:canoa_client/roles/roles_host.dart';
import 'package:canoa_client/usage/limit_models.dart';
import 'package:canoa_client/usage/usage_host.dart';
import 'package:coqui_acp_chat/coqui_acp_chat.dart' show UsageBucket, UsageCoverage, UsageRefill, UsageReport;
import 'package:test/test.dart';

final class _FakeLink implements HostLink {
  final _incoming = StreamController<String>.broadcast();
  final calls = <(String method, Map<String, Object?> params)>[];
  final Map<String, Object? Function(Map<String, Object?> params)> handlers = {};

  @override
  Stream<String> get messages => _incoming.stream;

  @override
  Future<void> send(String message) async {
    final decoded = jsonDecode(message) as Map<String, Object?>;
    final id = decoded['id'];
    final method = decoded['method'] as String;
    final params = (decoded['params'] as Map?)?.cast<String, Object?>() ?? const <String, Object?>{};
    calls.add((method, params));
    final handler = handlers[method];
    if (handler == null) {
      _incoming.add(jsonEncode({'jsonrpc': '2.0', 'id': id, 'error': {'code': -32601, 'message': 'no such method'}}));
      return;
    }
    try {
      final result = handler(params);
      _incoming.add(jsonEncode({'jsonrpc': '2.0', 'id': id, 'result': result}));
    } on ControlFailed catch (error) {
      _incoming.add(jsonEncode({'jsonrpc': '2.0', 'id': id, 'error': {'code': error.code, 'message': error.message}}));
    }
  }

  void push(String method, Map<String, Object?> params) {
    _incoming.add(jsonEncode({'jsonrpc': '2.0', 'method': method, 'params': params}));
  }

  @override
  Future<void> close() => _incoming.close();
}

void main() {
  group('roles models and ControlRolesHost.connected', () {
    test('parses roles/list, roles/resolve, roles/served and pushes', () async {
      final link = _FakeLink();
      final control = ControlClient(link);
      final host = ControlRolesHost.connected(control);
      addTearDown(() async {
        host.dispose();
        await control.close();
      });

      link.handlers['roles/list'] = (_) => {
        'roles': [
          {
            'name': 'planner',
            'title': 'Planner',
            'strategy': ['priority', 'headroom'],
            'handover': 'ask',
            'serving': 'claude/work/opus',
            'members': [
              {'id': 'claude/work/opus', 'agent': 'claude', 'account': 'work', 'model': 'opus', 'serving': true},
              {
                'id': 'codex/personal/gpt-5',
                'agent': 'codex',
                'account': 'personal',
                'model': 'gpt-5',
                'why_not': {'member': 'codex/personal/gpt-5', 'why': 'five-hour window used up', 'until': 1700003600, 'allowance': true},
              },
            ],
          },
        ],
        'limits': {'max_asks': {'default': 5, 'least': 0, 'most': 20}},
      };
      link.handlers['roles/resolve'] = (p) => {
        'role': p['role'],
        'member': {'id': 'claude/work/opus', 'agent': 'claude', 'account': 'work', 'model': 'opus'},
        'why': 'start',
        'usage_known': true,
      };
      link.handlers['roles/served'] = (_) => {
        'turns': [
          {'role': 'planner', 'member': 'claude/work/opus', 'agent': 'claude', 'account': 'work', 'model': 'opus'},
        ],
      };
      link.handlers['roles/bind'] = (_) => {'bound': true};
      link.handlers['roles/unbind'] = (_) => {'unbound': true};
      link.handlers['roles/continue'] = (_) => {'continued': true};

      final listed = await host.list();
      expect(listed.roles, hasLength(1));
      expect(listed.roles.single.label, 'Planner');
      expect(listed.roles.single.servingMember?.id, 'claude/work/opus');
      expect(listed.roles.single.members[1].whyNot?.why, 'five-hour window used up');
      expect(listed.limits['max_asks']?.byDefault, 5);

      final resolved = await host.resolve('planner');
      expect(resolved.member.agent, 'claude');
      expect(resolved.member.account, 'work');

      final served = await host.served('claude', 's1');
      expect(served.role, 'planner');
      expect(served.member?.id, 'claude/work/opus');

      await host.bind(role: 'planner', member: 'claude/work/opus', entry: 'claude', session: 's1', cwd: '/tmp');
      await host.continueMove('s1');
      await host.unbind(entry: 'claude', session: 's1');

      final movedFuture = host.moves.first;
      final askFuture = host.asks.first;
      final withdrawnFuture = host.withdrawn.first;
      // Allow broadcast listeners to attach to control.pushes.
      await Future<void>.delayed(Duration.zero);

      link.push('roles/moved', {
        'role': 'planner',
        'from': {'entry': 'claude', 'session': 's1'},
        'to': {'entry': 'codex', 'session': 's2'},
        'member': {'entry': 'codex', 'account': 'personal', 'model': 'gpt-5'},
        'losses': [{'kind': 'thinking', 'count': 2}],
      });
      link.push('roles/ask', {
        'role': 'planner',
        'from': {'entry': 'claude', 'session': 's1'},
        'to': {'entry': 'codex', 'model': 'gpt-5'},
        'reason': 'five-hour window used up',
      });
      link.push('roles/withdrawn', {
        'from': {'entry': 'claude', 'session': 's1'},
      });

      final moved = await movedFuture;
      expect(moved.to.entry, 'codex');
      expect(moved.losses.single.kind, 'thinking');
      expect(moved.losses.single.count, 2);

      final ask = await askFuture;
      expect(ask.to.entry, 'codex');
      expect(ask.reason, 'five-hour window used up');

      final withdrawn = await withdrawnFuture;
      expect(withdrawn.entry, 'claude');
      expect(withdrawn.session, 's1');
    });

    test('roles/resolve translates -32002 to RoleRefused', () async {
      final link = _FakeLink()
        ..handlers['roles/resolve'] = (_) => throw const ControlFailed(-32002, 'all members used up');
      final control = ControlClient(link);
      final host = ControlRolesHost.connected(control);
      addTearDown(() async {
        host.dispose();
        await control.close();
      });
      await expectLater(host.resolve('planner'), throwsA(isA<RoleRefused>().having((e) => e.message, 'message', 'all members used up')));
    });
  });

  group('usage models, warning rules, and ControlUsageSource.connected', () {
    test('UsageRow strips recorded totals when through_canoa is present', () {
      final row = UsageRow.parse({
        'observed_at': 1000,
        'supported': false,
        'through_canoa': {
          'today_utc': {'cost_micro_usd': 1250000},
          'last_30_days': {'cost_micro_usd': 5000000, 'unpriced_tokens': 400},
        },
        'buckets': [
          {'id': 'recorded_today', 'source': 'recorded', 'unit': 'tokens', 'used': 100},
          {'id': 'recorded_30_days', 'source': 'recorded', 'unit': 'tokens', 'used': 500},
          {'id': 'recorded_model_opus', 'source': 'recorded', 'unit': 'tokens', 'used': 500},
        ],
      }, accountId: 'id-key')!;
      expect(row.id, 'id-key');
      expect(row.spent?.today.costMicroUsd, 1250000);
      expect(row.spent?.last30Days.unpricedTokens, 400);
      expect(row.report.buckets.map((b) => b.id), ['recorded_model_opus']);
    });

    test('accountDisplayName matches app naming for named, automatic, and env-key accounts', () {
      const named = AccountInfo(name: 'work', provider: 'claude', kind: 'claude-login', id: 'id-work');
      const local = AccountInfo(name: 'local', provider: 'claude', kind: 'local', id: 'local:claude', automatic: true);
      const env = AccountInfo(name: 'local', provider: 'claude', kind: 'local', id: 'local:claude', automatic: true, via: 'environment key (ANTHROPIC_API_KEY)');
      expect(accountDisplayName(named, machineLoginLabel: "This machine's login"), 'work');
      expect(accountDisplayName(local, machineLoginLabel: "This machine's login"), "This machine's login");
      expect(accountDisplayName(env, machineLoginLabel: "This machine's login"), 'Environment key (ANTHROPIC_API_KEY)');
    });

    test('warnPermilleFromConfig, bucketWarnLevel, tightestBucket, lowAllowanceBucket, and percentLeftOf', () {
      expect(warnPermilleFromConfig(null), defaultWarnPermille);
      expect(warnPermilleFromConfig({'warn_permille': 650}), 650);
      expect(warnPermilleFromConfig({'warn_permille': 0}), defaultWarnPermille);
      expect(warnPermilleFromConfig({'warn_permille': 1500}), defaultWarnPermille);

      const now = 10000;
      final calm = UsageBucket(id: 'week', label: 'Weekly', used: 700, limit: 1000, refill: const UsageRefill('fixed_window', resetsAt: now + 3600));
      final low = UsageBucket(id: 'five', label: '5-hour', used: 850, limit: 1000, refill: const UsageRefill('fixed_window', resetsAt: now + 3600));
      final past = UsageBucket(id: 'old', label: 'Old', used: 990, limit: 1000, refill: const UsageRefill('fixed_window', resetsAt: now - 10));
      final onlyOpus = UsageBucket(id: 'opus', label: 'Opus', used: 950, limit: 1000, models: const UsageCoverage('only', ['opus']));

      expect(bucketWarnLevel(calm, now), UsageWarnLevel.calm);
      expect(bucketWarnLevel(calm, now, warnPermille: 650), UsageWarnLevel.warn);
      expect(bucketWarnLevel(low, now), UsageWarnLevel.warn);
      expect(bucketWarnLevel(past, now), UsageWarnLevel.calm);

      final report = UsageReport(supported: true, buckets: [calm, past, onlyOpus]);
      expect(lowAllowanceBucket(report, now, model: 'sonnet'), isNull);
      expect(lowAllowanceBucket(report, now, model: 'opus')?.id, 'opus');
      expect(lowAllowanceBucket(UsageReport(supported: true, buckets: [calm, low]), now)?.id, 'five');

      expect(percentLeftOf(0), 0);
      expect(percentLeftOf(1), 1);
      expect(percentLeftOf(999), 99);
      expect(percentLeftOf(1000), 100);
      expect(formatDollars(500), r'$0.0005');
      expect(formatDollars(1250000), r'$1.25');
      expect(formatGroupedDigits(1234567), '1,234,567');
    });

    test('ControlUsageSource.connected and AccountsControl.connected call control methods', () async {
      final link = _FakeLink();
      final control = ControlClient(link);
      final usage = ControlUsageSource.connected('This host', control);
      final accounts = AccountsControl.connected(control);
      addTearDown(control.close);

      link.handlers['usage/limits'] = (_) => {'accounts': [{'account': 'id-w', 'buckets': []}]};
      link.handlers['usage/read'] = (p) => {'account': {'account': p['account'], 'supported': true, 'buckets': []}};
      link.handlers['accounts/list'] = (_) => {
        'accounts': [
          {'name': 'work', 'provider': 'claude', 'kind': 'claude-login', 'id': 'id-w', 'state': 'signed in', 'fits': ['claude']},
        ],
        'vaults': ['system'],
      };
      link.handlers['accounts/entries'] = (_) => {
        'entries': [
          {'name': 'claude', 'harness': 'claude', 'accounts': ['work'], 'open': true, 'accepts': ['claude-code'], 'usable': ['work']},
        ],
      };
      link.handlers['history/account'] = (p) => {'moved': true, 'session': 's-new', 'via': 'provider'};

      expect(await usage.limits(), hasLength(1));
      expect(await usage.read('work', refresh: true), isA<Map>());
      expect((await accounts.list()).single.name, 'work');
      expect((await accounts.entries()).single.harness, 'claude');
      final moved = await accounts.moveSession(entry: 'claude', session: 's1', cwd: '/tmp', from: machineLogin, to: 'work');
      expect(moved.moved, isTrue);
      expect(moved.session, 's-new');
      expect(link.calls.last.$2['from'], isNull);
    });

    test('LimitRow parses limits/state rows', () {
      final row = LimitRow.fromJson({
        'name': 'weekly-cap',
        'scope': 'account',
        'name_of_scope': 'work',
        'figure': {'kind': 'bucket', 'used': 850, 'limit': 1000, 'permille': 850, 'bucket': 'weekly'},
        'state': 'warn',
        'warn_permille': 800,
        'stop_permille': 950,
      });
      expect(row.scope, LimitScope.account);
      expect(row.state, LimitState.warn);
      expect(row.permille, 850);
    });
  });
}
