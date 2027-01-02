/// What the host says of usage allowances and how a client reads and warns on them, without Flutter.
library;

import 'package:coqui_acp_chat/coqui_acp_chat.dart' show UsageBucket, UsageReport;

import '../accounts/account_models.dart';
import '../control/control_client.dart';
import '../control/host_control.dart';
import 'key_spending.dart';

export 'key_spending.dart';

/// The `[usage] warn_permille` default: thousandths used from which a bucket is shown as running low.
const int defaultWarnPermille = 800;

/// The provider an account is listed under when nothing says which it is.
const otherProvider = 'Other';

/// Reads `[usage] warn_permille` from the `usage` section of `config/get`, falling back to [defaultWarnPermille].
int warnPermilleFromConfig(Object? section) {
  final value = section is Map ? section['warn_permille'] : null;
  if (value is int && value >= 1 && value <= 1000) return value;
  return defaultWarnPermille;
}

/// How an allowance bucket stands against the warning threshold: nothing wrong, close to the limit, or out of it.
enum UsageWarnLevel { calm, warn, danger }

/// The warning level of [bucket], by the same rule the app warns by: exhausted is danger; from [warnPermille] used, or a status
/// the agent itself named `warning`, is warn. A disabled bucket or one whose window has ended is calm.
UsageWarnLevel bucketWarnLevel(UsageBucket bucket, int now, {int warnPermille = defaultWarnPermille}) {
  if (bucket.isDisabled || bucket.pastReset(now)) return UsageWarnLevel.calm;
  if (bucket.isExhausted) return UsageWarnLevel.danger;
  if (bucket.status == 'warning' || (bucket.fractionPermille ?? 0) >= warnPermille) return UsageWarnLevel.warn;
  return UsageWarnLevel.calm;
}

int _bucketRank(UsageBucket bucket, int now) {
  if (bucket.isDisabled) return -3;
  if (bucket.pastReset(now)) return -2;
  if (bucket.isExhausted) return 2000;
  return bucket.fractionPermille ?? -1;
}

/// The buckets of [report] ordered from tightest to calmest: exhausted first, then highest fraction used, and last past-reset,
/// disabled or unmeasured buckets.
List<UsageBucket> orderedBuckets(UsageReport report, int now) {
  final indexed = report.buckets.indexed.toList()
    ..sort((a, b) {
      final byRank = _bucketRank(b.$2, now).compareTo(_bucketRank(a.$2, now));
      return byRank != 0 ? byRank : a.$1.compareTo(b.$1);
    });
  return [for (final (_, bucket) in indexed) bucket];
}

/// The buckets grouped by `group` when the harness sorts them, else one section per bucket in [orderedBuckets] order.
List<(String?, List<UsageBucket>)> usageSections(UsageReport report, int now) {
  if (!report.buckets.any((bucket) => bucket.group != null)) {
    return [for (final bucket in orderedBuckets(report, now)) (null, [bucket])];
  }
  final sections = <(String?, List<UsageBucket>)>[];
  for (final bucket in report.buckets) {
    final group = bucket.group;
    final at = group == null ? -1 : sections.indexWhere((section) => section.$1 == group);
    if (at >= 0) {
      sections[at].$2.add(bucket);
    } else {
      sections.add((group, [bucket]));
    }
  }
  return sections;
}

/// The tightest active bucket of [report] that covers [model], or null when none has a figure or is exhausted.
UsageBucket? tightestBucket(UsageReport report, int now, {String? model}) {
  UsageBucket? best;
  var bestRank = -1;
  for (final bucket in report.buckets) {
    if (bucket.isDisabled || bucket.pastReset(now)) continue;
    final covered = bucket.models;
    if (covered.kind == 'only' && model != null && !covered.models.contains(model)) continue;
    final rank = bucket.isExhausted ? 2000 : bucket.fractionPermille;
    if (rank != null && rank > bestRank) {
      bestRank = rank;
      best = bucket;
    }
  }
  return best;
}

/// The tightest active bucket of [report] covering [model] once it is low by [bucketWarnLevel]; null otherwise.
UsageBucket? lowAllowanceBucket(UsageReport report, int now, {String? model, int warnPermille = defaultWarnPermille}) {
  final tightest = tightestBucket(report, now, model: model);
  if (tightest == null) return null;
  return bucketWarnLevel(tightest, now, warnPermille: warnPermille) == UsageWarnLevel.calm ? null : tightest;
}

/// [left] thousandths as a whole percent, to the nearest: some left is never said as 0, and some used never as 100.
int percentLeftOf(int left) {
  var percent = (left + 5) ~/ 10;
  if (left > 0 && percent == 0) percent = 1;
  if (left < 1000 && percent == 100) percent = 99;
  return percent;
}

/// Millionths of a US dollar as dollars: `$1.50`, and four places under a cent so a small cost does not read as none.
String formatDollars(int microUsd) {
  final value = microUsd / 1e6;
  return microUsd > 0 && value < 0.01 ? '\$${value.toStringAsFixed(4)}' : '\$${value.toStringAsFixed(2)}';
}

/// 1,234,567.
String formatGroupedDigits(int value) {
  final text = '$value';
  final out = StringBuffer();
  for (var i = 0; i < text.length; i++) {
    if (i > 0 && (text.length - i) % 3 == 0) out.write(',');
    out.write(text[i]);
  }
  return out.toString();
}

/// A length of time in its two largest units: `1 h 20 m`, `3 d 4 h`, `45 s`.
String formatSpan(int seconds) {
  if (seconds < 60) return seconds <= 0 ? '0 s' : '$seconds s';
  final days = seconds ~/ 86400, hours = seconds % 86400 ~/ 3600, minutes = seconds % 3600 ~/ 60;
  if (days > 0) return hours == 0 ? '$days d' : '$days d $hours h';
  if (hours > 0) return minutes == 0 ? '$hours h' : '$hours h $minutes m';
  return '$minutes m';
}

/// What the account is called in lists and usage views: the harness's own login is `local` for each harness, which says nothing.
String accountDisplayName(AccountInfo account, {required String machineLoginLabel}) {
  if (!account.automatic) return account.name;
  final via = account.via;
  return via == null || via.isEmpty ? machineLoginLabel : '${via[0].toUpperCase()}${via.substring(1)}';
}

/// The harness named by a `local:<harness>` or `<harness>:local` account id; null for any other id.
String? localHarnessOf(String key) {
  if (key.startsWith('local:') && key.length > 6) return key.substring(6);
  if (key.endsWith(':local') && key.length > 6) return key.substring(0, key.length - 6);
  return null;
}

/// A host that answers `usage/limits`: its name as the person knows it, and how to ask it.
abstract interface class UsageSource {
  String get name;

  /// The `accounts` array of the host's `usage/limits` answer.
  Future<List<Object?>> limits();

  /// The host's `usage/summary` answer for [params]: from, to, group_by and the filters.
  Future<Object?> summary(Map<String, Object?> params);
}

/// A host that can read an account's allowances from its provider now, with no session.
abstract interface class UsageReader {
  /// The row `usage/limits` would list for the account called [name], or null when the host has none. [harness] says whose it is
  /// when the name is not one account's but each harness's own (`local`, the login a harness has where it runs). [refresh] asks
  /// the provider again even where the host holds an answer a moment old.
  Future<Object?> read(String name, {String? harness, bool refresh = false});
}

/// The host's usage over its control channel.
final class ControlUsageSource implements UsageSource, UsageReader {
  ControlUsageSource(this.name, HostControl control) : _ready = (() => control.ready(wait: false));

  /// Borrows a control channel whose owner closes it.
  ControlUsageSource.connected(this.name, ControlClient client) : _ready = (() async => client);

  @override
  final String name;
  final Future<ControlClient> Function() _ready;

  @override
  Future<List<Object?>> limits() async {
    final result = await (await _ready()).call('usage/limits', const {});
    final accounts = result is Map ? result['accounts'] : null;
    return accounts is List ? accounts : const [];
  }

  @override
  Future<Object?> summary(Map<String, Object?> params) async => (await _ready()).call('usage/summary', params);

  @override
  Future<Object?> read(String name, {String? harness, bool refresh = false}) async {
    final result = await (await _ready()).call('usage/read', {'account': name, 'harness': ?harness, if (refresh) 'refresh': true});
    return result is Map ? result['account'] : null;
  }
}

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

/// One parsed row of `usage/limits` or `usage/read`, with its report, spending, models and who it belongs to.
final class UsageRow {
  const UsageRow({required this.id, required this.report, required this.readAt, this.provider, this.who, this.spent, this.models});

  /// [row] without the host's token totals for today and 30 days, which would say the same spending a second way.
  static Map<String, Object?> withoutRecordedTotals(Map<Object?, Object?> row) => {
    ...row.cast<String, Object?>(),
    if (row['buckets'] case final List<Object?> buckets)
      'buckets': [
        for (final each in buckets)
          if (each is! Map || each['source'] != 'recorded' || !const ['recorded_today', 'recorded_30_days'].contains(each['id'])) each,
      ],
  };

  /// Parses one row of `usage/limits` or `usage/read`. When [accountId] is given (for `usage/read`, whose row may omit `account`),
  /// it stands in for the row's account id.
  static UsageRow? parse(Object? json, {String? accountId}) {
    if (json is! Map) return null;
    final id = accountId ?? (json['account'] is String ? json['account'] as String : null);
    if (id == null) return null;
    final spent = KeySpending.parse(json['through_canoa']);
    final base = spent == null ? json.cast<String, Object?>() : withoutRecordedTotals(json);
    final report = UsageReport.parse({'supported': true, ...base, 'account': id});
    if (report == null) return null;
    final observed = json['observed_at'], updated = json['updated_at'];
    final at = observed is int && observed > 0 ? observed : (updated is int ? updated : 0);
    final rawProvider = json['provider'] ?? json['harness'];
    final provider = rawProvider is String && rawProvider.trim().isNotEmpty ? rawProvider.trim() : null;
    return UsageRow(
      id: id,
      report: report,
      readAt: at,
      provider: provider,
      who: AccountWho.parse(json['details']),
      spent: spent,
      models: AccountModels.parse(json['models']),
    );
  }

  final String id;
  final UsageReport report;
  final int readAt;
  final String? provider;
  final AccountWho? who;
  final KeySpending? spent;
  final AccountModels? models;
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
