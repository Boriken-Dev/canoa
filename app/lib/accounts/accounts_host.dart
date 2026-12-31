import 'dart:async';

import 'package:coqui_acp/secret.dart';
import 'package:coqui_acp_chat_ui/accounts.dart';

import '../acp/link_secret.dart';
import '../brand.dart';
import '../desktop/control_client.dart';
import '../desktop/host_control.dart';
import '../l10n/app_text.dart';
import '../providers/provider_catalog.dart';
import '../usage/key_spending.dart';
import 'account_models.dart';

/// What the app asks of the host about accounts. Nothing it returns holds a credential.
abstract interface class AccountsHost {
  /// The agents the host has loaded: which have accounts to add, and what each is called and looks like.
  Future<List<AgentProvider>> providersLoaded();

  /// The account providers the host carries.
  Future<List<AccountProvider>> accountProviders();

  /// The kinds and sign-in methods of the account provider [provider], and no other provider's.
  Future<AccountCatalog> catalog(String provider);

  /// The accounts in canoa.cfg, as the host reads them now.
  Future<List<AccountInfo>> list();

  /// What went through the host on the key account [name]: the `through_canoa` member of its `usage/read` row, or null when the
  /// row has none, as one whose provider reports an allowance window.
  Future<KeySpending?> spent(String name);

  /// Forgets an account's stored credential and its place, and takes it out of canoa.cfg.
  Future<void> remove(String name);

  /// The vaults of the host that can keep an account's login: names of `[secrets.providers]`.
  Future<List<String>> vaults();

  /// Writes where the login of the account [name] is kept and who may use it together; what is null is taken out of canoa.cfg.
  Future<void> keep(String name, {String? vault, String? item, int? usesAtOnce, bool sessionCopies = false});

  /// Ends the hold [holder] of the login of the account [name], whoever has it.
  Future<void> free(String name, String holder);

  /// The agent entries of the host that run a provider with accounts, and the accounts each offers.
  Future<List<AccountEntry>> entries();

  /// The pools of the host: the person's own, then the host's `any-<standard>` ones.
  Future<List<PoolInfo>> pools();

  /// Makes the pool [name], or changes it to hold exactly [accounts], in that order, all providing [standard]. The host refuses an
  /// account that does not, in words that name it; it writes canoa.cfg and serves the pool when it starts again.
  Future<void> setPool(String name, String standard, List<String> accounts);

  /// Takes the pool [name] out of canoa.cfg; the host refuses while an entry offers it.
  Future<void> removePool(String name);

  /// Which account the next turn of a session of [entry] runs on. [account] is what the session was started on (a pool, whose accounts
  /// are taken in turn, or one account), [current] the account it runs on now, [idleSeconds] how long ago its last turn ended (null
  /// for one that has had none), [lifetime] its prompt cache (`default`, `off`, `short` or `long`) and [limited] the limits the client
  /// heard of. Throws [TurnRefused] when no account of the pool has usage left.
  Future<TurnAdvice> poolsTurn({
    required String entry,
    required String account,
    String? model,
    String? current,
    int? idleSeconds,
    String? lifetime,
    List<LimitHint> limited = const [],
  });

  /// Makes the entry [entry] offer exactly [accounts], in that order, in the host's canoa.cfg, which the host alone writes. An entry
  /// it does not have is made when [harness] says what it runs. The next session on the entry has them; true when the host does not
  /// serve the entry yet and has to start again to.
  Future<bool> offer(String entry, List<String> accounts, {String? harness});

  /// Carries the conversation [session] of [entry], which worked in [cwd], from the account [from] (the entry's first when null)
  /// to [to]: nothing when the accounts keep their conversations in one place, else through the provider's own export and import.
  /// [machineLogin] for either is the login the agent has where it runs.
  Future<AccountMove> moveSession({required String entry, required String session, required String cwd, String? from, required String to});

  /// Signs in by [method] and makes the account [name], or signs in again to it when [again]. [key] is the caller's mark of the
  /// account, which the sign-in carries.
  SignIn begin({required String provider, required String name, String? method, Map<String, Object?> inputs = const {}, bool again = false, String? key});
}

/// How long a sign-in may wait for the person: the host gives up on a question after four minutes.
const Duration signInWait = Duration(minutes: 11);

/// The host's accounts over its control channel: management is local, so only this process's own link asks.
final class ControlAccountsHost implements AccountsHost {
  ControlAccountsHost(this._control, {DateTime Function()? now}) : _now = now ?? DateTime.now;

  final HostControl _control;
  final DateTime Function() _now;

  Future<Object?> _call(String method, Map<String, Object?> params) async =>
      (await _control.ready(wait: false)).call(method, params);

  @override
  Future<List<AgentProvider>> providersLoaded() async {
    final result = await _call('providers/list', const {});
    final listed = result is Map ? result['providers'] : null;
    return [if (listed is List) for (final each in listed) ?AgentProvider.parse(each)];
  }

  @override
  Future<List<AccountProvider>> accountProviders() async {
    final result = await _call('accounts/providers', const {});
    final listed = result is Map ? result['providers'] : null;
    return [if (listed is List) for (final each in listed) ?AccountProvider.parse(each)];
  }

  @override
  Future<AccountCatalog> catalog(String provider) async {
    final result = await _call('accounts/catalog', {'provider': provider});
    if (result case {'logins': final List logins}) {
      return AccountCatalog.fromJson({
        ...result as Map,
        'logins': [
          for (final login in logins)
            if (login case {'missing_program': final String title})
              {...login, 'unavailable':AppText.current('accounts.program_missing', {'name': title})}
            else
              login,
        ],
      });
    }
    return AccountCatalog.fromJson(result);
  }

  @override
  Future<List<AccountInfo>> list() async {
    final result = await _call('accounts/list', const {});
    final accounts = result is Map ? result['accounts'] : null;
    return [if (accounts is List) for (final each in accounts) ?AccountInfo.parse(each)];
  }

  @override
  Future<KeySpending?> spent(String name) async {
    final result = await _call('usage/read', {'account': name});
    final row = result is Map ? result['account'] : null;
    return row is Map ? KeySpending.parse(row['through_canoa']) : null;
  }

  @override
  Future<void> remove(String name) async {
    await _call('accounts/remove', {'name': name});
  }

  @override
  Future<List<String>> vaults() async {
    final result = await _call('accounts/list', const {});
    final vaults = result is Map ? result['vaults'] : null;
    return [if (vaults is List) for (final each in vaults) if (each is String) each];
  }

  @override
  Future<void> keep(String name, {String? vault, String? item, int? usesAtOnce, bool sessionCopies = false}) async {
    await _call('accounts/keep', {
      'account': name,
      'vault': ?vault,
      'item': ?item,
      'uses_at_once': ?usesAtOnce,
      'session_copies': sessionCopies,
    });
  }

  @override
  Future<void> free(String name, String holder) async {
    await _call('accounts/free', {'account': name, 'holder': holder});
  }

  @override
  Future<AccountMove> moveSession({required String entry, required String session, required String cwd, String? from, required String to}) async =>
      AccountMove.parse(await _call('history/account', {
        'entry': entry,
        'session': session,
        'cwd': cwd,
        // The empty name is the login the agent has where it runs, which the host reads as null.
        if (from != null) 'from': from == machineLogin ? null : from,
        'to': to == machineLogin ? null : to,
      }));

  @override
  Future<List<AccountEntry>> entries() async {
    final result = await _call('accounts/entries', const {});
    final entries = result is Map ? result['entries'] : null;
    return [if (entries is List) for (final each in entries) ?AccountEntry.parse(each)];
  }

  @override
  Future<List<PoolInfo>> pools() async {
    final result = await _call('pools/list', const {});
    final pools = result is Map ? result['pools'] : null;
    return [if (pools is List) for (final each in pools) ?PoolInfo.parse(each)];
  }

  @override
  Future<void> setPool(String name, String standard, List<String> accounts) async {
    await _call('pools/set', {'name': name, 'standard': standard, 'accounts': accounts});
  }

  @override
  Future<void> removePool(String name) async {
    await _call('pools/remove', {'name': name});
  }

  @override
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

  @override
  Future<bool> offer(String entry, List<String> accounts, {String? harness}) async {
    final answer = await _call('accounts/offer', {'entry': entry, 'accounts': accounts, 'harness': ?harness});
    return answer is Map && answer['restart'] == true;
  }

  @override
  SignIn begin({required String provider, required String name, String? method, Map<String, Object?> inputs = const {}, bool again = false, String? key}) {
    ControlClient? client;
    final run = SignIn(provider: provider, name: name, method: method, again: again, key: key, onCancel: () => unawaited(client?.close()));
    unawaited(() async {
      try {
        // A link of its own: closing it is how the host is told to stop.
        client = await _control.open(wait: false);
        if (!run.running) return;
        final secrets = await client!.linkSecrets();
        final result = await client!.call(
          again ? 'accounts/login' : 'accounts/add',
          {'name': name, if (!again) 'provider': provider, 'method': ?method, if (inputs.isNotEmpty) 'inputs': inputs},
          ControlListener(
            onNotification: (method, params) => _heard(run, method, params),
            onRequest: (method, params) => _asked(run, secrets, method, params),
          ),
          signInWait,
        );
        final made = result is Map && result['account'] is Map
            ? AccountInfo.parse({...(result['account'] as Map).cast<String, Object?>(), 'state': 'signed in'})
            : null;
        if (made == null) {
          run.fail('the host did not say which account it made');
        } else {
          run.done(made.name);
        }
      } on ControlFailed catch (error) {
        const missingAddress = ' showed no address to open';
        final message = error.message;
        run.fail(message.endsWith(missingAddress)
            ? AppText.current('accounts.no_address', {'name': message.substring(0, message.length - missingAddress.length)})
            : message);
      } on Object catch (error) {
        // A cancel closes the link, which ends the request with an error that is not news.
        if (run.running) run.fail('$error');
      } finally {
        unawaited(client?.close());
      }
    }());
    return run;
  }

  void _heard(SignIn run, String method, Map<String, Object?> params) {
    if (method != 'accounts/progress') return;
    if (params['say'] case final String text when text.isNotEmpty) run.say(text);
    if (SignInPage.fromJson(params['open_url'], now: _now()) case final page?) run.showPage(page);
  }

  Future<Object?> _asked(SignIn run, LinkSecretIdentity? secrets, String method, Map<String, Object?> params) async {
    if (method != acpSecretRequestMethod) throw StateError('the caller answers no $method');
    final asked = await openSealedAsk(secrets, params, () => _now().millisecondsSinceEpoch ~/ 1000);
    if (asked == null) return const AcpSecretCancelled().toJson();
    // No reply means the sign-in no longer asks: it ended, or another form replaced this one.
    return (await run.ask(asked) ?? const AcpSecretCancelled()).toJson();
  }
}

/// Checks a form the host sealed to the key this link was proved by and readies the app's answer to it: what the person types is
/// sealed to the host and goes nowhere else. Null, which answers the host with a cancel, where the link has no secret to bind by
/// (nothing is asked) or the request is not bound to the host this link proved (it is never drawn as a form). A sign-in and a
/// program install put their questions to the person this way and no other.
Future<SealedSignInAsk?> openSealedAsk(LinkSecretIdentity? secrets, Map<String, Object?> params, int Function() seconds) async {
  if (secrets == null) return null;
  final request = AcpSecretRequestParams.fromJson(params);
  secrets.identity.verifier.trust(secrets.host);
  final environment = SecretCardEnvironment(
    prover: secrets.identity.prover,
    verifier: secrets.identity.verifier,
    expected: secrets.host,
    host: Brand.name,
    now: seconds,
  );
  try {
    await environment.verifier.collector(environment.expected, AcpSecretMethod.request, request.context, request.recipient, environment.seconds);
  } on AcpSecretException {
    return null;
  }
  return SealedSignInAsk(request, environment);
}
