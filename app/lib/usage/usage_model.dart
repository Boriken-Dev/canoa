import 'dart:async';

import 'package:canoa_client/usage/usage_host.dart';
import 'package:coqui_acp_chat/coqui_acp_chat.dart' show UsageReport;
import 'package:flutter/foundation.dart';

import '../accounts/account_models.dart';
import '../accounts/accounts_controller.dart';
import '../chat/session_picker.dart' show machineLoginLabel;
import '../desktop/control_client.dart' show ControlFailed, hostWords, linkEnded;
import '../providers/provider_catalog.dart' show providerCatalog;
import '../l10n/app_text.dart';
import 'spend_model.dart';

export 'package:canoa_client/usage/usage_host.dart'
    show
        AccountLimits,
        AccountModels,
        AccountWho,
        ControlUsageSource,
        KeySpending,
        ModelFamily,
        ReadNote,
        ReadNoteKind,
        SpendingPeriod,
        UsageReader,
        UsageSource,
        otherProvider;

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

  final _heard = <String, List<UsageRow>>{};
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
      _heard[source.name] = [for (final each in entries) ?UsageRow.parse(each)];
      _problems.remove(source.name);
      _lost.remove(source.name);
    } on Object catch (error) {
      if (!_gone(source, error)) _problems[source.name] = '$error';
    }
  }

  /// How long a host is waited for, so one that never answers does not leave the refresh spinning for ever.
  static const _patience = Duration(seconds: 90);

  /// What each host's provider said when asked of an account with no session, by the host's name and the account's identity.
  final _read = <String, Map<String, UsageRow>>{};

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
                final heard = UsageRow.parse(row, accountId: account.id);
                if (heard == null) return;
                (_read[source.name] ??= {})[account.id] = heard;
                final spent = heard.spent;
                final spents = _spent[source.name] ??= {};
                spent == null ? spents.remove(account.id) : spents[account.id] = spent;
                final models = heard.models;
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
    final byId = <String, List<(String, UsageRow)>>{};
    for (final source in sources) {
      for (final heard in _heard[source.name] ?? const <UsageRow>[]) {
        byId.putIfAbsent(heard.id, () => []).add((source.name, heard));
      }
      for (final heard in (_read[source.name] ?? const <String, UsageRow>{}).values) {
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
          unlisted: localHarnessOf(key) == null && !(accounts?.listed.any((each) => each.id == key) ?? false),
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
  static String _label(AccountInfo account) => accountDisplayName(account, machineLoginLabel: machineLoginLabel);

  ({String name, String provider, bool automatic, String? note}) _resolveAccount(
    String key,
    List<(String, UsageRow)> heard,
  ) {
    final info = accounts?.listed.where((each) => each.id == key).firstOrNull;
    if (info != null) {
      return (name: _label(info), provider: info.groupId, automatic: info.automatic, note: info.note);
    }
    final localHarness = localHarnessOf(key);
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

  String? _heardProvider(List<(String, UsageRow)> heard) {
    UsageRow? best;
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
    return localHarnessOf(key) == null ? AppText.current('usage.unknown') : machineLoginLabel;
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
