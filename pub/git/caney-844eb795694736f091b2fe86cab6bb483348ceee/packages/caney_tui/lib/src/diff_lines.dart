import 'dart:math';

import 'package:caney_core/diff.dart';
import 'package:characters/characters.dart';

import 'renderer.dart';

/// What [diffLines] says of a difference. An app in another language extends it.
class DiffWords {
  const DiffWords();

  String get none => 'No differences';

  /// Unchanged lines that are folded.
  String folded(int count) => '$count lines the same';

  /// Lines a unified diff leaves out.
  String skipped(int count) =>
      count == 1 ? '1 line not in this diff' : '$count lines not in this diff';

  /// The lines that found no room, [changed] of them added or removed.
  String more(int count, int changed) =>
      '$count more ${count == 1 ? 'line' : 'lines'}, $changed changed';

  /// What of one line found no room.
  String moreCharacters(int count) => count == 1
      ? '1 more character in this line'
      : '$count more characters in this line';

  String get tooLarge => 'Too large to compare here';
  String get rough =>
      'Too different to compare line by line: some old lines are shown removed and then the new ones added';
  String get cut => 'This diff is too long: only its start is shown';
  String get onlySpaces => 'only spaces differ';
  String onlyLineEnd(String from, String to) =>
      'only the line end differs: $from to $to';
  String lineEndChanged(String from, String to) =>
      'the line end differs too: $from to $to';

  /// Of an added line that ends in another way than the one before it.
  String lineEndIs(String ending) => 'the line end is $ending';
  String get noLineEnd => 'none';
  String get noNewline => 'no newline at the end';
  String get uncounted => "the part's header counts wrong: read no further";
  String get newFile => 'new file';
  String get deletedFile => 'deleted';
  String renamed(String from, String to) => '$from renamed to $to';
  String copied(String from, String to) => '$from copied to $to';
  String names(String from, String to) => '$from → $to';
}

/// [diff] as lines to draw, and whether all of it is in them.
///
/// What is the text's own stands behind `│ ` and a sign: `+ ` added, `- ` removed, two spaces unchanged, `@@ ` what a
/// unified diff says itself. What stands behind no bar is said by [words]. [path] is a heading, behind the bar.
///
/// [around] unchanged lines are left at each side of a change, null for all. With [rows] the lines take about that
/// many rows at [columns], and the last says how much more there is; without, nothing is left out.
({List<Line> lines, bool whole}) diffLines(
  TextDiff diff, {
  required int columns,
  int? rows,
  int? around = 3,
  String? path,
  DiffWords words = const DiffWords(),
}) {
  final head = <Line>[
    if (path != null && path.isNotEmpty) _file(path),
    if (diff.same)
      [Span(words.none)]
    else if (diff.limit case final limit?)
      [
        Span(switch (limit) {
          DiffLimit.tooLarge => words.tooLarge,
          DiffLimit.rough => words.rough,
          DiffLimit.cut => words.cut,
        }, Style.warning),
      ],
  ];
  if (diff.same) return (lines: head, whole: true);

  final drawn = _Drawn(
    diff.lines,
    words,
    columns,
    rows == null ? null : max(1, rows ~/ 4),
  );
  final all = foldDiff(diff.lines, around: around);
  final room = rows == null ? null : rows - rowsOf(head, columns);
  final shown = <({List<Line> lines, int rows})>[];
  var used = 0;
  for (final row in all) {
    final lines = drawn.row(row);
    final takes = room == null ? 0 : rowsOf(lines, columns);
    if (room != null && used + takes > room) break;
    shown.add((lines: lines, rows: takes));
    used += takes;
  }
  if (shown.length == all.length) {
    return (
      lines: [...head, for (final one in shown) ...one.lines],
      whole: !drawn.clipped,
    );
  }
  var count = 0, changed = 0;
  void leave(DiffRow row) {
    count += max(1, row.hidden);
    final kind = diff.lines[row.at].kind;
    if (kind == DiffKind.added || kind == DiffKind.removed) changed++;
  }

  all.skip(shown.length).forEach(leave);
  Line more() => _note(words.more(count, changed));
  while (shown.isNotEmpty && used + rowsOf([more()], columns) > room!) {
    used -= shown.removeLast().rows;
    leave(all[shown.length]);
  }
  return (
    lines: [...head, for (final one in shown) ...one.lines, more()],
    whole: false,
  );
}

Line _file(String name) => [
  const Span('│ ', Style.bold),
  Span(_visible(name), Style.bold),
];

Line _note(String text) => [Span('… $text', Style.dim)];

/// A space that is not the usual one looks like it.
final _otherSpace = RegExp('[\u00a0\u1680\u2000-\u200a\u202f\u205f\u3000]');

/// [text] with a tab as an arrow and room, with [dots] a space as a dot, and all else that is not seen spelled.
String _visible(String text, {bool dots = false}) => text
    .split('\t')
    .map(
      (
        part,
      ) => disclose(dots ? part.replaceAll(' ', '·') : part).replaceAllMapped(
        _otherSpace,
        (found) =>
            '<U+${found[0]!.codeUnitAt(0).toRadixString(16).toUpperCase().padLeft(4, '0')}>',
      ),
    )
    .join('→   ');

final class _Drawn {
  _Drawn(this.all, this.words, this.columns, this.most);

  final List<DiffLine> all;
  final DiffWords words;
  final int columns;

  /// The most rows of one line, null for no end.
  final int? most;

  /// Whether a line was longer than [most].
  var clipped = false;

  List<Line> row(DiffRow row) {
    if (row.hidden > 0) return [_note(words.folded(row.hidden))];
    final line = all[row.at];
    return switch (line.kind) {
      DiffKind.kept => _text(row.at, '│   ', Style.normal, Style.normal),
      DiffKind.added => _text(row.at, '│ + ', Style.added, Style.addedPart),
      DiffKind.removed => _text(
        row.at,
        '│ - ',
        Style.removed,
        Style.removedPart,
      ),
      DiffKind.other => _text(row.at, '│ @@ ', Style.dim, Style.dim),
      DiffKind.gap => [
        if (line.count case final count? when count > 0)
          _note(words.skipped(count)),
        if (line.text.isNotEmpty || (line.count ?? 0) == 0)
          ..._text(row.at, '│ @@ ', Style.dim, Style.dim),
      ],
      DiffKind.file => [
        _file(switch ((line.oldName, line.newName)) {
          (final from?, final to?) when from != to => switch (line.move) {
            DiffMove.renamed => words.renamed(from, to),
            DiffMove.copied => words.copied(from, to),
            null => words.names(from, to),
          },
          _ => line.text,
        }),
        if (line.oldName == null && line.newName != null) _note(words.newFile),
        if (line.newName == null && line.oldName != null)
          _note(words.deletedFile),
      ],
    };
  }

  List<Line> _text(int at, String mark, Style face, Style part) {
    final line = all[at];
    final text = line.text;
    final parts = _changed(at);
    // Spaces are drawn where they end a line, and all of them where they are what differs.
    var ends = text.length;
    while (ends > 0 && (text[ends - 1] == ' ' || text[ends - 1] == '\t')) {
      ends--;
    }
    if (line.only == DiffOnly.spaces) ends = 0;

    Line draw(int length) {
      final cuts = <int>{
        0,
        length,
        min(ends, length),
        for (final (from, to) in parts) ...[min(from, length), min(to, length)],
      }.toList()..sort();
      return [
        Span(mark, face == Style.normal ? Style.dim : face),
        for (var i = 0; i + 1 < cuts.length; i++)
          Span(
            _visible(
              text.substring(cuts[i], cuts[i + 1]),
              dots: cuts[i] >= ends,
            ),
            parts.any((one) => one.$1 <= cuts[i] && cuts[i] < one.$2)
                ? part
                : face,
          ),
      ];
    }

    var length = text.length;
    if (most case final most?) {
      var count = most * columns;
      if (text.length > count || rowsOf([draw(length)], columns) > most) {
        do {
          length = text.characters.take(count).string.length;
          count -= max(1, count ~/ 8);
        } while (count > 0 && rowsOf([draw(length)], columns) > most);
      }
    }
    if (length < text.length) clipped = true;
    return [
      draw(length),
      if (length < text.length)
        _note(words.moreCharacters(text.length - length)),
      for (final note in _notes(at)) _note(note),
    ];
  }

  List<(int, int)> _changed(int at) {
    final line = all[at];
    final other = line.pair;
    if (other == null || line.only == DiffOnly.ending) return const [];
    return line.kind == DiffKind.removed
        ? changedParts(line.text, all[other].text).before
        : changedParts(all[other].text, line.text).after;
  }

  Iterable<String> _notes(int at) sync* {
    final line = all[at];
    String end(DiffEnding ending) => switch (ending) {
      DiffEnding.lf => 'LF',
      DiffEnding.crlf => 'CRLF',
      DiffEnding.none => words.noLineEnd,
    };
    // What two lines differ in is said once, at the one that is there now.
    final before = line.pair == null ? null : all[line.pair!].ending;
    if (line.kind == DiffKind.added) {
      if (line.only == DiffOnly.spaces) yield words.onlySpaces;
      if (before != null && before != line.ending) {
        yield line.only == DiffOnly.ending
            ? words.onlyLineEnd(end(before), end(line.ending))
            : words.lineEndChanged(end(before), end(line.ending));
        return;
      }
      if (before == null &&
          line.ending != DiffEnding.none &&
          line.ending != _endingAbove(at)) {
        yield words.lineEndIs(end(line.ending));
      }
    }
    if (line.ending == DiffEnding.none) yield words.noNewline;
    if (line.uncounted) yield words.uncounted;
  }

  /// How the line above [at] in the new text ends, a line feed where there is none.
  DiffEnding _endingAbove(int at) {
    for (var i = at - 1; i >= 0; i--) {
      switch (all[i].kind) {
        case DiffKind.kept || DiffKind.added:
          return all[i].ending;
        case DiffKind.file:
          return DiffEnding.lf;
        case DiffKind.removed || DiffKind.gap || DiffKind.other:
      }
    }
    return DiffEnding.lf;
  }
}
