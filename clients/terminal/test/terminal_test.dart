import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'package:canoa_terminal/chat.dart';
import 'package:canoa_terminal/keys.dart';
import 'package:canoa_terminal/renderer.dart';
import 'package:test/test.dart';
import 'screen.dart';

Line line(String text) => [Span(text)];

void main() {
  final screen = Screen((columns: 30, rows: 6));
  final renderer = Renderer(screen.write, screen.size);
  test('200 turns reach scrollback in order, only changed rows repaint', () {
    renderer.start();
    for (var i = 0; i < 200; i++) {
      renderer.draw([], [line('stream $i'), line('draft')]);
      final before = screen.paints;
      renderer.draw([], [line('more $i'), line('draft')]);
      expect(screen.paints - before, 1);
      renderer.draw([line('answer $i')], [line('draft')]);
    }
    renderer.draw([], []);
    renderer.restore();
    expect(screen.lines.where((s) => s.isNotEmpty), [
      for (var i = 0; i < 200; i++) 'answer $i',
    ]);
    expect(screen.frames, greaterThan(200));
    expect(screen.visible, isTrue);
    expect(screen.paste, isFalse);
  });
  test('resize during a stream preserves history and clears old rows', () {
    final model = Screen((columns: 18, rows: 7));
    final r = Renderer(model.write, model.size);
    r.draw([line('past')], [line('stream one'), line('plan'), line('draft')]);
    void resize(int width, int height, String chunk) {
      r.size = (columns: width, rows: height);
      model.resize(r.size);
      r.draw([], [line(chunk), line('draft')]);
      expect(
        model.lines.where((l) => l.isNotEmpty).join(),
        'past' + chunk + 'draft',
      );
    }

    resize(6, 6, 'stream two');
    resize(20, 6, 'stream three');
    resize(20, 2, 'last');
    r.draw([line('last')], [line('')]);
    expect(model.lines.where((s) => s.isNotEmpty), ['past', 'last']);
  });
  test('wrapping counts graphemes and terminal columns', () {
    final model = Screen((columns: 4, rows: 6));
    Renderer(
      model.write,
      model.size,
    ).draw([], [line('a界e\u0301👩🏽‍💻🇵🇷1️⃣好')]);
    expect(model.lines, ['a界e\u0301', '👩🏽‍💻🇵🇷', '1️⃣好']);
    expect(cells('\u0301'), 0);
  });
  test(
    'agent controls cannot move the screen, change modes or reorder text',
    () {
      final model = Screen((columns: 60, rows: 6));
      final controls = String.fromCharCodes([
        ...List.generate(32, (i) => i),
        ...List.generate(33, (i) => 127 + i),
      ]);
      final attacks = [
        '\x1b[2J',
        '\x1b[?25l',
        '\x1b]52;c;bad\x07',
        '\x9b3A',
        '\x1bPbad\x1b\\',
        '\x1b[?2026l',
        '\u202e\u2066\u200f',
      ];
      Renderer(
        model.write,
        model.size,
      ).draw([line('safe')], [line('a$controls${attacks.join()}b')]);
      expect(model.lines, ['safe', 'a   ', 'b']);
      expect(model.visible, isTrue);
      expect(model.frames, 1);
      expect(clean('\t\n'), '\t\n');
      for (final a in attacks) {
        expect(clean('a${a}b'), 'ab');
      }
    },
  );
  test('fragmented UTF-8, escape keys, modifiers and paste', () async {
    final input = StreamController<List<int>>();
    final result = keys(input.stream).toList();
    for (final b in utf8.encode(
      '界\x1b[A\x1b[B\x1b[C\x1b[D\x1b[H\x1b[F\x1b[1;5D\x1b[1;5C\x1b[200~1\r\n\x03\x1b[201~\x1b\r\x1b[13;2u\x03\x04\x1b',
    )) {
      input.add([b]);
    }
    await Future<void>.delayed(const Duration(milliseconds: 90));
    input.add([13]);
    await input.close();
    final events = await result;
    expect(events.map((e) => e.key), [
      Key.text,
      Key.up,
      Key.down,
      Key.right,
      Key.left,
      Key.home,
      Key.end,
      Key.wordLeft,
      Key.wordRight,
      Key.paste,
      Key.newline,
      Key.newline,
      Key.interrupt,
      Key.eof,
      Key.escape,
      Key.enter,
    ]);
    expect(events.first.text, '界');
    expect(events[9].text, '1\n\x03');
  });
  test(
    'bracketed input stays literal even across escape and UTF-8 chunks',
    () async {
      final strokes = await keys(
        Stream.fromIterable(
          utf8.encode('\x1b[200~1\r界\x1b[A\x1b[201~').map((b) => [b]),
        ),
      ).toList();
      expect(strokes, [(key: Key.paste, text: '1\n界\x1b[A')]);
    },
  );
  test('tool labels occupy a single row even with embedded newlines', () {
    expect(oneRow('read\n界👩🏽‍💻abc', 9), 'read 界👩🏽‍💻');
  });
  test('a held key or paste cannot answer a permission', () {
    for (final stroke in [
      (key: Key.enter, text: ''),
      (key: Key.text, text: '1'),
      (key: Key.down, text: ''),
      (key: Key.paste, text: '1\r'),
    ]) {
      final choice = Choice();
      for (var i = 0; i < 100; i++) {
        expect(choice.press(stroke, 4), isNull);
      }
    }
  });
  test('composer edits clusters, recalls messages and restores the draft', () {
    final c = Composer();
    String? press(Key k, [String s = '']) => c.press((key: k, text: s));
    press(Key.text, 'a👩🏽‍💻');
    press(Key.erase);
    press(Key.newline);
    press(Key.paste, 'two words');
    press(Key.wordLeft);
    press(Key.text, 'more ');
    expect(press(Key.enter), 'a\ntwo more words');
    press(Key.text, 'draft');
    press(Key.up);
    expect(c.text, 'a\ntwo more words');
    press(Key.down);
    expect(c.text, 'draft');
  });
  test('startup failure restores the cursor and paste mode', () async {
    final model = Screen((columns: 80, rows: 24));
    final binary = Platform.environment['CANOA_TEST_TUI'];
    final p = await Process.start(binary ?? Platform.resolvedExecutable, [
      if (binary == null) 'bin/canoa_tui.dart',
      './missing-acp-program',
    ]);
    final output = p.stdout.transform(utf8.decoder).join();
    expect(await p.exitCode, 1);
    model.write(await output);
    expect(model.lines, contains(tr('error')));
    expect(model.visible, isTrue);
    expect(model.paste, isFalse);
  });
  test('Markdown styles headings, lists, code and emphasis', () {
    final rows = markdown(
      '# Title\n- **one** and *two*\n\x60code\x60\n\x60\x60\x60\n*literal*\n\x60\x60\x60',
    ).toList();
    expect(rows.first.last.style, Style.bold);
    expect(rows[1].first.text, '• ');
    expect(
      rows[1].map((s) => s.style),
      containsAll([Style.bold, Style.italic]),
    );
    expect(rows[2].where((s) => s.style == Style.code).single.text, 'code');
    expect(rows.last.single.text, '*literal*');
  });
}
