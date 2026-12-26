import 'dart:collection';
import 'package:characters/characters.dart';

typedef Size = ({int columns, int rows});

final _unsafe = RegExp(
  r'(?:\x1b\[|\x9b)[0-?]*[ -/]*[@-~]|'
  r'(?:\x1b[\]PX^_]|[\x90\x98\x9d-\x9f])[^\x07\x1b\x9c]*(?:\x07|\x1b\\|\x9c|$)|'
  r'\x1b[ -/]*[0-~]|'
  r'[\x00-\x08\x0b-\x1f\x7f-\x9f\u061c\u200e\u200f\u202a-\u202e\u2066-\u206f]',
);

/// The boundary for all displayed text, including labels and pasted input.
String clean(String text) => text.replaceAll(_unsafe, '');

final _marks = RegExp(r'^[\p{Mn}\p{Me}\p{Cf}]+$', unicode: true);
final _emoji = RegExp(r'\p{Emoji_Presentation}', unicode: true);

/// Columns per extended grapheme, with ambiguous widths treated as narrow.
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
  normal(0),
  bold(1),
  italic(3),
  code(36),
  cursor(7);

  const Style(this.value);
  final int value;
}

class Span {
  const Span(this.text, [this.style = Style.normal]);
  final String text;
  final Style style;
}

typedef Line = List<Span>;

class Renderer {
  Renderer(this.write, this.size);
  final void Function(String) write;
  Size size;
  Size? _last;
  List<String> _live = [];
  static const _csi = '\x1b[';

  void start() => write('${_csi}?2004h${_csi}?25l\r');
  void restore() => write('${_csi}0m${_csi}?2004l${_csi}?25h${_csi}?2026l');

  Iterable<String> _rows(Line line) sync* {
    var row = StringBuffer();
    var column = 0;
    for (final span in line) {
      final style = span.style;
      var styled = false;
      for (final glyph in clean(span.text).characters) {
        final width = glyph == '\t' ? 4 - column % 4 : cells(glyph);
        if (glyph == '\n' || column + width > size.columns) {
          if (styled) row.write('${_csi}0m');
          styled = false;
          yield row.toString();
          row = StringBuffer();
          column = 0;
          if (glyph == '\n') continue;
        }
        if (width > size.columns) continue;
        final value = glyph == '\t' ? ' ' * width : glyph;
        if (style != Style.normal && !styled) {
          row.write('$_csi${style.value}m');
          styled = true;
        }
        row.write(value);
        column += width;
      }
      if (styled) row.write('${_csi}0m');
    }
    yield row.toString();
  }

  /// Between frames the cursor rests at column zero of the last live row.
  void draw(Iterable<Line> finished, Iterable<Line> live) {
    final resized = _last != size;
    final next = Queue<String>();
    for (final line in live) {
      for (final row in _rows(line)) {
        if (next.length == size.rows) next.removeFirst();
        next.add(row);
      }
    }
    final out = StringBuffer();
    var y = (_live.length - 1).clamp(0, size.rows - 1);
    void move(int target) {
      if (target < y) out.write('$_csi${y - target}A');
      if (target > y) out.write('\r\n' * (target - y));
      y = target;
    }

    var index = 0;
    void paint(String row) {
      if (resized || index >= _live.length || row != _live[index]) {
        move(index);
        out.write('${_csi}2K$row\r');
      }
      index++;
    }

    for (final line in finished) {
      for (final row in _rows(line)) {
        paint(row);
      }
    }
    final start = index;
    for (final row in next) {
      paint(row);
    }
    final bottom = index == 0 ? 0 : index - 1;
    if (index < _live.length) {
      move(index);
      out.write('${_csi}0J');
    }
    move(bottom);
    if (start > 0 && next.isEmpty) out.write('\r\n');
    if (out.isNotEmpty) write('${_csi}?2026h$out${_csi}?2026l');
    _live = next.toList();
    _last = size;
  }
}
