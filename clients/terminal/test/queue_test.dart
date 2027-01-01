import 'dart:async';

import 'package:canoa_terminal/chat.dart';
import 'package:caney_core/chords.dart';
import 'package:caney_tui/caney_tui.dart';
import 'package:coqui_acp/coqui_acp.dart';
import 'package:coqui_acp_chat/coqui_acp_chat.dart';
import 'package:test/test.dart';

import 'screen.dart';

const _enter = Stroke.chord(Chord('Enter'));
const _esc = Stroke.chord(Chord('Esc'));
const _steer = Stroke.chord(Chord('S', alt: true));
const _back = Stroke.chord(Chord('U', alt: true));

void main() {
  test('a message waits, goes now, or comes back', () async {
    final link = _Link();
    final session = ChatSession(id: 's', sessionId: 's')..attach(link);
    final screen = Screen((columns: 80, rows: 24));
    final renderer = Renderer(screen.write, screen.size);
    final chat = Conversation(session);
    void draw() {
      chat.size = renderer.size;
      chat.render(renderer.draw);
    }

    void running() => session.apply(
      AcpSessionUpdate('s', {
        'sessionUpdate': 'state_update',
        'state': 'running',
      }),
    );
    void idle(String reason) => session.apply(
      AcpSessionUpdate('s', {
        'sessionUpdate': 'state_update',
        'state': 'idle',
        'stopReason': reason,
      }),
    );

    await chat.press(Stroke.typed('later'));
    await chat.press(_steer);
    draw();
    expect(chat.input.text, 'later');
    expect(screen.lines, contains(tr('cannot_steer')));

    running();
    draw();
    link.failCancel = true;
    await chat.press(_steer);
    expect(chat.input.text, 'later');
    expect(session.queue, isEmpty);

    link.failCancel = false;
    await chat.press(_steer);
    draw();
    expect(session.queue.single.text, 'later');
    expect(screen.lines, contains('1  later'));
    idle('cancelled');
    await _pump();
    expect(link.prompted, ['later']);

    final held = ChatSession(id: 'h', sessionId: 'h')..attach(_Link());
    final heldScreen = Screen((columns: 80, rows: 24));
    final heldRenderer = Renderer(heldScreen.write, heldScreen.size);
    final heldChat = Conversation(held);
    void drawHeld() {
      heldChat.size = heldRenderer.size;
      heldChat.render(heldRenderer.draw);
    }

    held.apply(
      AcpSessionUpdate('h', {
        'sessionUpdate': 'state_update',
        'state': 'running',
      }),
    );
    await heldChat.press(Stroke.typed('kept'));
    final sending = heldChat.press(_enter);
    await _pump();
    drawHeld();
    expect(held.queue.single.text, 'kept');
    expect(heldScreen.lines, contains('Waiting'));
    expect(heldScreen.lines, contains('1  kept'));
    await heldChat.press(_back);
    expect(held.queue, isEmpty);
    expect(heldChat.input.text, 'kept');
    final again = heldChat.press(_enter);
    await _pump();
    await heldChat.press(_esc);
    held.apply(
      AcpSessionUpdate('h', {
        'sessionUpdate': 'state_update',
        'state': 'idle',
        'stopReason': 'cancelled',
      }),
    );
    await sending;
    await again;
    drawHeld();
    expect(held.queue.single.text, 'kept');
    expect(heldScreen.lines.join('\n'), contains(tr('queue_stopped')));

    final plainOut = StringBuffer();
    final plainSession = ChatSession(id: 'p');
    final plain = Conversation(plainSession)..plain = true;
    final plainRenderer = Renderer.plain(
      plainOut.write,
      size: (columns: 80, rows: 24),
    );
    plainSession.apply(
      AcpSessionUpdate('p', {
        'sessionUpdate': 'state_update',
        'state': 'running',
      }),
    );
    await plain.press(Stroke.typed('wait please'));
    final plainSend = plain.press(_enter);
    await _pump();
    plain.size = plainRenderer.size;
    plain.render(plainRenderer.draw);
    plain.render(plainRenderer.draw);
    expect('Waiting'.allMatches(plainOut.toString()), hasLength(1));
    expect(plainOut.toString(), contains('1  wait please'));
    plainSession.apply(
      AcpSessionUpdate('p', {'sessionUpdate': 'state_update', 'state': 'idle'}),
    );
    await plainSend;
  });
}

Future<void> _pump() async {
  for (var i = 0; i < 8; i++) {
    await Future<void>.delayed(Duration.zero);
  }
}

/// A channel whose only job is to take a prompt and a stop, so the test can see them.
final class _Link extends ChatConnection {
  final _updates = StreamController<AcpSessionUpdate>();
  final _events = StreamController<AcpEvent>();

  @override
  Stream<AcpSessionUpdate> get updates => _updates.stream;

  @override
  Stream<AcpEvent> get events => _events.stream;

  @override
  bool get isClosed => false;

  @override
  int? get protocolVersion => 1;

  final prompted = <String>[];
  var failCancel = false;

  @override
  Future<String?> prompt(
    String sessionId,
    String text, {
    List<AcpAttachment> attachments = const [],
  }) async {
    prompted.add(text);
    return 'm';
  }

  @override
  Future<void> cancel(String sessionId) async {
    if (failCancel) throw StateError('the agent cannot be stopped');
  }

  @override
  Future<void> setMode(String sessionId, String modeId) async {}

  @override
  Future<Map<String, dynamic>> setConfigOption(
    String sessionId,
    String configId,
    String value,
  ) async => {};

  @override
  Future<void> close() async {}
}
