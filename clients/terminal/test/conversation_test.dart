import 'package:canoa_terminal/chat.dart';
import 'package:canoa_terminal/keys.dart';
import 'package:canoa_terminal/renderer.dart';
import 'package:coqui_acp/coqui_acp.dart';
import 'package:coqui_acp_chat/coqui_acp_chat.dart';
import 'package:test/test.dart';
import 'screen.dart';

void main() {
  late ChatSession session;
  late Screen screen;
  late Conversation chat;
  void update(String kind, Map<String, dynamic> data) {
    session.apply(AcpSessionUpdate('s', {'sessionUpdate': kind, ...data}));
    chat.draw();
  }

  void chunk(String text) => update('agent_message_chunk', {
    'content': {'type': 'text', 'text': text},
  });
  void step(String status, String title) => update('tool_call_update', {
    'toolCallId': 'read',
    'status': status,
    'title': title,
  });
  Future<void> key(Key k, [String text = '']) =>
      chat.press((key: k, text: text));
  void ask() {
    session.askPermission(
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
    chat.draw();
  }

  setUp(() {
    session = ChatSession(id: 's');
    screen = Screen((columns: 60, rows: 6));
    chat = Conversation(session, Renderer(screen.write, screen.size));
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
  test('question keeps its full context once and marks invisible text', () {
    ask();
    chat.draw();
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
  });
  test('a break the agent did not write as one is spelled out', () {
    session.askPermission(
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
    chat.draw();
    expect(
      screen.lines,
      containsAllInOrder(['│ echo a<U+E00A>1  Allow once', '│ rm b']),
    );
  });
  test('every file of an edit is named in the request, and how many are not', () {
    final many = const ChatLimits().toolBlocks + 2;
    session.askPermission(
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
            AcpPermissionOption(optionId: 'a', name: 'yes', kind: 'allow_once'),
          ],
        ),
      ),
    );
    chat.draw();
    expect(
      screen.lines,
      containsAllInOrder([
        for (var i = 1; i <= many - 2; i++) '│ src/part$i.js',
        '2 more changes are not listed.',
      ]),
    );
  });
  test('typing through a question preserves the draft', () async {
    ask();
    await key(Key.text, '1');
    await key(Key.enter);
    expect(session.pendingPermissions, isNotEmpty);
    expect(chat.composer.text, '1\n');
    await Future<void>.delayed(const Duration(milliseconds: 720));
    await key(Key.text, '1');
    await key(Key.enter);
    chat.draw();
    expect(session.pendingPermissions, isEmpty);
    expect(screen.lines, contains('› 1'));
    expect(chat.composer.text, '1\n');
  });
  test('an agent that does not stop can be left with Ctrl+C again', () async {
    await key(Key.text, 'draft');
    expect(chat.exits(Key.interrupt), isFalse);
    // The session here has no agent behind it to be told.
    await expectLater(key(Key.interrupt), throwsStateError);
    expect(screen.lines.join(), contains(tr('stopping')));
    expect(chat.exits(Key.interrupt), isFalse, reason: 'the key is still held');
    await Future<void>.delayed(const Duration(milliseconds: 520));
    expect(chat.exits(Key.interrupt), isTrue);
    update('state_update', {'state': 'idle'});
    expect(chat.exits(Key.interrupt), isFalse, reason: 'the draft goes first');
  });
  test('small windows refuse even a confirmed choice', () async {
    screen.resize(chat.screen.size = (columns: 60, rows: 2));
    ask();
    await Future<void>.delayed(const Duration(milliseconds: 710));
    await key(Key.text, '1');
    await key(Key.enter);
    expect(session.pendingPermissions, isNotEmpty);
    expect(screen.lines.join(), contains('too small'));
  });
  test('selection has a sign', () async {
    ask();
    await Future<void>.delayed(const Duration(milliseconds: 710));
    await key(Key.text, '1');
    chat.draw();
    expect(screen.lines, contains('> 1  ' + tr('allow_once')));
  });
}
