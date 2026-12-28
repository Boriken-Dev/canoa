part of '../session_store.dart';

/// How a request of a conversation ended without the person answering it here. One answered elsewhere is a record under its
/// step, as one answered here is.
enum EndingKind {
  /// The agent took it back.
  withdrawn,

  /// The connection ended before an answer was given.
  lostBefore,

  /// The connection ended after an answer was sent and before anything said it arrived.
  lostSent,

  /// Nobody answered in time, and it was refused.
  timedOut,
}

/// The last request of a conversation that ended so, which is said until the person goes on.
final class RequestEnding {
  const RequestEnding(this.kind, {required this.agent, this.tool, this.call});

  final EndingKind kind;
  final String agent;

  /// The kind of the tool call it was about (`edit`, `execute`, ...).
  final String? tool;

  /// The tool call it was about.
  final String? call;
}

extension SessionEndings on SessionStore {
  /// The host says who answered: it replaces what this app saw by itself, and an answer that was on its way did arrive.
  void _answered(ChatSession session, String call, AnswerRecord record) {
    session.answers[call] = record;
    session.answerInFlight.remove(call);
    if (session.ending?.call == call && session.ending?.kind != EndingKind.timedOut) session.ending = null;
    _notify(about: session);
  }

  /// Says to [from] how [decision] was reached, for the host's record, and keeps an answer of the person's as one nothing has
  /// confirmed yet.
  void _claim(ChatSession session, VerifiedAgent from, AcpPermissionRequest request, AcpDecision decision) {
    final call = request.toolCallId;
    if (call.isEmpty) return;
    final question = session.chat.settledPermissions.where((each) => each.toolCallId == call).lastOrNull;
    final outcome = question?.outcome;
    // What the chat answered without putting it to the person was a remembered rule's answer, or Bypass's.
    if (question == null ? decision is AcpCancel : outcome?.how != Settlement.answered || outcome?.by == null) return;
    final by = outcome?.by;
    final how = by == model.bypassClient || (question == null && session.bypass)
        ? 'bypass'
        : question == null
        ? 'rule'
        : 'person';
    final folder = session.cwd;
    from.hub.claim(
      call,
      how: how,
      rule: how == 'rule' && folder != null ? folder.split(RegExp(r'[\\/]')).where((part) => part.isNotEmpty).lastOrNull : null,
      then: session.answerThen.remove(call),
    );
    session.answeredHere.add(call);
    if (how == 'person') session.answerInFlight[call] = request.kind;
  }

  /// A request is being asked: what was known of an earlier one about the same call, or of how the last one ended, is past.
  void _requestAsked(ChatSession session, AcpPermissionRequest request) {
    session
      ..ending = null
      ..answers.remove(request.toolCallId)
      ..answeredHere.remove(request.toolCallId)
      ..answeredLive.remove(request.toolCallId)
      ..answerInFlight.remove(request.toolCallId);
  }

  /// The agent went on, or ended its turn, with the request about [call] still open (every one of them when [call] is null):
  /// it has taken it back. A task's request is the task's to end.
  void _withdrawnByAgent(ChatSession session, String? call) {
    for (final question in [...session.pendingPermissions]) {
      if (question.task != null || (call != null && question.toolCallId != call)) continue;
      session.chat.settle(question, const AcpCancel());
      session.ending = RequestEnding(EndingKind.withdrawn, agent: session.agent, tool: question.kind, call: question.toolCallId);
      _notify(about: session);
    }
  }

  /// What an update of a tool call says of a request about it: one still open was taken back once the call is over, and an
  /// answer sent for it has arrived once the call moves on.
  void _toolMoved(ChatSession session, Map<String, Object?> update) {
    final call = update['toolCallId'], status = update['status'];
    if (call is! String || status is! String) return;
    if (status == 'completed' || status == 'failed') _withdrawnByAgent(session, call);
    if (status != 'pending') session.answerInFlight.remove(call);
  }

  /// The connection ended: an answer sent over it that nothing confirmed may or may not have arrived.
  void _lostAnswers(ChatSession session) {
    final sent = session.answerInFlight.entries.firstOrNull;
    if (sent == null) return;
    session.ending = RequestEnding(EndingKind.lostSent, agent: session.agent, tool: sent.value, call: sent.key);
    session.answerInFlight.clear();
  }

  /// The person's last message once more, which is only ever sent by their press: the work it asked for may then be done
  /// twice. What it attached does not go again.
  Future<void> askAgain(ChatSession session) async {
    final text = session.messages.where((message) => message.role == MessageRole.user).lastOrNull?.text;
    if (text == null || text.isEmpty) return;
    dismissEnding(session);
    await sendTextTo(session, text, attached: false);
  }

  /// The person has read how the request ended.
  void dismissEnding(ChatSession session) {
    if (session.ending == null) return;
    session.ending = null;
    _notify(about: session);
  }
}
