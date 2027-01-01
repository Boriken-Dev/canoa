import 'dart:io';

import 'package:canoa_terminal/chat.dart';
import 'package:caney_core/chords.dart';
import 'package:caney_tui/caney_tui.dart';
import 'package:coqui_acp_chat/coqui_acp_chat.dart';
import 'package:test/test.dart';

void main() {
  const edit = Stroke.chord(Chord('E', alt: true));

  test('editor opens the draft with quoted arguments and cleans up', () async {
    final chat = Conversation(ChatSession(id: 's'))
      ..editorOf = () => r'''"editor path" --wait 'two words' another\ word''';
    chat.input.before = 'draft';
    var suspended = false;
    chat.handTerminal = (work) async {
      suspended = true;
      await work();
    };
    late File file;
    chat.runEditor = (program, args) async {
      expect(suspended, isTrue);
      expect(program, 'editor path');
      expect(args.take(3), ['--wait', 'two words', 'another word']);
      file = File(args.last);
      expect(await file.readAsString(), 'draft');
      await file.writeAsString('edited');
    };
    await chat.press(edit);
    expect(chat.input.text, 'edited');
    expect(await file.exists(), isFalse);
  });

  test('failed editor start is caught inside press', () async {
    final chat = Conversation(ChatSession(id: 's'))
      ..editorOf = () => 'editor'
        ..handTerminal = ((work) => work())
        ..runEditor = ((_, _) async =>
            throw const ProcessException('editor', []));
    chat.input.before = 'draft';
    await chat.press(edit);
    expect(chat.input.text, 'draft');
    chat.render((fixed, _) {
      expect(
        fixed.expand((line) => line).map((span) => span.text),
        contains(tr('editor_failed')),
      );
    });
  });
}
