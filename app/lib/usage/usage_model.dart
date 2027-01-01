import 'dart:async';

import 'package:coqui_acp_chat/coqui_acp_chat.dart' show UsageReport;
import 'package:flutter/foundation.dart';

import '../accounts/account_models.dart';
import '../accounts/accounts_controller.dart';
import '../chat/session_picker.dart' show machineLoginLabel;
import '../desktop/control_client.dart' show ControlFailed, hostWords, linkEnded;
import '../providers/provider_catalog.dart' show providerCatalog;
import '../desktop/host_control.dart';
import '../l10n/app_text.dart';
import 'key_spending.dart';
import 'spend_model.dart';

/// A host that answers `usage/limits`: its name as the person knows it, and how to ask it.
abstract interface class UsageSource {
  String get name;

  /// The `accounts` array of the host's `usage/limits` answer.
  Future<List<Object?>> limits();

  /// The host's `usage/summary` answer for [params]: from, to, group_by and the filters.
  Future<Object?> summary(Map<String, Object?> params);
}

/// A host that can read an account's allowances from its provider now, with no session: what [UsageController] asks of each
/// account it lists, so an account no session has run on shows what the provider can say.
abstract interface class UsageReader {
  /// The row `usage/limits` would list for the account called [name], or null when the host has none. [harness] says whose it is
  /// when the name is not one account's but each harness's own (`local`, the login a harness has where it runs). [refresh] asks
  /// the provider again even where the host holds an answer a moment old.
  Future<Object?> read(String name, {String? harness, bool refresh = false});
}

/// The host this app's control link reaches.
final class ControlUsageSource implements UsageSource, UsageReader {
  ControlUsageSource(this.name, this._control);

  @override
  final String name;
  final HostControl _control;

  @override
  Future<List<Object?>> limits() async {
    final result = await (await _control.ready(
      wait: false,
    )).call('usage/limits', const {});
    final accounts = result is Map ? result['accounts'] : null;
    return accounts is List ? accounts : const [];
  }

  @override
  Future<Object?> summary(Map<String, Object?> params) async =>
      (await _control.ready(wait: false)).call('usage/summary', params);

  @override
  Future<Object?> read(String name, {String? harness, bool refresh = false}) async {
    final result = await (await _control.ready(wait: false)).call('usage/read', {'account': name, 'harness': ?harness, if (refresh) 'refresh': true});
    return result is Map ? result['account'] : null;
  }
}

/// The provider an account is listed under when nothing says which it is.
const otherProvider = 'Other';

/// Why an account shows no figures after its provider was asked with no session.
enum ReadNoteKind {
  /// The provider has no limits to report for this kind of account, and says why.
  notOffered,

  /// The provider answered and has no figures yet.
  notYet,

  /// The question itself failed.
  failed,
}

/// What asking an account's provider came to when it gave no figures: which of the three, and the words for it.
final class ReadNote {
  const ReadNote(this.kind, this.text);

  final ReadNoteKind kind;
  final String text;
}

/// Who an account is, as its agent says when its provider is asked with no session: an email address or a name, and the plan.
final class AccountWho {
  const AccountWho({this.label, this.plan});

  /// The details of a row's `details` object, or null when it holds neither.
  static AccountWho? parse(Object? json) {
    if (json is! Map) return null;
    final label = json['label'], plan = json['plan'];
    final who = AccountWho(label: label is String && label.isNotEmpty ? label : null, plan: plan is String && plan.isNotEmpty ? plan : null);
    return who.label == null && who.plan == null ? null : who;
  }

  final String? label, plan;

  /// The words shown under the account's name: the label and the plan, as far as they are known.
  String get text => [?label, ?plan].join(' · ');
}

/// One family of the models an account offers, with what is left of it.
final class ModelFamily {
  const ModelFamily(this.name, {this.unlimited = false, this.leftPermille});

  final String name;

  /// The provider reports limits and none of them covers the family.
  final bool unlimited;

  /// The least left among the allowances that cover it, in thousandths; null when unlimited, or when nothing says.
  final int? leftPermille;
}

/// The model families a host lists for an account, from the account's own model list.
final class AccountModels {
  const AccountModels({this.families = const [], this.unknownBecause, this.staleBecause, this.ageSeconds, this.notRead});

  /// The `models` member of a row, or null when it has none.
  static AccountModels? parse(Object? json) {
    if (json is! Map) return null;
    final families = json['families'], unknown = json['unknown_because'], stale = json['stale_because'], age = json['age_seconds'], notRead = json['not_read'];
    return AccountModels(
      families: [
        for (final each in families is List ? families : const [])
          if (each case {'name': final String name} when name.isNotEmpty)
            ModelFamily(name, unlimited: each['unlimited'] == true, leftPermille: each['left_permille'] is int ? each['left_permille'] as int : null),
      ],
      unknownBecause: unknown is String ? unknown : null,
      staleBecause: stale is String ? stale : null,
      ageSeconds: age is int ? age : null,
      notRead: notRead is String ? notRead : null,
    );
  }

  final List<ModelFamily> families;

  /// Why there is no list at all; [families] is empty then.
  final String? unknownBecause;

  /// Why the newest reading of the list failed, when [families] come from an earlier one, [ageSeconds] old.
  final String? staleBecause;
  final int? ageSeconds;

  /// Why the list was not asked for, `in_use` or `until_chat`; no failure of the list.
  final String? notRead;
}

/// What is known of one account's allowances: the newest reading among the hosts that reported its identity.
final class AccountLimits {
  const AccountLimits({
    required this.id,
    required this.name,
    required this.provider,
    required this.hosts,
    required this.report,
    required this.readAt,
    this.note,
    this.readFailure,
    this.who,
    this.automatic = false,
    this.loginNote,
    this.models,
    this.spent,
    this.unlisted = false,
    this.asking = false,
  });

  /// Whether its provider is being asked now and nothing is known of it yet.
  final bool asking;

  /// What went through the hosts on a key with no allowance window; null for any other account.
  final KeySpending? spent;

  /// The model families the account offers, when a host was asked and said.
  final AccountModels? models;

  /// No list of accounts names it, so [name] is its id.
  final bool unlisted;

  /// Who the account is, when its agent said.
  final AccountWho? who;

  /// Whether it is the login a harness has where it runs, which the host makes itself.
  final bool automatic;

  /// Why the host could not tell whether that login is there, when its provider could not say; null when it could.
  final String? loginNote;

  /// Why there are no figures, when a host was asked and gave none; null when figures show or no host was asked.
  final ReadNote? note;

  /// Why the last read gave no new figures, when figures from an earlier reading still show; null when it did.
  final String? readFailure;

  /// The identity the agent reported; two hosts reporting the same one are the same allowance.
  final String id;
  final String name, provider;

  /// The hosts that reported it, in the order they were asked.
  final List<String> hosts;
  final UsageReport report;

  /// Unix seconds the figures were read from the provider, or the host heard them when that is not said.
  final int readAt;
}

/// Which accounts the Usage section shows and the figures of each, over every host it asks. The index, the toolbar's filters and
/// the main view read the same selection.
class UsageController extends ChangeNotifier {
  UsageController({required this.sources, this.accounts, this.now}) {
    // Providers are named by what these two list, which may arrive after the figures.
    accounts?.addListener(_accountsChanged);
    providerCatalog.addListener(_notify);
  }

  /// The name of the source that is the host this app is linked to; [hostName] says it in the app's words.
  static const localHost = 'This host';

  String hostName(String name) => name == localHost ? AppText.current('usage.this_host') : name;

  /// The provider's name as Settings, Accounts say it; [provider] itself when nothing names it.
  String providerTitle(String provider) => provider == otherProvider
      ? AppText.current('usage.other')
      : accounts?.accountProviders.where((each) => each.groupId == provider || each.id == provider).firstOrNull?.label ??
            providerCatalog.resolve(provider)?.title ??
            provider;

  final List<UsageSource> sources;

  /// Names and providers of accounts this computer's host lists; an identity it does not list is shown by what was reported.
  final AccountsController? accounts;

  /// Unix seconds; the clock's when null.
  final int Function()? now;

  final _heard = <String, List<_Heard>>{};
  final _problems = <String, String>{};
  bool _loading = false, _disposed = false;

  String? _host, _provider, _account;

  /// The filters: a host's name, a provider, an account's identity; null is all.
  String? get host => _host;
  String? get provider => _provider;
  String? get account => _account;
  bool get loading => _loading;

  /// Why a host answered nothing, by its name.
  Map<String, String> get problems => Map.unmodifiable(_problems);

  int get clock => now?.call() ?? DateTime.now().millisecondsSinceEpoch ~/ 1000;

  /// Chooses what to show. An account fixes the provider it is listed under; a provider alone clears the account.
  void select({String? host, String? provider, String? account}) {
    _host = host;
    _provider = provider;
    _account = account;
    _model = _session = null;
    if (account != null) {
      final found = all.where((each) => each.id == account).firstOrNull;
      if (found != null) _provider = found.provider;
    }
    _changed();
  }

  void selectHost(String? host) {
    _host = host;
    _clearMissing();
    _changed();
  }

  void selectProvider(String? provider) {
    _provider = provider;
    _clearMissing();
    _changed();
  }

  void selectAccount(String? account) {
    _account = account;
    _changed();
  }

  // An account the other filters now leave out is dropped, so a choice made before never leaves the view empty.
  void _clearMissing() {
    if (_account != null && !visible.any((each) => each.id == _account)) {
      _account = null;
    }
  }

  /// The hosts whose link ended while they were read: what was read of them stays and nothing is said of each account.
  final _lost = <String>{};
  bool _again = false;

  bool get linkLost => _lost.isNotEmpty;

  /// Whether [error] says only that [source] cannot be reached since its link ended.
  bool _gone(UsageSource source, Object error) {
    if (!linkEnded(error) && !(_lost.contains(source.name) && error is! ControlFailed)) return false;
    _lost.add(source.name);
    return true;
  }

  /// Asks every host again, and each account's provider anew: [fresh] false lets a host answer from what it read a moment ago,
  /// as when the page opens.
  Future<void> refresh({bool fresh = true}) async {
    if (_loading) {
      // A link that came back while the read it broke is still ending: read once more after it.
      _again |= linkLost;
      return;
    }
    _loading = true;
    _notify();
    final wasLost = linkLost;
    try {
      do {
        _again = false;
        _opened = true;
        _asked.clear();
        await Future.wait([for (final source in sources) _ask(source)]);
        _notify();
        await _readEach(fresh);
      } while (_again && !_disposed);
    } finally {
      _loading = false;
      _notify();
    }
    if (wasLost && _view != UsageView.limits && !_disposed) await refreshSpend();
  }

  /// The accounts asked since the last refresh began, and those whose answer is still awaited, by identity.
  final _asked = <String>{}, _asking = <String>{};
  bool _opened = false;

  Iterable<AccountInfo> get _unasked => (accounts?.listed ?? const <AccountInfo>[]).where((each) => !_asked.contains(each.id));

  // A host that has just started lists its accounts after the page's first refresh: the ones that arrive late are asked then.
  void _accountsChanged() {
    _notify();
    if (_opened && !_loading && !_disposed && _unasked.isNotEmpty) unawaited(_readLate());
  }

  Future<void> _readLate() async {
    _loading = true;
    try {
      await _readEach(false);
    } finally {
      _loading = false;
      _notify();
    }
    if (_again && !_disposed) await refresh(fresh: false);
  }

  Future<void> _ask(UsageSource source) async {
    try {
      final entries = await source.limits().timeout(_patience);
      _heard[source.name] = [for (final each in entries) ?_Heard.parse(each)];
      _problems.remove(source.name);
      _lost.remove(source.name);
    } on Object catch (error) {
      if (!_gone(source, error)) _problems[source.name] = '$error';
    }
  }

  /// How long a host is waited for, so one that never answers does not leave the refresh spinning for ever.
  static const _patience = Duration(seconds: 90);

  /// What each host's provider said when asked of an account with no session, by the host's name and the account's identity.
  final _read = <String, Map<String, _Heard>>{};

  /// Why a host's provider gave no figures for an account, by the host's name and the account's identity.
  final _notes = <String, Map<String, ReadNote>>{};

  /// Who a host's provider said an account is, by the host's name and the account's identity.
  final _who = <String, Map<String, AccountWho>>{};

  /// The model families a host listed, by the host's name and the account's identity.
  final _models = <String, Map<String, AccountModels>>{};

  /// What went through each host on a key, by the host's name and the account's identity.
  final _spent = <String, Map<String, KeySpending>>{};

  KeySpending? _spentOf(String id) {
    KeySpending? sum;
    for (final source in sources) {
      final spent = _spent[source.name]?[id];
      if (spent != null) sum = sum?.plus(spent) ?? spent;
    }
    return sum;
  }

  /// [row] without the host's token totals for today and 30 days, which would say the same spending a second way.
  static Map<String, Object?> _withoutTotals(Map<Object?, Object?> row) => {
    ...row.cast<String, Object?>(),
    if (row['buckets'] case final List<Object?> buckets)
      'buckets': [
        for (final each in buckets)
          if (each is! Map || each['source'] != 'recorded' || !const ['recorded_today', 'recorded_30_days'].contains(each['id'])) each,
      ],
  };

  AccountModels? _modelsOf(String id) {
    for (final source in sources) {
      final models = _models[source.name]?[id];
      if (models != null) return models;
    }
    return null;
  }

  /// Why the last refresh gave no new figures for [id], by the first host that says.
  String? _failureOf(String id) {
    for (final source in sources) {
      final note = _notes[source.name]?[id];
      if (note == null) continue;
      // A provider that answers with no figures, or none offered, has said nothing of the figures an earlier reading holds.
      return note.kind == ReadNoteKind.failed ? note.text : AppText.current('usage.read_no_figures', {'why': note.text});
    }
    return null;
  }

  AccountWho? _whoOf(String id) {
    for (final source in sources) {
      final who = _who[source.name]?[id];
      if (who != null) return who;
    }
    return null;
  }

  /// Asks each host that can for every account this computer lists, so an account no session has run on still says what its
  /// provider can report. A provider that reports only during a turn answers nothing, and an answer that fails leaves the account
  /// as it was. Accounts listed meanwhile are asked too.
  Future<void> _readEach(bool fresh) async {
    while (!_disposed) {
      final next = _unasked.toList();
      if (next.isEmpty) return;
      final ids = {for (final each in next) each.id};
      _asked.addAll(ids);
      if (sources.any((each) => each is UsageReader)) _asking.addAll(ids);
      _notify();
      try {
        await _readAll(next, fresh);
      } finally {
        _asking.removeAll(ids);
      }
    }
  }

  Future<void> _readAll(List<AccountInfo> listed, bool fresh) async {
    await Future.wait([
      for (final source in sources)
        if (source is UsageReader)
          for (final account in listed)
            () async {
              try {
                final row = await (source as UsageReader).read(account.name, harness: account.automatic ? account.fits.firstOrNull : null, refresh: fresh).timeout(_patience);
                final spent = KeySpending.parse(row is Map ? row['through_canoa'] : null);
                final heard = _Heard.parse(row is Map ? {'account': account.id, ...spent == null ? row.cast<String, Object?>() : _withoutTotals(row)} : null);
                if (heard == null) return;
                (_read[source.name] ??= {})[account.id] = heard;
                final spents = _spent[source.name] ??= {};
                spent == null ? spents.remove(account.id) : spents[account.id] = spent;
                final models = AccountModels.parse(row is Map ? row['models'] : null);
                final listed = _models[source.name] ??= {};
                models == null ? listed.remove(account.id) : listed[account.id] = models;
                final who = heard.who;
                final whos = _who[source.name] ??= {};
                who == null ? whos.remove(account.id) : whos[account.id] = who;
                // A key with no window shows what it spent, so a provider with nothing to say of it is no news.
                final failure = heard.report.readFailure;
                final note = heard.report.buckets.isNotEmpty || spent != null
                    ? null
                    : failure != null
                    ? ReadNote(ReadNoteKind.failed, failure)
                    : heard.report.supported
                    ? ReadNote(ReadNoteKind.notYet, AppText.current('usage.read_none_yet'))
                    : ReadNote(ReadNoteKind.notOffered, heard.report.unsupportedBecause ?? AppText.current('usage.read_not_offered'));
                final notes = _notes[source.name] ??= {};
                note == null ? notes.remove(account.id) : notes[account.id] = note;
              } on Object catch (error) {
                if (_gone(source, error)) return;
                // The question failed: said in words, and what the sessions reported stands.
                (_notes[source.name] ??= {})[account.id] = ReadNote(ReadNoteKind.failed, hostWords(error));
              }
            }(),
    ]);
  }

  /// Every account any host reported, and every account this computer lists that none did, one for each identity, the newest
  /// reading winning, in a stable order: provider, then name.
  List<AccountLimits> get all {
    final byId = <String, List<(String, _Heard)>>{};
    for (final source in sources) {
      for (final heard in _heard[source.name] ?? const <_Heard>[]) {
        byId.putIfAbsent(heard.id, () => []).add((source.name, heard));
      }
      for (final heard in (_read[source.name] ?? const <String, _Heard>{}).values) {
        // A reading with figures stands beside what sessions heard; one with none says nothing the account's row lacks.
        if (heard.report.buckets.isNotEmpty) byId.putIfAbsent(heard.id, () => []).add((source.name, heard));
      }
    }
    final merged = <AccountLimits>[];
    for (final each in accounts?.listed ?? const <AccountInfo>[]) {
      if (byId.containsKey(each.id)) continue;
      final spent = _spentOf(each.id);
      ReadNote? note;
      // Spending shows in place of a note; a read that failed since is said over the figures.
      if (spent == null) {
        for (final source in sources) {
          note ??= _notes[source.name]?[each.id];
        }
      }
      final hosts = [for (final source in sources) if (_spent[source.name]?[each.id] != null) source.name];
      merged.add(AccountLimits(id: each.id, name: _label(each), provider: each.groupId, hosts: hosts, report: UsageReport.parse({'supported': true})!, readAt: 0, note: note, readFailure: spent == null ? null : _failureOf(each.id), who: _whoOf(each.id), automatic: each.automatic, loginNote: each.note, models: _modelsOf(each.id), spent: spent, asking: _asking.contains(each.id)));
    }
    for (final MapEntry(:key, :value) in byId.entries) {
      var newest = value.first.$2;
      for (final (_, heard) in value) {
        // The later one in the list is a provider's own reading, which stands over a session's report of the same second.
        if (heard.readAt >= newest.readAt) newest = heard;
      }
      final resolved = _resolveAccount(key, value);
      merged.add(
        AccountLimits(
          id: key,
          name: resolved.name,
          provider: resolved.provider,
          hosts: {for (final (host, _) in value) host}.toList(),
          report: newest.report,
          readAt: newest.readAt,
          who: _whoOf(key),
          readFailure: _failureOf(key),
          automatic: resolved.automatic,
          loginNote: resolved.note,
          models: _modelsOf(key),
          spent: _spentOf(key),
          unlisted: _localHarnessOf(key) == null && !(accounts?.listed.any((each) => each.id == key) ?? false),
        ),
      );
    }
    merged.sort((a, b) {
      final provider = a.provider == b.provider
          ? 0
          : a.provider == otherProvider
          ? 1
          : b.provider == otherProvider
          ? -1
          : a.provider.compareTo(b.provider);
      if (provider != 0) return provider;
      // A harness's own login is the account a session runs on when none is chosen: first under its provider.
      if (a.automatic != b.automatic) return a.automatic ? -1 : 1;
      return a.name.toLowerCase().compareTo(b.name.toLowerCase());
    });
    return merged;
  }

  /// What the account is called on the page: the harness's own login is `local` for each harness, which says nothing.
  static String _label(AccountInfo account) {
    if (!account.automatic) return account.name;
    final via = account.via;
    return via == null ? machineLoginLabel : '${via[0].toUpperCase()}${via.substring(1)}';
  }

  ({String name, String provider, bool automatic, String? note}) _resolveAccount(
    String key,
    List<(String, _Heard)> heard,
  ) {
    final info = accounts?.listed.where((each) => each.id == key).firstOrNull;
    if (info != null) {
      return (name: _label(info), provider: info.groupId, automatic: info.automatic, note: info.note);
    }
    final localHarness = _localHarnessOf(key);
    final heardProvider = _heardProvider(heard);
    if (localHarness != null) {
      final localInfo = accounts?.listed
          .where(
            (each) =>
                each.automatic &&
                (each.agent == localHarness ||
                    each.groupId == localHarness ||
                    each.provider == localHarness),
          )
          .firstOrNull;
      if (localInfo != null) {
        return (
          name: _label(localInfo),
          provider: localInfo.groupId,
          automatic: true,
          note: localInfo.note,
        );
      }
      final provider =
          _canonicalProvider(heardProvider) ??
          _canonicalProvider(localHarness) ??
          heardProvider ??
          localHarness;
      return (name: machineLoginLabel, provider: provider, automatic: true, note: null);
    }
    if (heardProvider != null) {
      return (
        name: key,
        provider: _canonicalProvider(heardProvider) ?? heardProvider,
        automatic: false,
        note: null,
      );
    }
    final byKey = _canonicalProvider(key);
    if (byKey != null) {
      return (name: key, provider: byKey, automatic: false, note: null);
    }
    return (name: key, provider: otherProvider, automatic: false, note: null);
  }

  static String? _localHarnessOf(String key) {
    if (key.startsWith('local:') && key.length > 6) return key.substring(6);
    if (key.endsWith(':local') && key.length > 6) {
      return key.substring(0, key.length - 6);
    }
    return null;
  }

  String? _heardProvider(List<(String, _Heard)> heard) {
    _Heard? best;
    for (final (_, each) in heard) {
      final raw = each.provider?.trim();
      if (raw == null || raw.isEmpty) continue;
      if (best == null || each.readAt >= best.readAt) best = each;
    }
    return best?.provider?.trim();
  }

  String? _canonicalProvider(String? raw) {
    final trimmed = raw?.trim();
    if (trimmed == null || trimmed.isEmpty) return null;
    final providers = accounts?.accountProviders ?? const [];
    for (final each in providers) {
      if (each.id == trimmed || each.agent == trimmed) return each.groupId;
    }
    final lower = trimmed.toLowerCase();
    for (final each in providers) {
      if (each.info.title.toLowerCase() == lower ||
          each.groupId.toLowerCase() == lower ||
          each.id.toLowerCase() == lower) {
        return each.groupId;
      }
    }
    for (final each in providerCatalog.providers) {
      if (each.id == trimmed || each.accounts?.provider == trimmed) {
        return each.id;
      }
    }
    for (final each in providerCatalog.providers) {
      if (each.id.toLowerCase() == lower ||
          each.title.toLowerCase() == lower ||
          each.accounts?.provider.toLowerCase() == lower) {
        return each.id;
      }
    }
    return providerCatalog.resolve(trimmed)?.id;
  }

  /// What the filters leave.
  List<AccountLimits> get visible => [
    for (final each in all)
      if ((_host == null || each.hosts.contains(_host)) &&
          (_provider == null || each.provider == _provider) &&
          (_account == null || each.id == _account))
        each,
  ];

  /// The providers any account is listed under.
  List<String> get providers =>
      {for (final each in all) each.provider}.toList();

  List<AccountLimits> of(String provider) => [
    for (final each in all)
      if (each.provider == provider) each,
  ];

  // ---- Tokens and Cost: sums the hosts keep, asked for by range and filter; no record is loaded here.

  UsageView _view = UsageView.limits;
  SpendRange _range = SpendRange.week;
  Breakdown _breakdown = Breakdown.account;
  int? _customFrom, _customTo;
  String? _model, _session;
  int _spendRun = 0;
  bool _spendLoading = false;
  SpendSummary _byDay = const SpendSummary(), _byAccount = const SpendSummary(), _byOther = const SpendSummary();
  final _perHost = <String, SpendRow>{};
  final _notCovered = <String, String>{};

  UsageView get view => _view;
  SpendRange get range => _range;
  Breakdown get breakdown => _breakdown;
  String? get model => _model;
  String? get session => _session;
  bool get spendLoading => _spendLoading;

  /// Everything the range holds, summed over the hosts that answered.
  SpendRow get total => _byDay.total;

  /// The zone days are cut in, as the hosts say it.
  String get timezone => _byDay.timezone;

  SpendSummary get byDay => _byDay;
  SpendSummary get byAccount => _byAccount;

  /// The hosts that answered nothing, by name, and why.
  Map<String, String> get notCovered => Map.unmodifiable(_notCovered);

  /// The groups of the chosen breakdown.
  List<SpendRow> get rows => switch (_breakdown) {
    Breakdown.account => _byAccount.groups,
    Breakdown.day => _byDay.groups,
    Breakdown.host => [for (final MapEntry(:key, :value) in _perHost.entries) value.plus(const SpendRow(), key: key)],
    _ => _byOther.groups,
  };

  /// The range as Unix seconds, `from <= time < to`: rolling for the presets, whole days in the hosts' zone for a custom one.
  (int, int) get span {
    final now = clock;
    if (_range == SpendRange.custom && _customFrom != null && _customTo != null) return (_customFrom!, _customTo!);
    final days = _range == SpendRange.custom ? SpendRange.week.days : _range.days;
    return (now - days * 86400, now + 1);
  }

  /// Chooses what the Limits, Tokens and Cost views show.
  void setView(UsageView view) {
    _view = view;
    _changed();
  }

  void setRange(SpendRange range) {
    _range = range;
    _changed();
  }

  /// A custom range of whole days: [from] to [lastDay], both inclusive, as Unix seconds of each day's start.
  void setCustom(int from, int lastDay) {
    _range = SpendRange.custom;
    _customFrom = from;
    _customTo = lastDay + 86400;
    _changed();
  }

  void setBreakdown(Breakdown breakdown) {
    _breakdown = breakdown;
    _changed();
  }

  void selectModel(String? model) {
    _model = model;
    _changed();
  }

  void selectSession(String? session) {
    _session = session;
    _changed();
  }

  /// An account's name as the person knows it; Unknown when no host or account list names it.
  String accountName(String? key) {
    if (key == null || key.isEmpty) return AppText.current('usage.unknown');
    final known = all.where((each) => each.id == key).firstOrNull?.name;
    if (known != null) return known;
    return _localHarnessOf(key) == null ? AppText.current('usage.unknown') : machineLoginLabel;
  }

  /// What every host recorded the session with this id spending, over all time; null when no host answered.
  Future<SpendRow?> sessionSpend(String id) async {
    final rows = <SpendRow>[];
    for (final source in sources) {
      try {
        final answer = SpendSummary.parse(await source.summary({'session': id, 'group_by': 'day'}));
        if (answer != null) rows.add(answer.total);
      } on Object {
        continue;
      }
    }
    return rows.isEmpty ? null : rows.reduce((a, b) => a.plus(b));
  }

  void _changed() {
    _notify();
    if (_view != UsageView.limits) unawaited(refreshSpend());
  }

  /// Asks the hosts for the sums the views show: by day, by account, and by the chosen breakdown when it is another.
  Future<void> refreshSpend() async {
    final run = ++_spendRun;
    _spendLoading = true;
    _notify();
    final (from, to) = span;
    final base = <String, Object?>{
      'from': from,
      'to': to,
      'account': ?_account,
      'provider': ?_provider,
      'model': ?_model,
      'session': ?_session,
    };
    final other = switch (_breakdown) {
      Breakdown.provider => 'provider',
      Breakdown.model => 'model',
      Breakdown.session => 'session',
      _ => null,
    };
    final asked = [for (final source in sources) if (_host == null || source.name == _host) source];
    final answers = <String, (SpendSummary, SpendSummary, SpendSummary?)>{};
    final failed = <String, String>{};
    var gone = false;
    Future<SpendSummary> ask(UsageSource source, String groupBy) async {
      final answer = SpendSummary.parse(await source.summary({...base, 'group_by': groupBy}));
      if (answer == null) throw const FormatException('the answer was not a summary');
      return answer;
    }

    await Future.wait([
      for (final source in asked)
        () async {
          try {
            final day = await ask(source, 'day');
            final account = await ask(source, 'account');
            final extra = other == null ? null : await ask(source, other);
            answers[source.name] = (day, account, extra);
            _lost.remove(source.name);
          } on Object catch (error) {
            if (_gone(source, error)) {
              gone = true;
            } else {
              failed[source.name] = '$error';
            }
          }
        }(),
    ]);
    if (run != _spendRun || _disposed) return;
    // The sums held stay while a link is gone.
    if (gone) {
      _spendLoading = false;
      _notify();
      return;
    }
    final ok = answers.values.toList();
    _byDay = SpendSummary.merge([for (final each in ok) each.$1]);
    _byAccount = SpendSummary.merge([for (final each in ok) each.$2]);
    _byOther = SpendSummary.merge([for (final each in ok) ?each.$3]);
    _perHost
      ..clear()
      ..addEntries([for (final MapEntry(:key, :value) in answers.entries) MapEntry(key, value.$1.total)]);
    _notCovered
      ..clear()
      ..addAll(failed);
    _spendLoading = false;
    _notify();
  }

  void _notify() {
    if (!_disposed) notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    accounts?.removeListener(_accountsChanged);
    providerCatalog.removeListener(_notify);
    super.dispose();
  }
}

final class _Heard {
  const _Heard(this.id, this.report, this.readAt, [this.provider, this.who]);

  static _Heard? parse(Object? json) {
    if (json is! Map || json['account'] is! String) return null;
    final id = json['account'] as String;
    final report = UsageReport.parse({
      'supported': true,
      ...json.cast<String, Object?>(),
    });
    if (report == null) return null;
    final observed = json['observed_at'], updated = json['updated_at'];
    final at = observed is int && observed > 0
        ? observed
        : (updated is int ? updated : 0);
    final rawProvider = json['provider'] ?? json['harness'];
    final provider = rawProvider is String && rawProvider.trim().isNotEmpty
        ? rawProvider.trim()
        : null;
    return _Heard(id, report, at, provider, AccountWho.parse(json['details']));
  }

  final AccountWho? who;
  final String id;
  final UsageReport report;
  final int readAt;
  final String? provider;
}
