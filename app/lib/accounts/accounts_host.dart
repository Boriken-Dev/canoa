import 'dart:async';
import 'dart:convert';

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
  /// account, which the sign-in carries. A sign-in already running for that name is that one, not a second.
  SignIn begin({required String provider, required String name, String? method, Map<String, Object?> inputs = const {}, bool again = false, String? key});

  /// The sign-ins this person has under way. Empty when none are kept to pick up.
  Future<List<SignIn>> underWay();

  /// Whether closing the screen that shows a sign-in leaves it running.
  bool get keepsSignIns;
}

/// The host's accounts over its control channel: management is local, so only this process's own link asks.
final class ControlAccountsHost implements AccountsHost {
  ControlAccountsHost(this._control, {DateTime Function()? now}) : _now = now ?? DateTime.now;

  final HostControl _control;
  final DateTime Function() _now;

  /// A sign-in this process is following, by the account's name, so a second start is not sent.
  final _byName = <String, _SignInRun>{};

  /// By the host's id, once the run has one.
  final _byId = <String, _SignInRun>{};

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
              {...login, 'unavailable': AppText.current('accounts.program_missing', {'name': title})}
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
  bool get keepsSignIns => true;

  @override
  Future<List<SignIn>> underWay() async {
    final client = await _control.open(wait: false);
    try {
      final result = await client.call('accounts/sign_ins');
      final running = <SignIn>[];
      for (final row in _signInRows(result)) {
        if (!_signInGoing(row['state'])) continue;
        final id = row['id'];
        final name = row['name'];
        if (id is! String || name is! String) continue;
        final known = _byId[id] ?? _byName[name];
        if (known != null && known.run.running) {
          running.add(known.run);
          continue;
        }
        final adopted = _SignInRun.adopted(this, row);
        adopted.hold(row);
        _byName[name] = adopted;
        _byId[id] = adopted;
        adopted.start();
        running.add(adopted.run);
      }
      return running;
    } finally {
      await client.close();
    }
  }

  @override
  SignIn begin({required String provider, required String name, String? method, Map<String, Object?> inputs = const {}, bool again = false, String? key}) {
    final found = _byName[name];
    if (found != null && found.run.running) return found.run;
    final run = _SignInRun(this, provider: provider, name: name, method: method, inputs: inputs, again: again, key: key);
    _byName[name] = run;
    run.start();
    return run.run;
  }

  Future<void> _cancel(String id) async {
    final client = await _control.open(wait: false);
    try {
      await client.call('accounts/sign_in_cancel', {'id': id});
    } on Object {
      // The host ends it when its link is gone for long enough. A cancel that could not be sent changes nothing here.
    } finally {
      await client.close();
    }
  }
}

/// One sign-in the host keeps. The link that follows it may end; the next one reads the row and does not start another.
final class _SignInRun {
  _SignInRun(
    this._host, {
    required this.provider,
    required this.name,
    required this.method,
    required this.inputs,
    required this.again,
    required this.key,
  }) {
    run = SignIn(provider: provider, name: name, method: method, again: again, key: key, onCancel: _personCancelled);
  }

  _SignInRun.adopted(ControlAccountsHost host, Map<String, Object?> row)
    : this(
        host,
        provider: row['provider'] is String ? row['provider'] as String : '',
        name: row['name'] is String ? row['name'] as String : '',
        method: row['method'] is String ? row['method'] as String : null,
        inputs: const {},
        again: row['again'] == true,
        key: null,
      );

  final ControlAccountsHost _host;
  final String provider, name;
  final String? method, key;
  final Map<String, Object?> inputs;
  final bool again;
  late final SignIn run;

  String _id = '';
  int _revision = -1;
  String? _askedKey;
  bool _started = false;
  bool _hostEnded = false;
  bool _sentCancel = false;
  bool _pendingCancel = false;
  ControlClient? _client;
  Map<String, Object?>? _held;

  void start() => unawaited(_loop());

  void hold(Map<String, Object?> row) {
    final id = row['id'];
    if (id is String && id.isNotEmpty) _id = id;
    _held = row;
    _started = true;
  }

  void _personCancelled() {
    if (_hostEnded || _sentCancel) return;
    if (_id.isEmpty) {
      _pendingCancel = true;
      return;
    }
    _sentCancel = true;
    unawaited(_host._cancel(_id));
  }

  /// The wait before a lost link is tried again, doubled up to the longest while the host stays away.
  static const _firstPause = Duration(milliseconds: 200);
  static const _longestPause = Duration(seconds: 5);

  Future<void> _loop() async {
    var pause = _firstPause;
    while (run.running) {
      final ControlClient client;
      try {
        client = await _host._control.open(wait: false);
      } on Object {
        if (!run.running) return;
        run.lost();
        await Future<void>.delayed(pause);
        pause = pause * 2 > _longestPause ? _longestPause : pause * 2;
        continue;
      }
      pause = _firstPause;
      _client = client;
      // Before the watch is asked, so a row the host sends as the watch begins is heard.
      final heard = client.pushes.listen(_pushed);
      try {
        if (!_started) await _begin(client);
        if (!run.running) return;
        _started = true;
        final held = _held;
        if (held != null) {
          _held = null;
          _show(held, snapshot: true);
        }
        final watched = await client.call('accounts/sign_ins', {'watch': true});
        for (final row in _signInRows(watched)) {
          if (_id.isEmpty && row['name'] == name && _signInGoing(row['state']) && row['id'] is String) {
            _id = row['id'] as String;
            _host._byId[_id] = this;
          }
          if (row['id'] == _id) _show(row, snapshot: true);
        }
        if (_pendingCancel && _id.isNotEmpty) {
          _pendingCancel = false;
          _sentCancel = true;
          unawaited(_host._cancel(_id));
        }
        await client.ended;
        if (run.running) run.lost();
      } on ControlFailed catch (error) {
        if (run.running) run.fail(_refusal(error));
        return;
      } on LinkEnded {
        if (run.running) run.lost();
      } finally {
        await heard.cancel();
        if (identical(_client, client)) _client = null;
        await client.close();
      }
    }
  }

  Future<void> _begin(ControlClient client) async {
    final listed = await client.call('accounts/sign_ins');
    final match = _signInRows(listed).where((row) => row['name'] == name && _signInGoing(row['state'])).firstOrNull;
    // Set before the start is sent: a link that dies as it is sent must not send a second one. The host returns the first row.
    final Object? row;
    if (match != null) {
      _started = true;
      row = match;
    } else {
      _started = true;
      row = await client.call(again ? 'accounts/login' : 'accounts/add', {
        'name': name,
        if (!again) 'provider': provider,
        'method': ?method,
        if (inputs.isNotEmpty) 'inputs': inputs,
      });
    }
    if (row is! Map || row['id'] is! String) {
      run.fail('the host did not say which sign-in it started');
      return;
    }
    final cast = row.cast<String, Object?>();
    _id = cast['id'] as String;
    _host._byId[_id] = this;
    _show(cast, snapshot: true);
  }

  void _pushed(ControlPush push) {
    if (push.method != 'accounts/sign_in') return;
    final row = push.params['sign_in'];
    if (row is! Map) return;
    final cast = row.cast<String, Object?>();
    if (_id.isEmpty || cast['id'] != _id) return;
    _show(cast, snapshot: false);
  }

  /// [snapshot] is a list just read. The same revision is shown again when the link had dropped, and skipped when it had not.
  void _show(Map<String, Object?> row, {required bool snapshot}) {
    final revision = row['revision'] is int ? row['revision'] as int : null;
    final newer = revision == null || revision > _revision;
    final lines = _said(row['lines']);
    final page = _page(row['page']);
    final reseat = !run.linked || !_prefix(run.said, lines);
    if (_terminal(row['state']) && run.running && (newer || snapshot)) {
      if (revision != null && newer) _revision = revision;
      _end(row);
      return;
    }
    if (!newer && !(snapshot && reseat)) return;
    if (revision != null && newer) _revision = revision;
    if (reseat) {
      _askedKey = null;
      run.restore(said: lines, page: page);
    } else if (newer) {
      for (final line in lines.skip(run.said.length)) {
        run.say(line);
      }
      if (page != null && !_samePage(run.page, page)) run.showPage(page);
    }
    _question(row['question']);
  }

  void _end(Map<String, Object?> row) {
    final state = row['state'];
    if (state == 'done') {
      final outcome = row['outcome'];
      final account = outcome is Map ? outcome['account'] : null;
      final made = account is Map && account['name'] is String ? account['name'] as String : null;
      run.done(made);
    } else if (state == 'failed') {
      run.fail(_why(row));
    } else if (state == 'cancelled') {
      _hostEnded = true;
      run.cancel();
    }
  }

  void _question(Object? question) {
    if (!run.running) return;
    if (question is! Map) {
      _askedKey = null;
      return;
    }
    final sealing = question['sealing'];
    final key = sealing is Map ? 'sealed:${_sealKey(sealing)}' : 'plain:${question['title']}:${_sealKey(question['schema'])}';
    if (key == _askedKey && run.asking != null) return;
    _askedKey = key;
    if (sealing is Map) {
      unawaited(_askSealed(key, sealing.cast<String, Object?>()));
    } else {
      final title = question['title'];
      final schema = question['schema'];
      if (title is! String || schema is! Map) return;
      unawaited(_askPlain(key, title, schema.cast<String, Object?>()));
    }
  }

  Future<void> _askSealed(String key, Map<String, Object?> sealing) async {
    final client = _client;
    if (client == null || client.over) return;
    final asked = await openSealedAsk(await client.linkSecrets(), sealing, () => _host._now().millisecondsSinceEpoch ~/ 1000);
    if (asked == null || _askedKey != key || !run.running) return;
    final reply = await run.ask(asked);
    if (reply == null || _askedKey != key || !run.running) return;
    await _answer(key, {'sealed': reply.toJson()});
  }

  Future<void> _askPlain(String key, String title, Map<String, Object?> schema) async {
    final reply = await run.ask(SignInFormAsk(title: title, schema: schema));
    if (reply == null || _askedKey != key || !run.running) return;
    await _answer(key, {'values': reply});
  }

  Future<void> _answer(String key, Map<String, Object?> answer) async {
    final client = _client;
    if (client == null || client.over || _id.isEmpty) {
      if (_askedKey == key) _askedKey = null;
      return;
    }
    try {
      await client.call('accounts/sign_in_answer', {'id': _id, 'answer': answer});
    } on LinkEnded {
      if (_askedKey == key) _askedKey = null;
    } on ControlFailed catch (error) {
      if (run.running) run.fail(_refusal(error));
    }
  }
}

bool _signInGoing(Object? state) => state == 'running' || state == 'waiting';

bool _terminal(Object? state) => state == 'done' || state == 'failed' || state == 'cancelled';

List<Map<String, Object?>> _signInRows(Object? result) {
  final listed = result is Map ? result['sign_ins'] : null;
  if (listed is! List) return const [];
  return [for (final each in listed) if (each is Map) each.cast<String, Object?>()];
}

List<String> _said(Object? lines) => [if (lines is List) for (final each in lines) if (each is String) each];

bool _prefix(List<String> had, List<String> next) {
  if (next.length < had.length) return false;
  for (var i = 0; i < had.length; i++) {
    if (had[i] != next[i]) return false;
  }
  return true;
}

/// The page's end is the absolute time the host sent. Counting it again from now would extend a code that has not moved.
SignInPage? _page(Object? json) {
  if (json is! Map || json['url'] is! String) return null;
  final code = json['user_code'];
  final ends = json['ends'];
  return SignInPage(
    url: json['url'] as String,
    userCode: code is String ? code : null,
    expiresAt: ends is int ? DateTime.fromMillisecondsSinceEpoch(ends) : null,
  );
}

bool _samePage(SignInPage? had, SignInPage next) =>
    had != null && had.url == next.url && had.userCode == next.userCode && had.expiresAt == next.expiresAt;

String _sealKey(Object? value) {
  try {
    return jsonEncode(value);
  } on Object {
    return '';
  }
}

String _why(Map<String, Object?> row) {
  final outcome = row['outcome'];
  final error = outcome is Map ? outcome['error'] : null;
  final message = error is Map ? error['message'] : null;
  return message is String && message.isNotEmpty ? message : AppText.current('accounts.sign_in_failed');
}

String _refusal(ControlFailed error) {
  const missingAddress = ' showed no address to open';
  final message = error.message;
  if (!message.endsWith(missingAddress)) return message;
  return AppText.current('accounts.no_address', {'name': message.substring(0, message.length - missingAddress.length)});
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
