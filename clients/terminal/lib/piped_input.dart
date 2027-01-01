import 'dart:async';

import 'package:coqui_acp/coqui_acp.dart';
import 'package:coqui_acp_chat/coqui_acp_chat.dart';

import 'chat.dart';

/// Keeps the program until everything typed has its answer, and refuses what the agent asks once
/// the input has ended and no answer can come.
class PipedInput {
  PipedInput(this.quit);

  final void Function(int code) quit;

  Conversation? _conversation;
  _Answers? _owed;
  var _ended = false;
  var _refused = false;
  var _pressing = 0;

  /// The conversation on the screen from here on.
  void show(Conversation conversation) {
    _conversation = conversation;
    _owed = _Answers(conversation.session);
  }

  /// Runs [act], one key's work, and ends when what it sent is answered.
  Future<void> press(Future<void> Function() act) async {
    _pressing++;
    try {
      await act();
      await _owed?.done;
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
    final conversation = _conversation;
    if (!_ended || conversation == null) return;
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

  bool get _busy =>
      session.status != ChatStatus.disconnected &&
      (session.currentTurn != null ||
          _handing.isNotEmpty && session.queueHeld == null);

  void _look() {
    for (final message in session.queue) {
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
