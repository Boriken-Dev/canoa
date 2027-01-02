import 'dart:async';
import 'dart:collection';

import 'package:characters/characters.dart';

/// Columns and rows of the screen. Both are at least 1 when a program measures a terminal.
typedef TerminalSize = ({int columns, int rows});

final _unsafe = RegExp(
  r'(?:\x1b\[|\x9b)[0-?]*[ -/]*[@-~]|'
  r'(?:\x1b[\]PX^_]|[\x90\x98\x9d-\x9f])[^\x07\x1b\x9c]*(?:\x07|\x1b\\|\x9c)|'
  r'\x1b[ -/]*[0-~]|'
  r'[\x00-\x08\x0b-\x1f\x7f-\x9f\u061c\u200e\u200f\u202a-\u202e\u2066-\u206f]',
);

/// [text] with terminal sequences, controls and direction marks taken out. A tab and a line feed stay:
/// they are layout, not a sequence.
String clean(String text) => text.replaceAll(_unsafe, '');

final _hidden = RegExp(
  r'[\p{Cc}\p{Cf}\p{Co}\p{Default_Ignorable_Code_Point}\u2028\u2029]',
  unicode: true,
);

/// [text] with every character that draws nothing, or nothing known, spelled `<U+XXXX>`.
///
/// This is stricter than `showHidden`: a tab, a line end, a private-use character, and a joiner or a
/// variation selector that belongs to an emoji are spelled too. A name uses `oneLine` instead.
String disclose(String text) => text.replaceAllMapped(_hidden, (match) {
  final code = match[0]!.runes.first;
  return '<U+${code.toRadixString(16).toUpperCase().padLeft(4, '0')}>';
});

final _marks = RegExp(r'^[\p{Mn}\p{Me}\p{Cf}]+$', unicode: true);
// Joined: the VM knows Emoji_Presentation, and a lint's property list does not.
final _emoji = RegExp(
  [r'\p{', 'Emoji_Presentation', '}'].join(),
  unicode: true,
);

/// Columns of one extended grapheme. An ambiguous width is narrow.
int cells(String cluster) {
  final c = cluster.runes.first;
  if (c < 128 && cluster.length == 1) return 1;
  if (cluster.contains('\ufe0f') || cluster.contains('\u20e3')) return 2;
  if (_marks.hasMatch(cluster)) return 0;
  if (_emoji.hasMatch(cluster) && !cluster.contains('\ufe0e')) return 2;
  return c >= 0x1100 &&
          (c <= 0x115f ||
              c == 0x2329 ||
              c == 0x232a ||
              c >= 0x2e80 && c <= 0xa4cf && c != 0x303f ||
              c >= 0xac00 && c <= 0xd7a3 ||
              c >= 0xf900 && c <= 0xfaff ||
              c >= 0xfe10 && c <= 0xfe19 ||
              c >= 0xfe30 && c <= 0xfe6f ||
              c >= 0xff01 && c <= 0xff60 ||
              c >= 0xffe0 && c <= 0xffe6 ||
              c >= 0x16fe0 && c <= 0x18dff ||
              c >= 0x1aff0 && c <= 0x1b2ff ||
              c >= 0x20000 && c <= 0x3fffd)
      ? 2
      : 1;
}

/// [text] on one row of [columns], after [clean]. A tab or a line feed is a space.
String oneRow(String text, int columns) {
  var width = 0;
  final row = StringBuffer();
  for (final c in clean(text).replaceAll(RegExp(r'[\t\n]'), ' ').characters) {
    width += cells(c);
    if (width > columns) return row.toString();
    row.write(c);
  }
  return row.toString();
}

enum Style {
  normal('0'),
  bold('1'),
  dim('2'),
  italic('3'),
  code('36'),
  warning('33'),
  cursor('7'),

  /// A line that is added, and what of it changed.
  added('32'),
  addedPart('7;32'),

  /// A line that is removed, and what of it changed.
  removed('31'),
  removedPart('7;31');

  const Style(this.sgr);

  /// What it is in the terminal's own writing.
  final String sgr;
}

final class Span {
  const Span(this.text, [this.style = Style.normal]);
  final String text;
  final Style style;
}

typedef Line = List<Span>;

/// How many rows [lines] take on a screen of [columns], wrapped as [Renderer.draw] wraps live lines.
///
/// A finished line may take fewer: the terminal wraps it, and fills each row.
int rowsOf(Iterable<Line> lines, int columns) {
  var rows = 0;
  for (final line in lines) {
    rows += _rows(line, columns, color: false).length;
  }
  return rows;
}

typedef _Row = ({String text, int width});

const _csi = '\x1b[';

final _mark = RegExp(r'^( *)(?:│ (?:[+-] |@@ |  )|[•│>+-] |\d+[.)] )');

RegExpMatch? _markOf(Line line) =>
    _mark.firstMatch(line.firstOrNull?.text ?? '');

/// Wider than any line, so that [_rows] breaks only at a line feed.
const _unbroken = 1 << 30;

Iterable<_Row> _rows(Line line, int columns, {required bool color}) sync* {
  final row = StringBuffer();
  var column = 0;
  var current = Style.normal;
  void style(Style next) {
    if (!color) next = Style.normal;
    if (next == current) return;
    if (current != Style.normal) row.write('${_csi}0m');
    if (next != Style.normal) row.write('$_csi${next.sgr}m');
    current = next;
  }

  _Row take() {
    style(Style.normal);
    final result = (text: row.toString(), width: column);
    row.clear();
    column = 0;
    return result;
  }

  final prefix = _markOf(line);
  final indent = (prefix?.end ?? 0) + 2 <= columns ? prefix?.end ?? 0 : 0;
  final bar = prefix != null && prefix[0]!.startsWith('│', prefix[1]!.length);
  // What a wrapped line goes on behind: a bar is drawn on every row, so that none looks like a line of its own.
  void hang() {
    if (indent == 0) return;
    style(bar ? line.first.style : Style.normal);
    row.write(bar ? '${prefix[1]}│'.padRight(indent) : ' ' * indent);
    column = indent;
  }

  final word = <(String, Style)>[];
  var width = 0, spaces = 0;
  Iterable<_Row> flush() sync* {
    if (word.isEmpty) return;
    // A word too long for a row begins beside the mark of its line, not under it.
    if (column > 0 &&
        column + spaces > indent &&
        column + spaces + width > columns) {
      yield take();
      hang();
      spaces = 0;
    }
    if (spaces > 0) {
      style(Style.normal);
      row.write(' ' * spaces);
      column += spaces;
      spaces = 0;
    }
    for (final (glyph, face) in word) {
      final n = cells(glyph);
      if (n > columns) continue;
      if (column + n > columns) {
        yield take();
        hang();
      }
      style(face);
      row.write(glyph);
      column += n;
    }
    word.clear();
    width = 0;
  }

  for (final span in line) {
    for (final glyph in clean(span.text).characters) {
      if (glyph == '\n' || glyph == ' ' || glyph == '\t') {
        yield* flush();
        if (glyph == '\n') {
          row.write(' ' * spaces);
          column += spaces;
          yield take();
          spaces = 0;
        } else {
          spaces += glyph == '\t' ? 4 - (column + spaces) % 4 : 1;
          if (column + spaces > columns) {
            row.write(' ' * (columns - column));
            column = columns;
            yield take();
            hang();
            spaces = 0;
          }
        }
      } else {
        word.add((glyph, span.style));
        width += cells(glyph);
      }
    }
  }
  yield* flush();
  row.write(' ' * spaces);
  column += spaces;
  yield take();
}

/// Draws finished lines once and the live lines every frame, as terminal sequences.
///
/// [Renderer.plain] writes no sequence at all: for a screen reader, `TERM=dumb`, or an output that
/// is not a terminal. Give each finished line once. Give the whole live area every time.
final class Renderer {
  Renderer(
    void Function(String text) write,
    TerminalSize size, {
    bool color = true,
  }) : this._(write, size, color: color, plain: false, settle: Duration.zero);

  /// Plain lines. A live line is written after [settle] with no change, and only when that text was
  /// not among the live lines written last. [settle] is 300 ms.
  Renderer.plain(
    void Function(String text) write, {
    TerminalSize size = (columns: 80, rows: 24),
    Duration settle = const Duration(milliseconds: 300),
  }) : this._(write, size, color: false, plain: true, settle: settle);

  Renderer._(
    this.write,
    this.size, {
    required this.color,
    required this.plain,
    required Duration settle,
  }) : _settle = settle;

  final void Function(String text) write;
  final bool color;
  final bool plain;
  final Duration _settle;
  TerminalSize size;

  TerminalSize? _last;
  List<_Row> _live = [];
  Timer? _hold;
  List<String> _pending = const [];
  List<String> _written = const [];

  /// Bracketed paste and the reports of focus on, cursor hidden. Nothing, when [plain].
  void start() {
    if (plain) return;
    write('$_csi?2004h$_csi?1004h$_csi?25l\r');
  }

  /// The modes put back, and a pending plain line dropped. Nothing, when [plain].
  void restore() {
    _hold?.cancel();
    _hold = null;
    if (plain) return;
    write('$_csi?7h${_csi}0m$_csi?1004l$_csi?2004l$_csi?25h$_csi?2026l');
  }

  int _reflow(String text) {
    var count = 1, width = 0;
    for (final c in clean(text).characters) {
      if (width + cells(c) > size.columns) {
        count++;
        width = 0;
      }
      width += cells(c);
    }
    return count;
  }

  String _plainText(Line line) {
    final text = StringBuffer();
    for (final span in line) {
      text.write(clean(span.text));
    }
    return text.toString();
  }

  void _writePlain(String text) =>
      write(text.endsWith('\n') ? text : '$text\n');

  void _drawPlain(Iterable<Line> finished, Iterable<Line> live) {
    for (final line in finished) {
      _writePlain(_plainText(line));
    }
    final next = [for (final line in live) _plainText(line)];
    if (_same(next, _pending)) return;
    _pending = next;
    _hold?.cancel();
    _hold = Timer(_settle, () {
      _hold = null;
      final skip = [..._written];
      for (final text in _pending) {
        final at = skip.indexOf(text);
        if (at >= 0) {
          skip.removeAt(at);
        } else {
          _writePlain(text);
        }
      }
      _written = [..._pending];
    });
  }

  /// A finished line wider than the screen is written whole and the terminal wraps it, so that a copy has
  /// no line end in it and a new width wraps it anew. One that begins with a mark (`• `, `> `, `1. `, `│ `)
  /// is broken here, for its indent.
  ///
  /// Between frames the cursor rests at column zero of the last live row.
  void draw(Iterable<Line> finished, Iterable<Line> live) {
    if (plain) {
      _drawPlain(finished, live);
      return;
    }
    final resized = _last != size;
    final next = Queue<_Row>();
    for (final line in live) {
      for (final row in _rows(line, size.columns, color: color)) {
        if (next.length == size.rows) next.removeFirst();
        next.add(row);
      }
    }
    final out = StringBuffer();
    var y = 0;
    for (final row in _live.take(_live.isEmpty ? 0 : _live.length - 1)) {
      y += resized && row.width > size.columns ? _reflow(row.text) : 1;
    }
    y = y.clamp(0, size.rows - 1);
    void move(int target) {
      if (target < y) out.write('$_csi${y - target}A');
      if (target > y) out.write('\r\n' * (target - y));
      y = target;
    }

    if (resized && _live.isNotEmpty) {
      move(0);
      out.write('${_csi}0J');
    }
    var index = 0;
    var erased = resized;
    void paint(_Row row) {
      if (row.width > size.columns) {
        // It covers an unknown number of the old rows, so none is left under it. Every move after it is
        // counted from its last row: how many it took does not matter.
        move(index);
        if (!erased) out.write('${_csi}0J');
        erased = true;
        out.write('$_csi?7h${row.text}$_csi?7l\r');
      } else if (erased || index >= _live.length || row != _live[index]) {
        move(index);
        out.write('${_csi}2K${row.text}\r');
      }
      index++;
    }

    for (final line in finished) {
      final columns = _markOf(line) == null ? _unbroken : size.columns;
      for (final row in _rows(line, columns, color: color)) {
        paint(row);
      }
    }
    final start = index;
    for (final row in next) {
      paint(row);
    }
    final bottom = index == 0 ? 0 : index - 1;
    if (!erased && index < _live.length) {
      move(index);
      out.write('${_csi}0J');
    }
    move(bottom);
    if (start > 0 && next.isEmpty) out.write('\r\n');
    if (out.isNotEmpty) {
      write('$_csi?2026h$_csi?7l$out$_csi?7h$_csi?2026l');
    }
    _live = next.toList();
    _last = size;
  }
}

bool _same(List<String> a, List<String> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}
