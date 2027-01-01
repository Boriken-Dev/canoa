import 'package:canoa_terminal/open_conversations.dart';
import 'package:coqui_acp/coqui_acp.dart';
import 'package:coqui_acp_chat/coqui_acp_chat.dart';
import 'package:test/test.dart';

void main() {
  test('needs you, unread outcomes, working, then idle', () {
    final open = OpenConversations();
    ChatSession add(String id) {
      final session = ChatSession(id: id);
      _state(session, 'idle');
      open.add(session);
      addTearDown(session.dispose);
      return session;
    }

    final idle = add('idle');
    final working = add('work');
    final done = add('done');
    final failed = add('failed');
    final waiting = add('waiting');
    open.show(idle);
    for (final session in [working, done, failed, waiting]) {
      _state(session, 'running');
      expect(open.changed(session), isFalse);
    }
    _state(done, 'idle');
    _state(failed, 'idle', reason: 'error');
    open.changed(done);
    open.changed(failed);
    _ask(waiting);
    expect(open.changed(waiting), isTrue);
    expect(open.changed(waiting), isFalse);
    expect(open.needingYou, 1);
    expect(open.ordered(), [waiting, done, failed, working, idle]);
    expect(open.state(failed), OpenState.failed);
    expect(open.state(done), OpenState.done);
    open.show(waiting);
    expect(open.needingYou, 0);
    expect(open.changed(waiting), isFalse);
    open.remove(waiting);
    open.show(done);
    expect(open.state(done), OpenState.idle);
    expect(open.ordered(), [failed, working, idle, done]);
  });

  test('one notice per wait and none for a question seen as it arrives', () {
    final open = OpenConversations();
    final one = ChatSession(id: 'one');
    final two = ChatSession(id: 'two');
    addTearDown(one.dispose);
    addTearDown(two.dispose);
    open.add(one);
    _ask(one);
    expect(open.changed(one), isFalse);
    open.add(two);
    expect(open.needingYou, 1);
    expect(open.changed(one), isFalse);
    one.withdraw(one.pendingPermissions.first, Withdrawal.elsewhere);
    expect(open.changed(one), isFalse);
    expect(open.needingYou, 0);
    _ask(one);
    expect(open.changed(one), isTrue);
  });
}

void _state(ChatSession session, String state, {String? reason}) {
  session.apply(
    AcpSessionUpdate(session.id, {
      'sessionUpdate': 'state_update',
      'state': state,
      if (reason != null) 'stopReason': reason,
    }),
  );
}

void _ask(ChatSession session) {
  session.askPermission(
    AcpPermissionRequest(
      sessionId: session.id,
      toolCallId: 'tool',
      options: const [
        AcpPermissionOption(
          optionId: 'allow',
          name: 'Allow',
          kind: 'allow_once',
        ),
      ],
    ),
  );
}
