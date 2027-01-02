import 'dart:convert';

import 'package:canoa_terminal/chat.dart';
import 'package:caney_core/chords.dart';
import 'package:caney_tui/caney_tui.dart';
import 'package:coqui_acp/coqui_acp.dart';
import 'package:coqui_acp_chat/coqui_acp_chat.dart';
import 'package:test/test.dart';

import 'screen.dart';

const _enter = Stroke.chord(Chord('Enter'));

void main() {
  late ChatSession session;
  late Screen screen;
  late Renderer renderer;
  late Conversation chat;
  late StringBuffer raw;
  late List<String> oscSent;

  void startScreen(TerminalSize size) {
    session = ChatSession(id: 's');
    screen = Screen(size);
    raw = StringBuffer();
    oscSent = [];
    renderer = Renderer((text) {
      raw.write(text);
      screen.write(text);
    }, screen.size);
    chat = Conversation(session)
      ..osc = (command) {
        oscSent.add(command);
        return true;
      };
  }

  void draw() {
    chat.size = renderer.size;
    chat.render(renderer.draw);
  }

  void update(String kind, Map<String, dynamic> data) {
    session.apply(AcpSessionUpdate('s', {'sessionUpdate': kind, ...data}));
    draw();
  }

  var messageNumber = 0;
  void agentText(String text) {
    final id = 'a${++messageNumber}';
    update('state_update', {'state': 'running'});
    update('agent_message_chunk', {
      'messageId': id,
      'content': {'type': 'text', 'text': text},
    });
    update('state_update', {'state': 'idle', 'stopReason': 'end_turn'});
  }

  test('finished prose breaks at spaces and keeps span styles across breaks', () {
    startScreen((columns: 18, rows: 16));
    agentText('hello **bold words across** and *dim words here* end');

    // No word is split across lines.
    expect(
      screen.lines.take(3),
      ['hello bold words', 'across and dim', 'words here end'],
    );
    // The bold span crosses the first break and the dim span crosses the second.
    final output = raw.toString();
    expect(output, contains('\x1b[1mbold\x1b[0m \x1b[1mwords\x1b[0m'));
    expect(output, contains('\x1b[1macross\x1b[0m'));
    expect(output, contains('\x1b[2mdim\x1b[0m'));
    expect(output, contains('\x1b[2mwords\x1b[0m'));

    // The person's words also break at spaces when finished.
    startScreen((columns: 16, rows: 12));
    update('user_message_chunk', {
      'messageId': 'u1',
      'content': {'type': 'text', 'text': 'alpha beta gamma delta'},
    });
    expect(screen.lines.take(2), ['› alpha beta', 'gamma delta']);
  });

  test('finished list items and quotes keep their hanging indent', () {
    startScreen((columns: 14, rows: 16));
    agentText(
      '- one two three four\n'
      '1. alpha beta gamma\n'
      '> quote words wrap',
    );
    expect(
      screen.lines.take(6),
      [
        '• one two',
        '  three four',
        '1. alpha beta',
        '   gamma',
        '> quote words',
        '  wrap',
      ],
    );
  });

  test('wide glyphs count two cells at the edge', () {
    startScreen((columns: 10, rows: 14));
    agentText('12345678 漢\n1234567 漢\n1234567 漢字\n漢字漢字 漢');
    expect(
      screen.lines.take(7),
      [
        '12345678',
        '漢',
        '1234567 漢',
        '1234567',
        '漢字',
        '漢字漢字',
        '漢',
      ],
    );
  });

  test('code blocks and a single word wider than the window stay whole', () {
    const longCode = 'final address = "https://example.com/a/very/long/path/in/code";';
    const markedCode = '- a very long code line starting with a dash marker';
    const indentedCode = '    const indented = "another_long_indented_code_line";';
    const longWord = 'https://example.com/one/very/long/unbroken/address';
    startScreen((columns: 20, rows: 24));
    agentText(
      'See $longWord next.\n\n'
      '- $longWord\n\n'
      '```dart\n$longCode\n$markedCode\n```\n\n'
      '$indentedCode',
    );

    expect(
      screen.copied,
      containsAllInOrder([
        'See',
        longWord,
        'next.',
        '',
        '• $longWord',
        '',
        longCode,
        markedCode,
        '',
        indentedCode,
      ]),
    );
  });

  test('a paragraph keeps the same breaks when it becomes finished', () {
    startScreen((columns: 20, rows: 12));
    update('state_update', {'state': 'running'});
    update('agent_message_chunk', {
      'content': {
        'type': 'text',
        'text': 'The quick **brown fox** jumps over the lazy dog\n- alpha beta gamma delta',
      },
    });
    final liveRows = screen.lines.take(5).toList();
    expect(liveRows, [
      'The quick brown fox',
      'jumps over the lazy',
      'dog',
      '• alpha beta gamma',
      '  delta',
    ]);

    update('state_update', {'state': 'idle', 'stopReason': 'end_turn'});
    final finishedRows = screen.lines.take(5).toList();
    expect(finishedRows, liveRows);
  });

  test('/copy copies the last reply as raw Markdown via base64 OSC 52', () async {
    startScreen((columns: 24, rows: 16));
    const reply =
        'First paragraph with **bold words** that wrap across rows.\n\n'
        'Safe against \x07\x1b]52;c;evil\x07\x1b\\ endings.';
    agentText('Earlier reply.');
    agentText(reply);

    await chat.press(const Stroke.typed('/copy'));
    await chat.press(_enter);
    draw();

    expect(oscSent, hasLength(1));
    final cmd = oscSent.single;
    expect(cmd, startsWith('52;c;'));
    final payload = cmd.substring('52;c;'.length);
    expect(payload, matches(RegExp(r'^[A-Za-z0-9+/=]+$')));
    expect(utf8.decode(base64Decode(payload)), reply);
    expect(
      screen.copied,
      contains(tr('copy_reply_many', {'count': 3})),
    );
  });

  test('/copy code copies the last code block of the last reply', () async {
    startScreen((columns: 40, rows: 16));
    const reply =
        'First block:\n'
        '```dart\n'
        'print(1);\n'
        '```\n'
        'Second block:\n'
        '```python\n'
        'x = 1\n'
        'y = 2\n'
        '```\n'
        'Done.';
    agentText(reply);

    await chat.press(const Stroke.typed('/copy code'));
    await chat.press(_enter);
    draw();

    expect(oscSent, hasLength(1));
    final payload = oscSent.single.substring('52;c;'.length);
    expect(utf8.decode(base64Decode(payload)), 'x = 1\ny = 2');
    expect(
      screen.lines,
      contains(tr('copy_code_many', {'count': 2})),
    );

    oscSent.clear();
    agentText('```sh\necho one\n```');
    await chat.press(const Stroke.typed('/copy code'));
    await chat.press(_enter);
    draw();
    expect(oscSent, hasLength(1));
    expect(
      utf8.decode(base64Decode(oscSent.single.substring('52;c;'.length))),
      'echo one',
    );
    expect(screen.lines, contains(tr('copy_code_one')));

    oscSent.clear();
    agentText('No code blocks in this reply.');
    await chat.press(const Stroke.typed('/copy code'));
    await chat.press(_enter);
    draw();
    expect(oscSent, isEmpty);
    expect(screen.lines, contains(tr('copy_no_code')));
  });

  test('/copy with no reply yet says so and sends nothing', () async {
    startScreen((columns: 40, rows: 12));
    update('user_message_chunk', {
      'messageId': 'u1',
      'content': {'type': 'text', 'text': 'hello'},
    });

    await chat.press(const Stroke.typed('/copy'));
    await chat.press(_enter);
    draw();

    expect(oscSent, isEmpty);
    expect(screen.lines, contains(tr('copy_empty')));
  });

  test('/copy in plain mode says it needs a terminal', () async {
    final plainOut = StringBuffer();
    final plainSession = ChatSession(id: 'p');
    final plainOsc = <String>[];
    final plainChat = Conversation(plainSession)
      ..plain = true
      ..osc = (command) {
        plainOsc.add(command);
        return false;
      };
    final plainRenderer = Renderer.plain(
      plainOut.write,
      size: (columns: 80, rows: 24),
      settle: Duration.zero,
    );
    plainSession.apply(
      AcpSessionUpdate('p', {
        'sessionUpdate': 'agent_message_chunk',
        'content': {'type': 'text', 'text': 'Reply text'},
      }),
    );
    await plainChat.press(const Stroke.typed('/copy'));
    await plainChat.press(_enter);
    plainChat.size = plainRenderer.size;
    plainChat.render(plainRenderer.draw);

    expect(plainOsc, isEmpty);
    expect(plainOut.toString(), contains(tr('copy_plain')));
  });
}
