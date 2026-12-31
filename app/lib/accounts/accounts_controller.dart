import 'dart:async';

import 'package:coqui_acp_chat/accounts.dart';
import 'package:coqui_acp_chat/coqui_acp_chat.dart' show UsageReport;
import 'package:flutter/foundation.dart';

import '../brand.dart';
import '../config/canoa_config.dart';
import '../desktop/control_client.dart' show hostWords, linkEnded;
import '../providers/provider_catalog.dart';
import '../roles/roles_controller.dart';
import '../usage/key_spending.dart';
import 'account_models.dart';
import 'accounts_host.dart';

/// Takes the configuration after an account was made or removed, writes it and has the host serve it: the app's own writer.
typedef ChangeAccountConfig = Future<void> Function(CanoaConfig Function(CanoaConfig config) edit);

/// The accounts Settings lists and the composer offers: what the host says of each, the kinds of each provider, which entries
/// offer which, and what a session holds. It is what the shared account screens ask to add an account and to sign in to one again.
class AccountsController extends ChangeNotifier implements SignInHost {
  AccountsController({
    required this.host,
    required this.config,
    required this.change,
    this.restart,
    this.usage,
    this.usageHeard,
    this.holder,
    this.hostIsHere = true,
    this.roles,
  }) {
    usageHeard?.addListener(_heardUsage);
  }

  /// Tells when what [usage] answers has changed, which a page that shows it draws again for.
  final Listenable? usageHeard;

  void _heardUsage() {
    if (!_disposed) notifyListeners();
  }

  final AccountsHost host;

  /// The host's roles, which Settings lists beside the pools; null where the app has none.
  final RolesController? roles;

  /// The configuration as the app holds it now: which entries offer which accounts is read from it.
  final CanoaConfig Function() config;

  /// Writes a change to canoa.cfg (an entry offering an account) and restarts the host so it serves it.
  final ChangeAccountConfig change;

  /// Has the host serve what it just wrote about pools, which it reads when it starts; the person is asked first. Null where the
  /// app cannot start that host.
  final Future<void> Function()? restart;

  /// What the sessions on an account have last heard of its allowances, by the account's id.
  final UsageReport? Function(String accountId)? usage;

  /// Whether the person is at the host's computer. Where they are not, a sign-in that comes back to the host's loopback reaches
  /// nothing: a device code is chosen first, and a method that works only there is greyed.
  final bool hostIsHere;

  /// The title of the open session that runs on [account], or null when none does.
  final String? Function(String account)? holder;


  /// What the host last said it has loaded; null until it has, when what the app already knows of the host's agents stands in.
  List<AgentProvider>? _agents;
  List<AccountInfo> _accounts = const [];
  List<AccountInfo> _logins = const [];
  List<AccountEntry> _entries = const [];
  List<PoolInfo> _pools = const [];
  final _catalogs = <String, AccountCatalog>{};
  List<AccountProvider>? _accountProviders;
  String? _problem;
  bool _loading = false;
  bool _disposed = false;

  /// The accounts canoa.cfg names, which are the ones to offer, sign in again to and remove.
  List<AccountInfo> get accounts => _accounts;

  /// The automatic `local` account of each harness that has a login of its own: the host lists them with the rest, and they are kept
  /// apart because nothing is offered, signed in again or removed for them. One per harness; its [AccountInfo.id] tells them apart.
  List<AccountInfo> get logins => _logins;

  /// Every account the host lists, the ones that are canoa.cfg's first: what has usage to show.
  List<AccountInfo> get listed => [..._accounts, ..._logins];

  /// The pools of the host, the person's own first and then its own `any-<standard>` ones.
  List<PoolInfo> get pools => [for (final each in _pools) if (each.listable) each];

  /// The agent entries the host lists, which a built-in source is one of before canoa.cfg names it.
  List<AccountEntry> get hostEntries => _entries;

  /// canoa.cfg as the host serves it: the entries the host lists, with what each offers, over the app's own configuration.
  CanoaConfig get _view => config().withHostEntries(_entries);
  String? get problem => _problem;
  bool get loading => _loading;

  /// Every account provider an account can be added through: the host's own list, an agent's own first and then the makers. Where the
  /// host lists none, the agents it has loaded that make accounts, each standing for its own provider.
  List<AccountProvider> get accountProviders =>
      _accountProviders ??
      [
        for (final each in _agents ?? providerCatalog.providers)
          if (each.accounts != null) AccountProvider(AccountProviderInfo(id: each.accounts!.provider, title: each.title), agent: each.id),
      ];

  /// The account provider [id], or null when the host lists none of that id.
  AccountProvider? providerNamed(String id) => accountProviders.where((each) => each.id == id).firstOrNull;

  /// The accounts the account provider [provider] made, in canoa.cfg's order.
  List<AccountInfo> of(String provider) => [for (final each in _accounts) if (each.provider == provider) each];

  AccountInfo? named(String name) => _accounts.where((each) => each.name == name).firstOrNull;

  /// The accounts the agent entry [entry] offers a client, in the order it lists them, the first being the default. Empty when it
  /// offers none: its harness then runs on the login it has where it runs.
  List<AccountInfo> offeredBy(String entry) => [
    for (final name in _view.hostAccountsOf(entry)) ?named(name),
  ];

  /// The pools the agent entry [entry] offers a session: those it names and the host's own its harness accepts.
  List<EntryPool> poolsOf(String entry) => [for (final each in hostEntry(entry)?.pools ?? const <EntryPool>[]) if (each.listable) each];

  /// The pool of [entry] called [name]; null when [name] is no pool the entry offers (an account's name, say).
  EntryPool? poolOf(String entry, String? name) => name == null ? null : poolsOf(entry).where((each) => each.name == name).firstOrNull;

  /// The account or pool a session of [entry] starts on when the person chose none: the first the entry lists when that is a pool,
  /// else the first account it offers that can be used; null runs the login the agent has where it runs.
  String? defaultOf(String entry) {
    final first = _view.hostAccountsOf(entry).firstOrNull;
    if (first != null && poolOf(entry, first) != null) return first;
    return offeredBy(entry).where((each) => each.usable).firstOrNull?.name;
  }

  /// Every standard some account provides or a pool of the host is of, in the order the accounts are, for a new pool to be of.
  List<String> get standards => {
    for (final each in _accounts) ...each.types,
    for (final each in _pools) each.standard,
  }.toList();

  /// What a pool of [standard] may hold: the login a harness has where it runs (`local`) when the host's own pool of the standard
  /// holds it, then the accounts that provide it, in canoa.cfg's order.
  List<String> membersFor(String standard) => [
    if (_pools.any((each) => each.automatic && each.standard == standard && each.accounts.contains(localAccount))) localAccount,
    for (final each in _accounts)
      if (each.types.contains(standard)) each.name,
  ];

  /// The provider the agent entry [entry] runs, which takes accounts; null for an entry that runs a program of its own.
  String? harnessOf(String entry) {
    final harness = _view.hostHarnessOf(entry);
    return harness != null && accountProviders.any((each) => each.agent == harness) ? harness : null;
  }

  /// What the host lists of [entry], or null for one it does not list.
  AccountEntry? hostEntry(String entry) => _entries.where((each) => each.name == entry).firstOrNull;

  /// The credential standards [entry]'s agent accepts, the most preferred first; empty when the host does not say.
  List<String> acceptsOf(String entry) => hostEntry(entry)?.accepts ?? const [];

  /// Every account a session of [entry] can run on: those the entry lists, in its order, then the others. Which others is the host's
  /// match of what each account supports to what the agent accepts, whichever provider made the account; a host that does not say
  /// leaves the entry's provider's own. A key the host trusts with accounts may choose any of them, so the choice is not narrowed to
  /// what canoa.cfg lists.
  List<AccountInfo> availableTo(String entry) {
    final harness = harnessOf(entry);
    if (harness == null) return const [];
    final listed = offeredBy(entry);
    final usable = hostEntry(entry)?.usable;
    final rest = usable == null
        ? [for (final each in _accounts) if (each.fits.contains(harness)) each]
        : [for (final each in _accounts) if (usable.contains(each.name)) each];
    return [...listed, for (final each in rest) if (!listed.any((one) => one.name == each.name)) each];
  }

  /// The named choice for the login the agent has where it runs, when the host matched it to an account of this harness.
  AccountInfo? machineLoginChoice(String entry, Iterable<AccountInfo> choices) {
    final harness = harnessOf(entry);
    return choices.where((each) => each.machineLogin && each.agent == harness).firstOrNull;
  }

  /// Whether the harness of [entry] has a login where the host runs, or the host could not tell. The host lists the automatic `local`
  /// account of a harness only then, so a harness with none has no machine login to run on.
  bool hasMachineLogin(String entry) {
    final harness = harnessOf(entry);
    return harness != null && _logins.any((each) => each.agent == harness);
  }

  /// Whether the credential of [account] reaches the agent in its environment (an API key or a token, not a login kept in a folder
  /// of its own), so a repository's settings could redirect it unless the entry that runs it lists it and limits them.
  bool keyReachesAgent(AccountInfo account) {
    final kind = catalogIfKnown(account.provider)?.kind(account.kind);
    return kind != null && !kind.stateDir && kind.endpoints.any((each) => each.purpose == 'model_api' && each.key != null);
  }

  /// Whether a session of [entry] cannot start on [account] until the entry offers it: its key reaches the agent.
  bool needsOffer(String entry, AccountInfo account) => !offeredBy(entry).any((each) => each.name == account.name) && keyReachesAgent(account);

  /// The agent entries that run the provider [harness], which can offer its accounts.
  List<String> entriesRunning(String harness) => _view.hostEntriesRunning(harness);

  /// The agent entries that can offer [account]: those that run an agent it fits.
  List<String> entriesFor(AccountInfo account) => [
    for (final harness in account.fits)
      for (final entry in entriesRunning(harness)) entry,
  ];

  /// Whether the entry [entry] is open to every paired key, so an account offered there reaches them all.
  bool isOpen(String entry) => _view.hostEntryIsOpen(entry);

  /// The entries that offer [account].
  List<String> offering(String account) => [
    for (final entry in _view.hostEntries)
      if (_view.hostAccountsOf(entry.name).contains(account)) entry.name,
  ];

  /// The providers as the account screens list them, each called what a person reads.
  @override
  Future<List<AccountProviderInfo>> providers() async => [
    for (final each in accountProviders)
      AccountProviderInfo(id: each.id, title: each.label, description: each.info.description, unavailable: each.info.unavailable),
  ];

  /// The current sign-in methods, which can change when a program is installed or removed.
  @override
  Future<AccountCatalog> catalog(String provider) async => _catalogs[provider] = _usableFromHere(await host.catalog(provider));

  /// A method that opens no page does nothing on the host's screen (what it asks comes to this app), so it is used from wherever
  /// the person is, whether or not its provider marks it so.
  static AccountCatalog _usableFromHere(AccountCatalog catalog) => AccountCatalog(provider: catalog.provider, kinds: catalog.kinds, logins: [
    for (final each in catalog.logins)
      each.remote || each.steps.contains(LoginMethodInfo.openUrl)
          ? each
          : LoginMethodInfo(id: each.id, title: each.title, description: each.description, produces: each.produces, inputs: each.inputs, steps: each.steps, remote: true, unavailable: each.unavailable),
  ]);

  AccountCatalog? catalogIfKnown(String provider) => _catalogs[provider];

  /// The title of the session holding [account], if one does.
  String? heldBy(String account) => holder?.call(account);

  /// The usage the sessions on [account] last heard of its allowances.
  UsageReport? usageOf(AccountInfo account) => usage?.call(account.id);

  final _spent = <String, KeySpending>{};
  final _spentProblems = <String, String>{};
  final _spentReading = <String>{};

  /// What went through the host on [account], once [readSpent] has read it; null for one that has no such figures.
  KeySpending? spentOf(AccountInfo account) => _spent[account.id];

  /// Why the last [readSpent] of [account] failed; null when it did not.
  String? spentProblemOf(AccountInfo account) => _spentProblems[account.id];

  bool readingSpent(AccountInfo account) => _spentReading.contains(account.id);

  /// Asks the host what went through it on [account], when it is a key: no other kind has the figure.
  Future<void> readSpent(AccountInfo account) async {
    if (account.automatic || catalogIfKnown(account.provider)?.kind(account.kind)?.key != true) return;
    if (!_spentReading.add(account.id)) return;
    _notify();
    try {
      final spent = await host.spent(account.name);
      spent == null ? _spent.remove(account.id) : _spent[account.id] = spent;
      _spentProblems.remove(account.id);
    } on Object catch (error) {
      if (!linkEnded(error)) _spentProblems[account.id] = hostWords(error);
    } finally {
      _spentReading.remove(account.id);
      _notify();
    }
  }

  /// Asks the host which accounts there are, and for the catalog of each provider they use.
  Future<void> refresh() async {
    // One in flight may have asked before what changed: ask once more when it is over, so the last word is the newest.
    if (_loading) {
      _again = true;
      return;
    }
    _loading = true;
    _notify();
    try {
      final listed = await host.list();
      _accounts = [for (final each in listed) if (!each.automatic) each];
      _logins = [for (final each in listed) if (each.automatic) each];
      try {
        final loaded = await host.providersLoaded();
        _agents = loaded;
        providerCatalog.replace(loaded);
      } on Object {
        // A host with no list of its agents leaves what the app already knew of them.
      }
      try {
        _entries = await host.entries();
      } on Object {
        // A host with no list of its entries leaves what canoa.cfg names.
      }
      try {
        _pools = await host.pools();
      } on Object {
        // A host with no pools lists none.
      }
      _problem = null;
      try {
        _accountProviders = await host.accountProviders();
      } on Object {
        // A host with no list of its account providers leaves the agents' own.
      }
      for (final provider in {..._accounts.map((each) => each.provider)}) {
        try {
          await catalog(provider);
        } on Object {
          // The kind of one provider is unknown: its accounts are listed all the same.
        }
      }
    } on Object catch (error) {
      _problem = 'The host did not list the accounts: $error';
    } finally {
      _loading = false;
      _notify();
    }
    if (_again && !_disposed) {
      _again = false;
      await refresh();
    }
  }

  bool _again = false;

  /// Signs in through the account provider [provider] to make [name], or to sign in to it [again]. An account that was made is
  /// offered by an entry running an agent it fits.
  @override
  SignIn begin({required String provider, required String name, String? method, Map<String, Object?> inputs = const {}, bool again = false, String? key}) {
    final run = host.begin(provider: provider, name: name, method: method, inputs: inputs, again: again, key: key);
    void ended() {
      if (run.phase != SignInPhase.done) return;
      run.removeListener(ended);
      unawaited(again ? refresh() : _made(name, provider));
    }

    run.addListener(ended);
    return run;
  }

  /// A sign-in runs over a link of its own, which closing its screen ends, so there is none to pick up.
  @override
  Future<List<SignIn>> underWay() async => const [];

  @override
  bool get keepsSignIns => false;

  Future<void> _made(String name, String provider) async {
    try {
      // What the host says the account fits is known once it is listed.
      await refresh();
      final known = named(name);
      final harness = known?.fits.firstOrNull ?? known?.agent ?? providerNamed(provider)?.agent;
      if (harness != null) await change((config) => config.withAccountOffered(account: name, harness: harness));
    } on Object catch (error) {
      _problem = '${Brand.name} could not offer $name to a source: $error';
    }
    await refresh();
  }

  /// Offers [account] to the entry [entry], which runs its provider, or stops offering it there.
  Future<void> setOffered(AccountInfo account, String entry, {required bool offered}) async {
    await change(
      (config) => offered
          ? config.withAccountOffered(account: account.name, harness: harnessOf(entry) ?? account.fits.firstOrNull ?? '', entry: entry)
          : config.withoutAccountOffered(account.name, only: entry),
    );
    _notify();
  }

  /// Writes where the login of the account [name] is kept and who may use it together. A refusal is the host's words.
  Future<void> keep(String name, {String? vault, String? item, int? usesAtOnce, bool sessionCopies = false}) async {
    await host.keep(name, vault: vault, item: item, usesAtOnce: usesAtOnce, sessionCopies: sessionCopies);
    await refresh();
  }

  /// Ends the hold [holder] of the login of the account [name].
  Future<void> free(String name, String holder) async {
    await host.free(name, holder);
    await refresh();
  }

  /// Forgets [account]: no entry offers it any more, then the host takes its credential and place away. A refusal (a session holds
  /// it) is the host's words, thrown as they are, and the offers stay as they were.
  Future<void> remove(AccountInfo account) async {
    // What each entry offered, in its order, so a refusal puts back exactly that and not the account in another place.
    final before = {for (final entry in offering(account.name)) entry: _view.hostAccountsOf(entry)};
    await change((config) => config.withoutAccountOffered(account.name));
    try {
      await host.remove(account.name);
    } on Object {
      await change((config) {
        var restored = config;
        for (final MapEntry(:key, :value) in before.entries) {
          restored = restored.withAccountsOf(key, value);
        }
        return restored;
      });
      rethrow;
    } finally {
      await refresh();
    }
  }

  /// Makes the pool [name] or changes it to hold [accounts], in that order. A refusal is the host's words, thrown as they are; the
  /// host serves the pool when it starts again, which [restart] does when the person agrees.
  Future<void> setPool(String name, String standard, List<String> accounts) async {
    await host.setPool(name, standard, accounts);
    await refresh();
    await restart?.call();
  }

  /// Takes the pool [name] away; the host refuses while an entry offers it, in its own words.
  Future<void> removePool(String name) async {
    await host.removePool(name);
    await refresh();
    await restart?.call();
  }

  /// The configuration changed under it: what entries offer is read again.
  void changed() => _notify();

  void _notify() {
    if (!_disposed) notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    usageHeard?.removeListener(_heardUsage);
    super.dispose();
  }
}
