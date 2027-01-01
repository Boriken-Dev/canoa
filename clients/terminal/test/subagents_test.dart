import 'package:canoa_client/acp/delegate.dart';
import 'package:canoa_terminal/chat.dart';
import 'package:canoa_terminal/open_conversations.dart';
import 'package:canoa_terminal/subagents.dart';
import 'package:caney_core/chords.dart';
import 'package:caney_tui/caney_tui.dart';
import 'package:coqui_acp/coqui_acp.dart';
import 'package:coqui_acp_chat/coqui_acp_chat.dart';
import 'package:test/test.dart';

import 'screen.dart';

const _enter = Stroke.chord(Chord('Enter'));
const _escape = Stroke.chord(Chord('Esc'));

void main() {
  test(
    'two live rows, a child permission, and one line when a child fails',
    () async {
      final fixture = _Fixture();
      final (:session, :children, :view) = fixture.parts;
      fixture.task('first', 'WORKING');
      fixture.task('second', 'WORKING');
      fixture.draw();
      expect(fixture.text, contains('2 subagents working'));
      expect(fixture.text, contains('second · worker · Working'));
      fixture.update('second', {
        'sessionUpdate': 'agent_message_chunk',
        'content': {'type': 'text', 'text': 'Only in the child'},
      });
      fixture.task('first', 'FAILED', reason: 'No result available');
      fixture.draw();
      fixture.draw();
      expect('No result available'.allMatches(fixture.text), hasLength(1));
      expect(fixture.text, isNot(contains('Only in the child')));

      final other = ChatSession(id: 'other');
      addTearDown(other.dispose);
      final open = OpenConversations()
        ..add(session, childNeedsYou: () => children.needsYou)
        ..add(other);
      final permission = session.askPermission(
        AcpPermissionRequest(
          sessionId: 'parent',
          toolCallId: 'second:call',
          title: 'May I read?',
          meta: {
            delegateMeta: {'taskId': 'second', 'title': 'second'},
          },
          options: const [
            AcpPermissionOption(
              optionId: 'yes',
              name: 'Allow',
              kind: 'allow_once',
            ),
          ],
        ),
      );
      await Future<void>.delayed(Duration.zero);
      fixture.draw();
      expect(fixture.text, contains('second asks · May I read?'));
      expect(open.changed(session), isTrue);
      expect(open.needingYou, 1);
      expect(open.ordered().first, session);
      await Future<void>.delayed(const Duration(milliseconds: 710));
      await view.press(const Stroke.typed('1'));
      await view.press(_enter);
      expect(await permission, isA<AcpSelect>());
      expect(open.changed(session), isFalse);
      expect(open.needingYou, 0);
      fixture.task('second', 'COMPLETED');
      fixture.draw();
      expect(fixture.text, contains('second · worker · Completed'));
    },
  );

  test(
    'waiting branches come first, Enter reads, Esc returns, and stop follows the tree',
    () async {
      final stopped = <String>[];
      final fixture = _Fixture(
        stop: (id) async {
          stopped.add(id);
          return true;
        },
      );
      final (:session, :children, :view) = fixture.parts;
      fixture.task('old', 'COMPLETED');
      fixture.task('working', 'WORKING');
      fixture.task('waiting', 'INPUT_REQUIRED');
      fixture.task('nested', 'WORKING', parent: 'waiting');
      fixture.update('waiting', {
        'sessionUpdate': 'tool_call',
        'toolCallId': 'read',
        'title': 'Check the notes',
        'status': 'completed',
      });
      expect(children.tree.views.map((child) => child.id), [
        'waiting',
        'nested',
        'working',
        'old',
      ]);
      expect(children.tree['nested']!.depth, 1);
      fixture.draw();
      await fixture.command('/subagents');
      await view.press(_enter);
      expect(fixture.text, contains('✓ Check the notes'));
      expect(session.messages, isEmpty);
      await view.press(_escape);
      await view.press(const Stroke.typed('t'));
      expect(stopped, ['nested', 'waiting']);
      expect(children.tasks['nested']!.phase, TaskPhase.canceled);
      expect(children.tasks['working']!.phase, TaskPhase.working);
      await view.press(const Stroke.chord(Chord('Up')));
      await view.press(const Stroke.chord(Chord('Up')));
      await view.press(const Stroke.typed('s'));
      expect(stopped, ['nested', 'waiting', 'working']);
      await view.press(_escape);
      expect(children.open, isFalse);
    },
  );

  test(
    'plain lines start and end once, and a printed number opens the same child',
    () async {
      final fixture = _Fixture(plain: true);
      fixture.task('one', 'WORKING');
      fixture.task('two', 'WORKING');
      fixture.update('two', {
        'sessionUpdate': 'agent_message_chunk',
        'content': {'type': 'text', 'text': 'From child two'},
      });
      fixture.draw();
      await fixture.command('/subagents');
      expect(fixture.text, contains('2  two'));
      fixture.task('one', 'FAILED', reason: 'No file');
      fixture.task('two', 'COMPLETED');
      fixture.draw();
      fixture.draw();
      expect('one · worker · Starting'.allMatches(fixture.text), hasLength(1));
      expect('one · worker · Failed'.allMatches(fixture.text), hasLength(1));
      expect('two · worker · Completed'.allMatches(fixture.text), hasLength(1));
      expect(fixture.text, isNot(contains('From child two')));
      await fixture.command('/subagents 2');
      expect(fixture.text, contains('From child two'));
    },
  );

  test(
    'an agent-started child stays in its own thread and cannot be stopped',
    () async {
      final stopped = <String>[];
      final fixture = _Fixture(
        stop: (id) async {
          stopped.add(id);
          return true;
        },
      );
      final (:session, :children, :view) = fixture.parts;
      void update(Map<String, Object?> raw) =>
          session.apply(AcpSessionUpdate('parent', raw));
      const call = 'side-call';
      update({
        'sessionUpdate': 'tool_call',
        'toolCallId': call,
        'title': 'Launch',
        'status': 'in_progress',
      });
      update({
        'sessionUpdate': 'tool_call_update',
        'toolCallId': call,
        '_meta': {
          childMetaKey: {
            'id': 'side',
            'parentToolCallId': call,
            'title': 'Survey',
            'task': 'Read the notes',
            'model': 'survey-model',
            'state': 'working',
          },
        },
      });
      update({
        'sessionUpdate': 'agent_message_chunk',
        'content': {'type': 'text', 'text': 'Child reply'},
        '_meta': {
          childMetaKey: {'id': 'side'},
        },
      });
      update({
        'sessionUpdate': 'agent_message_chunk',
        'content': {'type': 'text', 'text': 'Parent reply'},
      });
      fixture.draw();
      expect(
        fixture.text.indexOf('Survey'),
        lessThan(fixture.text.indexOf('Parent reply')),
      );
      expect(fixture.text, contains('survey-model'));
      expect(fixture.text, isNot(contains('Child reply')));
      await fixture.command('/subagents');
      expect(fixture.text, contains("only that agent can stop it"));
      await view.press(const Stroke.typed('s'));
      expect(stopped, isEmpty);
      await view.press(_enter);
      expect(fixture.text, contains('Read the notes'));
      expect(fixture.text, contains('Child reply'));
      expect(children.tasks.all.single.native, isTrue);
    },
  );
}

final class _Fixture {
  _Fixture({bool plain = false, Future<bool> Function(String)? stop}) {
    final session = ChatSession(id: 'parent', agent: 'parent')
      ..apply(
        AcpSessionUpdate('parent', {
          'sessionUpdate': 'state_update',
          'state': 'idle',
        }),
      );
    final children = Subagents(session, stop: stop);
    final view = Conversation(session, subagents: children)
      ..plain = plain
      ..size = screen.size;
    parts = (session: session, children: children, view: view);
    renderer = plain
        ? Renderer.plain(
            printed.write,
            size: screen.size,
            settle: Duration.zero,
          )
        : Renderer(screen.write, screen.size);
    addTearDown(() {
      view.hide();
      session.dispose();
    });
  }

  final screen = Screen((columns: 110, rows: 30));
  final printed = StringBuffer();
  late final Renderer renderer;
  late final ({ChatSession session, Subagents children, Conversation view})
  parts;
  String get text =>
      parts.view.plain ? printed.toString() : screen.lines.join('\n');

  void draw() => parts.view.render(renderer.draw);

  Future<void> command(String text) async {
    await parts.view.press(Stroke.typed(text));
    await parts.view.press(_enter);
  }

  void task(String id, String phase, {String? parent, String? reason}) {
    parts.children.tasks.apply({
      'taskId': id,
      'event': {
        'task': {
          'metadata': {
            'title': id,
            'source': 'worker',
            'parentTaskId': ?parent,
          },
          'status': {
            'state': 'TASK_STATE_$phase',
            'timestamp': DateTime.now().toUtc().toIso8601String(),
            if (reason != null)
              'message': {
                'parts': [
                  {'text': reason},
                ],
              },
          },
        },
      },
    });
  }

  void update(String id, Map<String, Object?> update) {
    parts.children.tasks.apply({'taskId': id, 'update': update});
  }
}
