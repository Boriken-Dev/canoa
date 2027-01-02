import 'package:canoa_terminal/chat.dart';
import 'package:caney_core/chords.dart';
import 'package:caney_tui/caney_tui.dart';
import 'package:coqui_acp/coqui_acp.dart';
import 'package:coqui_acp_chat/coqui_acp_chat.dart';
import 'package:test/test.dart';
import 'screen.dart';

const _enter = Stroke.chord(Chord('Enter'));
const _interrupt = Stroke.chord(Chord('C', control: true));

void main() {
  late ChatSession session;
  late Screen screen;
  late Renderer renderer;
  late Conversation chat;
  late StringBuffer escapes;
  void draw() {
    chat.size = renderer.size;
    chat.render(renderer.draw);
  }

  void update(String kind, Map<String, dynamic> data) {
    session.apply(AcpSessionUpdate('s', {'sessionUpdate': kind, ...data}));
    draw();
  }

  void chunk(String text) => update('agent_message_chunk', {
    'content': {'type': 'text', 'text': text},
  });
  void step(String status, String title) => update('tool_call_update', {
    'toolCallId': 'read',
    'status': status,
    'title': title,
  });
  Future<void> key(Stroke stroke) => chat.press(stroke);

  Future<void> permit(AcpPermissionRequest request) async {
    session.askPermission(request);
    await Future<void>.delayed(Duration.zero);
    draw();
  }

  Future<void> ask() {
    return permit(
      visibleRequest(
        const AcpPermissionRequest(
          sessionId: 's',
          toolCallId: 't',
          title: 'Run\u200bnow',
          description: 'first\nsecond\nthird\nfourth\nlast\u202e\x07\u{e0010}',
          rawInput: {'command': 'test\t/bin\u200f a\u0000b\ufeff'},
          options: [
            AcpPermissionOption(optionId: 'a', name: 'yes', kind: 'allow_once'),
            AcpPermissionOption(optionId: 'b', name: 'no', kind: 'reject_once'),
          ],
        ),
      ),
    );
  }

  setUp(() {
    session = ChatSession(id: 's');
    screen = Screen((columns: 60, rows: 6));
    escapes = StringBuffer();
    renderer = Renderer((text) {
      escapes.write(text);
      screen.write(text);
    }, screen.size);
    chat = Conversation(session);
    update('state_update', {'state': 'running'});
  });
  test('blocks reach history while a turn runs', () {
    chunk('first\n\n- second\n- third\n\n\x60\x60\x60\nfourth\n\x60\x60\x60\n');
    chunk('tail\n' * 12);
    expect(screen.lines.take(5), ['first', '', '• second', '• third', '']);
    expect(screen.lines.where((s) => s == 'fourth'), hasLength(1));
    update('state_update', {'state': 'idle'});
    expect(screen.lines.where((s) => s == 'tail'), hasLength(12));
  });
  test('a running step holds later text until it ends', () {
    chunk('before');
    update('tool_call', {
      'toolCallId': 'read',
      'title': 'old',
      'status': 'in_progress',
    });
    chunk('after\n\n' * 10);
    step('in_progress', 'new');
    expect(screen.lines, isNot(contains('old')));
    expect(screen.lines.where((s) => s == 'after').length, lessThan(10));
    step('completed', 'final');
    expect(screen.lines.take(3), ['before', '✓ final', 'after']);
    expect(screen.lines.where((s) => s == 'after'), hasLength(10));
    update('state_update', {'state': 'idle'});
    expect(screen.lines.where((s) => s == 'after'), hasLength(10));
  });
  test(
    'question keeps its full context once and marks invisible text',
    () async {
      await ask();
      draw();
      expect(
        screen.lines.join(),
        contains('test<U+0009>/bin<U+200F> a<U+0000>b<U+FEFF>'),
      );
      expect(screen.lines.join(), contains('Run<U+200B>now'));
      expect(
        screen.lines,
        containsAllInOrder([
          '│ first',
          '│ second',
          '│ third',
          '│ fourth',
          '│ last<U+202E><U+0007><U+E0010>',
        ]),
      );
    },
  );
  test('the diff in the question', () async {
    final before = [for (var i = 0; i < 20; i++) 'line $i'];
    final after = [...before]..[10] = 'line 10 changed\u200b';
    await permit(
      visibleRequest(
        AcpPermissionRequest(
          sessionId: 's',
          toolCallId: 't',
          title: 'Edit',
          toolCall: {
            'content': [
              {
                'type': 'diff',
                'path': 'src/a.dart',
                'oldText': before.join('\n'),
                'newText': after.join('\n'),
              },
              {
                'patch': {
                  'text':
                      '--- a/n.txt\n+++ b/n.txt\n@@ -1,3 +1,3 @@\n one\n-two\n+three\n four\n',
                },
              },
            ],
          },
          options: const [
            AcpPermissionOption(optionId: 'a', name: 'yes', kind: 'allow_once'),
          ],
        ),
      ),
    );
    draw();
    expect(
      screen.lines,
      containsAllInOrder([
        '│ src/a.dart',
        '│   line 7',
        '│ - line 10',
        '│ + line 10 changed<U+200B>',
        '│   line 13',
        '… 6 unchanged lines',
        '│ - two',
        '│ + three',
      ]),
    );
    final styles = RegExp(
      r'\x1b\[([0-9;]+)m',
    ).allMatches(escapes.toString()).map((match) => match[1]).toSet();
    expect(styles, contains('7'));
    expect(styles.difference({'0', '1', '2', '7'}), isEmpty);
    session.withdraw(session.pendingPermissions.first, Withdrawal.elsewhere);
    await permit(
      visibleRequest(
        AcpPermissionRequest(
          sessionId: 's',
          toolCallId: 'long',
          title: 'Edit',
          toolCall: {
            'content': [
              {
                'type': 'diff',
                'path': 'big.txt',
                'oldText': '',
                'newText': List.filled(6000, 'x').join('\n'),
              },
            ],
          },
          options: const [
            AcpPermissionOption(optionId: 'a', name: 'yes', kind: 'allow_once'),
          ],
        ),
      ),
    );
    draw();
    expect(screen.lines, contains('The change is too long to show.'));
  });
  test('F4 expands a truncated permission diff', () async {
    final added = '${'x' * 800}end';
    await permit(
      visibleRequest(
        AcpPermissionRequest(
          sessionId: 's',
          toolCallId: 't',
          title: 'Edit',
          toolCall: {
            'content': [
              {'type': 'diff', 'path': 'a.txt', 'newText': added},
            ],
          },
          options: const [
            AcpPermissionOption(optionId: 'a', name: 'yes', kind: 'allow_once'),
          ],
        ),
      ),
    );
    draw();
    expect(screen.lines, contains(tr('show_changes')));
    expect(screen.lines.any((line) => line.endsWith('xend')), isFalse);
    await key(const Stroke.chord(Chord('F4')));
    expect(screen.lines.any((line) => line.endsWith('xend')), isTrue);
    expect(session.pendingPermissions, hasLength(1));
  });

  test('a break the agent did not write as one is spelled out', () async {
    await permit(
      visibleRequest(
        const AcpPermissionRequest(
          sessionId: 's',
          toolCallId: 't',
          title: 'Run',
          rawInput: {'command': 'echo a\ue00a1  Allow once\nrm b'},
          options: [
            AcpPermissionOption(optionId: 'a', name: 'yes', kind: 'allow_once'),
          ],
        ),
      ),
    );
    draw();
    expect(
      screen.lines,
      containsAllInOrder(['│ echo a<U+E00A>1  Allow once', '│ rm b']),
    );
  });
  test(
    'every file of an edit is named in the request, and how many are not',
    () async {
      final many = const ChatLimits().toolBlocks + 2;
      await permit(
        visibleRequest(
          AcpPermissionRequest(
            sessionId: 's',
            toolCallId: 't',
            title: 'Edit the parts',
            toolCall: {
              'content': [
                for (var i = 1; i <= many; i++)
                  {'type': 'diff', 'path': 'src/part$i.js', 'newText': '$i'},
              ],
            },
            options: const [
              AcpPermissionOption(
                optionId: 'a',
                name: 'yes',
                kind: 'allow_once',
              ),
            ],
          ),
        ),
      );
      draw();
      expect(
        screen.lines,
        containsAllInOrder([
          for (var i = 1; i <= many - 2; i++) '│ src/part$i.js',
          '2 more changes are not listed.',
        ]),
      );
    },
  );
  test('typing through a question preserves the draft', () async {
    await ask();
    await key(const Stroke.typed('1'));
    await key(_enter);
    expect(session.pendingPermissions, isNotEmpty);
    expect(chat.input.text, '1\n');
    await Future<void>.delayed(const Duration(milliseconds: 720));
    await key(const Stroke.typed('1'));
    await key(_enter);
    draw();
    expect(session.pendingPermissions, isEmpty);
    expect(screen.lines, contains('› 1'));
    expect(chat.input.text, '1\n');
  });
  test('a paste never answers a question', () async {
    await ask();
    await Future<void>.delayed(const Duration(milliseconds: 720));
    await key(const Stroke.pasted('1\n'));
    expect(session.pendingPermissions, isNotEmpty);
    expect(chat.input.text, isEmpty);
    expect(chat.input.before, isEmpty);
  });
  test('an agent that does not stop can be left with Ctrl+C again', () async {
    await key(const Stroke.typed('draft'));
    expect(chat.exits(_interrupt), isFalse);
    // The session here has no agent behind it to be told.
    await expectLater(key(_interrupt), throwsStateError);
    expect(screen.lines.join(), contains(tr('stopping')));
    expect(chat.exits(_interrupt), isFalse, reason: 'the key is still held');
    await Future<void>.delayed(const Duration(milliseconds: 520));
    expect(chat.exits(_interrupt), isTrue);
    update('state_update', {'state': 'idle'});
    expect(chat.exits(_interrupt), isFalse, reason: 'the draft goes first');
  });
  test('Ctrl+C clears an idle draft, and the next one leaves', () async {
    update('state_update', {'state': 'idle'});
    await key(const Stroke.typed('draft'));
    expect(chat.exits(_interrupt), isFalse);
    await key(_interrupt);
    expect(chat.input.text, isEmpty);
    expect(chat.exits(_interrupt), isTrue);
  });
  test('small windows refuse even a confirmed choice', () async {
    renderer.size = (columns: 60, rows: 2);
    screen.resize(renderer.size);
    await ask();
    await Future<void>.delayed(const Duration(milliseconds: 710));
    await key(const Stroke.typed('1'));
    await key(_enter);
    expect(session.pendingPermissions, isNotEmpty);
    expect(screen.lines.join(), contains('too small'));
  });
  test('selection has a sign', () async {
    await ask();
    await Future<void>.delayed(const Duration(milliseconds: 710));
    await key(const Stroke.typed('1'));
    draw();
    expect(screen.lines, contains('> 1  ${tr('allow_once')}'));
  });
}
