/// The line that stays under a step: who answered its request, what, and when.
library;

import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart' show ChatEntry, ChatEntryData, shortLine;
import 'package:material_ui/material_ui.dart';

import '../acp/client.dart';
import '../l10n/app_text.dart';
import '../session_store.dart';

/// A record as a sentence. [mine] is an answer given from this window, or from another of the same device and name.
String answerWords(AppText t, AnswerRecord record, {required bool mine, bool elsewhereNow = false}) {
  if (record.how == 'timeout') return t('answer.timeout');
  final what = record.cancelled
      ? 'cancelled'
      : switch (record.kind) {
          'allow_once' => 'allow_once',
          'allow_always' => 'allow_always',
          'reject_once' || 'reject_always' => 'deny',
          _ => 'other',
        };
  final then = what == 'deny' && (record.then == 'stop' || record.then == 'message') ? record.then : null;
  if (record.how == 'person' && mine) {
    return then == null ? t('answer.mine.$what') : t('answer.mine.$then');
  }
  final where = _where(t, record, elsewhereNow: elsewhereNow);
  return t('answer.${then ?? what}', {'where': where});
}

String _where(AppText t, AnswerRecord record, {required bool elsewhereNow}) {
  final name = record.name, rule = record.rule;
  switch (record.how) {
    case 'rule':
      return rule == null ? t('answer.where.rule') : t('answer.where.rule_in', {'rule': rule});
    case 'bypass':
      return t('answer.where.bypass');
    case 'profile':
      return t('answer.where.hook', {'name': name ?? ''});
    case 'approver':
      return t('answer.where.approver', {'name': name ?? ''});
  }
  // Another window of this same device says no more than that it was another one.
  if (elsewhereNow && answerDevice != null && record.device == answerDevice!.kind && name == answerDevice!.name) {
    return t('answer.where.window');
  }
  return switch (record.device ?? record.via) {
    'extension' => name == null ? t('answer.where.extension') : t('answer.where.extension_named', {'name': name}),
    'phone' => t('answer.where.phone'),
    'browser' || 'page' => name == null ? t('answer.where.browser') : t('answer.where.browser_named', {'name': name}),
    'app' => t('answer.where.app'),
    'host' => t('answer.where.host'),
    _ => t('answer.where.device'),
  };
}

/// When, as the person reads it: the hour today, the date and the hour otherwise.
String answerTime(BuildContext context, DateTime now, DateTime at) {
  final words = MaterialLocalizations.of(context);
  final local = at.toLocal();
  final time = words.formatTimeOfDay(TimeOfDay.fromDateTime(local), alwaysUse24HourFormat: MediaQuery.alwaysUse24HourFormatOf(context));
  return DateUtils.isSameDay(now, local) ? time : '${words.formatShortMonthDay(local)} $time';
}

/// The line for [call] of [session].
String answerLine(BuildContext context, ChatSession session, String call, AnswerRecord record, DateTime now) {
  final here = session.answeredHere.contains(call);
  final live = session.answeredLive.contains(call);
  final device = answerDevice;
  final alike = device != null && record.device == device.kind && record.name == device.name;
  final words = answerWords(AppText.of(context), record, mine: here || (alike && !live), elsewhereNow: live && !here);
  final at = record.at;
  return at == null ? words : AppText.of(context)('answer.at', {'line': words, 'time': answerTime(context, now, at)});
}

// One entry for each record and wording, so the transcript sees the same line from one build to the next.
final Expando<Map<String, ChatEntry>> _lines = Expando();

/// [entries] with a line under each step whose request somebody answered. A step the transcript does not hold has no line.
/// A finished turn is folded up to its last call, which leaves that call's line alone under the fold, so where a turn has
/// several calls each line names its own.
List<ChatEntryData> withAnswers(BuildContext context, ChatSession session, List<ChatEntryData> entries, {DateTime? now}) {
  if (session.answers.isEmpty) return entries;
  final today = now ?? DateTime.now();
  final held = _lines[session] ??= {};
  ChatEntry line(String call, String? step, AnswerRecord record, DateTime at) {
    var text = answerLine(context, session, call, record, today);
    if (step != null) text = AppText.of(context)('answer.step', {'step': step, 'line': text});
    final key = 'answer:$call';
    final kept = held[key];
    if (kept != null && kept.text == text) return kept;
    return held[key] = ChatEntry(MessageRole.notice, text, at: record.at ?? at, key: key, version: text);
  }

  // How many calls each turn holds: a turn starts at a message of the person.
  final calls = [0];
  for (final entry in entries) {
    if (entry.role == MessageRole.user) calls.add(0);
    if (entry.tool != null) calls.last++;
  }
  var turn = 0;
  final shown = <ChatEntryData>[];
  for (final entry in entries) {
    if (entry.role == MessageRole.user) turn++;
    shown.add(entry);
    final tool = entry.tool;
    final record = tool == null ? null : session.answers[tool.id];
    if (record != null) shown.add(line(tool!.id, calls[turn] > 1 ? shortLine(tool.title) : null, record, entry.at));
  }
  return shown;
}
