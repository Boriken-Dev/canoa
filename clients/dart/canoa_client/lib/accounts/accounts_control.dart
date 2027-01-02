/// The host's non-interactive `accounts/*`, `pools/*` and `history/account` control methods, without Flutter.
library;

import '../control/control_client.dart';
import '../control/host_control.dart';
import '../providers/provider_catalog.dart';
import '../usage/key_spending.dart';
import 'account_models.dart';

/// Reads accounts, entries, pools and key spending over `@control`, and moves a conversation to another account.
/// Sign-in flows stay in the UI host (`AccountsHost`).
final class AccountsControl {
  AccountsControl(HostControl control) : _ready = (() => control.ready(wait: false));

  /// Borrows a control channel whose owner closes it.
  AccountsControl.connected(ControlClient client) : _ready = (() async => client);

  final Future<ControlClient> Function() _ready;

  Future<Object?> _call(String method, Map<String, Object?> params) async => (await _ready()).call(method, params);

  Future<List<AgentProvider>> providersLoaded() async {
    final result = await _call('providers/list', const {});
    final listed = result is Map ? result['providers'] : null;
    return [if (listed is List) for (final each in listed) ?AgentProvider.parse(each)];
  }

  Future<List<AccountProvider>> accountProviders() async {
    final result = await _call('accounts/providers', const {});
    final listed = result is Map ? result['providers'] : null;
    return [if (listed is List) for (final each in listed) ?AccountProvider.parse(each)];
  }

  Future<List<AccountInfo>> list() async {
    final result = await _call('accounts/list', const {});
    final accounts = result is Map ? result['accounts'] : null;
    return [if (accounts is List) for (final each in accounts) ?AccountInfo.parse(each)];
  }

  Future<KeySpending?> spent(String name) async {
    final result = await _call('usage/read', {'account': name});
    final row = result is Map ? result['account'] : null;
    return row is Map ? KeySpending.parse(row['through_canoa']) : null;
  }

  Future<void> remove(String name) async {
    await _call('accounts/remove', {'name': name});
  }

  Future<List<String>> vaults() async {
    final result = await _call('accounts/list', const {});
    final vaults = result is Map ? result['vaults'] : null;
    return [if (vaults is List) for (final each in vaults) if (each is String) each];
  }

  Future<void> keep(String name, {String? vault, String? item, int? usesAtOnce, bool sessionCopies = false}) async {
    await _call('accounts/keep', {
      'account': name,
      'vault': ?vault,
      'item': ?item,
      'uses_at_once': ?usesAtOnce,
      'session_copies': sessionCopies,
    });
  }

  Future<void> free(String name, String holder) async {
    await _call('accounts/free', {'account': name, 'holder': holder});
  }

  Future<AccountMove> moveSession({required String entry, required String session, required String cwd, String? from, required String to}) async =>
      AccountMove.parse(await _call('history/account', {
        'entry': entry,
        'session': session,
        'cwd': cwd,
        // The empty name is the login the agent has where it runs, which the host reads as null.
        if (from != null) 'from': from == machineLogin ? null : from,
        'to': to == machineLogin ? null : to,
      }));

  Future<List<AccountEntry>> entries() async {
    final result = await _call('accounts/entries', const {});
    final entries = result is Map ? result['entries'] : null;
    return [if (entries is List) for (final each in entries) ?AccountEntry.parse(each)];
  }

  Future<List<PoolInfo>> pools() async {
    final result = await _call('pools/list', const {});
    final pools = result is Map ? result['pools'] : null;
    return [if (pools is List) for (final each in pools) ?PoolInfo.parse(each)];
  }

  Future<void> setPool(String name, String standard, List<String> accounts) async {
    await _call('pools/set', {'name': name, 'standard': standard, 'accounts': accounts});
  }

  Future<void> removePool(String name) async {
    await _call('pools/remove', {'name': name});
  }

  Future<TurnAdvice> poolsTurn({
    required String entry,
    required String account,
    String? model,
    String? current,
    int? idleSeconds,
    String? lifetime,
    List<LimitHint> limited = const [],
  }) async {
    try {
      final result = await _call('pools/turn', {
        'entry': entry,
        'account': account,
        'model': ?model,
        'current': ?current,
        'idle_seconds': ?idleSeconds,
        'lifetime': ?lifetime,
        if (limited.isNotEmpty) 'limited': [for (final hit in limited) {'account': hit.account, 'resets_at': ?hit.resetsAt}],
      });
      return TurnAdvice.parse(result) ?? (throw StateError('the host did not say which account takes the turn'));
    } on ControlFailed catch (error) {
      // -32002 is a refusal: no account of the pool can take it. Any other failure is a host that cannot say.
      if (error.code == -32002) throw TurnRefused(error.message);
      rethrow;
    }
  }

  Future<bool> offer(String entry, List<String> accounts, {String? harness}) async {
    final answer = await _call('accounts/offer', {'entry': entry, 'accounts': accounts, 'harness': ?harness});
    return answer is Map && answer['restart'] == true;
  }
}
