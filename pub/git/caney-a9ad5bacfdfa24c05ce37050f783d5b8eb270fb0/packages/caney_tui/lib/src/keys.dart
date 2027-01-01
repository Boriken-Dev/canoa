import 'dart:async';
import 'dart:convert';

import 'package:caney_core/chords.dart';
import 'package:characters/characters.dart';

/// One thing the person did: characters ([typed] or [pasted]), a [chord], or the window brought to
/// the front or left ([focus]).
///
/// [text] is empty for a chord and for the focus. [chord] is null for both others. A paste is one
/// stroke, never a shortcut by itself.
final class Stroke {
  const Stroke.typed(this.text) : pasted = false, chord = null, focus = null;
  const Stroke.pasted(this.text) : pasted = true, chord = null, focus = null;
  const Stroke.chord(this.chord) : text = '', pasted = false, focus = null;
  const Stroke.focus(bool this.focus) : text = '', pasted = false, chord = null;

  final String text;
  final bool pasted;
  final Chord? chord;

  /// True when the terminal says it has the focus now, false when it lost it. Null for every other
  /// stroke. A terminal that does not report it never sends one.
  final bool? focus;

  @override
  bool operator ==(Object other) =>
      other is Stroke &&
      other.text == text &&
      other.pasted == pasted &&
      other.chord == chord &&
      other.focus == focus;

  @override
  int get hashCode => Object.hash(text, pasted, chord, focus);

  @override
  String toString() => focus != null
      ? 'Stroke.focus($focus)'
      : chord != null
      ? 'Stroke.chord($chord)'
      : pasted
      ? 'Stroke.pasted($text)'
      : 'Stroke.typed($text)';
}

/// Key strokes from the bytes a terminal writes. UTF-8 may arrive split. A lone Escape waits 40 ms,
/// in case the rest of a sequence is still coming. An unfinished sequence is dropped after 100 ms.
/// A release (`:3`) is nothing. A press and a repeat are the chord.
///
/// Pausing the listener pauses [input], and what was read of an unfinished sequence is dropped.
Stream<Stroke> strokes(Stream<List<int>> input) {
  late StreamController<Stroke> output;
  late StreamSubscription<String> source;
  Timer? timer;
  var buffer = '';
  var pasting = false;

  void emit(Stroke stroke) => output.add(stroke);

  void read(String chunk) {
    timer?.cancel();
    buffer += chunk;
    while (buffer.isNotEmpty) {
      if (pasting) {
        final end = buffer.indexOf('\x1b[201~');
        if (end < 0) return;
        emit(
          Stroke.pasted(
            buffer.substring(0, end).replaceAll(RegExp(r'\r\n?'), '\n'),
          ),
        );
        buffer = buffer.substring(end + 6);
        pasting = false;
        continue;
      }
      if (buffer == '\x1b') {
        timer = Timer(const Duration(milliseconds: 40), () {
          buffer = '';
          emit(const Stroke.chord(Chord('Esc')));
        });
        return;
      }
      if (buffer.startsWith('\x1b[') || buffer.startsWith('\x1bO')) {
        final end = buffer.indexOf(RegExp(r'[@-~]'), 2);
        if (end < 0) {
          timer = Timer(const Duration(milliseconds: 100), () => buffer = '');
          return;
        }
        final code = buffer.substring(2, end + 1);
        buffer = buffer.substring(end + 1);
        if (code == '200~') {
          pasting = true;
        } else {
          final stroke = _sequence(code);
          if (stroke != null) emit(stroke);
        }
        continue;
      }
      if (buffer.startsWith('\x1b\x1b')) {
        buffer = buffer.substring(1);
        emit(const Stroke.chord(Chord('Esc')));
        continue;
      }
      final glyph = buffer.characters.first;
      buffer = buffer.substring(glyph.length);
      if (glyph == '\x1b') {
        if (buffer.isEmpty) {
          buffer = '\x1b';
          timer = Timer(const Duration(milliseconds: 40), () {
            buffer = '';
            emit(const Stroke.chord(Chord('Esc')));
          });
          return;
        }
        final next = buffer.characters.first;
        buffer = buffer.substring(next.length);
        final chord = _alt(next);
        if (chord != null) emit(Stroke.chord(chord));
        continue;
      }
      final stroke = _glyph(glyph);
      if (stroke != null) emit(stroke);
    }
  }

  output = StreamController(
    onListen: () {
      source = input
          .transform(const Utf8Decoder(allowMalformed: true))
          .listen(
            read,
            onError: output.addError,
            onDone: () {
              timer?.cancel();
              if (buffer == '\x1b') emit(const Stroke.chord(Chord('Esc')));
              output.close();
            },
          );
    },
    onPause: () {
      timer?.cancel();
      buffer = '';
      pasting = false;
      source.pause();
    },
    onResume: () => source.resume(),
    onCancel: () {
      timer?.cancel();
      return source.cancel();
    },
  );
  return output.stream;
}

Stroke? _glyph(String glyph) {
  switch (glyph) {
    case '\r' || '\n' || '\r\n':
      return const Stroke.chord(Chord('Enter'));
    case '\t':
      return const Stroke.chord(Chord('Tab'));
    case '\x7f' || '\b':
      return const Stroke.chord(Chord('Backspace'));
  }
  if (glyph.length == 1) {
    final unit = glyph.codeUnitAt(0);
    if (unit == 0) {
      return const Stroke.chord(Chord('Space', control: true));
    }
    // Ctrl+A is 1. Ctrl+H, Ctrl+I, Ctrl+J and Ctrl+M are Backspace, Tab and Enter, already taken.
    if (unit >= 1 && unit <= 26) {
      return Stroke.chord(
        Chord(String.fromCharCode(0x40 + unit), control: true),
      );
    }
    if (unit < 32) return null;
  }
  return Stroke.typed(glyph);
}

/// Escape then a character: Alt and that key. A character with no chord name is dropped.
Chord? _alt(String next) {
  switch (next) {
    case '\r' || '\n' || '\r\n':
      return const Chord('Enter', alt: true);
    case '\t':
      return const Chord('Tab', alt: true);
    case '\x7f' || '\b':
      return const Chord('Backspace', alt: true);
  }
  if (next.length != 1) return null;
  final unit = next.codeUnitAt(0);
  if (unit >= 0x61 && unit <= 0x7a) {
    return Chord(String.fromCharCode(unit - 0x20), alt: true);
  }
  if (unit >= 0x41 && unit <= 0x5a) return Chord(next, alt: true);
  if (unit >= 0x30 && unit <= 0x39) return Chord(next, alt: true);
  final name = switch (next) {
    ',' || '.' || '/' || '`' || '=' || '-' => next,
    ' ' => 'Space',
    _ => null,
  };
  return name == null ? null : Chord(name, alt: true);
}

/// The modifier number of a CSI sequence: 1 is none, then shift, alt, control and meta as bits.
Chord _modified(String key, int mod) {
  final bits = mod <= 1 ? 0 : mod - 1;
  return Chord(
    key,
    shift: bits & 1 != 0,
    alt: bits & 2 != 0,
    control: bits & 4 != 0,
    meta: bits & 8 != 0,
  );
}

Stroke? _sequence(String code) {
  if (code.isEmpty) return null;
  if (code == 'I') return const Stroke.focus(true);
  if (code == 'O') return const Stroke.focus(false);
  final end = code[code.length - 1];
  final body = code.substring(0, code.length - 1);
  final fields = body.isEmpty ? const <String>[] : body.split(';');
  if (end == 'u') return _csiU(fields);
  if (end == '~') return _tilde(fields);
  return _letter(end, fields);
}

/// `code ; modifiers : event u`. A release, event 3, is nothing.
Stroke? _csiU(List<String> fields) {
  if (fields.isEmpty) return null;
  final key = int.tryParse(fields.first.split(':').first);
  if (key == null) return null;
  final mod = _mod(fields.length < 2 ? null : fields[1]);
  if (mod == null) return null;
  final name = _codeName(key);
  return name == null ? null : Stroke.chord(_modified(name, mod));
}

Stroke? _tilde(List<String> fields) {
  if (fields.isEmpty) return null;
  final n = int.tryParse(fields.first.split(':').first);
  if (n == null) return null;
  // modifyOtherKeys: 27 ; modifier ; key ~
  if (n == 27 && fields.length >= 3) {
    final modField = fields[1].split(':');
    final keyField = fields[2].split(':');
    // A release is nothing, whether the event sits on the modifier or the key.
    if (modField.length > 1 && int.tryParse(modField[1]) == 3) return null;
    if (keyField.length > 1 && int.tryParse(keyField[1]) == 3) return null;
    final mod = int.tryParse(modField.first) ?? 1;
    final key = int.tryParse(keyField.first);
    if (key == null) return null;
    final name = _codeName(key);
    return name == null ? null : Stroke.chord(_modified(name, mod));
  }
  final mod = _mod(fields.length < 2 ? null : fields[1]);
  if (mod == null) return null;
  final name = _tildeName(n);
  return name == null ? null : Stroke.chord(_modified(name, mod));
}

/// Null when the field's event is a release.
int? _mod(String? field) {
  if (field == null) return 1;
  final parts = field.split(':');
  if (parts.length > 1 && int.tryParse(parts[1]) == 3) return null;
  return int.tryParse(parts.first) ?? 1;
}

Stroke? _letter(String end, List<String> fields) {
  final name = switch (end) {
    'A' => 'Up',
    'B' => 'Down',
    'C' => 'Right',
    'D' => 'Left',
    'H' => 'Home',
    'F' => 'End',
    'Z' => 'Tab',
    'P' => 'F1',
    'Q' => 'F2',
    'R' => 'F3',
    'S' => 'F4',
    _ => null,
  };
  if (name == null) return null;
  // CSI Z, with no modifier, is Shift+Tab.
  final mod = _mod(fields.length < 2 ? null : fields[1]);
  if (mod == null) return null;
  return Stroke.chord(
    _modified(name, end == 'Z' && fields.length < 2 ? 2 : mod),
  );
}

String? _tildeName(int n) => switch (n) {
  1 || 7 => 'Home',
  3 => 'Delete',
  4 || 8 => 'End',
  5 => 'PageUp',
  6 => 'PageDown',
  11 => 'F1',
  12 => 'F2',
  13 => 'F3',
  14 => 'F4',
  15 => 'F5',
  17 => 'F6',
  18 => 'F7',
  19 => 'F8',
  20 => 'F9',
  21 => 'F10',
  23 => 'F11',
  24 => 'F12',
  _ => null,
};

String? _codeName(int code) {
  if (code >= 97 && code <= 122) return String.fromCharCode(code - 32);
  if (code >= 65 && code <= 90) return String.fromCharCode(code);
  if (code >= 48 && code <= 57) return String.fromCharCode(code);
  if (code >= 57364 && code <= 57387) return 'F${code - 57363}';
  return switch (code) {
    8 || 127 || 57347 => 'Backspace',
    9 || 57346 => 'Tab',
    10 || 13 || 57345 => 'Enter',
    27 || 57344 => 'Esc',
    32 => 'Space',
    44 => ',',
    45 => '-',
    46 => '.',
    47 => '/',
    61 => '=',
    96 => '`',
    57349 => 'Delete',
    57350 => 'Left',
    57351 => 'Right',
    57352 => 'Up',
    57353 => 'Down',
    57354 => 'PageUp',
    57355 => 'PageDown',
    57356 => 'Home',
    57357 => 'End',
    _ => null,
  };
}
