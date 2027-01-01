import 'package:coqui_acp_chat/coqui_acp_chat.dart';

/// Order in the switcher. Failed and finished turns have equal priority.
enum OpenState {
  needsYou(0),
  done(1),
  failed(1),
  working(2),
  idle(3);

  const OpenState(this.order);
  final int order;
}

/// What is open and what happened since the person last looked.
final class OpenConversations {
  final _rows = <ChatSession, _Row>{};
  ChatSession? _shown;

  ChatSession? get shown => _shown;
  Iterable<ChatSession> get sessions => _rows.keys;

  void add(ChatSession session, {bool Function()? childNeedsYou}) {
    _rows[session] = _Row(
      _finished(session),
      session.needsYou || (childNeedsYou?.call() ?? false),
      childNeedsYou,
    );
    show(session);
  }

  void show(ChatSession session) {
    _shown = session;
    _rows[session]!.seen = _finished(session);
  }

  void remove(ChatSession session) {
    _rows.remove(session);
    if (_shown == session) _shown = null;
  }

  /// True once when a conversation in the background starts waiting for the person.
  bool changed(ChatSession session) {
    final row = _rows[session]!;
    final waiting = session.needsYou || (row.childNeedsYou?.call() ?? false);
    final notice = waiting && !row.waiting && session != _shown;
    row.waiting = waiting;
    if (session == _shown) row.seen = _finished(session);
    return notice;
  }

  int get needingYou => _rows.entries
      .where((row) => row.key != _shown && row.value.waiting)
      .length;

  OpenState state(ChatSession session) {
    final row = _rows[session]!;
    if (row.waiting) return OpenState.needsYou;
    final turn = _finished(session);
    final unseen = turn != null && turn != row.seen;
    if (session.status == ChatStatus.disconnected ||
        unseen && turn.outcome == TurnOutcome.failed) {
      return OpenState.failed;
    }
    if (unseen) return OpenState.done;
    if (session.status == ChatStatus.working || session.currentTurn != null) {
      return OpenState.working;
    }
    return OpenState.idle;
  }

  List<ChatSession> ordered() {
    final groups = List.generate(4, (_) => <ChatSession>[]);
    for (final session in sessions) {
      groups[state(session).order].add(session);
    }
    return groups.expand((group) => group).toList();
  }

  static ChatTurn? _finished(ChatSession session) => session.turns.reversed
      .where(
        (turn) =>
            turn.outcome == TurnOutcome.completed ||
            turn.outcome == TurnOutcome.failed,
      )
      .firstOrNull;
}

final class _Row {
  _Row(this.seen, this.waiting, this.childNeedsYou);
  final bool Function()? childNeedsYou;
  ChatTurn? seen;
  bool waiting;
}
