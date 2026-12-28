import 'package:caney_player/src/subtitle_text.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('WebVTT: header, notes, styles, places and marks are passed over', () {
    final cues = parseCues('''
\ufeffWEBVTT - a title

NOTE
not a cue

STYLE
::cue { color: red }

intro
00:01.000 --> 00:02.000 position:10% line:0
<v Ana>Hello &amp; welcome</v>
<c.yellow>&lt;there&gt;</c>

01:00:00.500 --> 01:00:01.000
later
''');
    expect(cues, hasLength(2));
    expect(cues.first.from, const Duration(seconds: 1));
    expect(cues.first.lines, ['Hello & welcome', '<there>']);
    expect(cues.last.from, const Duration(hours: 1, milliseconds: 500));
  });

  test('cues that overlap are both shown, and an end is not part of a cue', () {
    final cues = parseCues(
      '00:00:01,000 --> 00:00:03,000\nA\n\n00:00:02,000 --> 00:00:04,000\nB',
    );
    expect(linesAt(cues, const Duration(seconds: 2)), ['A', 'B']);
    expect(linesAt(cues, const Duration(seconds: 3)), ['B']);
    expect(linesAt(cues, const Duration(seconds: 4)), isEmpty);
  });

  List<List<String>> linesOf(String file) => [
    for (final cue in parseCues(file)) cue.lines,
  ];

  test('a cue ends where the next begins, without a blank line between', () {
    expect(
      linesOf(
        '1\n00:00:01,000 --> 00:00:02,000\nA\n2\n00:00:03,000 --> 00:00:04,000\nB\n00:00:05,000 --> 00:00:06,000\nC\n',
      ),
      [
        ['A'],
        ['B'],
        ['C'],
      ],
    );
  });

  test('characters written by name or number are read, once', () {
    expect(
      linesOf(
        '00:01.000 --> 00:02.000\nit&#39;s &quot;so&quot; &#x263A; &apos;a&apos; &amp;lt; &#99999999; &nothing;\n',
      ),
      [
        ["it's \"so\" \u263a 'a' &lt; &#99999999; &nothing;"],
      ],
    );
  });

  test(r'\N of ASS begins a line', () {
    expect(linesOf('1\n00:00:01,000 --> 00:00:02,000\n{\\an8}A\\NB\n'), [
      ['A', 'B'],
    ]);
  });

  test('less and greater in the text stay, marks go', () {
    expect(
      linesOf(
        '00:01.000 --> 00:02.000\n1 < 2 and 3 > 2\n<v.loud Ana><00:00:01.500><c.yellow>ok</c></v>\n',
      ),
      [
        ['1 < 2 and 3 > 2', 'ok'],
      ],
    );
  });

  test('a time without milliseconds', () {
    expect(linesOf('1\n00:00:01 --> 00:00:02\nA\n'), [
      ['A'],
    ]);
  });

  test('cues that begin together keep the order of the file', () {
    final file = [
      for (var i = 0; i < 200; i++) '00:00:01,000 --> 00:00:09,000\nL$i\n',
    ].join('\n');
    expect(linesAt(parseCues(file), const Duration(seconds: 2)), [
      for (var i = 0; i < 200; i++) 'L$i',
    ]);
  });

  test('a file that is no subtitles has no cue', () {
    expect(parseCues('<html><body>not found</body></html>'), isEmpty);
  });
}
