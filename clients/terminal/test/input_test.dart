import 'dart:async';

import 'package:canoa_terminal/chat.dart';
import 'package:caney_core/chords.dart';
import 'package:caney_tui/caney_tui.dart';
import 'package:coqui_acp/coqui_acp.dart';
import 'package:coqui_acp_chat/coqui_acp_chat.dart';
import 'package:test/test.dart';

import 'screen.dart';

const _up = Stroke.chord(Chord('Up'));
const _down = Stroke.chord(Chord('Down'));
const _enter = Stroke.chord(Chord('Enter'));

void main() {
  test('earlier messages and a pasted block', () async {
    final link = _Link();
    final session = ChatSession(id: 's', sessionId: 's')..attach(link);
    final screen = Screen((columns: 80, rows: 24));
    final renderer = Renderer(screen.write, screen.size);
    final chat = Conversation(session);
    void draw() {
      chat.size = renderer.size;
      chat.render(renderer.draw);
    }

    void said(String id, String text) {
      session.apply(
        AcpSessionUpdate('s', {
          'sessionUpdate': 'user_message_chunk',
          'messageId': id,
          'content': {'type': 'text', 'text': text},
        }),
      );
    }

    said('m1', 'first');
    said('m2', 'a\nb\nc');
    await chat.press(const Stroke.typed('draft'));
    await chat.press(_up);
    expect(chat.input.text, 'a\nb\nc');
    await chat.press(_up);
    expect(chat.input.text, 'a\nb\nc');
    expect(chat.input.before, 'a\nb');
    await chat.press(_up);
    expect(chat.input.before, 'a');
    await chat.press(_up);
    expect(chat.input.text, 'first');
    await chat.press(_down);
    expect(chat.input.text, 'a\nb\nc');
    await chat.press(_down);
    expect(chat.input.text, 'draft');

    await chat.press(const Stroke.pasted('one\ntwo\nthree'));
    draw();
    final counted = '› ${tr('pasted', {'count': 3})}';
    expect(screen.lines, contains(counted));
    expect(screen.lines, isNot(contains('two')));
    expect(chat.input.text, 'draftone\ntwo\nthree');
    await chat.press(const Stroke.typed('X'));
    draw();
    expect(screen.lines, isNot(contains(counted)));
    expect(screen.lines.join('\n'), contains('two'));

    chat.input.clear();
    link.onPrompt = (_) {
      session.apply(
        AcpSessionUpdate('s', {
          'sessionUpdate': 'state_update',
          'state': 'idle',
          'stopReason': 'end_turn',
        }),
      );
    };
    await chat.press(const Stroke.pasted('one\ntwo\nthree'));
    await chat.press(_enter);
    expect(link.prompted, ['one\ntwo\nthree']);

    final plainOut = StringBuffer();
    final plain = Conversation(ChatSession(id: 'p'))..plain = true;
    final plainRenderer = Renderer.plain(
      plainOut.write,
      size: (columns: 80, rows: 24),
      settle: Duration.zero,
    );
    await plain.press(const Stroke.pasted('one\ntwo\nthree'));
    plain.size = plainRenderer.size;
    plain.render(plainRenderer.draw);
    plain.render(plainRenderer.draw);
    await Future<void>.delayed(Duration.zero);
    expect(plainOut.toString(), contains(tr('pasted', {'count': 3})));
    expect(
      tr('pasted', {'count': 3}).allMatches(plainOut.toString()),
      hasLength(1),
    );
    expect(plainOut.toString(), isNot(contains('two')));
  });
}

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
  void Function(String text)? onPrompt;

  @override
  Future<String?> prompt(
    String sessionId,
    String text, {
    List<AcpAttachment> attachments = const [],
  }) async {
    prompted.add(text);
    onPrompt?.call(text);
    return 'm';
  }

  @override
  Future<void> cancel(String sessionId) async {}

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
