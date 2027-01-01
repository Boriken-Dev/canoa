import 'package:canoa_client/acp/child_view.dart';
import 'package:coqui_acp_chat/coqui_acp_chat.dart' show Compaction, MessageRole, ToolCall;
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart';
import 'package:flutter/widgets.dart';

import '../acp/delegate.dart' show TaskUsage;
import '../session_store.dart';
import 'delegation_row.dart';
import 'session_views.dart' show SessionEntries;

export 'package:canoa_client/acp/child_view.dart';

/// The children one card stands for.
final class DelegationView {
  const DelegationView(this.children);

  final List<ChildView> children;

  /// How many children are in [state].
  int count(ChildState state) => children.where((child) => child.state == state).length;

  /// The children that have not ended.
  int get live => children.where((child) => child.live).length;
  int get failed => count(ChildState.failed);
  int get stopped => count(ChildState.cancelled);

  /// The children that wait for the person.
  int get needInput => count(ChildState.waitingForInput);

  /// The counts as parts of a line, each child in exactly one: "2 working", "1 needs input", "1 done". Starting and waiting for a
  /// task count as working. A state no child is in has no part.
  List<(String, ChildState)> get parts {
    int n(Iterable<ChildState> states) => children.where((child) => states.contains(child.state)).length;
    final counts = [
      (n(const [ChildState.starting, ChildState.working, ChildState.waitingForTask]), 'working', ChildState.working),
      (needInput, 'needs input', ChildState.waitingForInput),
      (count(ChildState.completed), 'done', ChildState.completed),
      (failed, 'failed', ChildState.failed),
      (stopped, 'cancelled', ChildState.cancelled),
      (count(ChildState.unknown), 'unknown', ChildState.unknown),
    ];
    return [for (final (number, word, state) in counts) if (number > 0) ('$number $word', state)];
  }

  /// "4 subagents · 2 working · 1 needs input · 1 done".
  String get summary => [subagents(children.length), for (final (text, _) in parts) text].join(' · ');

  /// How long the children have been at it: from the first start to now, or to the last end once none runs; null when none has a
  /// start.
  Duration? elapsedAt(DateTime now) {
    final starts = [for (final child in children) ?child.started];
    if (starts.isEmpty) return null;
    final first = starts.reduce((a, b) => a.isBefore(b) ? a : b);
    final ends = [for (final child in children) ?child.ended];
    final last = live == 0 && ends.isNotEmpty ? ends.reduce((a, b) => a.isAfter(b) ? a : b) : now;
    final span = last.difference(first);
    return span.isNegative ? Duration.zero : span;
  }
}

Lineage sessionLineage(ChatSession session) {
  final asking = <String, String>{};
  for (final question in session.pendingPermissions) {
    if (question.task case final task?) asking.putIfAbsent(task.id, () => question.title);
  }
  return Lineage.of(session.tasks, asking: asking);
}

/// The rows the session inspector's Lineage list draws: one per task of [session], each task followed by those it started. Each has
/// its source's mark ([ChildView.provider]), title, state and elapsed time ([ChildView.elapsedAt]); [SessionStore.openChild] opens
/// its thread.
List<ChildView> lineage(ChatSession session) => sessionLineage(session).views;

/// The entry of a transcript that stands for a turn's delegation tool calls: one row for all its children.
final class DelegationEntry implements ChatEntryData {
  const DelegationEntry({required this.view, required this.at, required this.now, required this.onOpen});

  final DelegationView view;
  @override
  final DateTime at;

  /// What the time is, for the lengths the row shows.
  final DateTime Function() now;

  /// Opens a child's thread.
  final void Function(String taskId) onOpen;

  @override
  MessageRole get role => MessageRole.notice;

  @override
  String get text {
    return '${subagents(view.children.length)}: ${[for (final child in view.children) '${child.title} (${child.word})'].join(', ')}';
  }

  @override
  ToolCall? get tool => null;

  @override
  Compaction? get compaction => null;
}

/// [session]'s entries with each turn's delegation tool calls, and the `task_status` and `cancel` calls that went with them, folded
/// into one [DelegationEntry] where the turn's first of them was. A call is a turn's when its result names the task; a task no call
/// names (an agent that shows no result) goes to the last turn that delegated. Calls with no task of this app's to show for them
/// stay as the agent sent them.
List<ChatEntryData> delegationEntries(ChatSession session, {required void Function(String taskId) onOpen, required DateTime Function() now}) {
  final entries = session.entries;
  if (session.tasks.isEmpty) return entries;
  final turns = <int, List<int>>{};
  var turn = 0;
  for (var i = 0; i < entries.length; i++) {
    if (entries[i].role == MessageRole.user) turn++;
    final tool = entries[i].tool;
    if (tool != null && (isDelegationCall(tool) || session.tasks.nativeOf(tool.id) != null)) (turns[turn] ??= []).add(i);
  }
  if (turns.isEmpty) return entries;
  final named = <int, List<String>>{};
  final claimed = <String>{};
  for (final MapEntry(:key, :value) in turns.entries) {
    for (final i in value) {
      final own = session.tasks.nativeOf(entries[i].tool!.id);
      if (own != null && claimed.add(own.id)) (named[key] ??= []).add(own.id);
      for (final id in delegationIds(entries[i].tool!)) {
        if (session.tasks[id] != null && claimed.add(id)) (named[key] ??= []).add(id);
      }
    }
  }
  final unnamed = [for (final task in session.tasks.all) if (!task.native && !claimed.contains(task.id)) task.id];
  if (unnamed.isNotEmpty) (named[turns.keys.last] ??= []).addAll(unnamed);

  final tree = sessionLineage(session);
  final folded = <int>{};
  final out = <ChatEntryData>[];
  for (var i = 0; i < entries.length; i++) {
    final tool = entries[i].tool;
    if (tool == null || !(isDelegationCall(tool) || session.tasks.nativeOf(tool.id) != null)) {
      out.add(entries[i]);
      continue;
    }
    // Which turn this call is of: the one whose list holds it.
    final mine = turns.entries.firstWhere((entry) => entry.value.contains(i)).key;
    final ids = named[mine];
    if (ids == null || ids.isEmpty) {
      out.add(entries[i]);
      continue;
    }
    if (!folded.add(mine)) continue;
    out.add(DelegationEntry(
      view: DelegationView([for (final id in ids) ?tree[id]]),
      at: entries[i].at,
      now: now,
      onOpen: onOpen,
    ));
  }
  return out;
}

/// Draws a [DelegationEntry] as its row, and passes on any other.
Widget? drawDelegation(BuildContext context, ChatEntryData entry) =>
    entry is DelegationEntry ? DelegationRow(view: entry.view, now: entry.now, onOpen: entry.onOpen) : null;

/// Canoa's own content kinds for the conversation's renderer registry.
const ChatRenderers delegationRenderers = ChatRenderers(entry: [drawDelegation]);

/// A child's tokens in one line, each counter it reported and "Not reported" for the rest, so a missing counter is never read as 0:
/// "Input 120 · Output 30 · Cache read Not reported · Cache write Not reported". A child that reported none says only that.
String tokensLine(TaskUsage? usage) {
  if (usage == null) return 'Not reported';
  String of(int? count) => count == null ? 'Not reported' : compactCount(count);
  return 'Input ${of(usage.input)} · Output ${of(usage.output)} · Cache read ${of(usage.cacheRead)} · Cache write ${of(usage.cacheWrite)}';
}
