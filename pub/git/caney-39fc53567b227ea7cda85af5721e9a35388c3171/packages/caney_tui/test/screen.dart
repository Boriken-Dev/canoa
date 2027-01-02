import 'package:caney_tui/caney_tui.dart';
import 'package:characters/characters.dart';

/// The viewport ends at the bottom of the buffer. Older rows are scrollback.
class Screen {
  Screen(this.size);
  TerminalSize size;
  final lines = <String>[''];
  int row = 0, column = 0, frames = 0, paints = 0;
  bool synced = false, visible = true, paste = false, focus = false;
  final _escape = RegExp(r'\x1b\[(\??[\d;]*)([A-Za-z])');

  final _soft = <int>{};

  /// The rows with each one the terminal wrapped joined to the one before it, as a copy has them.
  List<String> get copied {
    final text = <String>[];
    for (final (i, line) in lines.indexed) {
      _soft.contains(i) ? text.last += line : text.add(line);
    }
    return text;
  }

  bool wrap = true;
  int wrappedPaints = 0;

  void resize(TerminalSize value) {
    // Shrinking can discard unused space below the cursor first.
    while (lines.length > row + 1 &&
        lines.last.isEmpty &&
        lines.length > value.rows) {
      lines.removeLast();
    }
    final hard = <String>[];
    var cursor = 0;
    for (var i = 0; i < lines.length; i++) {
      if (_soft.contains(i)) {
        hard.last += lines[i];
      } else {
        hard.add(lines[i]);
      }
      if (i == row) cursor = hard.length - 1;
    }
    _soft.clear();
    lines.clear();
    size = value;
    for (final (i, text) in hard.indexed) {
      if (i == cursor) row = lines.length;
      lines.add('');
      var width = 0;
      for (final c in text.characters) {
        if (width + cells(c) > size.columns) {
          _soft.add(lines.length);
          lines.add('');
          width = 0;
        }
        lines.last += c;
        width += cells(c);
      }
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
            _soft.remove(row);
            if (n == 2) lines[row] = '';
            paints++;
          case 'J':
            _soft.removeWhere((i) => i >= row);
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
              case '?7':
                wrap = on;
              case '?25':
                visible = on;
              case '?2004':
                paste = on;
              case '?1004':
                focus = on;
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
      if (c.codeUnitAt(0) < 32 || !synced) {
        throw StateError('unexpected output');
      }
      if (wrap) {
        wrappedPaints++;
        if (column + cells(c) > size.columns) {
          row++;
          column = 0;
          if (row == lines.length) lines.add('');
          _soft.add(row);
        }
      }
      column += cells(c);
      if (column > size.columns) throw StateError('overflow');
      lines[row] += c;
    }
    if (synced) throw StateError('unfinished frame');
  }
}
