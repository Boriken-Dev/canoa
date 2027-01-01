import 'package:canoa_terminal/chat.dart';
import 'package:caney_tui/caney_tui.dart';
import 'package:coqui_acp/coqui_acp.dart';
import 'package:coqui_acp_chat/coqui_acp_chat.dart';
import 'package:test/test.dart';

import 'screen.dart';

void main() {
  test('the plan is drawn while it changes and kept once', () {
    final session = ChatSession(id: 's');
    final screen = Screen((columns: 80, rows: 24));
    final renderer = Renderer(screen.write, screen.size);
    final chat = Conversation(session);
    void draw() {
      chat.size = renderer.size;
      chat.render(renderer.draw);
    }

    void plan(String kind, List<Map<String, String>> entries) {
      session.apply(
        AcpSessionUpdate('s', {
          'sessionUpdate': kind,
          if (kind == 'plan_update')
            'plan': {'type': 'items', 'entries': entries}
          else
            'entries': entries,
        }),
      );
      draw();
    }

    session.apply(
      AcpSessionUpdate('s', {
        'sessionUpdate': 'state_update',
        'state': 'running',
      }),
    );
    draw();
    plan('plan', [
      {'content': 'Read the code\u200b', 'status': 'completed'},
      {'content': 'Change it', 'status': 'in_progress'},
      {'content': 'Run the tests', 'status': 'pending'},
    ]);
    expect(screen.lines.where((line) => line == 'Plan'), hasLength(1));
    expect(screen.lines, contains('1  done  Read the code<U+200B>'));
    expect(screen.lines, contains('2  in progress  Change it'));
    expect(screen.lines, contains('3  to do  Run the tests'));

    plan('plan', [
      {'content': 'Read the code\u200b', 'status': 'completed'},
      {'content': 'Change it', 'status': 'completed'},
      {'content': 'Run the tests', 'status': 'in_progress'},
    ]);
    expect(screen.lines.where((line) => line == 'Plan'), hasLength(1));
    expect(screen.lines, contains('2  done  Change it'));
    expect(screen.lines, isNot(contains('2  in progress  Change it')));

    plan('plan_update', [
      {'content': 'Read the code\u200b', 'status': 'completed'},
      {'content': 'Change it', 'status': 'in_progress'},
      {'content': 'Rewrite the test', 'status': 'cancelled'},
      {'content': 'Run the tests', 'status': 'pending'},
    ]);
    expect(screen.lines.where((line) => line == 'Plan'), hasLength(2));
    expect(screen.lines, contains('3  in progress  Run the tests'));
    expect(screen.lines, contains('3  cancelled  Rewrite the test'));

    session.apply(
      AcpSessionUpdate('s', {'sessionUpdate': 'state_update', 'state': 'idle'}),
    );
    draw();
    expect(screen.lines.where((line) => line == 'Plan'), hasLength(2));
    expect(
      screen.lines.where((line) => line.contains('Rewrite the test')),
      hasLength(1),
    );

    final plainOut = StringBuffer();
    final plainSession = ChatSession(id: 'p');
    final plain = Conversation(plainSession)..plain = true;
    final plainRenderer = Renderer.plain(
      plainOut.write,
      size: (columns: 80, rows: 24),
    );
    void drawPlain() {
      plain.size = plainRenderer.size;
      plain.render(plainRenderer.draw);
    }

    plainSession.apply(
      AcpSessionUpdate('p', {
        'sessionUpdate': 'state_update',
        'state': 'running',
      }),
    );
    plainSession.apply(
      AcpSessionUpdate('p', {
        'sessionUpdate': 'plan',
        'entries': [
          {'content': 'Read the code', 'status': 'completed'},
          {'content': 'Change it', 'status': 'in_progress'},
          {'content': 'Run the tests', 'status': 'pending'},
        ],
      }),
    );
    drawPlain();
    plainSession.apply(
      AcpSessionUpdate('p', {
        'sessionUpdate': 'plan',
        'entries': [
          {'content': 'Read the code', 'status': 'completed'},
          {'content': 'Change it', 'status': 'completed'},
          {'content': 'Run the tests', 'status': 'pending'},
        ],
      }),
    );
    drawPlain();
    expect('Plan'.allMatches(plainOut.toString()), hasLength(1));
    expect(plainOut.toString(), contains('2  in progress  Change it'));
    expect(plainOut.toString(), isNot(contains('2  done  Change it')));

    plainSession.apply(
      AcpSessionUpdate('p', {
        'sessionUpdate': 'plan_update',
        'plan': {
          'type': 'items',
          'entries': [
            {'content': 'Read the code', 'status': 'completed'},
            {'content': 'Rewrite the test', 'status': 'pending'},
          ],
        },
      }),
    );
    drawPlain();
    expect('Plan'.allMatches(plainOut.toString()), hasLength(2));
    expect(plainOut.toString(), contains('2  to do  Rewrite the test'));
  });
}
