import 'dart:async';
import 'dart:convert';

import 'package:canoa_client/asks/ask.dart';
import 'package:canoa_client/asks/asks_host.dart';
import 'package:canoa_client/asks/asks_model.dart';
import 'package:canoa_client/control/control_client.dart';
import 'package:canoa_terminal/chat.dart';
import 'package:canoa_terminal/for_you.dart';
import 'package:caney_core/chords.dart';
import 'package:caney_tui/caney_tui.dart';
import 'package:coqui_acp_chat/coqui_acp_chat.dart' show ChatSession;
import 'package:test/test.dart';

import 'screen.dart';

const _enter = Stroke.chord(Chord('Enter'));
const _escape = Stroke.chord(Chord('Esc'));
final _now = DateTime(2027, 1, 2, 11);

void main() {
  test(
    'pushes update the status and leave the draft and cursor alone',
    () async {
      final host = _Host()..put('a1', 'Choose a colour');
      final shown = await _Show.open(host);
      expect(shown.visible, contains(tr('asks.count', {'n': 1})));
      final notices = <String>[];
      shown.chat
        ..inFront = false
        ..osc = ((line) {
          notices.add(line);
          return true;
        });
      shown.chat.input
        ..before = 'unsent '
        ..after = 'draft';
      host.put('a2', 'Check the figures', push: true);
      await pump();
      expect(shown.visible, contains(tr('asks.count', {'n': 2})));
      expect(notices, ['9;${tr('notice_foryou')}']);
      expect(shown.chat.input.before, 'unsent ');
      expect(shown.chat.input.after, 'draft');
      host.put('a1', 'Choose a colour', state: AskState.answered, push: true);
      host.put('a2', 'Check the figures', state: AskState.answered, push: true);
      await pump();
      expect(shown.visible, isNot(contains('for you')));
      expect(notices, hasLength(1));
    },
  );

  test('workspace order, arrow selection, details, and Escape', () async {
    final host = _Host()
      ..put('a1', 'Here and answered', state: AskState.answered)
      ..put('a2', 'Here and waiting')
      ..put(
        'a3',
        'Away and answered',
        folder: 'other',
        state: AskState.answered,
      )
      ..put('a4', 'Away and waiting', folder: 'other');
    final shown = await _Show.open(host);
    await shown.type('/foryou');
    expect(
      shown.visible,
      stringContainsInOrder([
        'Here and waiting',
        'Here and answered',
        'Away and waiting',
        'other',
        'Away and answered',
        'other',
      ]),
    );
    shown.chat.input
      ..before = 'unsent '
      ..after = 'draft';
    await shown.chat.press(const Stroke.chord(Chord('Down')));
    await shown.chat.press(_enter);
    expect(shown.transcript, contains('From Agent Ana'));
    expect(shown.transcript, contains('The rest of the question'));
    expect(shown.transcript, contains('notes.md'));
    expect(shown.transcript, contains('A follow-up already written'));
    await shown.chat.press(_escape);
    expect(shown.visible, contains('Away and waiting'));
    await shown.chat.press(_escape);
    expect(shown.visible, contains('unsent draft'));
    expect(shown.chat.input.before, 'unsent ');
  });

  test('answer by number and pick several choices', () async {
    for (final multiple in [false, true]) {
      final host = _Host()..put('a1', 'Choose', multiple: multiple);
      final shown = await _Show.open(host);
      await shown.openFirst();
      await shown.type('1');
      if (multiple) await shown.type('2');
      await shown.choose(tr('asks.answer'));
      expect(host.calls.single.$1, 'answer');
      expectAnswer(
        host.calls.single.$3,
        multiple ? ['red', 'blue'] : ['red'],
        null,
      );
    }
  });

  test('write an answer and ask back without answering', () async {
    final host = _Host()..put('a1', 'Choose');
    final shown = await _Show.open(host);
    await shown.openFirst();
    await shown.choose(tr('asks.text_label'));
    await shown.type('What shade?');
    await shown.choose(tr('asks.ask_back'));
    expect(host.calls.single.$3, 'What shade?');
    expect(host.asks['a1']!.state, AskState.open);
    await shown.choose(tr('asks.text_label'));
    await shown.type('Navy blue, please.');
    await shown.choose(tr('asks.answer'));
    expectAnswer(host.calls.last.$3, [], 'Navy blue, please.');
  });

  test(
    'later, show now, dismiss and reopen update the waiting count',
    () async {
      final host = _Host()..put('a1', 'Choose');
      final shown = await _Show.open(host);
      await shown.openFirst();
      await shown.choose(tr('asks.later'));
      expect(
        shown.visible,
        stringContainsInOrder([
          tr('asks.later.hour'),
          tr('asks.later.tomorrow'),
          tr('asks.later.week'),
        ]),
      );
      await shown.choose(tr('asks.later.tomorrow'));
      expect(host.calls.last.$3, DateTime(2027, 1, 3, 9));
      expect(shown.visible, isNot(contains('1 for you')));
      await shown.choose(tr('asks.show_now'));
      expect(host.calls.last.$3, isNull);
      expect(shown.visible, contains('1 for you'));
      await shown.choose(tr('asks.dismiss'));
      expect(host.asks['a1']!.state, AskState.dismissed);
      expect(shown.visible, isNot(contains('1 for you')));
      await shown.choose(tr('asks.reopen'));
      expect(host.asks['a1']!.state, AskState.open);
      expect(shown.visible, contains('1 for you'));
    },
  );

  test(
    'a pushed revision keeps the written draft and shows the newer answer',
    () async {
      final host = _Host()..put('a1', 'Choose');
      final shown = await _Show.open(host);
      await shown.openFirst();
      await shown.choose(tr('asks.text_label'));
      await shown.type('My draft');
      host.put(
        'a1',
        'Choose',
        state: AskState.answered,
        text: 'Answer from another window',
        push: true,
      );
      await pump();
      await shown.choose(tr('asks.answer'));
      expect(host.calls, isEmpty);
      expect(shown.fixed, contains(tr('asks.moved')));
      expect(shown.transcript, contains('Answer from another window'));
      await shown.choose(tr('asks.send_changed'));
      expect(host.calls.single.$2, 2);
      expectAnswer(host.calls.single.$3, [], 'My draft');
    },
  );

  test('a revision refused by the host is read again', () async {
    final host = _Host()..put('a1', 'Choose');
    final shown = await _Show.open(host);
    await shown.openFirst();
    await shown.type('1');
    host.put('a1', 'Changed meanwhile', state: AskState.answered, text: 'Blue');
    await shown.choose(tr('asks.answer'));
    expect(host.calls, isEmpty);
    expect(shown.fixed, contains(tr('asks.moved')));
    expect(shown.transcript, contains('Changed meanwhile'));
  });

  test('no link, no method, and refused each say why in one line', () async {
    for (final (failure, message) in [
      (null, tr('host_only')),
      (ControlFailed(-32601, 'missing'), tr('foryou_unavailable')),
      (
        ControlFailed(-32000, 'Permission refused'),
        tr('asks.failed', {'why': 'Permission refused'}),
      ),
    ]) {
      final shown = await _Show.open(
        failure == null ? null : (_Host()..failure = failure),
      );
      await shown.type('/foryou');
      expect(shown.fixed, contains(message));
      expect(shown.fixed.where((line) => line == message), hasLength(1));
      expect(shown.visible, isNot(contains('for you')));
    }
  });

  test('piped lines select, write, answer, and go back', () async {
    final host = _Host()..put('a1', 'Choose');
    final model = AsksModel(host, now: () => _now);
    addTearDown(model.dispose);
    final output = StringBuffer();
    final input = StreamController<List<int>>();
    final chat = Conversation(ChatSession(id: 's'))
      ..plain = true
      ..forYou = ForYou(model, 'here', plain: true);
    final program = TerminalProgram.drive(
      TerminalDrive(
        bytes: input.stream,
        write: output.write,
        raw: () => () {},
        measure: () => (columns: 100, rows: 32),
        sigint: const Stream<void>.empty(),
        sigterm: const Stream<void>.empty(),
        sighup: const Stream<void>.empty(),
        resized: const Stream<void>.empty(),
        windows: false,
        terminal: false,
        term: 'dumb',
        frame: Duration.zero,
      ),
      draw: (screen) => chat.render(screen.draw),
      press: chat.press,
    );
    final exit = program.run(start: model.start);
    // List item, choose red, enter words, send, and back out through both lists.
    input.add(utf8.encode('/foryou\n1\n1\n3\nDark red\n4\n3\n2\n'));
    await input.close();
    expect(await exit, 0);
    expectAnswer(host.calls.single.$3, ['red'], 'Dark red');
    expect(output.toString(), contains('1  Choose'));
    expect(output.toString(), isNot(contains('\x1b')));
    expect(chat.forYou!.open, isFalse);
  });
}

Future<void> pump() => Future<void>.delayed(Duration.zero);

void expectAnswer(Object? value, List<String> choices, String? text) {
  final (picked, written) = value as (List<String>, String?);
  expect(picked, choices);
  expect(written, text);
}

final class _Show {
  final chat = Conversation(ChatSession(id: 's'))
    ..size = (columns: 100, rows: 32);
  final screen = Screen((columns: 100, rows: 32));
  late final renderer = Renderer(screen.write, screen.size);
  final fixed = <String>[];
  List<String> _live = [];
  String get visible => _live.join('\n');
  String get transcript => screen.lines.join('\n');

  static Future<_Show> open(_Host? host) async {
    final shown = _Show();
    if (host != null) {
      final model = AsksModel(host, now: () => _now);
      addTearDown(model.dispose);
      await model.start();
      shown.chat.forYou = ForYou(model, 'here', plain: false);
      model.addListener(shown.draw);
    }
    shown.draw();
    return shown;
  }

  void draw() {
    String text(Line line) => line.map((span) => span.text).join();
    chat.render((history, live) {
      fixed.addAll(history.map(text));
      _live = live.map(text).toList();
      renderer.draw(history, live);
    });
  }

  Future<void> type(String text) async {
    await chat.press(Stroke.typed(text));
    await chat.press(_enter);
  }

  Future<void> openFirst() async {
    await type('/foryou');
    await type('1');
  }

  Future<void> choose(String label) async {
    final line = _live.singleWhere((line) => line.trim().endsWith('  $label'));
    await type(RegExp(r'\d+').firstMatch(line)!.group(0)!);
  }
}

final class _Host implements AsksHost {
  final asks = <String, Ask>{};
  final calls = <(String, int, Object?)>[];
  final _changes = StreamController<AskChange>.broadcast();
  ControlFailed? failure;

  Ask put(
    String id,
    String title, {
    String folder = 'here',
    AskState state = AskState.open,
    bool multiple = false,
    List<String> choices = const [],
    String? text,
    DateTime? until,
    List<AskLine>? thread,
    bool push = false,
  }) {
    final revision = (asks[id]?.revision ?? 0) + 1;
    final ask = Ask(
      id: id,
      title: title,
      state: state,
      revision: revision,
      workspace: folder,
      created: _now,
      updated: _now.add(Duration(seconds: revision)),
      agent: 'Agent Ana',
      details: 'The rest of the question',
      references: const ['notes.md'],
      thread:
          thread ??
          [
            AskLine(
              at: _now,
              by: AskAuthor.agent,
              text: 'A follow-up already written',
            ),
          ],
      choices: const [
        AskChoice(id: 'red', label: 'Red'),
        AskChoice(id: 'blue', label: 'Blue'),
      ],
      multiple: multiple,
      laterUntil: until,
      answer: state == AskState.answered
          ? AskAnswer(
              at: _now.add(Duration(seconds: revision)),
              choices: choices,
              text: text,
            )
          : null,
    );
    asks[id] = ask;
    if (push) _changes.add(AskChange(id: id, revision: revision));
    return ask;
  }

  Ask _act(
    Ask ask,
    String action,
    Object? value, {
    AskState? state,
    List<String> choices = const [],
    String? text,
    DateTime? until,
    List<AskLine>? thread,
  }) {
    if (asks[ask.id]!.revision != ask.revision) {
      throw ControlFailed(-32000, 'The item changed');
    }
    calls.add((action, ask.revision, value));
    return put(
      ask.id,
      ask.title,
      folder: ask.workspace,
      state: state ?? ask.state,
      multiple: ask.multiple,
      choices: choices,
      text: text,
      until: until,
      thread: thread ?? ask.thread,
    );
  }

  @override
  Future<AskList> list() async {
    if (failure case final error?) throw error;
    return AskList(asks.values.toList(), AskCounts.parse(null));
  }

  @override
  Future<Ask> read(String id) async => asks[id]!;

  @override
  Future<Ask> answer(
    Ask ask, {
    List<String> choices = const [],
    String? text,
  }) async => _act(
    ask,
    'answer',
    (choices, text),
    state: AskState.answered,
    choices: choices,
    text: text,
  );

  @override
  Future<Ask> reply(Ask ask, String text) async => _act(
    ask,
    'reply',
    text,
    thread: [
      ...ask.thread,
      AskLine(at: _now, by: AskAuthor.person, text: text),
    ],
  );

  @override
  Future<Ask> later(Ask ask, DateTime? until) async =>
      _act(ask, 'later', until, until: until);

  @override
  Future<Ask> dismiss(Ask ask, {String? text}) async =>
      _act(ask, 'dismiss', text, state: AskState.dismissed);

  @override
  Future<Ask> reopen(Ask ask) async =>
      _act(ask, 'reopen', null, state: AskState.open);

  @override
  Future<Ask> sendAgain(Ask ask) async => throw UnimplementedError();

  @override
  Future<Ask> continueNow(String id) async => throw UnimplementedError();

  @override
  Stream<AskChange> get changes => _changes.stream;

  @override
  Stream<void> get reconnected => const Stream.empty();

  @override
  Future<void> subscribe() async {}

  @override
  void dispose() => unawaited(_changes.close());
}
