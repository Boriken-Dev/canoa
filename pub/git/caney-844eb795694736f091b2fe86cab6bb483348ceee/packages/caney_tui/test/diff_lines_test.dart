import 'package:caney_core/diff.dart';
import 'package:caney_tui/caney_tui.dart';
import 'package:test/test.dart';

List<String> _text(({List<Line> lines, bool whole}) drawn) => [
  for (final line in drawn.lines) line.map((span) => span.text).join(),
];

List<String> _compared(String before, String after) =>
    _text(diffLines(compareTexts(before, after), columns: 80));

void main() {
  test('a change has a sign, what is around it, and the rest is counted', () {
    final before = [for (var i = 1; i <= 20; i++) 'line $i\n'];
    final after = [...before]..[9] = 'line ten\n';
    final drawn = diffLines(
      compareTexts(before.join(), after.join()),
      columns: 80,
      path: 'a\u202eb.txt',
    );
    expect(drawn.whole, isTrue);
    expect(_text(drawn), [
      '│ a<U+202E>b.txt',
      '… 6 lines the same',
      '│   line 7',
      '│   line 8',
      '│   line 9',
      '│ - line 10',
      '│ + line ten',
      '│   line 11',
      '│   line 12',
      '│   line 13',
      '… 7 lines the same',
    ]);
    final added = drawn.lines[6];
    expect(
      [
        for (final span in added)
          if (span.style == Style.addedPart) span.text,
      ],
      ['ten'],
    );
  });

  test('what is not seen is drawn', () {
    expect(_compared('', '\ta\u200bb\u00a0c  \n'), [
      '│ + →   a<U+200B>b<U+00A0>c··',
    ]);
    expect(_compared('a b\n', 'a  b\n'), [
      '│ - a·b',
      '│ + a··b',
      '… only spaces differ',
    ]);
  });

  test('a line end that changed is said', () {
    expect(_compared('a\n', 'a\r\n'), [
      '│ - a',
      '│ + a',
      '… only the line end differs: LF to CRLF',
    ]);
    expect(
      _compared('x one\ny\n', 'x two\r\ny\n'),
      contains('… the line end differs too: LF to CRLF'),
    );
    expect(_compared('a\n', 'a\nb\r\nc\r\n'), [
      '│   a',
      '│ + b',
      '… the line end is CRLF',
      '│ + c',
    ]);
    expect(
      _compared('a\n', 'a'),
      contains('… only the line end differs: LF to none'),
    );
    expect(
      _compared('a\n', 'a\nb'),
      containsAllInOrder(['│ + b', '… no newline at the end']),
    );
  });

  test('what was not compared is said first', () {
    TextDiff limited(DiffLimit limit) => TextDiff(
      limit == DiffLimit.tooLarge ? [] : [const DiffLine(DiffKind.added, 'a')],
      limit: limit,
    );
    for (final limit in DiffLimit.values) {
      final lines = diffLines(limited(limit), columns: 80).lines;
      expect(lines.first.single.style, Style.warning, reason: limit.name);
      expect(lines.length, limit == DiffLimit.tooLarge ? 1 : 2);
    }
    expect(_compared('a\n', 'a\n'), ['No differences']);
  });

  test('a unified diff keeps every line that is not its own', () {
    final lines = _text(
      diffLines(
        readDiff(
          'diff --git a/x b/y\nold mode 100644\nnew mode 100755\n'
          'similarity index 90%\nrename from x\nrename to y\n'
          '--- a/x\n+++ b/y\n@@ -5,2 +5,2 @@ void f()\n a\n-b\n+c\n'
          'diff --git a/p.png b/p.png\nBinary files a/p.png and b/p.png differ\n',
        ),
        columns: 80,
      ),
    );
    expect(
      lines,
      containsAllInOrder([
        '│ x renamed to y',
        '│ @@ old mode 100644',
        '│ @@ new mode 100755',
        '… 4 lines not in this diff',
        '│ @@ void f()',
        '│   a',
        '│ - b',
        '│ + c',
        '│ @@ Binary files a/p.png and b/p.png differ',
      ]),
    );
  });

  test('a limit of rows is held, and says what it left out', () {
    final after = [for (var i = 0; i < 50; i++) 'line $i\n'].join();
    final diff = compareTexts('', after);
    for (final columns in [12, 24, 80]) {
      for (final rows in [6, 11, 30]) {
        final drawn = diffLines(diff, columns: columns, rows: rows, path: 'p');
        expect(drawn.whole, isFalse);
        expect(
          rowsOf(drawn.lines, columns),
          lessThanOrEqualTo(rows),
          reason: '$columns x $rows',
        );
        final shown = _text(drawn).where((line) => line.startsWith('│ + '));
        expect(
          _text(drawn).last,
          '… ${50 - shown.length} more lines, ${50 - shown.length} changed',
        );
      }
    }
    expect(diffLines(diff, columns: 80, rows: 50).whole, isTrue);
    expect(diffLines(diff, columns: 80).lines, hasLength(50));
  });

  test('a folded run left out counts as its lines', () {
    final same = [for (var i = 0; i < 9; i++) 'same $i\n'].join();
    final drawn = diffLines(
      compareTexts('a\n$same', 'b\n$same'),
      columns: 80,
      rows: 3,
    );
    expect(_text(drawn), ['│ - a', '│ + b', '… 9 more lines, 0 changed']);
  });

  test('one long line leaves room for the others', () {
    final drawn = diffLines(
      compareTexts('', '${'x' * 5000}\nlast\n'),
      columns: 20,
      rows: 20,
    );
    expect(drawn.whole, isFalse);
    final lines = _text(drawn);
    final shown = lines.first.length - 4;
    expect(shown, greaterThan(40));
    expect(lines.skip(1), [
      '… ${5000 - shown} more characters in this line',
      '│ + last',
    ]);
    expect(rowsOf([drawn.lines.first], 20), lessThanOrEqualTo(5));
  });
}
