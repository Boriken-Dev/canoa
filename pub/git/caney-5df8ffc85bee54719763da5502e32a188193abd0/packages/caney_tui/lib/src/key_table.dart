import 'package:caney_core/chords.dart';
import 'package:characters/characters.dart';

import 'keys.dart';

/// One shortcut: [id] is what the program matches, [what] is a line for the help, [keys] is chord text.
final class KeySpec {
  const KeySpec({required this.id, required this.what, required this.keys});

  final String id;
  final String what;
  final String keys;
}

/// The program's keys. [overrides] is the same map a `ShortcutTable` takes: an id to chord text, or
/// to [none]. A blank value keeps the default. `Mod` is Ctrl.
///
/// A default that is not a chord, or two specs with one id, is an [ArgumentError].
final class KeyTable {
  /// The override that takes the keys off a shortcut.
  static const none = 'none';

  KeyTable(Iterable<KeySpec> specs, {Map<String, String> overrides = const {}})
    : specs = List.unmodifiable(specs) {
    final ids = <String>{};
    for (final spec in this.specs) {
      if (!ids.add(spec.id)) {
        throw ArgumentError.value(spec.id, 'id', 'two shortcuts have this id');
      }
      final chord = Chord.parse(spec.keys, apple: false);
      if (chord == null) {
        throw ArgumentError.value(spec.keys, 'keys', 'not a chord');
      }
      _rows[spec.id] = (
        chord: chord,
        label: chordLabel(spec.keys, apple: false),
      );
    }
    for (final MapEntry(:key, :value) in overrides.entries) {
      final text = value.trim();
      if (!_rows.containsKey(key)) {
        _rejected.add(key);
      } else if (text.isEmpty) {
        continue;
      } else if (text == none) {
        _rows[key] = (chord: null, label: '');
      } else {
        final chord = Chord.parse(text, apple: false);
        if (chord == null || _unreachable(chord)) {
          _rejected.add(key);
        } else {
          _rows[key] = (chord: chord, label: chordLabel(text, apple: false));
        }
      }
    }
  }

  final List<KeySpec> specs;
  final _rows = <String, ({Chord? chord, String label})>{};
  final _rejected = <String>[];

  /// Ids of overrides that were skipped.
  List<String> get rejected => List.unmodifiable(_rejected);

  /// The shortcut [stroke] runs, or null. Typed or pasted text runs nothing, except typed text of
  /// one character when a shortcut is that key alone (`J`, `/`). A paste never does. The later spec
  /// wins when two share a chord.
  String? idOf(Stroke stroke) {
    if (stroke.pasted) return null;
    final chord = stroke.chord;
    if (chord != null) return _idOf(chord);
    if (stroke.text.characters.length != 1) return null;
    final typed = Chord.parse(stroke.text, apple: false);
    if (typed == null || !typed.alone) return null;
    return _idOf(typed);
  }

  /// The keys of [id] as text to show. Empty when it has none, or the id is not here.
  String keys(String id) => _rows[id]?.label ?? '';

  /// Each shortcut's keys and what it does, for a help sheet. A shortcut with no keys is left out,
  /// and so is one whose chord no terminal sends as itself.
  List<({String keys, String what})> get help {
    final lines = <({String keys, String what})>[];
    for (final spec in specs) {
      final row = _rows[spec.id]!;
      final chord = row.chord;
      if (row.label.isEmpty || chord == null || _unreachable(chord)) continue;
      lines.add((keys: row.label, what: spec.what));
    }
    return lines;
  }

  /// The shortcut that has [keys], other than [except]. Null when they are free or not a chord.
  KeySpec? takenBy(String keys, {String? except}) {
    final wanted = Chord.parse(keys, apple: false);
    if (wanted == null) return null;
    for (final spec in specs) {
      if (spec.id != except && _rows[spec.id]!.chord == wanted) return spec;
    }
    return null;
  }

  String? _idOf(Chord chord) {
    String? id;
    for (final spec in specs) {
      if (_rows[spec.id]!.chord == chord) id = spec.id;
    }
    return id;
  }
}

/// A terminal does not send the chord as itself: Command, the controls that are Tab, Enter or
/// Backspace, Ctrl+Shift and a letter, and Ctrl with a digit or a mark.
bool _unreachable(Chord chord) {
  if (chord.meta) return true;
  final unit = chord.key.length == 1 ? chord.key.codeUnitAt(0) : 0;
  final letter = unit >= 0x41 && unit <= 0x5a;
  final digit = unit >= 0x30 && unit <= 0x39;
  final mark = const {',', '.', '/', '`', '=', '-'}.contains(chord.key);
  if (chord.control && chord.shift && letter) return true;
  if (chord.control && (digit || mark)) return true;
  return chord.control &&
      !chord.alt &&
      !chord.shift &&
      const {'I', 'M', 'J', 'H'}.contains(chord.key);
}
