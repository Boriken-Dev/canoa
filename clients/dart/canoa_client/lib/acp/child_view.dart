import 'package:caney_core/caney_core.dart' show AppWords;
import 'package:coqui_acp_chat/coqui_acp_chat.dart' show ToolCall, ToolText;

import '../brand.dart';
import '../l10n/base_text.dart';
import 'delegate.dart';

/// The name the host gives its delegation tools as an MCP server. A tool call named for another server is not the host's.
const String delegationServer = '${Brand.program}-delegate';

const _delegationTools = {'delegate_task', 'task_status', 'cancel'};

final _server = RegExp(
  '(^|[^\\w-])${RegExp.escape(delegationServer)}(?![\\w-])',
);

/// Whether [tool] is a call of the host's own delegation tools: its title names the host's server and one of the three tools, in
/// whatever shape the agent writes them (`canoa-delegate: delegate_task`, `mcp__canoa-delegate__cancel`).
bool isDelegationCall(ToolCall tool) =>
    _server.hasMatch(tool.title) &&
    _delegationTools.any(
      (name) => RegExp('(^|[^\\w])$name(?![\\w])').hasMatch(tool.title),
    );

/// One task as the card, the waiting line and the lineage show it: plain data, with no widget and no session in it.
final class ChildView {
  const ChildView({
    required this.id,
    required this.title,
    required this.source,
    required this.phase,
    this.started,
    this.ended,
    this.message,
    this.native = false,
    this.parent,
    this.depth = 0,
    this.waitingForTask = false,
    this.lost = false,
    this.asks,
    this.updated,
    this.usage,
  });

  final String id;
  final String title;

  /// The name of the source the task runs on, which is its entry in canoa.cfg.
  final String source;
  final TaskPhase phase;
  final DateTime? started, ended;

  /// What the host last said of its state: a refusal's reason, what a failure was.
  final String? message;

  /// Whether the conversation's own agent started it, not the host's delegation tools: it cannot be stopped from here.
  final bool native;

  /// The task that started it, when one did.
  final String? parent;

  /// How many tasks stand above it in the lineage.
  final int depth;

  /// Whether it is waiting on a task of its own to end.
  final bool waitingForTask;

  /// Whether its connection ended while it ran, so how it ended is not known.
  final bool lost;

  /// What its agent asks of the person, when it waits for an answer; null otherwise.
  final String? asks;

  /// What its own session spent, where the host said; null when nobody reported it.
  final TaskUsage? usage;

  /// When the app last heard of it.
  final DateTime? updated;

  /// The provider whose mark stands for the source.
  String get provider => source.toLowerCase();

  /// Whether the task has not ended.
  bool get live => !phase.ended;

  /// Whether it ended without its reply: it failed or was refused.
  bool get failed => phase == TaskPhase.failed || phase == TaskPhase.rejected;

  /// Whether nothing is known of how it ended: its connection went with it running.
  bool get unknown => lost && phase == TaskPhase.canceled;

  /// The state, in the words the lineage uses.
  ChildState get state {
    if (unknown) return ChildState.unknown;
    if (asking) return ChildState.waitingForInput;
    return switch (phase) {
      TaskPhase.submitted => ChildState.starting,
      TaskPhase.working =>
        waitingForTask ? ChildState.waitingForTask : ChildState.working,
      TaskPhase.inputRequired ||
      TaskPhase.authRequired => ChildState.waitingForInput,
      TaskPhase.completed => ChildState.completed,
      TaskPhase.failed || TaskPhase.rejected => ChildState.failed,
      TaskPhase.canceled => ChildState.cancelled,
    };
  }

  /// The state as one word.
  String get wordKey =>
      'children.state.' +
      switch (phase) {
        _ when unknown => 'unknown',
        TaskPhase.authRequired => 'authRequired',
        TaskPhase.rejected => 'rejected',
        _ => state.name,
      };

  String get word => wordIn(baseLanguage);

  String wordIn(String language) =>
      AppWords(language, app: canoaWords, brand: canoaBrand)(wordKey);

  /// Whether its question or approval waits for the person: the thing a collapsed row has to show.
  bool get asking => live && asks != null;

  /// How long it ran, or has run at [now]; null when the host never said when it started.
  Duration? elapsedAt(DateTime now) {
    final from = started;
    if (from == null) return null;
    final span = (ended ?? now).difference(from);
    return span.isNegative ? Duration.zero : span;
  }

  static ChildView of(
    DelegateTask task, {
    String? parent,
    int depth = 0,
    bool waitingForTask = false,
    String? asks,
  }) => ChildView(
    id: task.id,
    title: task.title,
    source: task.source,
    phase: task.phase,
    started: task.started,
    ended: task.ended,
    message: task.message,
    native: task.native,
    parent: parent,
    depth: depth,
    waitingForTask: waitingForTask,
    lost: task.lost,
    asks: asks,
    updated: task.updated ?? task.ended ?? task.started,
    usage: task.usage,
  );
}

/// Where a subagent is, as the lineage names it.
enum ChildState {
  starting,
  working,
  waitingForInput,
  waitingForTask,
  completed,
  failed,
  cancelled,
  unknown,
}

/// Every task of [session] as the views show it, each with its parent, its depth and what it waits on. A task whose own task is
/// still running waits for it; the questions the conversation holds for a task are on that task's view.
final class Lineage {
  Lineage._(this.views, this._byId);

  factory Lineage.of(
    DelegateTasks tasks, {
    Map<String, String> asking = const {},
    bool attentionFirst = false,
  }) {
    final all = tasks.all;
    final byParent = <String?, List<DelegateTask>>{};
    for (final task in all) {
      byParent.putIfAbsent(tasks.parentOf(task)?.id, () => []).add(task);
    }
    if (attentionFirst) {
      int priority(DelegateTask task) {
        if (task.phase.ended) return 2;
        if (asking.containsKey(task.id) || task.phase.waitingOnPerson) return 0;
        return 1;
      }

      for (final siblings in byParent.values) {
        siblings.sort((a, b) {
          final rank = priority(a).compareTo(priority(b));
          return rank == 0 ? a.order.compareTo(b.order) : rank;
        });
      }
    }
    final views = <ChildView>[];
    final placed = <String>{};
    void place(DelegateTask task, String? parent, int depth) {
      if (!placed.add(task.id)) return;
      final below = byParent[task.id] ?? const [];
      views.add(
        ChildView.of(
          task,
          parent: parent,
          depth: depth,
          waitingForTask: below.any((child) => !child.phase.ended),
          asks:
              asking[task.id] ??
              (task.phase.waitingOnPerson ? task.message : null),
        ),
      );
      for (final child in below) {
        place(child, task.id, depth + 1);
      }
    }

    for (final task in byParent[null] ?? const <DelegateTask>[]) {
      place(task, null, 0);
    }
    // A cycle among parents would leave tasks unplaced; they still show, as roots.
    for (final task in all) {
      place(task, null, 0);
    }
    return Lineage._(views, {for (final view in views) view.id: view});
  }

  /// The tasks, each followed by the tasks it started.
  final List<ChildView> views;
  final Map<String, ChildView> _byId;

  ChildView? operator [](String id) => _byId[id];
}

final _taskId = RegExp(r'"taskId"\s*:\s*"([^"\\]{1,200})"');

/// The task ids named in a delegation tool's result.
Iterable<String> delegationIds(ToolCall tool) sync* {
  for (final block in tool.blocks.whereType<ToolText>()) {
    for (final match in _taskId.allMatches(block.text)) {
      yield match.group(1)!;
    }
  }
}
