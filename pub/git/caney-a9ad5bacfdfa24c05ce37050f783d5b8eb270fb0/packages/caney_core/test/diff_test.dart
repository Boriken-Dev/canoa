import 'dart:math' as math;

import 'package:caney_core/diff.dart';
import 'package:test/test.dart';

/// A line as `kind old new text`, with what else it says.
String said(DiffLine line) => [
  line.kind.name,
  line.oldNumber ?? '.',
  line.newNumber ?? '.',
  line.text,
  if (line.ending != DiffEnding.lf) line.ending.name,
  if (line.only != null) 'only ${line.only!.name}',
  if (line.uncounted) 'uncounted',
  if (line.kind == DiffKind.gap) '(${line.count})',
].join(' ');

List<String> all(TextDiff diff) => [for (final line in diff.lines) said(line)];

/// The old and the new text that [diff] says it is of.
(String, String) sides(TextDiff diff) {
  String side(DiffKind other) => [
    for (final line in diff.lines)
      if (line.kind == DiffKind.kept ||
          line.kind ==
              (other == DiffKind.added ? DiffKind.removed : DiffKind.added))
        '${line.text}${switch (line.ending) {
          DiffEnding.lf => '\n',
          DiffEnding.crlf => '\r\n',
          DiffEnding.none => '',
        }}',
  ].join();
  return (side(DiffKind.added), side(DiffKind.removed));
}

void main() {
  group('two texts', () {
    test('kept, removed and added lines with their numbers', () {
      final diff = compareTexts('a\nb\nc\n', 'a\nB\nc\nd\n');
      expect(all(diff), [
        'kept 1 1 a',
        'removed 2 . b',
        'added . 2 B',
        'kept 3 3 c',
        'added . 4 d',
      ]);
      expect((diff.added, diff.removed, diff.limit), (2, 1, null));
    });

    test(
      'a removed and an added line that took its place point at each other',
      () {
        final diff = compareTexts('a\none two\nc\n', 'a\none 2\nc\n');
        expect(diff.lines[1].pair, 2);
        expect(diff.lines[2].pair, 1);
        expect(diff.lines[0].pair, isNull);
      },
    );

    test('nothing, a new text and a text taken away', () {
      expect(compareTexts('', '').lines, isEmpty);
      expect(all(compareTexts('', 'a\nb')), [
        'added . 1 a',
        'added . 2 b none',
      ]);
      expect(all(compareTexts('a\n', '')), ['removed 1 . a']);
      expect(compareTexts('same\n', 'same\n').added, 0);
    });

    test('the same is every line kept and all of it compared', () {
      expect(compareTexts('a\n', 'a\n').same, isTrue);
      expect(compareTexts('a\n', 'a\r\n').same, isFalse);
      expect(const TextDiff([], limit: DiffLimit.tooLarge).same, isFalse);
    });

    test('unchanged lines away from a change are folded', () {
      final before = [for (var i = 0; i < 12; i++) 'line $i\n'];
      final lines = compareTexts(
        before.join(),
        ([...before]..[5] = 'new\n').join(),
      ).lines;
      List<(int, int)> rows(int? around, [Set<int> opened = const {}]) => [
        for (final row in foldDiff(lines, around: around, opened: opened))
          (row.at, row.hidden),
      ];
      expect(rows(1), [(0, 4), (4, 0), (5, 0), (6, 0), (7, 0), (8, 5)]);
      // A run of one is shown.
      expect(rows(4).first, (0, 0));
      expect(rows(1, {8}), hasLength(10));
      expect(rows(null), hasLength(13));
    });

    test(
      'two snippets that end with no line end are compared as if both had one',
      () {
        expect(all(compareTexts('a', 'a\nb')), ['kept 1 1 a', 'added . 2 b']);
      },
    );

    test('a line that differs only in its ending says so', () {
      expect(all(compareTexts('a\r\nb\r\n', 'a\nb\r\n')), [
        'removed 1 . a crlf only ending',
        'added . 1 a only ending',
        'kept 2 2 b crlf',
      ]);
      expect(all(compareTexts('a\n', 'a')), [
        'removed 1 . a only ending',
        'added . 1 a none only ending',
      ]);
    });

    test('a line that differs only in its spaces says so', () {
      expect(all(compareTexts('  a = 1;\nb\n', '\ta  = 1;\nb\n')), [
        'removed 1 .   a = 1; only spaces',
        'added . 1 \ta  = 1; only spaces',
        'kept 2 2 b',
      ]);
    });

    test(
      'lines that moved by their spaces are paired across other changes',
      () {
        final diff = compareTexts(
          'x\n  one\n  two\n',
          'new\n    one\n    two\n',
        );
        expect(
          [
            for (final line in diff.lines)
              '${line.text.trim()} ${line.only?.name}',
          ],
          [
            'x null',
            'one spaces',
            'two spaces',
            'new null',
            'one spaces',
            'two spaces',
          ],
        );
      },
    );

    test(
      'an added block is told from the line after it, not the one before',
      () {
        expect(all(compareTexts('f() {\n}\n', 'f() {\n}\n\ng() {\n}\n')), [
          'kept 1 1 f() {',
          'kept 2 2 }',
          'added . 3 ',
          'added . 4 g() {',
          'added . 5 }',
        ]);
      },
    );

    test('a replaced line stays beside what took its place', () {
      expect(all(compareTexts('x = 1;\nx = 1;\n', 'x = 2;\nx = 1;\n')), [
        'removed 1 . x = 1;',
        'added . 1 x = 2;',
        'kept 2 2 x = 1;',
      ]);
      expect(all(compareTexts('a\n\n\nb\n', 'a\nz\n\nb\n')), [
        'kept 1 1 a',
        'removed 2 . ',
        'added . 2 z',
        'kept 3 3 ',
        'kept 4 4 b',
      ]);
    });

    test('an unfinished last line ends as the rest of its own text does', () {
      expect(all(compareTexts('a\r\nb', 'a\r\nb\r\nc')), [
        'kept 1 1 a crlf',
        'kept 2 2 b crlf',
        'added . 3 c crlf',
      ]);
    });

    test('only spaces are not said where the line ending differs too', () {
      expect(all(compareTexts('  a\r\n', '\ta\n')), [
        'removed 1 .   a crlf',
        'added . 1 \ta',
      ]);
    });

    test('the same text twice is no difference, whatever its size', () {
      final diff = compareTexts(
        'a\n' * 11,
        'a\n' * 11,
        limits: const DiffLimits(lines: 10),
      );
      expect((diff.limit, diff.lines.length), (null, 0));
    });

    test('whatever the two texts, the lines give both back', () {
      final random = math.Random(7);
      for (var run = 0; run < 400; run++) {
        String text() {
          final lines = [
            for (var i = random.nextInt(30); i > 0; i--)
              'x${random.nextInt(1 + run % 9)}',
          ].join('\n');
          return random.nextBool() ? '$lines\n' : lines;
        }

        final before = text(), after = text();
        final diff = compareTexts(before, after);
        var (old, now) = sides(diff);
        // Where neither ends with a line end, both are read as if they did.
        if (!before.endsWith('\n') &&
            !after.endsWith('\n') &&
            before.isNotEmpty &&
            after.isNotEmpty) {
          old = old.substring(0, old.length - 1);
          now = now.substring(0, now.length - 1);
        }
        expect((old, now), (before, after), reason: '$run');
      }
    });

    test('the fewest lines are changed', () {
      // The longest common run of lines, by the table that compareTexts does not build.
      int common(List<String> a, List<String> b) {
        final table = [
          for (var i = 0; i <= a.length; i++) List.filled(b.length + 1, 0),
        ];
        for (var i = a.length - 1; i >= 0; i--) {
          for (var j = b.length - 1; j >= 0; j--) {
            table[i][j] = a[i] == b[j]
                ? table[i + 1][j + 1] + 1
                : math.max(table[i + 1][j], table[i][j + 1]);
          }
        }
        return table[0][0];
      }

      final random = math.Random(3);
      for (var run = 0; run < 300; run++) {
        List<String> lines() => [
          for (var i = random.nextInt(25); i > 0; i--) '${random.nextInt(6)}',
        ];
        final a = lines(), b = lines();
        final diff = compareTexts(
          a.map((line) => '$line\n').join(),
          b.map((line) => '$line\n').join(),
        );
        expect(diff.removed, a.length - common(a, b), reason: '$a $b');
        expect(diff.added, b.length - common(a, b), reason: '$a $b');
      }
    });
  });

  group('the bounds', () {
    test('a text past them is not compared', () {
      const limits = DiffLimits(chars: 100, lines: 10);
      for (final (before, after) in [
        ('x' * 101, ''),
        ('', 'x' * 101),
        ('a\n' * 11, ''),
      ]) {
        final diff = compareTexts(before, after, limits: limits);
        expect(diff.limit, DiffLimit.tooLarge);
        expect(diff.lines, isEmpty);
      }
      expect(compareTexts('a\n' * 10, 'b', limits: limits).limit, isNull);
    });

    test('comparing is bound by default further than reading is', () {
      final long = 'a\n' * 5001;
      expect(compareTexts(long, 'b').limit, DiffLimit.tooLarge);
      expect(
        compareTexts('a' * (256 * 1024 + 1), 'b').limit,
        DiffLimit.tooLarge,
      );
      expect(readDiff(long).limit, isNull);
      expect(readDiff('a\n' * 20001).limit, DiffLimit.cut);
    });

    test(
      'past the work they allow, the rest is all removed and then all added',
      () {
        final before = [for (var i = 0; i < 400; i++) '${i % 20}\n'].join();
        final after = [
          for (var i = 0; i < 400; i++) '${(i * 7) % 20}\n',
        ].join();
        final diff = compareTexts(
          before,
          after,
          limits: const DiffLimits(work: 100),
        );
        expect(diff.limit, DiffLimit.rough);
        expect(sides(diff), (before, after));
        // What the two begin and end with is still kept.
        expect(diff.lines.first.kind, DiffKind.kept);
        expect(compareTexts(before, after).limit, isNull);
      },
    );

    test('long texts with nothing in common are quick, and compared whole', () {
      final before = [for (var i = 0; i < 40000; i++) 'old $i\n'].join();
      final after = [for (var i = 0; i < 40000; i++) 'new $i\n'].join();
      final clock = Stopwatch()..start();
      final diff = compareTexts(
        before,
        after,
        limits: const DiffLimits(chars: 1 << 20, lines: 50000),
      );
      expect(diff.limit, isNull);
      expect((diff.removed, diff.added), (40000, 40000));
      expect(clock.elapsed, lessThan(const Duration(seconds: 5)));
    });
  });

  group('a unified diff', () {
    test('of git, with its names, gaps and a missing line end', () {
      final diff = readDiff('''
diff --git a/lib/a.dart b/lib/a.dart
index 111..222 100644
--- a/lib/a.dart
+++ b/lib/a.dart
@@ -3,3 +3,3 @@ void main() {
 a
-b
+c
 d
@@ -10 +10,2 @@
-e
\\ No newline at end of file
+e
+f
\\ No newline at end of file
''');
      expect(all(diff), [
        'file . . lib/a.dart',
        'gap . . void main() { (2)',
        'kept 3 3 a',
        'removed 4 . b',
        'added . 4 c',
        'kept 5 5 d',
        'gap . .  (4)',
        'removed 10 . e none only ending',
        'added . 10 e only ending',
        'added . 11 f none',
      ]);
      final file = diff.lines.first;
      expect((file.oldName, file.newName), ('lib/a.dart', 'lib/a.dart'));
      expect((diff.added, diff.removed), (3, 2));
    });

    test(
      'of several files: new, taken away, renamed, binary and with a new mode',
      () {
        final diff = readDiff('''
diff --git a/new.txt b/new.txt
new file mode 100644
--- /dev/null
+++ b/new.txt
@@ -0,0 +1 @@
+hello
diff --git a/gone.txt b/gone.txt
deleted file mode 100644
--- a/gone.txt
+++ /dev/null
@@ -1 +0,0 @@
-bye
diff --git a/one.txt b/two.txt
similarity index 100%
rename from one.txt
rename to two.txt
diff --git a/p.png b/p.png
index 1..2 100644
Binary files a/p.png and b/p.png differ
diff --git a/run.sh b/run.sh
old mode 100644
new mode 100755
''');
        expect(
          [
            for (final line in diff.lines)
              line.kind == DiffKind.file
                  ? 'file ${line.oldName} -> ${line.newName}'
                  : said(line),
          ],
          [
            'file null -> new.txt',
            'added . 1 hello',
            'file gone.txt -> null',
            'removed 1 . bye',
            'file one.txt -> two.txt',
            'file p.png -> p.png',
            'other . . Binary files a/p.png and b/p.png differ',
            'file run.sh -> run.sh',
            'other . . old mode 100644',
            'other . . new mode 100755',
          ],
        );
      },
    );

    test('of diff -u, with times after the names and no git header', () {
      final diff = readDiff(
        '--- old/x.txt\t2026-01-01 10:00\n'
        '+++ new/x.txt\t2026-01-02 10:00\n'
        '@@ -1,2 +1,2 @@\n'
        '--- a note\n'
        '+++ another\n'
        ' end\n',
      );
      expect(all(diff), [
        'file . . new/x.txt',
        'removed 1 . -- a note',
        'added . 1 ++ another',
        'kept 2 2 end',
      ]);
      expect(diff.lines.first.oldName, 'old/x.txt');
    });

    test('names git quoted are read back', () {
      final diff = readDiff(
        'diff --git "a/caf\\303\\251 \\"1\\".txt" "b/caf\\303\\251 \\"1\\".txt"\n'
        '--- "a/caf\\303\\251 \\"1\\".txt"\n'
        '+++ "b/caf\\303\\251 \\"1\\".txt"\n'
        '@@ -1 +1 @@\n'
        '-a\n'
        '+b\n',
      );
      expect(diff.lines.first.text, 'café "1".txt');
    });

    test('every line under a file leads to it', () {
      final diff = readDiff(
        'a letter\n'
        'diff --git a/x b/x\n'
        'old mode 100644\n'
        '--- a/x\n'
        '+++ b/x\n'
        '@@ -2,2 +2,2 @@\n'
        ' a\n'
        '-b\n'
        '+B\n'
        r'\ No newline at end of file'
        '\n'
        '--- y\n'
        '+++ y\n'
        '@@ -1 +1 @@\n'
        '-c\n'
        '+d\n',
      );
      String? of(DiffLine line) => line.file?.text;
      expect(diff.lines.map(of), [
        null,
        null,
        'x',
        'x',
        'x',
        'x',
        'x',
        null,
        'y',
        'y',
      ]);
      expect(diff.lines[5].file, same(diff.lines[1]));
      expect(compareTexts('a\n', 'b\n').lines.map(of), [null, null]);
    });

    test('a part is read by the counts of its header', () {
      final diff = readDiff(
        '--- a/x.sql\n'
        '+++ b/x.sql\n'
        '@@ -1,2 +1,2 @@\n'
        ' select 1;\n'
        '--- old\n'
        '+++ new\n'
        '@@ -9 +9 @@\n'
        '-a\n'
        '+b\n',
      );
      expect(all(diff), [
        'file . . x.sql',
        'kept 1 1 select 1;',
        'removed 2 . -- old',
        'added . 2 ++ new',
        'gap . .  (6)',
        'removed 9 . a',
        'added . 9 b',
      ]);
    });

    test('renamed and copied only where git says so', () {
      DiffMove? move(String text) => readDiff(text).lines.first.move;
      expect(
        move('diff --git a/x b/y\nrename from x\nrename to y\n'),
        DiffMove.renamed,
      );
      final copied = readDiff('diff --git a/x b/y\ncopy from x\ncopy to y\n');
      expect(copied.lines.single.move, DiffMove.copied);
      expect(
        (copied.lines.single.oldName, copied.lines.single.newName),
        ('x', 'y'),
      );
      expect(move('--- a.txt.orig\n+++ a.txt\n@@ -1 +1 @@\n-a\n+b\n'), isNull);
    });

    test('names lose whichever prefixes git gave them', () {
      (String?, String?) names(String text) {
        final file = readDiff(text).lines.first;
        return (file.oldName, file.newName);
      }

      expect(names('diff --git i/x.c w/x.c\n--- i/x.c\n+++ w/x.c\n'), (
        'x.c',
        'x.c',
      ));
      expect(names('diff --git c/x.c i/x.c\n--- /dev/null\n+++ i/x.c\n'), (
        null,
        'x.c',
      ));
      // One folder on both sides is a folder, not a prefix.
      expect(names('diff --git w/x w/x\n--- w/x\n+++ w/x\n'), ('w/x', 'w/x'));
    });

    test('of CRLF files, and with counts that are wrong', () {
      final diff = readDiff(
        '@@ -1,1 +1,1 @@\n'
        '-a\r\n'
        '+a\n'
        '+more than the header said\n',
      );
      expect(all(diff), [
        'removed 1 . a crlf only ending',
        'added . 1 a only ending',
        'other . . +more than the header said uncounted',
      ]);
    });

    test(
      'of format-patch: its letter stays as it stands, its end is no line',
      () {
        final diff = readDiff('''
Subject: [PATCH] one

 text of the letter
---
 x | 2 +-

diff --git a/x b/x
--- a/x
+++ b/x
@@ -1 +1 @@
-a
+b
--\x20
2.43.0
''');
        expect(
          [
            for (final line in diff.lines)
              if (line.kind == DiffKind.removed || line.kind == DiffKind.added)
                said(line),
          ],
          ['removed 1 . a', 'added . 1 b'],
        );
        expect(
          [
            for (final line in diff.lines)
              if (line.kind == DiffKind.other) line.text,
          ],
          containsAll([
            'Subject: [PATCH] one',
            ' text of the letter',
            '-- ',
            '2.43.0',
          ]),
        );
      },
    );

    test('nothing of a text that is no diff is lost', () {
      expect(all(readDiff('just\nwords\n')), [
        'other . . just',
        'other . . words',
      ]);
      expect(readDiff('').lines, isEmpty);
    });

    test('past the bound only its start is read, and it says so', () {
      final text = '@@ -1,100 +1,100 @@\n${' a\n' * 100}';
      final diff = readDiff(text, limits: const DiffLimits(chars: 60));
      expect(diff.limit, DiffLimit.cut);
      expect(diff.lines, isNotEmpty);
      expect(diff.lines.length, lessThan(30));
      expect(
        readDiff(text, limits: const DiffLimits(lines: 10)).lines.length,
        lessThanOrEqualTo(10),
      );
    });

    test('text thrown at it gives lines and no error', () {
      final random = math.Random(11);
      const pieces = [
        'diff --git ',
        '--- ',
        '+++ ',
        '@@ ',
        '-1,2 ',
        '+3 ',
        '@@',
        '\\ ',
        '+',
        '-',
        ' ',
        '"',
        'a/',
        'b/',
        '\n',
        '\r\n',
        '\t',
        'rename to ',
        'é',
        '999999999999999999999',
      ];
      for (var run = 0; run < 2000; run++) {
        final text = [
          for (var i = random.nextInt(60); i > 0; i--)
            pieces[random.nextInt(pieces.length)],
        ].join();
        readDiff(text);
      }
    });
  });

  group('the changed words of two lines', () {
    List<String> parts(String line, List<(int, int)> at) => [
      for (final (start, end) in at) line.substring(start, end),
    ];

    test('are those that are not in the other', () {
      const before = 'final total = count + 1;';
      const after = 'final total = items + 1;';
      final changed = changedParts(before, after);
      expect(parts(before, changed.before), ['count']);
      expect(parts(after, changed.after), ['items']);
    });

    test('words next to each other are one part', () {
      final changed = changedParts('a b.c d', 'a x-y d');
      expect(parts('a x-y d', changed.after), ['x-y']);
    });

    test('none where the lines have little in common, or are very long', () {
      expect(changedParts('alpha beta gamma', 'one two three').after, isEmpty);
      final long = 'word ' * 1000;
      expect(changedParts(long, '${long}x').after, isEmpty);
    });

    test('a character of two units is not split', () {
      final changed = changedParts('a 😀 b c d', 'a 😁 b c d');
      expect(parts('a 😁 b c d', changed.after), ['😁']);
    });
  });
}
