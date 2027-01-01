import 'dart:async';

import 'package:coqui_acp/coqui_acp.dart';
import 'package:coqui_acp_chat/coqui_acp_chat.dart';

import 'chat.dart';

/// Keeps the program until everything typed has its answer, and refuses what the agent asks once
/// the input has ended and no answer can come.
class PipedInput {
  PipedInput(this.quit);

  final void Function(int code) quit;

  final _chats = <Conversation, _Answers>{};
  _Answers? _owed;
  var _ended = false;
  var _refused = false;
  var _pressing = 0;

  /// The conversation on the screen from here on.
  void show(Conversation conversation) => _owed = _chats.putIfAbsent(
    conversation,
    () => _Answers(conversation.session),
  );

  void forget(Conversation conversation) {
    final answers = _chats.remove(conversation);
    if (identical(_owed, answers)) _owed = null;
    answers?.dispose();
  }

  /// Runs [act], one key's work, and ends when what it sent is answered.
  Future<void> press(Future<void> Function() act) async {
    final owed = _owed;
    _pressing++;
    try {
      await act();
      await owed?.done;
    } finally {
      _pressing--;
    }
    if (_refused && _pressing == 0) quit(2);
  }

  void ended() {
    _ended = true;
    look();
  }

  /// Called at each change of the session: a question refused here lets its turn end.
  void look() {
    if (!_ended) return;
    for (final conversation in _chats.keys.toList()) {
      _refuse(conversation);
    }
  }

  void _refuse(Conversation conversation) {
    final session = conversation.session;
    var any = false;
    while (session.answerPermission(allow: false) ||
        session.answerQuestion(const AcpElicitCancel())) {
      any = true;
    }
    if (!any) return;
    _refused = true;
    conversation.note(tr('input_ended'));
  }
}

/// What one conversation still owes an answer to. The end of the input waits for it, so a program
/// that pipes its lines in reads every answer.
class _Answers {
  _Answers(this.session) {
    session.addListener(_look);
  }

  final ChatSession session;

  /// A queued message leaves the queue before the agent has it, and its turn begins after that.
  final _handing = <QueuedMessage>{};
  final _waiting = <Completer<void>>[];
  var _disposed = false;

  void dispose() {
    _disposed = true;
    session.removeListener(_look);
    _look();
  }

  bool get _busy =>
      !_disposed &&
      session.status != ChatStatus.disconnected &&
      (session.currentTurn != null ||
          _handing.isNotEmpty && session.queueHeld == null);

  void _look() {
    for (final message in _disposed ? const <QueuedMessage>[] : session.queue) {
      if (!_handing.add(message)) continue;
      void taken() {
        _handing.remove(message);
        _look();
      }

      message.handedOver.then((_) => taken(), onError: (Object _) => taken());
    }
    if (_busy) return;
    for (final waiting in _waiting) {
      waiting.complete();
    }
    _waiting.clear();
  }

  Future<void> get done async {
    while (_busy) {
      final waiting = Completer<void>();
      _waiting.add(waiting);
      await waiting.future;
      // A turn begins with the agent's word, which comes after it took the message.
      await Future<void>.delayed(const Duration(milliseconds: 100));
    }
  }
}
