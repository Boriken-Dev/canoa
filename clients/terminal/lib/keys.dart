import 'package:caney_core/chords.dart';
import 'package:caney_tui/caney_tui.dart';

const _shared = {'stop_turn_esc', 'show_changes'};

// Other IDs from the desktop's Shortcuts page can coexist in [shortcuts].
const _desktop = {
  'palette',
  'assistant',
  'find',
  'new_session',
  'close_session',
  'toggle_index',
  'toggle_right',
  'toggle_bottom',
  'settings',
  'zoom_in',
  'zoom_out',
  'zoom_reset',
  'dictation',
  'paste_file',
  'select_all',
  'copy',
  'session_digit',
  'next_session',
  'focus_composer',
  'recall_prompt',
  'stop_turn',
  'allow_once',
  'reject_once',
  'shortcut_help',
};

const _defaults = {
  'enter': 'Enter',
  'newline': 'Alt+Enter',
  'shift_newline': 'Shift+Enter',
  'stop_turn_esc': 'Esc',
  'interrupt': 'Ctrl+C',
  'exit': 'Ctrl+D',
  'recall_prompt': 'Up',
  'next_prompt': 'Down',
  'left': 'Left',
  'right': 'Right',
  'home': 'Home',
  'end': 'End',
  'word_left': 'Ctrl+Left',
  'word_right': 'Ctrl+Right',
  'erase': 'Backspace',
  'delete': 'Delete',
  'steer': 'Alt+S',
  'unqueue': 'Alt+U',
  'show_changes': 'F4',
  'paste_file': 'Alt+V',
  'editor': 'Alt+E',
  'open_sessions': 'Alt+O',
};

// These additional strokes are built into caney's pieces.
const _fixed = {
  'Tab': 'tab',
  'Alt+Left': 'word_left',
  'Alt+B': 'word_left',
  'Alt+Right': 'word_right',
  'Alt+F': 'word_right',
  'Ctrl+A': 'home',
  'Ctrl+E': 'end',
  'Ctrl+W': 'erase_word',
  'Ctrl+U': 'erase_start',
  'Ctrl+K': 'erase_end',
  'PageUp': 'page_up',
  'PageDown': 'page_down',
};

final _specs = [
  for (final MapEntry(:key, :value) in _defaults.entries)
    KeySpec(id: key, what: 'key.$key', keys: value),
  for (final MapEntry(:key, :value) in _fixed.entries)
    KeySpec(id: key, what: 'key.$value', keys: key),
];
final _defaultTable = KeyTable(_specs);
final defaultKeys = TerminalKeys._(_defaultTable, const []);

/// One launch's keys, resolved together so a rejected binding keeps its default.
final class TerminalKeys {
  TerminalKeys._(this._table, this.rejected);

  factory TerminalKeys.fromSections(Object? sections) {
    if (sections is! Map) return defaultKeys;
    final overrides = <String, String>{};
    final rejected = <String>{};
    for (final name in ['shortcuts', 'terminal_shortcuts']) {
      final section = sections[name];
      if (section == null) continue;
      if (section is! Map) {
        rejected.add(name);
        continue;
      }
      for (final MapEntry(:key, :value) in section.entries) {
        if (key is! String) continue;
        final shared = name == 'shortcuts';
        if (shared && _desktop.contains(key)) continue;
        if (!_defaults.containsKey(key) ||
            shared != _shared.contains(key) ||
            value is! String) {
          rejected.add(key);
        } else if (value.trim().isNotEmpty) {
          overrides[key] = value;
        }
      }
    }
    var table = KeyTable(_specs, overrides: overrides);
    for (final id in table.rejected) {
      rejected.add(id);
      overrides.remove(id);
    }
    // Check the finished table, including unchanged defaults and fixed keys.
    // Returning one key to its default can expose another collision.
    while (true) {
      final collisions = overrides.keys.where((id) {
        final chord = table.keys(id);
        return chord.isNotEmpty && table.takenBy(chord, except: id) != null;
      }).toList();
      if (collisions.isEmpty) break;
      for (final id in collisions) {
        rejected.add(id);
        overrides.remove(id);
      }
      table = KeyTable(_specs, overrides: overrides);
    }
    return TerminalKeys._(table, List.unmodifiable(rejected));
  }

  final KeyTable _table;
  final List<String> rejected;
  List<KeySpec> get specs => _table.specs;
  String keys(String id) => _table.keys(id);
  bool configurable(String id) => _defaults.containsKey(id);

  // Plain input consists of whole lines and a synthetic Enter. Ctrl+C can also
  // arrive as a signal. A line containing one character is still text.
  String? idOf(Stroke stroke, {required bool plain}) {
    if (!plain) {
      return _table.idOf(
        !stroke.pasted && stroke.text == ' '
            ? const Stroke.chord(Chord('Space'))
            : stroke,
      );
    }
    return stroke.chord == null ? null : _defaultTable.idOf(stroke);
  }

  /// Translate an effective binding to the stroke caney's pieces understand.
  /// A displaced default must not reach a piece and still perform its old action.
  Stroke? forPiece(Stroke stroke, String? id) {
    if (id == null) {
      return _defaultTable.idOf(stroke) == null ? stroke : null;
    }
    return Stroke.chord(Chord.parse(_defaults[id] ?? id, apple: false)!);
  }
}
