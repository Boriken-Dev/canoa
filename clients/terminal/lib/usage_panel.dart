import 'dart:async';

import 'package:canoa_client/accounts/account_models.dart';
import 'package:canoa_client/control/control_client.dart' show hostWords;
import 'package:canoa_client/usage/usage_host.dart';
import 'package:caney_core/chords.dart';
import 'package:caney_tui/caney_tui.dart';
import 'package:coqui_acp_chat/coqui_acp_chat.dart' show UsageBucket, UsageReport, UsageUnit;

import 'chat.dart' show tr;

/// Formats a fixed-window refill time in the reader's own local time (`HH:MM` today, else `YYYY-MM-DD HH:MM`), or a token-bucket rate.
String? formatLocalRefill(UsageBucket bucket, DateTime now) {
  final nowSec = now.millisecondsSinceEpoch ~/ 1000;
  final refill = bucket.refill;
  if (refill.isFixedWindow) {
    final end = refill.resetsAt;
    if (end == null) return null;
    if (end <= nowSec) return tr('usage.reset_unreported');
    return tr('usage_refills', {'when': formatLocalTime(end, now)});
  }
  if (refill.isTokenBucket) {
    final per = refill.per!;
    if (per <= Duration.zero) return null;
    final perSecond = refill.amount! * 1000000 / per.inMicroseconds;
    final (rate, span) = per >= const Duration(hours: 1) ? (perSecond * 3600, 'h') : (perSecond * 60, 'min');
    final amount = bucket.unit == UsageUnit.microUsd ? formatDollars(rate.round()) : _compactCount(rate.round());
    final unit = _unitWords(bucket.unit);
    return '$amount${unit == null ? '' : ' $unit'}/$span';
  }
  return null;
}

/// Formats Unix [seconds] in the reader's local time zone: `HH:MM` when on the same local day as [now], else `YYYY-MM-DD HH:MM`.
String formatLocalTime(int seconds, DateTime now) {
  final at = DateTime.fromMillisecondsSinceEpoch(seconds * 1000).toLocal();
  final localNow = now.toLocal();
  String two(int n) => n.toString().padLeft(2, '0');
  final clock = '${two(at.hour)}:${two(at.minute)}';
  if (at.year == localNow.year && at.month == localNow.month && at.day == localNow.day) {
    return clock;
  }
  return '${at.year}-${two(at.month)}-${two(at.day)} $clock';
}

/// Short visual bar for [leftPercent] (0..100). Partial left is never drawn empty; partial used is never drawn full.
String usageBar(int leftPercent, {int width = 10}) {
  final clamped = leftPercent.clamp(0, 100);
  int filled;
  if (clamped == 0) {
    filled = 0;
  } else if (clamped == 100) {
    filled = width;
  } else {
    filled = (clamped * width / 100).round().clamp(1, width - 1);
  }
  return '[${'█' * filled}${'░' * (width - filled)}]';
}

String _compactCount(int count) {
  String scaled(double value, String suffix) {
    final text = value >= 100 || value == value.roundToDouble() ? value.round().toString() : value.toStringAsFixed(1);
    return '$text$suffix';
  }

  if (count < 1000) return '$count';
  if (count < 1000000) return scaled(count / 1000, 'k');
  if (count < 1000000000) return scaled(count / 1000000, 'M');
  return scaled(count / 1000000000, 'G');
}

String? _unitWords(UsageUnit unit) => switch (unit) {
  UsageUnit.tokens => 'tokens',
  UsageUnit.requests => 'requests',
  UsageUnit.microUsd || UsageUnit.permille => null,
  _ => unit.name,
};

String? _unmeasuredFigure(UsageBucket bucket) {
  final unit = _unitWords(bucket.unit);
  final tail = unit == null ? '' : ' $unit';
  String count(int value) => bucket.unit == UsageUnit.microUsd ? formatDollars(value) : _compactCount(value);
  if (bucket.used case final used?) return '${count(used)}$tail';
  if (bucket.remaining case final remaining?) return '${count(remaining)}$tail';
  return null;
}

/// One limit line for [bucket], never showing an unreported limit as 0% or 100%.
String formatBucketLine(UsageBucket bucket, DateTime now, {bool narrow = false}) {
  final nowSec = now.millisecondsSinceEpoch ~/ 1000;
  final name = disclose(bucket.name);
  if (bucket.isDisabled) return '$name · ${tr('usage.disabled')}';
  if (bucket.pastReset(nowSec)) return '$name · ${tr('usage.reset_unreported')}';
  final refill = formatLocalRefill(bucket, now);
  final used = bucket.isExhausted ? 1000 : bucket.fractionPermille;
  if (used == null) {
    final figure = _unmeasuredFigure(bucket) ?? tr('usage.not_reported');
    return [name, figure, ?refill].join(' · ');
  }
  final leftPct = bucket.isExhausted ? 0 : percentLeftOf(1000 - used);
  final bar = usageBar(leftPct, width: narrow ? 6 : 10);
  return [name, '$bar $leftPct%', ?refill].join('  ');
}

/// One line summarizing API key spending (`through_canoa`).
String formatKeySpending(KeySpending spent) {
  if (spent.isEmpty) return '${tr('usage.spent_title')}: ${tr('usage.spent_none')}';
  String period(SpendingPeriod p) => switch ((p.costMicroUsd, p.unpricedTokens)) {
    (final cost?, final tokens?) => '${formatDollars(cost)} + ${formatGroupedDigits(tokens)} tokens',
    (final cost?, null) => formatDollars(cost),
    (null, final tokens?) => tr('usage.spent_tokens', {'tokens': formatGroupedDigits(tokens)}),
    (null, null) => tr('usage.spent_nothing'),
  };
  return '${tr('usage.spent_title')}: ${tr('usage.spent_today')} ${period(spent.today)} · ${tr('usage.spent_month')} ${period(spent.last30Days)}';
}

final class _UsageEntry {
  _UsageEntry({
    required this.id,
    required this.name,
    required this.provider,
    required this.automatic,
    required this.current,
    this.account,
    this.report,
    this.spent,
    this.who,
  });

  final String id;
  final String name;
  final String provider;
  final bool automatic;
  final bool current;
  final AccountInfo? account;
  UsageReport? report;
  KeySpending? spent;
  AccountWho? who;
  String? readFailure;
  ReadNote? note;
}

/// The `/usage` view: shows cached limits at once, then refreshes each account concurrently via `usage/read`.
final class UsagePanel {
  UsagePanel({
    required this.listAccounts,
    required this.source,
    required this.reader,
    required this.currentAccount,
    this.currentHarness,
    this.onChanged,
    this.onCurrentReport,
    this.now = DateTime.now,
    required this.plain,
  });

  final Future<List<AccountInfo>> Function() listAccounts;
  final UsageSource source;
  final UsageReader reader;
  final String? Function() currentAccount;
  final String? Function()? currentHarness;
  final void Function()? onChanged;
  final void Function(UsageReport report)? onCurrentReport;
  final DateTime Function() now;
  final bool plain;

  bool _open = false;
  bool _reading = false;
  int _offset = 0;
  int _run = 0;
  String? _error;
  List<_UsageEntry> _entries = const [];
  final _fixed = <Line>[];

  bool get open => _open;
  bool get reading => _reading;

  bool _isCurrent(AccountInfo account) {
    final active = currentAccount();
    if (active != null && active.isNotEmpty) {
      if (account.name == active || account.id == active) return true;
    }
    if (account.automatic && (active == null || active.isEmpty || active == localAccount)) {
      final harness = currentHarness?.call();
      if (harness != null && (account.agent == harness || account.groupId == harness || account.fits.contains(harness))) {
        return true;
      }
    }
    return false;
  }

  /// Opens `/usage`. Shows what the host has at once and starts reading each account anew.
  Future<void> show() async {
    final run = ++_run;
    _error = null;
    _offset = 0;
    if (!plain) {
      _open = true;
      _reading = true;
      onChanged?.call();
    }
    await _loadInitial(run);
    if (run != _run) return;
    if (plain) {
      if (_error case final why?) {
        _fixed.add([Span(tr('usage_read_failed', {'why': disclose(why)}))]);
        onChanged?.call();
        return;
      }
      if (_entries.isEmpty) {
        _fixed.add([Span(tr('usage_empty'))]);
        onChanged?.call();
        return;
      }
      if (_entries.any((e) => e.report != null && e.report!.buckets.isNotEmpty)) {
        _appendPlainLines(_fixed);
      }
      _fixed.add([Span(tr('usage_reading'))]);
      onChanged?.call();
      await _readAll(run);
      if (run != _run) return;
      _appendPlainLines(_fixed);
      onChanged?.call();
      return;
    }
    onChanged?.call();
    unawaited(_readAll(run));
  }

  Future<void> _loadInitial(int run) async {
    List<AccountInfo> accounts;
    try {
      accounts = await listAccounts();
    } on Object catch (error) {
      if (run != _run) return;
      _error = hostWords(error);
      _reading = false;
      _entries = const [];
      return;
    }
    List<UsageRow> cached = const [];
    try {
      final raw = await source.limits();
      cached = [for (final item in raw) ?UsageRow.parse(item)];
    } on Object {
      // A host with no cached limits still lists its accounts and reads them.
    }
    if (run != _run) return;
    final byId = <String, UsageRow>{for (final row in cached) row.id: row};
    final machineLabel = tr('accounts.machine_login');
    final entries = <_UsageEntry>[];
    final seenIds = <String>{};
    for (final account in accounts) {
      seenIds.add(account.id);
      final heard = byId[account.id];
      final current = _isCurrent(account);
      entries.add(
        _UsageEntry(
          id: account.id,
          name: accountDisplayName(account, machineLoginLabel: machineLabel),
          provider: account.groupId,
          automatic: account.automatic,
          current: current,
          account: account,
          report: heard?.report,
          spent: heard?.spent,
          who: heard?.who,
        ),
      );
      if (current && heard != null) onCurrentReport?.call(heard.report);
    }
    for (final row in cached) {
      if (seenIds.contains(row.id)) continue;
      final active = currentAccount();
      final current = active != null && active.isNotEmpty && row.id == active;
      final localHarness = localHarnessOf(row.id);
      entries.add(
        _UsageEntry(
          id: row.id,
          name: localHarness != null ? machineLabel : row.id,
          provider: row.provider ?? localHarness ?? otherProvider,
          automatic: localHarness != null,
          current: current,
          report: row.report,
          spent: row.spent,
          who: row.who,
        ),
      );
      if (current) onCurrentReport?.call(row.report);
    }
    entries.sort((a, b) {
      if (a.current != b.current) return a.current ? -1 : 1;
      final byProvider = a.provider == b.provider
          ? 0
          : a.provider == otherProvider
          ? 1
          : b.provider == otherProvider
          ? -1
          : a.provider.compareTo(b.provider);
      if (byProvider != 0) return byProvider;
      if (a.automatic != b.automatic) return a.automatic ? -1 : 1;
      return a.name.toLowerCase().compareTo(b.name.toLowerCase());
    });
    _entries = entries;
  }

  Future<void> _readAll(int run) async {
    final targets = [for (final entry in _entries) if (entry.account != null) entry];
    if (targets.isEmpty) {
      _reading = false;
      onChanged?.call();
      return;
    }
    _reading = true;
    onChanged?.call();
    await Future.wait([
      for (final entry in targets) _readOne(run, entry),
    ]);
    if (run != _run) return;
    _reading = false;
    onChanged?.call();
  }

  Future<void> _readOne(int run, _UsageEntry entry) async {
    final account = entry.account!;
    try {
      final raw = await reader.read(
        account.name,
        harness: account.automatic ? (account.agent ?? account.fits.firstOrNull) : null,
        refresh: true,
      );
      if (run != _run) return;
      final row = UsageRow.parse(raw, accountId: account.id);
      if (row == null) return;
      if (row.report.buckets.isNotEmpty) {
        entry.report = row.report;
      } else if (entry.report == null) {
        entry.report = row.report;
      }
      if (row.spent != null) entry.spent = row.spent;
      if (row.who != null) entry.who = row.who;
      final failure = row.report.readFailure;
      if (row.report.buckets.isEmpty && row.spent == null) {
        if (failure != null) {
          entry.readFailure = failure;
          entry.note = ReadNote(ReadNoteKind.failed, failure);
        } else if (!row.report.supported) {
          entry.note = ReadNote(ReadNoteKind.notOffered, row.report.unsupportedBecause ?? tr('usage.read_not_offered'));
          entry.readFailure = null;
        } else {
          entry.note = ReadNote(ReadNoteKind.notYet, tr('usage.not_reported_yet'));
          entry.readFailure = null;
        }
      } else {
        entry.readFailure = failure;
        entry.note = null;
      }
      if (entry.current && entry.report != null) {
        onCurrentReport?.call(entry.report!);
      }
    } on Object catch (error) {
      if (run != _run) return;
      final why = hostWords(error);
      entry.readFailure = why;
      if ((entry.report?.buckets.isEmpty ?? true) && entry.spent == null) {
        entry.note = ReadNote(ReadNoteKind.failed, why);
      }
    }
    if (run == _run && !plain) onChanged?.call();
  }

  /// Drains any lines ready for plain output.
  List<Line> takePlain() {
    if (_fixed.isEmpty) return const [];
    final out = List<Line>.of(_fixed);
    _fixed.clear();
    return out;
  }

  void back() {
    _run++;
    _open = false;
    _reading = false;
  }

  Future<void> press(Stroke stroke) async {
    if (stroke.pasted) return;
    switch (stroke.chord) {
      case const Chord('Up'):
        if (_offset > 0) _offset--;
      case const Chord('Down'):
        _offset++;
      case const Chord('PageUp'):
        _offset = (_offset - 10).clamp(0, _offset);
      case const Chord('PageDown'):
        _offset += 10;
      default:
        if (stroke.chord == null && stroke.text.toLowerCase() == 'r' && !_reading) {
          await show();
        }
    }
  }

  List<Line> _buildLines({required int columns, required bool numbered}) {
    final lines = <Line>[];
    final at = now();
    final narrow = columns < 56;
    if (_error case final why?) {
      lines.add([Span(oneRow(tr('usage_read_failed', {'why': disclose(why)}), columns))]);
      return lines;
    }
    if (_entries.isEmpty) {
      lines.add([Span(oneRow(_reading ? tr('usage_reading') : tr('usage_empty'), columns))]);
      return lines;
    }
    for (final (index, entry) in _entries.indexed) {
      final header = [
        if (numbered) '${index + 1}  ${disclose(entry.name)}' else disclose(entry.name),
        if (entry.current) tr('usage_current'),
        if (entry.who case final who?) disclose(who.text),
      ].join(' · ');
      lines.add([Span(oneRow(header, columns), Style.bold)]);
      if (entry.account?.note case final loginNote?) {
        lines.add([Span(oneRow('  ${tr('usage.loginUnchecked', {'why': disclose(loginNote)})}', columns), Style.dim)]);
      }
      final report = entry.report;
      final buckets = report == null ? const <UsageBucket>[] : orderedBuckets(report, at.millisecondsSinceEpoch ~/ 1000);
      if (entry.spent case final spent?) {
        lines.add([Span(oneRow('  ${formatKeySpending(spent)}', columns))]);
      }
      for (final bucket in buckets) {
        lines.add([Span(oneRow('  ${formatBucketLine(bucket, at, narrow: narrow)}', columns))]);
      }
      if (buckets.isEmpty && entry.spent == null) {
        if (entry.note case final note?) {
          final text = note.kind == ReadNoteKind.failed
              ? tr('usage_read_failed', {'why': disclose(note.text)})
              : disclose(note.text);
          lines.add([Span(oneRow('  $text', columns), Style.dim)]);
        } else if (!_reading) {
          lines.add([Span(oneRow('  ${tr('usage.not_reported_yet')}', columns), Style.dim)]);
        }
      } else if (entry.readFailure case final failure?) {
        lines.add([Span(oneRow('  ${tr('usage_read_failed', {'why': disclose(failure)})}', columns), Style.dim)]);
      }
    }
    return lines;
  }

  void _appendPlainLines(List<Line> out) {
    out.add([Span(tr('usage_title'), Style.bold)]);
    out.addAll(_buildLines(columns: 1000, numbered: true));
  }

  void draw(List<Line> fixed, List<Line> live, TerminalSize size) {
    if (_fixed.isNotEmpty) {
      fixed.addAll(_fixed);
      _fixed.clear();
    }
    if (plain || !_open) return;
    live.add([Span(oneRow(tr('usage_title'), size.columns), Style.bold)]);
    if (_reading) {
      live.add([Span(oneRow(tr('usage_reading'), size.columns), Style.dim)]);
    }
    final content = _buildLines(columns: size.columns, numbered: false);
    final reserved = _reading ? 4 : 3;
    final rows = (size.rows - reserved).clamp(1, size.rows);
    final maxOffset = content.length > rows ? content.length - rows : 0;
    _offset = _offset.clamp(0, maxOffset);
    live.addAll(content.skip(_offset).take(rows));
    final footer = content.length > rows
        ? '${_offset + 1}-${(_offset + rows).clamp(1, content.length)} / ${content.length} · ${tr('usage_keys')}'
        : tr('usage_keys');
    live.add([Span(oneRow(footer, size.columns), Style.dim)]);
  }
}
