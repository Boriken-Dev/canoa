import 'package:characters/characters.dart';
import 'package:canoa_terminal/renderer.dart';

/// The viewport ends at the bottom of the buffer. Older rows are scrollback.
class Screen {
  Screen(this.size);
  Size size;
  final lines = <String>[''];
  int row = 0, column = 0, frames = 0, paints = 0;
  bool synced = false, visible = true, paste = false;
  final _escape = RegExp(r'\x1b\[(\??\d*)([A-Za-z])');

  void resize(Size value) {
    // Shrinking can discard unused space below the cursor first.
    while (lines.length > row + 1 &&
        lines.last.isEmpty &&
        lines.length > value.rows) {
      lines.removeLast();
    }
    size = value;
    for (var i = 0; i < lines.length; i++) {
      var width = 0;
      lines[i] = lines[i].characters
          .takeWhile((c) => (width += cells(c)) <= size.columns)
          .toString();
    }
  }

  void write(String data) {
    var remaining = data;
    while (remaining.isNotEmpty) {
      final match = _escape.matchAsPrefix(remaining);
      if (match != null) {
        final n = int.tryParse(match[1]!) ?? 1;
        switch (match[2]) {
          case 'A':
            row = (row - n).clamp(
              (lines.length - size.rows).clamp(0, row),
              row,
            );
          case 'B':
            row = (row + n).clamp(0, lines.length - 1);
          case 'K':
            if (!synced) throw StateError('erase outside frame');
            if (n == 2) lines[row] = '';
            paints++;
          case 'J':
            if (n == 2) {
              lines.fillRange(0, lines.length, '');
            } else {
              lines.fillRange(row, lines.length, '');
            }
          case 'h' || 'l':
            final on = match[2] == 'h';
            switch (match[1]) {
              case '?2026':
                if (on && synced) throw StateError('nested frame');
                synced = on;
                if (on) frames++;
              case '?25':
                visible = on;
              case '?2004':
                paste = on;
              default:
                throw StateError('unknown mode');
            }
          case 'm':
            break;
          default:
            throw StateError('unexpected CSI');
        }
        remaining = remaining.substring(match.end);
        continue;
      }
      final c = remaining.characters.first;
      remaining = remaining.substring(c.length);
      if (c == '\r') {
        column = 0;
        continue;
      }
      if (c == '\n' || c == '\r\n') {
        if (c == '\r\n') column = 0;
        row++;
        if (row == lines.length) lines.add('');
        continue;
      }
      if (c.codeUnitAt(0) < 32 || !synced)
        throw StateError('unexpected output');
      column += cells(c);
      if (column > size.columns) throw StateError('overflow');
      lines[row] += c;
    }
    if (synced) throw StateError('unfinished frame');
  }
}
