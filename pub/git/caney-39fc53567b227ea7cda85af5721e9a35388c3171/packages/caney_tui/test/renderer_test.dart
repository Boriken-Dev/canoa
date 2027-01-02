import 'package:caney_core/text.dart';
import 'package:caney_tui/caney_tui.dart';
import 'package:test/test.dart';
import 'package:xterm2_core/xterm2_core.dart' as vt;

import 'screen.dart';

Line line(String text) => [Span(text)];

void main() {
  test('200 turns reach scrollback in order, only changed rows repaint', () {
    final screen = Screen((columns: 30, rows: 6));
    final core = vt.Terminal()..resize(30, 6);
    final renderer = Renderer((frame) {
      screen.write(frame);
      core.write(frame);
    }, screen.size);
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
        for (var i = 0; i < core.lines.length; i++)
          core.lines[i].getText().trimRight(),
      ].where((s) => s.isNotEmpty),
      screen.lines.where((s) => s.isNotEmpty),
    );
    expect(core.cursorVisibleMode, isTrue);
    expect(core.autoWrapMode, isTrue);
    expect(screen.frames, greaterThan(200));
    expect(screen.visible, isTrue);
    expect(screen.paste, isFalse);
  });

  test('rowsOf is the rows that are drawn', () {
    final cases = <List<Line>>[
      [],
      [line('')],
      [line('aaaaaaa bbbbbb cc')],
      [line('> one two three four five six')],
      [line('a\n\nb'), line('c\td\te')],
      [line('漢字漢字漢字漢字'), line('aaaaaaaaaaaaaaaaaaaaaaaaa')],
      [
        const [Span('bold wo', Style.bold), Span('rds that go on')],
        line('ends in spaces        '),
      ],
    ];
    for (final lines in cases) {
      for (final columns in [1, 2, 5, 10, 11, 80]) {
        final screen = Screen((columns: columns, rows: 60));
        Renderer(screen.write, screen.size).draw([], lines);
        expect(
          rowsOf(lines, columns),
          lines.isEmpty ? 0 : screen.row + 1,
          reason: '$lines at $columns',
        );
      }
    }
    // Clipped rows would be two: 'aaaaaaa bb' and 'bbbb cc'.
    expect(rowsOf([line('aaaaaaa bbbbbb cccc')], 10), 3);
  });

  test('resize during a stream preserves history and clears old rows', () {
    final model = Screen((columns: 18, rows: 7));
    final renderer = Renderer(model.write, model.size);
    renderer.draw(
      [line('past')],
      [line('stream one'), line('plan'), line('draft')],
    );
    void resize(int width, int height, String chunk) {
      renderer.size = (columns: width, rows: height);
      model.resize(renderer.size);
      renderer.draw([], [line(chunk), line('draft')]);
      expect(model.lines.where((row) => row.isNotEmpty), [
        'past',
        if (width == 6) ...chunk.split(' ') else chunk,
        'draft',
      ]);
    }

    resize(6, 6, 'stream two');
    resize(20, 6, 'stream three');
    resize(20, 2, 'last');
    renderer.draw([line('last')], [line('')]);
    expect(model.lines.where((row) => row.isNotEmpty), ['past', 'last']);
  });

  test('colour off keeps the text and the movement', () {
    final data = StringBuffer();
    Renderer(data.write, (columns: 50, rows: 6), color: false).draw([], [
      [const Span('literal', Style.code), const Span(' choice', Style.cursor)],
    ]);
    expect(data.toString(), isNot(contains(RegExp(r'\x1b\[\d+m'))));
    expect(data.toString(), contains('literal choice'));
    expect(data.toString(), contains('\x1b['));
  });

  test('plain lines have no sequence and settle once', () async {
    final data = StringBuffer();
    final renderer = Renderer.plain(
      data.write,
      settle: Duration.zero,
      size: (columns: 20, rows: 4),
    );
    renderer.start();
    renderer.draw(
      [
        [const Span('kept\x1b[2J', Style.bold)],
      ],
      [
        [const Span('one')],
        [const Span('two')],
      ],
    );
    expect(data.toString(), 'kept\n');
    await Future<void>.delayed(Duration.zero);
    expect(data.toString(), 'kept\none\ntwo\n');
    renderer.draw(const [], [
      [const Span('two')],
      [const Span('three')],
    ]);
    await Future<void>.delayed(Duration.zero);
    expect(data.toString(), 'kept\none\ntwo\nthree\n');
    expect(data.toString(), isNot(contains('\x1b')));
    renderer.restore();
  });

  test(
    'a live line is written after it stays, and not while it changes',
    () async {
      final data = StringBuffer();
      final renderer = Renderer.plain(data.write, settle: Duration.zero);
      renderer.draw(const [], [line('a')]);
      renderer.draw(const [], [line('b')]);
      await Future<void>.delayed(Duration.zero);
      expect(data.toString(), 'b\n');
      renderer.draw(const [], [line('b')]);
      await Future<void>.delayed(Duration.zero);
      expect(data.toString(), 'b\n');
      renderer.restore();
    },
  );

  test('restore drops a live line that has not settled', () async {
    final data = StringBuffer();
    final renderer = Renderer.plain(data.write, settle: Duration.zero);
    renderer.draw([line('done')], [line('soon')]);
    expect(data.toString(), 'done\n');
    renderer.restore();
    await Future<void>.delayed(Duration.zero);
    expect(data.toString(), 'done\n');
  });

  test('a hard break survives narrowing and widening', () {
    final model = Screen((columns: 20, rows: 10));
    Renderer(model.write, model.size).draw([line('界abcd'), line('ef')], []);
    model.resize((columns: 4, rows: 10));
    expect(model.lines, ['界ab', 'cd', 'ef', '']);
    model.resize((columns: 20, rows: 10));
    expect(model.lines, ['界abcd', 'ef', '']);
  });

  for (final core in [false, true]) {
    test('the terminal wraps a long finished line, core=$core', () {
      const long = 'one two three four five six seven eight';
      const exact = '0123456789';
      const wide = '漢字漢字漢字 and more';
      final model = Screen((columns: 10, rows: 8));
      final terminal = vt.Terminal()..resize(10, 8);
      final renderer = Renderer(
        core ? terminal.write : model.write,
        model.size,
      );
      List<String> copied() {
        if (!core) return model.copied.where((s) => s.isNotEmpty).toList();
        final text = <String>[];
        for (var i = 0; i < terminal.lines.length; i++) {
          final row = terminal.lines[i];
          row.isWrapped ? text.last += row.getText() : text.add(row.getText());
        }
        return [
          for (final s in text)
            if (s.trimRight().isNotEmpty) s.trimRight(),
        ];
      }

      final past = <String>[];
      void draw(List<String> finished, List<String> live) {
        past.addAll(finished.expand((text) => text.split('\n')));
        renderer.draw(finished.map(line), live.map(line));
        expect(copied(), [...past, ...live]);
      }

      // Old live rows lie under it, more and fewer than it takes.
      draw([], ['a', 'b', 'c', 'd', 'e', 'f']);
      draw([long], ['draft']);
      draw(['short', exact, '$exact$exact', 'end'], ['g', 'draft']);
      draw([], ['h', 'draft']);
      draw([wide, '$long\nafter'], ['draft', 'i', 'j']);
      // More rows than the screen has.
      draw([List.filled(12, long).join(' ')], ['draft']);
      for (final width in [7, 30, 12]) {
        renderer.size = (columns: width, rows: 8);
        core ? terminal.resize(width, 8) : model.resize(renderer.size);
        draw([], ['at $width', 'draft']);
        draw([long], ['draft']);
      }
      draw([long], []);
      draw(['last'], []);
    });
  }

  test('a finished line with a mark keeps its indent', () {
    final model = Screen((columns: 10, rows: 12));
    Renderer(model.write, model.size).draw([
      line('• one two three'),
      line('> one two three'),
      line('│ + one two'),
    ], []);
    expect(model.copied, [
      '• one two',
      '  three',
      '> one two',
      '  three',
      '│ + one',
      '│   two',
      '',
    ]);
  });

  test('a style goes on over the rows of a finished line', () {
    final data = StringBuffer();
    Renderer(data.write, (columns: 6, rows: 4)).draw([
      [const Span('a\tb '), const Span('bold words', Style.bold)],
    ], []);
    expect(
      data.toString(),
      contains(
        '\x1b[?7ha   b \x1b[1mbold\x1b[0m \x1b[1mwords\x1b[0m\x1b[?7l\r\r\n',
      ),
    );
  });

  test('a wider glyph cannot start a live row', () {
    final model = Screen((columns: 10, rows: 4));
    final renderer = Renderer(model.write, model.size);
    renderer.draw([], [line('wide')]);
    expect(model.wrappedPaints, 0);
    expect(model.wrap, isTrue);
  });

  test('words and hanging indents survive a style change', () {
    final model = Screen((columns: 10, rows: 12));
    Renderer(model.write, model.size).draw([], [
      [const Span('• one '), const Span('two', Style.bold), const Span(' big')],
      [const Span('> one two big')],
      [const Span('12345678901')],
    ]);
    expect(model.lines, [
      '• one two',
      '  big',
      '> one two',
      '  big',
      '1234567890',
      '1',
    ]);
  });

  test(
    'a bar is on every row of its line, and a long word stays beside it',
    () {
      final model = Screen((columns: 10, rows: 12));
      Renderer(model.write, model.size).draw([], [
        [const Span('│ + one two'), const Span(' big', Style.addedPart)],
        [const Span('│ - 1234567890')],
        [const Span('│ + a         b')],
      ]);
      expect(model.lines, [
        '│ + one',
        '│   two',
        '│   big',
        '│ - 123456',
        '│   7890',
        '│ + a     ',
        '│      b',
      ]);
    },
  );

  for (final core in [false, true]) {
    test('reflow across three resizes, core=$core', () {
      final model = Screen((columns: 20, rows: 12));
      final terminal = vt.Terminal()..resize(20, 12);
      final renderer = Renderer(
        core ? terminal.write : model.write,
        model.size,
      );
      renderer.start();
      final past = [for (var i = 0; i < 11; i++) 'old $i', 'history'];
      renderer.draw(past.map(line), [
        line('0123456789abc'),
        line('second row'),
        line('tail'),
      ]);
      for (final width in [7, 16, 9]) {
        renderer.size = (columns: width, rows: 12);
        if (core) {
          terminal.resize(width, 12);
        } else {
          model.resize(renderer.size);
        }
        renderer.draw([], [line('next $width'), line('draft')]);
        final rows = core
            ? [
                for (var i = 0; i < terminal.lines.length; i++)
                  terminal.lines[i].getText().trimRight(),
              ]
            : model.lines;
        expect(rows.where((row) => row.isNotEmpty), [
          ...past,
          'next $width',
          'draft',
        ]);
      }
      renderer.restore();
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
    expect(cells('🇵🇷'), 2);
    expect(cells('\u2603'), 1);
  });

  test('controls cannot move the screen, change modes or reorder text', () {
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
    for (final attack in attacks) {
      expect(clean('a${attack}b'), 'ab');
    }
  });

  test('one row clips, and disclose spells a tab showHidden keeps', () {
    expect(oneRow('read\n界👩🏽‍💻abc', 9), 'read 界👩🏽‍💻');
    expect(disclose('a\tb'), 'a<U+0009>b');
    expect(showHidden('a\tb'), 'a\tb');
    expect(disclose('\uE000'), '<U+E000>');
  });
}
