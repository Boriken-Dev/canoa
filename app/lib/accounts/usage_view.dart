import 'package:caney/appearance.dart' show AppWords;
import 'package:coqui_acp_chat/coqui_acp_chat.dart' show UsageBucket, UsageReport;
// The app's own `dollars` keeps a cost under a cent from reading as none.
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart' hide dollars;
import 'package:material_ui/material_ui.dart';

import '../brand.dart';
import '../l10n/app_text.dart';
import '../usage/cost_view.dart' show dollars;
import '../usage/key_spending.dart';
import '../usage/spend_view.dart' show groupDigits;
import '../usage/usage_warn.dart';

/// How much of [bucket] is left, as Claude's and Codex's usage pages say it: `38% left`, to the nearest percent. Some is never said
/// as none and some used is never said as none used. Null when the bucket gives no fraction, and for a window that has ended,
/// whose figures are of the window before.
String? leftText(UsageBucket bucket, int now, {AppWords? words}) {
  final used = bucket.fractionPermille;
  if (used == null || bucket.pastReset(now)) return null;
  return (words ?? AppText.english)('usage.family_left', {'percent': '${percentOf(1000 - used)}'});
}

/// [left] thousandths as a whole percent, to the nearest: some is never said as none, and some used never as none used.
int percentOf(int left) {
  var percent = (left + 5) ~/ 10;
  if (left > 0 && percent == 0) percent = 1;
  if (left < 1000 && percent == 100) percent = 99;
  return percent;
}

/// The models [bucket] covers, in words: the names the harness gave, else the ids it covers, else `All models`. Null when it says
/// nothing of them, so no line is shown.
String? modelsText(UsageBucket bucket, {AppWords? words}) {
  if (bucket.modelNames.isNotEmpty) return bucket.modelNames.join(', ');
  return switch (bucket.models.kind) {
    'all' => (words ?? AppText.english)('usage.all_models'),
    'only' when bucket.models.models.isNotEmpty => bucket.models.models.join(', '),
    _ => null,
  };
}

/// The buckets as the view lists them: when the harness sorts them into groups, each group once, at the place its first bucket
/// has in the report, with its windows in the report's order; otherwise one section for each bucket, in the order of [ordered].
List<(String?, List<UsageBucket>)> usageSections(UsageReport report, int now) {
  if (!report.buckets.any((bucket) => bucket.group != null)) {
    return [for (final bucket in ordered(report, now)) (null, [bucket])];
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

/// Where an API key's figure came from, in words: the provider's rate-limit headers, a gateway's key information, or the tokens this
/// host recorded. Null for a figure the provider itself reports (a plan's window), which needs no source said.
String? sourceText(UsageBucket bucket, {AppWords? words}) => switch (bucket.source) {
  'response_headers' => (words ?? AppText.english)('usage.from_headers'),
  'gateway' => (words ?? AppText.english)('usage.from_gateway'),
  'recorded' => (words ?? AppText.english)('usage.from_recorded', {'app': Brand.name}),
  _ => null,
};

/// When [bucket] resets, as a countdown: `Resets in 3 h 20 m`. Null for a bucket that refills some other way.
String? resetText(UsageBucket bucket, int now, {AppWords? words}) {
  final left = bucket.resetsIn(now);
  if (left == null) return null;
  final say = words ?? AppText.english;
  return left == 0 ? say('usage.reset_unreported') : say('usage.resets_in', {'span': spanText(left)});
}

/// What a window's pace says, in the words a person uses: `At this pace you'll run out Friday evening`, or that the allowance
/// lasts to the reset. Null when there is no pace to read: no fixed window, nothing used yet, or a window only just begun,
/// whose first minutes say nothing of the rest.
///
/// [local] turns a Unix second into the person's own clock; the system's by default.
String? forecastText(UsageBucket bucket, int now, {DateTime Function(int seconds)? local, AppWords? words}) {
  final refill = bucket.refill;
  final end = refill.resetsAt, length = refill.length;
  final used = bucket.fractionPermille;
  if (!refill.isFixedWindow || end == null || length == null || used == null || bucket.pastReset(now)) return null;
  if (bucket.isExhausted || used >= 1000) return null;
  final window = length.inSeconds, elapsed = now - (end - window);
  // A tenth of the window is the least that shows a pace.
  if (window <= 0 || elapsed < window ~/ 10 || elapsed > window || used <= 0) return null;
  // Time to use what is left at the rate used so far: (1000 - used) / (used / elapsed).
  final toEmpty = (1000 - used) * elapsed ~/ used;
  final empty = now + toEmpty;
  final say = words ?? AppText.english;
  if (empty >= end) return say('usage.pace_lasts');
  final clock = local ?? (seconds) => DateTime.fromMillisecondsSinceEpoch(seconds * 1000);
  return say('usage.pace_runs_out', {'when': _when(clock(empty), clock(now), say)});
}

String _when(DateTime at, DateTime from, AppWords words) {
  final today = DateTime(from.year, from.month, from.day);
  final day = DateTime(at.year, at.month, at.day);
  final apart = day.difference(today).inDays;
  final part = switch (at.hour) {
    >= 5 && < 12 => 'morning',
    >= 12 && < 17 => 'afternoon',
    >= 17 && < 21 => 'evening',
    _ => 'night',
  };
  if (apart <= 0) {
    // Within the day, the hour is more use than a part of it.
    final hour = at.hour % 12 == 0 ? 12 : at.hour % 12;
    return words('usage.at_time', {'time': '$hour:${at.minute.toString().padLeft(2, '0')} ${at.hour < 12 ? 'AM' : 'PM'}'});
  }
  return words('usage.day_part', {'day': words(apart == 1 ? 'usage.tomorrow' : 'usage.weekday_${at.weekday}'), 'part': words('usage.part_$part')});
}

/// What the composer's account picker says of an account: the shortest window and the longest, each as `5 h 90% left`, so a person
/// sees both what is left now and what is left for the week. Null when no bucket gives a fraction of a fixed window.
String? windowSummary(UsageReport? report, int now, {AppWords? words}) {
  if (report == null) return null;
  final windows = [
    for (final bucket in report.buckets)
      if (bucket.refill.isFixedWindow && bucket.refill.length != null && leftText(bucket, now) != null) bucket,
  ]..sort((a, b) => a.refill.length!.compareTo(b.refill.length!));
  if (windows.isEmpty) return null;
  String say(UsageBucket bucket) => '${_windowName(bucket.refill.length!, words ?? AppText.english)} ${leftText(bucket, now, words: words)}';
  return windows.length == 1 ? say(windows.first) : '${say(windows.first)} · ${say(windows.last)}';
}

String _windowName(Duration length, AppWords words) {
  if (length >= const Duration(days: 7)) return length.inDays == 7 ? words('usage.week') : '${length.inDays} d';
  if (length >= const Duration(hours: 24)) return '${length.inDays} d';
  return '${length.inHours} h';
}

/// How long ago, to the nearest unit: `just now`, `4 min ago`, `2 h ago`.
String _ago(int seconds, AppWords words) {
  if (seconds < 45) return words('usage.just_now');
  final span = seconds < 3600
      ? '${(seconds / 60).round()} min'
      : seconds < 86400
          ? '${(seconds / 3600).round()} h'
          : '${(seconds / 86400).round()} d';
  return words('usage.ago', {'span': span});
}

/// How old a reading may be before it is said to be out of date.
const staleAfter = Duration(minutes: 30);

/// What an account's reports say: each bucket with how much is left, a bar, when it resets and the pace. The report is what the
/// sessions on the account last heard, so a figure says when it was observed.
class AccountUsageView extends StatelessWidget {
  const AccountUsageView({super.key, required this.report, this.now, this.warnPermille, this.large = false, this.readAt, this.spent});

  final UsageReport? report;

  /// What went through the host on a key with no allowance window, shown above any bucket.
  final KeySpending? spent;

  /// Unix seconds; the clock's when null.
  final int? now;
  /// From this many thousandths used a bucket shows as running low; the threshold of [UsageWarn] when null.
  final int? warnPermille;

  /// A page's view rather than a list row's: the figure big, a word for how it stands that colour does not carry, and when it was
  /// read.
  final bool large;

  /// Unix seconds the figures were read, for a bucket that does not say; the report's own when null.
  final int? readAt;

  @override
  Widget build(BuildContext context) {
    final at = now ?? DateTime.now().millisecondsSinceEpoch ~/ 1000;
    final scheme = Theme.of(context).colorScheme;
    final small = Theme.of(context).textTheme.bodySmall?.copyWith(color: scheme.onSurfaceVariant);
    final sections = report == null ? const <(String?, List<UsageBucket>)>[] : usageSections(report!, at);
    if (sections.isEmpty && spent == null) {
      return Text(
        report?.readFailure ?? context.t(report == null ? 'usage.none_heard' : 'usage.nothing_reported'),
        key: const Key('account-usage-empty'),
        style: small,
      );
    }
    final text = Theme.of(context).textTheme;
    Widget bucketOf(UsageBucket bucket, {required bool models}) => Padding(
      key: Key('account-usage ${bucket.id}'),
      padding: const EdgeInsets.only(bottom: 12),
      child: _Bucket(
        bucket: bucket,
        now: at,
        warnPermille: warnPermille ?? UsageWarn.of(context),
        large: large,
        readAt: bucket.observedAt > 0 ? bucket.observedAt : (readAt ?? report?.observedAt ?? 0),
        models: models,
      ),
    );
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      if (spent case final spent?)
        Padding(
          padding: const EdgeInsets.only(bottom: 12),
          child: _Spending(spent: spent, large: large),
        ),
      for (final (group, buckets) in sections)
        if (group == null)
          for (final bucket in buckets) bucketOf(bucket, models: true)
        else
          Padding(
            key: Key('account-group $group'),
            padding: const EdgeInsets.only(bottom: 4),
            child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
              Text(group, style: text.titleSmall),
              // A group's windows share its models: they are said once, under its name.
              if (_sharedModels(buckets, AppText.of(context)) case final models?)
                Padding(
                  padding: const EdgeInsets.only(top: 2),
                  child: Text(context.t('usage.models', {'models': models}), key: Key('account-models $group'), style: small),
                ),
              const SizedBox(height: 8),
              Padding(
                padding: const EdgeInsets.only(left: 12),
                child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
                  for (final bucket in buckets) bucketOf(bucket, models: _sharedModels(buckets, AppText.of(context)) == null),
                ]),
              ),
            ]),
          ),
    ]);
  }
}

/// What went through the host on a key: today and the last 30 days, with no bar or share since no limit is known.
class _Spending extends StatelessWidget {
  const _Spending({required this.spent, required this.large});

  final KeySpending spent;
  final bool large;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final text = Theme.of(context).textTheme;
    final small = text.bodySmall?.copyWith(color: scheme.onSurfaceVariant);
    String said(SpendingPeriod period) => switch ((period.costMicroUsd, period.unpricedTokens)) {
      (final cost?, final tokens?) => context.t('usage.spent_both', {'cost': dollars(cost), 'tokens': groupDigits(tokens)}),
      (final cost?, null) => dollars(cost),
      (null, final tokens?) => context.t('usage.spent_tokens', {'tokens': groupDigits(tokens)}),
      (null, null) => context.t('usage.spent_nothing'),
    };
    Widget row(String id, SpendingPeriod period) => Padding(
      padding: const EdgeInsets.only(top: 4),
      child: Row(crossAxisAlignment: CrossAxisAlignment.baseline, textBaseline: TextBaseline.alphabetic, children: [
        Text(context.t('usage.spent_$id'), style: text.bodyMedium),
        const SizedBox(width: 12),
        Expanded(child: Text(said(period), key: Key('key-spent $id'), textAlign: TextAlign.end, style: large ? text.titleMedium : text.bodyMedium)),
      ]),
    );
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      Text(context.t('usage.spent_title'), style: text.titleSmall),
      if (spent.isEmpty)
        Padding(
          padding: const EdgeInsets.only(top: 4),
          child: Text(context.t('usage.spent_none'), key: const Key('key-spent none'), style: text.bodyMedium),
        )
      else ...[row('today', spent.today), row('month', spent.last30Days)],
      Padding(
        padding: const EdgeInsets.only(top: 4),
        child: Text(context.t('usage.spent_note'), key: const Key('key-spent note'), style: small),
      ),
    ]);
  }
}

/// What every bucket of a group says of its models, when they all say the same; null when one differs or none says.
String? _sharedModels(List<UsageBucket> buckets, AppWords words) {
  final said = {for (final bucket in buckets) modelsText(bucket, words: words)};
  return said.length == 1 ? said.first : null;
}

class _Bucket extends StatelessWidget {
  const _Bucket({required this.bucket, required this.now, required this.warnPermille, required this.large, required this.readAt, required this.models});

  final UsageBucket bucket;
  final int now;
  /// From this many thousandths used a bucket shows as running low; the threshold of [UsageWarn] when null.
  final int warnPermille;
  final bool large;
  final int readAt;

  /// Whether the models the bucket covers are said under it, as they are not once for a group.
  final bool models;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final text = Theme.of(context).textTheme;
    final small = text.bodySmall?.copyWith(color: scheme.onSurfaceVariant);
    final words = AppText.of(context);
    final left = bucket.isDisabled ? words('usage.disabled') : leftText(bucket, now, words: words) ?? (bucket.isExhausted ? words('usage.limit_reached') : figureOf(bucket));
    final level = levelOf(bucket, now, warnPermille: warnPermille);
    final colour = switch (level) {
      UsageLevel.danger => scheme.error,
      UsageLevel.warn => scheme.tertiary,
      UsageLevel.calm => scheme.primary,
    };
    final used = bucket.pastReset(now) ? null : bucket.fractionPermille;
    final reset = bucket.isDisabled ? null : resetText(bucket, now, words: words), pace = forecastText(bucket, now, words: words);
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      Row(children: [
        Expanded(child: Text(bucket.name, style: text.bodyMedium)),
        if (left != null)
          Text(left, key: Key('account-left ${bucket.id}'), style: (large ? text.titleLarge : text.bodyMedium)?.copyWith(color: colour)),
      ]),
      if (used != null)
        Padding(
          padding: const EdgeInsets.symmetric(vertical: 4),
          child: ClipRRect(
            borderRadius: BorderRadius.circular(3),
            child: LinearProgressIndicator(value: (1000 - used) / 1000, minHeight: 6, color: colour, backgroundColor: scheme.surfaceContainerHighest),
          ),
        ),
      if (large && level != UsageLevel.calm)
        Row(key: Key('account-state ${bucket.id}'), children: [
          Icon(level == UsageLevel.danger ? Icons.error_outline : Icons.warning_amber_rounded, size: 16, color: colour),
          const SizedBox(width: 4),
          Text(
            words(bucket.isExhausted ? 'usage.limit_reached' : level == UsageLevel.danger ? 'usage.almost_used' : 'usage.running_low'),
            style: small?.copyWith(color: colour),
          ),
        ]),
      if (models)
        if (modelsText(bucket, words: words) case final covered?) Text(context.t('usage.models', {'models': covered}), key: Key('account-models ${bucket.id}'), style: small),
      if (reset != null) Text(reset, key: Key('account-reset ${bucket.id}'), style: small),
      if (sourceText(bucket, words: words) case final source?) Text(source, key: Key('account-source ${bucket.id}'), style: small),
      if (pace != null) Text(pace, key: Key('account-pace ${bucket.id}'), style: small?.copyWith(color: level == UsageLevel.calm ? null : colour)),
      if (large && readAt > 0) _read(small, scheme, words),
    ]);
  }

  /// When the figure was read, and a warning in words once it is old enough to have changed.
  Widget _read(TextStyle? small, ColorScheme scheme, AppWords words) {
    final age = now - readAt;
    final stale = age > staleAfter.inSeconds;
    return Text(
      words(stale ? 'usage.read_stale' : 'usage.read_at', {'ago': _ago(age, words)}),
      key: Key('account-read ${bucket.id}'),
      style: small?.copyWith(color: stale ? scheme.tertiary : null),
    );
  }
}
