import 'package:caney_core/chords.dart';
import 'package:characters/characters.dart';

import 'keys.dart';
import 'renderer.dart';

/// A list to choose from. Digits and the arrows move the mark. Enter confirms it.
///
/// One stroke does one of those, so a repeat never both moves and confirms. A whole number in one
/// typed stroke counts (`12`). A paste does not choose.
final class Choice {
  Choice(this.labels);

  final List<String> labels;

  /// The marked row, from 0, or null when none is.
  int? selected;

  /// The marked row when [stroke] confirms it, otherwise null.
  int? press(Stroke stroke) {
    final count = labels.length;
    final chord = stroke.chord;
    if (chord == const Chord('Enter')) return selected;
    if (!stroke.pasted && chord == null) {
      final number = int.tryParse(stroke.text);
      if (number != null && number > 0 && number <= count) {
        selected = number - 1;
      }
    } else if (chord != null && chord.alone && chord.key.length == 1) {
      final number = int.tryParse(chord.key);
      if (number != null && number > 0 && number <= count) {
        selected = number - 1;
      }
    }
    if (count > 0 &&
        (chord == const Chord('Up') || chord == const Chord('Down'))) {
      final step = chord == const Chord('Up') ? -1 : 1;
      final base = selected ?? (step > 0 ? -1 : 0);
      final next = (base + step) % count;
      selected = next < 0 ? next + count : next;
    }
    return null;
  }

  /// One line a row: `> 1  label` on the marked row, `  1  label` on the others.
  List<Line> lines() => [
    for (var i = 0; i < labels.length; i++)
      [
        Span(
          '${selected == i ? '> ' : '  '}${i + 1}  ${labels[i]}',
          selected == i ? Style.cursor : Style.normal,
        ),
      ],
  ];
}

/// A line of text being written, with a cursor cell and a history of what was entered.
///
/// [press] returns the text when Enter confirms it, and null until then. An empty line, or one of
/// only space, is not confirmed. Alt+Enter and Shift+Enter break the line.
final class InputLine {
  InputLine({this.prompt = '', List<String> history = const []})
    : _history = [...history],
      _at = history.length;

  /// Written before the text. Not part of [text].
  final String prompt;

  /// What is before the cursor.
  String before = '';

  /// What is after the cursor.
  String after = '';

  final List<String> _history;
  int _at;
  var _draft = '';

  String get text => before + after;

  /// The draft, gone. The history stays.
  void clear() {
    before = '';
    after = '';
    _draft = '';
    _at = _history.length;
  }

  /// What is before the cursor from [start] on, replaced by [text]: a completion put in the place of the word it is for.
  void replaceFrom(int start, String text) =>
      before = before.replaceRange(start, null, text);

  /// The line as it is now: the prompt, the text, and the cursor cell.
  List<Line> lines() {
    final tail = after.characters;
    final atBreak = tail.firstOrNull == '\n';
    return [
      [
        Span('$prompt$before'),
        Span(atBreak ? ' ' : tail.firstOrNull ?? ' ', Style.cursor),
        Span(atBreak ? after : tail.skip(1).toString()),
      ],
    ];
  }

  /// What Enter confirmed, or null when [stroke] only edited.
  ///
  /// With [confirm] false Enter breaks the line, for while the app cannot take the text.
  String? press(Stroke stroke, {bool confirm = true}) {
    final chord = stroke.chord;
    if (chord == null) {
      before += stroke.text;
      return null;
    }
    switch (chord) {
      case const Chord('Enter', alt: true) || const Chord('Enter', shift: true):
        before += '\n';
      case const Chord('Enter') when !confirm:
        before += '\n';
      case const Chord('Enter'):
        final message = text;
        if (message.trim().isEmpty) return null;
        _history.add(message);
        clear();
        return message;
      case const Chord('Left'):
        _move(false, false);
      case const Chord('B', alt: true) ||
          const Chord('Left', control: true) ||
          const Chord('Left', alt: true):
        _move(false, true);
      case const Chord('Right'):
        _move(true, false);
      case const Chord('F', alt: true) ||
          const Chord('Right', control: true) ||
          const Chord('Right', alt: true):
        _move(true, true);
      case const Chord('Home') || const Chord('A', control: true):
        after = text;
        before = '';
      case const Chord('End') || const Chord('E', control: true):
        before = text;
        after = '';
      case const Chord('Backspace'):
        if (before.isNotEmpty) {
          before = before.characters.skipLast(1).toString();
        }
      case const Chord('Delete'):
        if (after.isNotEmpty) {
          after = after.characters.skip(1).toString();
        }
      case const Chord('W', control: true):
        final suffix =
            RegExp(r'\S+\s*$|^\s+$').firstMatch(before)?.group(0) ?? '';
        before = before.substring(0, before.length - suffix.length);
      case const Chord('U', control: true):
        before = '';
      case const Chord('K', control: true):
        after = '';
      case const Chord('Tab'):
        before += '\t';
      case const Chord('Up') || const Chord('Down'):
        if (_at == _history.length) _draft = text;
        _at = (_at + (chord == const Chord('Up') ? -1 : 1)).clamp(
          0,
          _history.length,
        );
        before = _at == _history.length ? _draft : _history[_at];
        after = '';
      default:
        break;
    }
    return null;
  }

  void _move(bool forward, bool word) {
    if (forward) {
      final prefix = word
          ? RegExp(r'^\s*\S+|^\s+$').firstMatch(after)?.group(0) ?? ''
          : after.characters.firstOrNull ?? '';
      before += prefix;
      after = after.substring(prefix.length);
    } else {
      final suffix = word
          ? RegExp(r'\S+\s*$|^\s+$').firstMatch(before)?.group(0) ?? ''
          : before.characters.lastOrNull ?? '';
      before = before.substring(0, before.length - suffix.length);
      after = suffix + after;
    }
  }
}
