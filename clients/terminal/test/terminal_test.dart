import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'package:canoa_terminal/chat.dart';
import 'package:canoa_terminal/keys.dart';
import 'package:canoa_terminal/renderer.dart';
import 'package:test/test.dart';
import 'package:xterm2_core/xterm2_core.dart' as vt;
import 'screen.dart';

Line line(String text) => [Span(text)];

void main() {
  final screen = Screen((columns: 30, rows: 6));
  final coreScreen = vt.Terminal()..resize(30, 6);
  final renderer = Renderer((frame) {
    screen.write(frame);
    coreScreen.write(frame);
  }, screen.size);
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
    expect(
      [
        for (var i = 0; i < coreScreen.lines.length; i++)
          coreScreen.lines[i].getText().trimRight(),
      ].where((s) => s.isNotEmpty),
      screen.lines.where((s) => s.isNotEmpty),
    );
    expect(coreScreen.cursorVisibleMode, isTrue);
    expect(coreScreen.autoWrapMode, isTrue);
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
      expect(model.lines.where((l) => l.isNotEmpty), [
        'past',
        if (width == 6) ...chunk.split(' ') else chunk,
        'draft',
      ]);
    }

    resize(6, 6, 'stream two');
    resize(20, 6, 'stream three');
    resize(20, 2, 'last');
    r.draw([line('last')], [line('')]);
    expect(model.lines.where((s) => s.isNotEmpty), ['past', 'last']);
  });
  test('plain output keeps text and drops colour', () {
    final data = StringBuffer();
    Renderer(data.write, (columns: 50, rows: 6), color: false).draw([], [
      [const Span('literal', Style.code), const Span(' choice', Style.cursor)],
    ]);
    expect(data.toString(), isNot(contains(RegExp(r'\x1b\[\d+m'))));
    expect(data.toString(), contains('literal choice'));
  });
  test('a hard break survives narrowing and widening', () {
    final m = Screen((columns: 20, rows: 10));
    Renderer(m.write, m.size).draw([line('界abcd'), line('ef')], []);
    m.resize((columns: 4, rows: 10));
    expect(m.lines, ['界ab', 'cd', 'ef', '']);
    m.resize((columns: 20, rows: 10));
    expect(m.lines, ['界abcd', 'ef', '']);
  });
  test('a wider glyph cannot start a live row', () {
    final s = Screen((columns: 10, rows: 4));
    final r = Renderer(s.write, s.size);
    r.draw([], [line('wide')]);
    expect(s.wrappedPaints, 0);
    expect(s.wrap, isTrue);
  });
  test('words and hanging indents survive style changes', () {
    final s = Screen((columns: 10, rows: 12));
    Renderer(
      s.write,
      s.size,
    ).draw([], markdown('- one **two** big\n> one two big\n12345678901'));
    expect(s.lines, [
      '• one two',
      '  big',
      '> one two',
      '  big',
      '1234567890',
      '1',
    ]);
  });
  test('unfinished escape strings keep what follows', () {
    expect(clean('a\x1b]still here'), 'astill here');
    expect(clean('b\x90visible'), 'bvisible');
  });
  for (final core in [false, true]) {
    test('reflow across three resizes, core=$core', () {
      final s = Screen((columns: 20, rows: 12));
      final t = vt.Terminal()..resize(20, 12);
      final r = Renderer(core ? t.write : s.write, s.size);
      r.start();
      final past = [for (var i = 0; i < 11; i++) 'old $i', 'history'];
      r.draw(past.map(line), [
        line('0123456789abc'),
        line('second row'),
        line('tail'),
      ]);
      for (final w in [7, 16, 9]) {
        r.size = (columns: w, rows: 12);
        if (core) {
          t.resize(w, 12);
        } else {
          s.resize(r.size);
        }
        r.draw([], [line('next $w'), line('draft')]);
        final rows = core
            ? [
                for (var i = 0; i < t.lines.length; i++)
                  t.lines[i].getText().trimRight(),
              ]
            : s.lines;
        expect(rows.where((v) => v.isNotEmpty), [...past, 'next $w', 'draft']);
      }
      r.restore();
    });
  }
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
  test(
    'startup failure in a dumb terminal shows a plain reason and restores modes',
    () async {
      final model = Screen((columns: 80, rows: 24));
      final binary = Platform.environment['CANOA_TEST_TUI'];
      final p = await Process.start(
        binary ?? Platform.resolvedExecutable,
        [if (binary == null) 'bin/canoa_tui.dart', './missing-acp-program'],
        environment: {'TERM': 'dumb'},
      );
      final output = p.stdout.transform(utf8.decoder).join();
      expect(await p.exitCode, 1);
      final data = await output;
      expect(data, isNot(contains(RegExp(r'\x1b\[[1-9]\d*m'))));
      model.write(data);
      expect(model.lines.join(), contains('missing-acp-program'));
      expect(model.visible, isTrue);
      expect(model.paste, isFalse);
    },
  );
  test('hints use the shared chord spelling', () {
    expect(tr('ready'), contains('Alt+Enter'));
    expect(tr('ready'), contains('Ctrl+D'));
    expect(tr('working'), contains('Esc'));
    expect(tr('ready'), contains('Ctrl+C'));
    expect(shortcuts.map((s) => s.id).toSet(), hasLength(shortcuts.length));
    for (final spec in shortcuts) {
      expect(spec.what, isNotEmpty);
      expect(spec.reserved, isTrue);
    }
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
