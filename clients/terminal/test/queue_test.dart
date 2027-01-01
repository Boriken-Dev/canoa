import 'dart:async';
import 'dart:io';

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

const _pastePicture = Stroke.chord(Chord('V', alt: true));
const _png = [137, 80, 78, 71, 13, 10, 26, 10];

void main() {
  test(
    'a message given to the running turn shows as on its way until the agent has it',
    () async {
      final link = _Link()..steers = true;
      final session = ChatSession(id: 's', sessionId: 's')..attach(link);
      final screen = Screen((columns: 80, rows: 24));
      final renderer = Renderer(screen.write, screen.size);
      final chat = Conversation(session);
      void draw() {
        chat.size = renderer.size;
        chat.render(renderer.draw);
      }

      session.apply(
        AcpSessionUpdate('s', {
          'sessionUpdate': 'state_update',
          'state': 'running',
        }),
      );
      await chat.press(Stroke.typed('left, not right'));
      await chat.press(_steer);
      draw();
      expect(link.steering.single.$2, 'left, not right');
      expect(link.cancels, 0);
      expect(chat.input.text, isEmpty);
      final line = tr('on_its_way', {'text': 'left, not right'});
      expect(screen.lines, contains(line));

      link.took(link.steering.single.$1);
      await _pump();
      draw();
      expect(screen.lines, isNot(contains(line)));
      expect(session.queue, isEmpty);
      expect(link.prompted, isEmpty);
    },
  );

  test(
    'a dropped path or URI attaches one image and erasing the mark removes it',
    () async {
      final folder = await Directory.systemTemp.createTemp('picture-test-');
      addTearDown(() => folder.delete(recursive: true));
      final file = File.fromUri(folder.uri.resolve('two%20words.png'));
      await file.writeAsBytes(_png);
      final chat = Conversation(ChatSession(id: 's', cwd: folder.path));
      String mark(int number) =>
          tr('image_mark', {'number': number, 'name': 'two words.png'});

      for (final (i, path) in [
        '"${file.path}"',
        r'two\ words.png',
        file.uri.toString(),
      ].indexed) {
        await chat.press(Stroke.pasted(path));
        expect(chat.input.text, mark(i + 1));
        await chat.press(const Stroke.chord(Chord('Backspace')));
        expect(chat.input.text, isEmpty);
      }
    },
  );

  test('a pasted path that is no picture stays text', () async {
    final folder = await Directory.systemTemp.createTemp('picture-test-');
    addTearDown(() => folder.delete(recursive: true));
    final file = File.fromUri(folder.uri.resolve('note.png'));
    await file.writeAsString('this is text');
    final chat = Conversation(ChatSession(id: 's', cwd: folder.path));
    await chat.press(const Stroke.pasted('note.png'));
    expect(chat.input.text, 'note.png');
    chat.input.clear();
    final both = '${file.uri} ${file.uri}';
    await chat.press(Stroke.pasted(both));
    expect(chat.input.text, both);
  });

  test(
    'clipboard stand-in attaches a picture and reports an empty clipboard',
    () async {
      final chat = Conversation(ChatSession(id: 's'))
        ..clipboard = (() async => _png);
      final paste = chat.press(_pastePicture);
      final typed = chat.press(const Stroke.typed('text'));
      await Future.wait([paste, typed]);
      final name = tr('clipboard_name');
      expect(
        chat.input.text,
        '${tr('image_mark', {'number': 1, 'name': '$name.png'})}text',
      );
      chat.clipboard = () async => null;
      await chat.press(_pastePicture);
      chat.render((fixed, _) {
        expect(
          fixed.expand((line) => line).map((span) => span.text),
          contains(tr('clipboard_empty')),
        );
      });
    },
  );

  test('an agent without images still gets the text', () async {
    final link = _Link();
    final session = ChatSession(id: 's', sessionId: 's')..attach(link);
    final chat = Conversation(session)..clipboard = (() async => _png);
    await chat.press(const Stroke.typed('hello'));
    await chat.press(_pastePicture);
    final send = chat.press(_enter);
    await _pump();
    session.apply(
      AcpSessionUpdate('s', {
        'sessionUpdate': 'state_update',
        'state': 'idle',
        'stopReason': 'end_turn',
      }),
    );
    await send;
    expect(link.prompted, ['hello']);
    expect(link.attached.single, isEmpty);
    chat.render((fixed, _) {
      expect(
        fixed.expand((line) => line).map((span) => span.text),
        contains(tr('no_images')),
      );
    });
  });

  test('the queue sends its image and Up drops a vanished picture', () async {
    final folder = await Directory.systemTemp.createTemp('picture-test-');
    addTearDown(() => folder.delete(recursive: true));
    final file = File.fromUri(folder.uri.resolve('one.png'));
    await file.writeAsBytes(_png);
    final link = _Link();
    final session = ChatSession(id: 's', sessionId: 's', cwd: folder.path)
      ..attach(link);
    final chat = Conversation(session)..takesImages = true;
    void state(String state) {
      session.apply(
        AcpSessionUpdate('s', {
          'sessionUpdate': 'state_update',
          'state': state,
          if (state == 'idle') 'stopReason': 'end_turn',
        }),
      );
    }

    state('running');
    await chat.press(const Stroke.typed('look'));
    await chat.press(const Stroke.pasted('one.png'));
    final send = chat.press(_enter);
    await _pump();
    final mark = tr('image_mark', {'number': 1, 'name': 'one.png'});
    expect(session.queue.single.text, 'look $mark');
    expect(session.queue.single.attachments.single.isImage, isTrue);
    await chat.press(_back);
    expect(chat.input.text, 'look $mark');
    final again = chat.press(_enter);
    await _pump();
    state('idle');
    await _pump();
    state('idle');
    await Future.wait([send, again]);
    expect(link.prompted, ['look $mark']);
    expect(link.attached.single.single.isImage, isTrue);
    await chat.press(const Stroke.chord(Chord('Up')));
    expect(chat.input.text, 'look $mark');
    await file.delete();
    await chat.press(const Stroke.chord(Chord('Down')));
    await chat.press(const Stroke.chord(Chord('Up')));
    expect(chat.input.text.trimRight(), 'look');
  });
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

  var steers = false;
  final steering = <(String, String)>[];
  final _steered = StreamController<AcpSteered>();

  @override
  Stream<AcpSteered> get steered => _steered.stream;

  @override
  bool canSteer(String sessionId) => steers;

  @override
  Future<void> steer(
    String sessionId,
    String id,
    String text, {
    List<AcpAttachment> attachments = const [],
  }) async => steering.add((id, text));

  void took(String id) =>
      _steered.add(AcpSteered('s', id, AcpSteerOutcome.now));

  var cancels = 0;
  final prompted = <String>[];
  final attached = <List<AcpAttachment>>[];
  var failCancel = false;

  @override
  Future<String?> prompt(
    String sessionId,
    String text, {
    List<AcpAttachment> attachments = const [],
  }) async {
    prompted.add(text);
    attached.add(attachments);
    return 'm';
  }

  @override
  Future<void> cancel(String sessionId) async {
    if (failCancel) throw StateError('the agent cannot be stopped');
    cancels++;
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
