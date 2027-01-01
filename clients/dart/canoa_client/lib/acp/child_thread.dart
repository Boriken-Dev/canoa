import 'package:coqui_acp/coqui_acp.dart' show AcpSessionUpdate;
import 'package:coqui_acp_chat/coqui_acp_chat.dart' as pkg;

import 'delegate.dart';

/// What a child said, built from the updates the host sent, through the same model the conversation's own agent's updates go
/// through, so every card the transcript draws for the agent it draws for the child.
final class ChildThread {
  ChildThread(DelegateTask task)
    : _session = pkg.ChatSession(id: task.id, agent: task.source);

  final pkg.ChatSession _session;
  int _applied = 0;

  /// Takes what [task] heard since the last call.
  void sync(DelegateTask task) {
    final fresh = task.updatesSeen - _applied;
    if (fresh <= 0) return;
    final updates = task.updates;
    for (final raw in updates.sublist(
      updates.length - (fresh > updates.length ? updates.length : fresh),
    )) {
      _session.apply(AcpSessionUpdate(task.id, raw));
    }
    _applied = task.updatesSeen;
  }

  /// What the child has said, in order, for voice mode to follow.
  List<pkg.ChatMessage> get messages => _session.messages;
  Map<String, pkg.TerminalView> get terminals => _session.terminals;
  List<pkg.PlanEntry> get plan => _session.plan;
}
