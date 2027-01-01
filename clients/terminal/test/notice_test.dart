import 'dart:async';

import 'package:canoa_terminal/chat.dart';
import 'package:caney_tui/caney_tui.dart';
import 'package:coqui_acp/coqui_acp.dart';
import 'package:coqui_acp_chat/coqui_acp_chat.dart';
import 'package:test/test.dart';

import 'screen.dart';

void main() {
  test('a notice when the window is not in front', () async {
    final heard = <String>[];
    final done = '\x1b]9;${tr('notice_done')}\x07';
    final ask = '\x1b]9;${tr('notice_question')}\x07';

    Future<void> flushed() => Future<void>.delayed(Duration.zero);

    Conversation chatOf(
      ChatSession session, {
      bool? inFront = false,
      bool quiet = false,
      bool plain = false,
    }) => Conversation(session)
      ..inFront = inFront
      ..quiet = quiet
      ..plain = plain
      ..osc = ((command) {
        if (plain) return false;
        heard.add(command);
        return true;
      });

    void paint(Conversation chat, Renderer renderer) {
      chat.size = renderer.size;
      chat.render(renderer.draw);
    }

    void running(ChatSession session) {
      session.apply(
        AcpSessionUpdate('s', {
          'sessionUpdate': 'state_update',
          'state': 'running',
        }),
      );
    }

    void idle(ChatSession session) {
      session.apply(
        AcpSessionUpdate('s', {
          'sessionUpdate': 'agent_message_chunk',
          'content': {'type': 'text', 'text': 'done\u200b'},
        }),
      );
      session.apply(
        AcpSessionUpdate('s', {
          'sessionUpdate': 'state_update',
          'state': 'idle',
          'stopReason': 'end_turn',
        }),
      );
    }

    final away = ChatSession(id: 's');
    final awayScreen = Screen((columns: 80, rows: 24));
    final awayRenderer = Renderer(awayScreen.write, awayScreen.size);
    final awayChat = chatOf(away, inFront: null);
    await awayChat.press(const Stroke.focus(false));
    running(away);
    paint(awayChat, awayRenderer);
    await flushed();
    expect(heard, isEmpty);
    idle(away);
    paint(awayChat, awayRenderer);
    await flushed();
    expect(heard, [done]);
    paint(awayChat, awayRenderer);
    await flushed();
    expect(heard, [done]);
    expect(awayScreen.lines.join('\n'), isNot(contains(']9;')));

    heard.clear();
    for (final (bool? inFront, bool quiet) in [
      (true, false),
      (null, false),
      (false, true),
    ]) {
      final session = ChatSession(id: 's');
      final screen = Screen((columns: 80, rows: 24));
      final renderer = Renderer(screen.write, screen.size);
      final chat = chatOf(session, inFront: inFront, quiet: quiet);
      running(session);
      paint(chat, renderer);
      idle(session);
      paint(chat, renderer);
      await flushed();
    }
    expect(heard, isEmpty);

    final unseen = ChatSession(id: 's');
    final unseenScreen = Screen((columns: 80, rows: 24));
    final unseenRenderer = Renderer(unseenScreen.write, unseenScreen.size);
    running(unseen);
    idle(unseen);
    paint(chatOf(unseen), unseenRenderer);
    await flushed();
    expect(heard, isEmpty);

    final asked = ChatSession(id: 'q');
    final askedScreen = Screen((columns: 80, rows: 24));
    final askedRenderer = Renderer(askedScreen.write, askedScreen.size);
    final askedChat = chatOf(asked);
    asked.askPermission(
      visibleRequest(
        const AcpPermissionRequest(
          sessionId: 'q',
          toolCallId: 't',
          title: 'Run\u200bnow',
          options: [
            AcpPermissionOption(optionId: 'a', name: 'yes', kind: 'allow_once'),
            AcpPermissionOption(optionId: 'b', name: 'no', kind: 'reject_once'),
          ],
        ),
      ),
    );
    paint(askedChat, askedRenderer);
    await flushed();
    expect(heard, [ask]);
    paint(askedChat, askedRenderer);
    await flushed();
    expect(heard, [ask]);
    asked.askQuestion(
      const AcpElicitation(
        sessionId: 'q',
        message: 'Name\u200b',
        fields: [AcpTextField('name')],
      ),
    );
    paint(askedChat, askedRenderer);
    await flushed();
    expect(heard, [ask, ask]);
    for (final one in heard) {
      expect(one, startsWith('9;'));
      expect(one.substring(0, one.length - 1), isNot(contains('\x07')));
      expect(one, isNot(contains('\u200b')));
    }
    expect(heard, isNot(contains('\x07')));

    heard.clear();
    final plainSession = ChatSession(id: 'p');
    final plainOut = StringBuffer();
    final plainRenderer = Renderer.plain(
      plainOut.write,
      size: (columns: 80, rows: 24),
      settle: Duration.zero,
    );
    final plainChat = chatOf(plainSession, plain: true);
    List<String> plainLines() => plainOut.toString().split('\n');
    running(plainSession);
    paint(plainChat, plainRenderer);
    idle(plainSession);
    paint(plainChat, plainRenderer);
    plainSession.askPermission(
      visibleRequest(
        const AcpPermissionRequest(
          sessionId: 'p',
          toolCallId: 't',
          title: 'Run now',
          options: [
            AcpPermissionOption(optionId: 'a', name: 'yes', kind: 'allow_once'),
          ],
        ),
      ),
    );
    paint(plainChat, plainRenderer);
    await flushed();
    expect(
      plainLines().where((line) => line == tr('notice_done')),
      hasLength(1),
    );
    expect(
      plainLines().where((line) => line == tr('notice_question')),
      hasLength(1),
    );
    expect(heard, isEmpty);
    paint(plainChat, plainRenderer);
    await flushed();
    expect(
      plainLines().where((line) => line == tr('notice_done')),
      hasLength(1),
    );
    expect(
      plainLines().where((line) => line == tr('notice_question')),
      hasLength(1),
    );
  });
}
