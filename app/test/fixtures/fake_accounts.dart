// A host's accounts the tests control: its catalog, the accounts it lists, the sign-ins it was asked for (each driven by the test),
// and the sealed form a sign-in asks, bound by an in-process link's secret as the real one is.
import 'dart:typed_data';

import 'package:canoa/accounts/account_models.dart';
import 'package:canoa/accounts/accounts_host.dart';
import 'package:canoa/acp/link_secret.dart';
import 'package:canoa/providers/provider_catalog.dart';
import 'package:canoa_client/usage/key_spending.dart';
import 'providers_fixture.dart';
import 'package:coqui_acp/secret.dart';
import 'package:coqui_acp_chat/accounts.dart';
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart' show SecretCardEnvironment;

/// The 32 bytes the host and the app share on the link, fixed so both ends derive the same keys.
final Uint8List linkSecret = Uint8List.fromList(List<int>.generate(32, (i) => i + 9));

const claudeCatalog = {
  'harness': 'claude',
  'kinds': [
    {
      'id': 'claude-login',
      'provides': ['claude-code'],
      'title': 'Claude subscription',
      'rotates': true,
      'state_dir': true,
      'notices': ['A login on disk the agent\'s commands can read'],
    },
    {
      'id': 'anthropic-api-key',
      'provides': ['anthropic-api'],
      'title': 'Anthropic API key',
      'settings': {
        'type': 'object',
        'properties': {'base_url': {'type': 'string', 'title': 'Base URL'}},
      },
      'endpoints': [
        {'key': 'base_url', 'purpose': 'model_api', 'default': 'https://api.anthropic.com'},
      ],
    },
  ],
  'logins': [
    {
      'id': 'subscription',
      'title': 'Sign in with a Claude subscription',
      'description': 'Open a page, sign in, and paste the code it shows.',
      'produces': 'claude-login',
      'steps': ['open_url', 'paste_code'],
      'inputs': {
        'type': 'object',
        'properties': {
          'email': {'type': ['string', 'null'], 'title': 'Email', 'format': 'email', 'description': 'Filled in for you on the sign-in page.'},
        },
      },
    },
    {'id': 'api-key', 'title': 'Use an Anthropic API key', 'description': 'Paste an API key. It is checked, then kept encrypted.', 'produces': 'anthropic-api-key', 'steps': ['ask']},
    {
      'id': 'token-first',
      'title': 'Token first',
      'produces': 'claude-login',
      'inputs': {
        'type': 'object',
        'properties': {'token': {'type': 'string', 'title': 'Token', 'writeOnly': true, 'x-sensitive': true}},
      },
    },
    {
      'id': 'sso',
      'title': 'Single sign-on',
      'produces': 'claude-login',
      'inputs': {
        'type': 'object',
        'properties': {'email': {'type': 'string', 'title': 'Work email'}},
        'required': ['email'],
      },
    },
  ],
};

const keyForm = '{"type":"object","properties":{"api_key":{"type":"string","title":"API key","writeOnly":true,"x-sensitive":true}},"required":["api_key"]}';

String _secretForm(String field) =>
    '{"type":"object","properties":{"$field":{"type":"string","title":"$field","writeOnly":true,"x-sensitive":true}},"required":["$field"]}';

/// The app's half of the link binding, and the host's prover for it.
Future<({LinkSecretIdentity app, AcpSecretProver host, AcpSecretVerifier hostVerifier})> linkEnds() async {
  final app = await linkSecretIdentity(linkSecret);
  final key = await AcpLinkKey.derive(linkSecret);
  final host = AcpSecretProver.linked(key, AcpLinkRole.host);
  return (app: app, host: host, hostVerifier: AcpSecretVerifier(own: host.id, link: key, linkRole: AcpLinkRole.host));
}

/// The sealed request the host asks a sign-in's form with, and the environment the app checks and answers it with.
Future<(AcpSecretRequestParams, SecretCardEnvironment, AcpSecretReceiver)> keyRequest({
  String id = 'canoa-secret-1',
  String message = 'Anthropic API key',
  String? field,
}) async {
  final ends = await linkEnds();
  final now = DateTime.now().millisecondsSinceEpoch ~/ 1000;
  final context = AcpSecretContext(sessionId: 'accounts', requestId: id, message: message, schema: field == null ? keyForm : _secretForm(field));
  final receiver = await AcpSecretReceiver.create(AcpSecretMethod.request, context, ends.host, ends.app.identity.prover.id, now);
  ends.app.identity.verifier.trust(ends.app.host);
  final environment = SecretCardEnvironment(
    prover: ends.app.identity.prover, verifier: ends.app.identity.verifier, expected: ends.app.host, host: 'Canoa',
  );
  return (AcpSecretRequestParams(context: context, recipient: receiver.recipient), environment, receiver);
}

/// Codex as its provider says it: a browser sign-in that takes the address the browser ends on, and a device code.
const codexCatalog = {
  'harness': 'codex',
  'kinds': [
    {'id': 'codex-chatgpt', 'title': 'ChatGPT login', 'rotates': true, 'state_dir': true},
  ],
  'logins': [
    {'id': 'chatgpt', 'title': 'Sign in with ChatGPT', 'produces': 'codex-chatgpt', 'steps': ['open_url', 'paste_code'], 'remote': true},
    {'id': 'chatgpt-device', 'title': 'Sign in with ChatGPT by a code', 'produces': 'codex-chatgpt', 'steps': ['open_url', 'user_code'], 'remote': true},
  ],
};

/// OpenCode as its provider says it: a key for one provider (asked first which variable it is for), and the sign-in its own `auth.json`
/// keeps, which no method drives.
const opencodeCatalog = {
  'harness': 'opencode',
  'kinds': [
    {
      'id': 'opencode-login',
      'provides': ['opencode'],
      'title': 'OpenCode sign-in',
      'rotates': true,
      'state_dir': true,
      'notices': ['the login is kept in a file that what the agent runs can read'],
    },
    {
      'id': 'opencode-provider-key',
      'provides': ['opencode-key'],
      'title': 'OpenCode provider key',
      'state_dir': true,
      'settings': {
        'type': 'object',
        'properties': {
          'variable': {
            'type': 'string',
            'examples': ['OPENAI_API_KEY', 'GROQ_API_KEY'],
          },
        },
        'required': ['variable'],
      },
      'notices': ["the credential is in the environment of every program the agent runs, in the variable the account names, over the person's own value of it"],
    },
  ],
  'logins': [
    {
      'id': 'provider-key',
      'title': "A provider's key, kept by OpenCode",
      'description': 'Runs `opencode auth login` for a provider and types the key it asks for',
      'produces': 'opencode-login',
      'steps': ['ask'],
      'remote': true,
      'inputs': {
        'type': 'object',
        'properties': {
          'provider': {'type': 'string', 'title': 'Provider', 'examples': ['openrouter', 'openai']},
          'method': {'type': 'string', 'title': 'Login method', 'examples': ['Manually enter API Key']},
        },
        'required': ['provider'],
      },
    },
    {
      'id': 'provider-code',
      'title': 'Sign in with a code',
      'description': 'Runs `opencode auth login` for a provider that shows a page and a code to confirm there',
      'produces': 'opencode-login',
      'steps': ['open_url', 'user_code'],
      'remote': true,
      'inputs': {
        'type': 'object',
        'properties': {
          'provider': {'type': 'string', 'title': 'Provider', 'examples': ['github-copilot', 'openai']},
          'method': {'type': 'string', 'title': 'Login method', 'examples': ['ChatGPT Pro/Plus (headless)']},
        },
        'required': ['provider'],
      },
    },
    {
      'id': 'api-key',
      'title': 'Provider API key',
      'description': "Asks which environment variable the key goes in (a provider's own is suggested, any other name works) and then the key",
      'produces': 'opencode-provider-key',
      'steps': ['ask'],
      'remote': true,
      'inputs': {
        'type': 'object',
        'properties': {
          'variable': {'type': 'string', 'title': 'Variable', 'examples': ['OPENAI_API_KEY', 'GROQ_API_KEY']},
        },
        'required': ['variable'],
      },
    },
  ],
};

/// Pi as its provider says it: a provider's key whose variable names the API it is a key of (the kind lists no standard of its own),
/// and the sign-in its own `auth.json` keeps, which no method drives.
const piCatalog = {
  'harness': 'pi',
  'kinds': [
    {
      'id': 'pi-api-key',
      'provides': <String>[],
      'title': 'Pi provider key',
      'state_dir': true,
      'settings': {
        'type': 'object',
        'properties': {
          'variable': {
            'type': 'string',
            'examples': ['ANTHROPIC_API_KEY', 'OPENAI_API_KEY', 'GROQ_API_KEY'],
            'x-provides-by-value': {
              'ANTHROPIC_API_KEY': ['anthropic-api'],
              'OPENAI_API_KEY': ['openai-api'],
            },
          },
        },
        'required': ['variable'],
      },
      'notices': ['the credential is in the environment of every program the agent runs, in the variable the account names'],
    },
    {
      'id': 'pi-oauth',
      'provides': ['pi'],
      'title': 'Pi sign-in',
      'rotates': true,
      'state_dir': true,
      'notices': ['the login is kept in a file that what the agent runs can read'],
    },
  ],
  'logins': [
    {
      'id': 'api-key',
      'title': 'Provider API key',
      'description': 'Asks which environment variable the key goes in and then the key',
      'produces': 'pi-api-key',
      'steps': ['ask'],
      'remote': true,
      'inputs': {
        'type': 'object',
        'properties': {
          'variable': {'type': 'string', 'title': 'Variable', 'examples': ['ANTHROPIC_API_KEY', 'OPENAI_API_KEY', 'GROQ_API_KEY']},
        },
        'required': ['variable'],
      },
    },
  ],
};

final class FakeAccountsHost implements AccountsHost {
  FakeAccountsHost({List<AccountInfo>? accounts, List<AgentProvider>? providers})
    : accounts = accounts ?? [],
      providers = providers ?? providersOf(const ['claude', 'codex', 'opencode']);

  /// The agents the host says it has loaded; the three that make accounts unless a test says otherwise.
  final List<AgentProvider> providers;

  final List<AccountInfo> accounts;
  final catalogs = <String, Object?>{'claude': claudeCatalog, 'codex': codexCatalog, 'opencode': opencodeCatalog, 'pi': piCatalog};
  final signIns = <SignIn>[];
  final inputsGiven = <Map<String, Object?>>[];
  final removed = <String>[];

  /// The agent entries the host lists, and what it was asked to make each offer, in order.
  final List<AccountEntry> hostEntries = [];
  final offers = <(String, List<String>)>[];
  final offerHarness = <String, String?>{};
  int cancelled = 0;

  /// When set, a sign-in keeps running after its screen closes, and [underWay] lists the ones still running.
  bool keepRuns = false;
  String? removeRefusal;

  /// The pools the host lists, and what it was asked to make or remove; a refusal is what [setPool] and [removePool] throw.
  final List<PoolInfo> hostPools = [];
  final poolsSet = <(String, String, List<String>)>[];
  final poolsRemoved = <String>[];
  String? poolRefusal;

  /// What the host is asked for each turn, and what it answers: [turnAdvice] by what the session was started on (a pool or an
  /// account), a refusal, or a failure of the host that is not one.
  final turnAsks = <({String entry, String account, String? model, String? current, int? idleSeconds, String? lifetime, List<LimitHint> limited})>[];
  final turnAdvice = <String, TurnAdvice>{};
  String? turnRefusal;
  bool turnFails = false;

  /// The `through_canoa` of each key account's `usage/read`, by name, or what the read throws; the accounts asked, in order.
  final spending = <String, Object?>{};
  final spentAsked = <String>[];

  @override
  Future<KeySpending?> spent(String name) async {
    spentAsked.add(name);
    final held = spending[name];
    if (held is Exception) throw held;
    return KeySpending.parse(held);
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
    turnAsks.add((entry: entry, account: account, model: model, current: current, idleSeconds: idleSeconds, lifetime: lifetime, limited: limited));
    if (turnFails) throw StateError('the host cannot be asked');
    if (turnRefusal != null) throw TurnRefused(turnRefusal!);
    return turnAdvice[account] ?? TurnAdvice(account: current ?? account);
  }

  @override
  Future<List<PoolInfo>> pools() async => List.of(hostPools);

  @override
  Future<void> setPool(String name, String standard, List<String> accounts) async {
    if (poolRefusal != null) throw StateError(poolRefusal!);
    poolsSet.add((name, standard, List.of(accounts)));
    hostPools
      ..removeWhere((each) => each.name == name)
      ..insert(hostPools.where((each) => !each.automatic).length, PoolInfo(name: name, standard: standard, accounts: List.of(accounts)));
  }

  @override
  Future<void> removePool(String name) async {
    if (poolRefusal != null) throw StateError(poolRefusal!);
    poolsRemoved.add(name);
    hostPools.removeWhere((each) => each.name == name);
  }

  @override
  Future<List<AgentProvider>> providersLoaded() async => List.of(providers);

  /// The account providers that are no agent's: makers, which a test names when it wants some.
  final List<AccountProvider> makers = [];

  @override
  Future<List<AccountProvider>> accountProviders() async => [
    for (final each in providers)
      if (each.accounts != null) AccountProvider(AccountProviderInfo(id: each.accounts!.provider, title: each.accounts!.title), agent: each.id),
    ...makers,
  ];

  /// The catalog of a provider is kept under the agent's id, or the maker's own.
  @override
  Future<AccountCatalog> catalog(String provider) async {
    final key = catalogs.containsKey(provider) ? provider : provider.replaceAll('_accounts', '');
    return AccountCatalog.fromJson({...?(catalogs[key] as Map<String, Object?>?), 'provider': provider});
  }

  /// Lists the `local` account of every harness not in [signedOut], as the host does for a harness whose own login is there; a test
  /// of the picker's machine login sets it. Off, only the accounts given are listed.
  bool listsLogins = false;
  final signedOut = <String>{};

  @override
  Future<List<AccountInfo>> list() async => [
    ...accounts,
    if (listsLogins)
      for (final each in providers)
        if (!signedOut.contains(each.id) && !accounts.any((one) => one.automatic && one.agent == each.id)) harnessLogin(each.id),
  ];

  @override
  Future<List<AccountEntry>> entries() async => List.of(hostEntries);

  @override
  Future<bool> offer(String entry, List<String> accounts, {String? harness}) async {
    offers.add((entry, List.of(accounts)));
    offerHarness[entry] = harness;
    final at = hostEntries.indexWhere((each) => each.name == entry);
    if (at >= 0) {
      final one = hostEntries[at];
      hostEntries[at] = AccountEntry(name: one.name, harness: one.harness, accounts: List.of(accounts), open: one.open, accepts: one.accepts, usable: one.usable, pools: one.pools);
    }
    return unserved;
  }

  /// Whether the host answers an offer with an entry it does not serve before it starts again.
  bool unserved = false;

  /// The moves the app asked for, and what the host answers: nothing moved (accounts that share a folder), a new id for the
  /// conversation, or a refusal.
  final moves = <({String entry, String session, String cwd, String? from, String to})>[];
  AccountMove? moved;
  String? moveRefusal;

  @override
  Future<AccountMove> moveSession({required String entry, required String session, required String cwd, String? from, required String to}) async {
    moves.add((entry: entry, session: session, cwd: cwd, from: from, to: to));
    if (moveRefusal != null) throw StateError(moveRefusal!);
    return moved ?? AccountMove(moved: false, session: session);
  }

  @override
  Future<void> remove(String name) async {
    if (removeRefusal != null) throw StateError(removeRefusal!);
    removed.add(name);
    accounts.removeWhere((each) => each.name == name);
  }

  /// The vaults the host says keep logins, what it was asked to write of an account and whose holds it ended.
  List<String> hostVaults = const ['file', 'system'];
  final kept = <(String, {String? vault, String? item, int? usesAtOnce, bool sessionCopies})>[];
  final freed = <(String, String)>[];
  String? keepRefusal;

  @override
  Future<List<String>> vaults() async => hostVaults;

  @override
  Future<void> keep(String name, {String? vault, String? item, int? usesAtOnce, bool sessionCopies = false}) async {
    if (keepRefusal != null) throw StateError(keepRefusal!);
    kept.add((name, vault: vault, item: item, usesAtOnce: usesAtOnce, sessionCopies: sessionCopies));
  }

  @override
  Future<void> free(String name, String holder) async => freed.add((name, holder));

  @override
  Future<List<SignIn>> underWay() async => [if (keepRuns) for (final run in signIns) if (run.running) run];

  @override
  bool get keepsSignIns => keepRuns;

  @override
  SignIn begin({required String provider, required String name, String? method, Map<String, Object?> inputs = const {}, bool again = false, String? key}) {
    inputsGiven.add(inputs);
    final run = SignIn(provider: provider, name: name, method: method, again: again, key: key, onCancel: () => cancelled++);
    signIns.add(run);
    return run;
  }
}

/// An account as the host lists it. [harness] stands for the agent whose own provider made it, which it fits; a maker's account names
/// its [provider] and the agents it [fits] instead, and no agent.
AccountInfo account(
  String name, {
  String kind = 'anthropic-api-key',
  String state = 'signed in',
  String harness = 'claude',
  String? provider,
  List<String>? fits,
  String id = '',
  List<String> provides = const [],
  bool automatic = false,
  String? via,
  String? note,
  List<String> warnings = const [],
  String? route,
}) {
  final maker = provider != null;
  return AccountInfo.parse({
    'name': name,
    'provider': provider ?? '${harness}_accounts',
    if (!maker) 'agent': harness,
    'fits': fits ?? [harness],
    'kind': kind,
    'id': id.isEmpty ? 'id-$name' : id,
    'state': state,
    if (provides.isNotEmpty) 'types': provides,
    if (automatic) 'automatic': true,
    'via': ?via,
    'note': ?note,
    'route': ?route,
    if (warnings.isNotEmpty) 'warnings': warnings,
  })!;
}

/// The automatic account of [harness] as the host lists it: `local`, of the kind a login the harness has where it runs is, under an id
/// that names the harness.
AccountInfo harnessLogin(String harness, {String? via, String? note}) =>    account('local', kind: 'harness-login', state: 'signed in where it runs', harness: harness, id: 'local:$harness', automatic: true, via: via, note: note);
