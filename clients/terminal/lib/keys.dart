import 'dart:async';
import 'dart:convert';
import 'package:characters/characters.dart';

enum Key {
  text,
  paste,
  up,
  down,
  left,
  right,
  home,
  end,
  wordLeft,
  wordRight,
  enter,
  newline,
  escape,
  interrupt,
  eof,
  erase,
  delete,
}

typedef ShortcutSpec = ({String id, String what, String keys, bool reserved});

const shortcuts = <ShortcutSpec>[
  (id: 'enter', what: 'Send or confirm', keys: 'Enter', reserved: true),
  (
    id: 'newline',
    what: 'Insert a line break',
    keys: 'Alt+Enter',
    reserved: true,
  ),
  (
    id: 'shift_newline',
    what: 'Insert a line break',
    keys: 'Shift+Enter',
    reserved: true,
  ),
  (id: 'stop_turn_esc', what: 'Stop the turn', keys: 'Esc', reserved: true),
  (
    id: 'interrupt',
    what: 'Stop, clear or exit',
    keys: 'Ctrl+C',
    reserved: true,
  ),
  (
    id: 'exit',
    what: 'Exit with an empty message',
    keys: 'Ctrl+D',
    reserved: true,
  ),
  (
    id: 'recall_prompt',
    what: 'Recall a message or select an option',
    keys: 'Up',
    reserved: true,
  ),
  (
    id: 'next_prompt',
    what: 'Next message or option',
    keys: 'Down',
    reserved: true,
  ),
  (id: 'left', what: 'Move left', keys: 'Left', reserved: true),
  (id: 'right', what: 'Move right', keys: 'Right', reserved: true),
  (id: 'home', what: 'Start of message', keys: 'Home', reserved: true),
  (id: 'end', what: 'End of message', keys: 'End', reserved: true),
  (id: 'word_left', what: 'Previous word', keys: 'Ctrl+Left', reserved: true),
  (id: 'word_right', what: 'Next word', keys: 'Ctrl+Right', reserved: true),
  (
    id: 'erase',
    what: 'Erase the previous character',
    keys: 'Backspace',
    reserved: true,
  ),
  (
    id: 'delete',
    what: 'Erase the next character',
    keys: 'Delete',
    reserved: true,
  ),
  (id: 'select_option', what: 'Select an option', keys: '1…9', reserved: true),
];

typedef Stroke = ({Key key, String text});

Stream<Stroke> keys(Stream<List<int>> input) {
  late StreamController<Stroke> output;
  late StreamSubscription<String> source;
  Timer? timer;
  var buffer = '';
  var pasting = false;
  void emit(Key key, [String text = '']) => output.add((key: key, text: text));
  void read(String chunk) {
    timer?.cancel();
    buffer += chunk;
    while (buffer.isNotEmpty) {
      if (pasting) {
        final end = buffer.indexOf('\x1b[201~');
        if (end < 0) return;
        emit(
          Key.paste,
          buffer.substring(0, end).replaceAll(RegExp(r'\r\n?'), '\n'),
        );
        buffer = buffer.substring(end + 6);
        pasting = false;
        continue;
      }
      if (buffer == '\x1b') {
        timer = Timer(const Duration(milliseconds: 40), () {
          buffer = '';
          emit(Key.escape);
        });
        return;
      }
      if (buffer.startsWith('\x1b[') || buffer.startsWith('\x1bO')) {
        final end = buffer.indexOf(RegExp(r'[@-~]'), 2);
        if (end < 0) {
          timer = Timer(const Duration(milliseconds: 100), () {
            buffer = '';
          });
          return;
        }
        final code = buffer.substring(2, end + 1);
        buffer = buffer.substring(end + 1);
        if (code == '200~') pasting = true;
        final key = switch (code) {
          'A' => Key.up,
          'B' => Key.down,
          'C' => Key.right,
          'D' => Key.left,
          'H' || '1~' || '7~' => Key.home,
          'F' || '4~' || '8~' => Key.end,
          '1;5D' || '1;3D' => Key.wordLeft,
          '1;5C' || '1;3C' => Key.wordRight,
          '3~' => Key.delete,
          '13;2u' ||
          '13;3u' ||
          '13;2:1u' ||
          '13;3:1u' ||
          '27;2;13~' ||
          '27;3;13~' => Key.newline,
          '13u' || '13;1u' => Key.enter,
          _ => null,
        };
        if (key != null) emit(key);
        continue;
      }
      if (buffer.startsWith('\x1b\x1b')) {
        buffer = buffer.substring(1);
        emit(Key.escape);
        continue;
      }
      final glyph = buffer.characters.first;
      buffer = buffer.substring(glyph.length);
      if (glyph == '\x1b') {
        final next = buffer.characters.first;
        buffer = buffer.substring(next.length);
        switch (next) {
          case '\r' || '\n':
            emit(Key.newline);
          case 'b':
            emit(Key.wordLeft);
          case 'f':
            emit(Key.wordRight);
        }
        continue;
      }
      switch (glyph) {
        case '\r' || '\n' || '\r\n':
          emit(Key.enter);
        case '\x03':
          emit(Key.interrupt);
        case '\x04':
          emit(Key.eof);
        case '\x7f' || '\b':
          emit(Key.erase);
        default:
          if (glyph.codeUnitAt(0) >= 32 || glyph == '\t') emit(Key.text, glyph);
      }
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
              if (buffer == '\x1b') emit(Key.escape);
              output.close();
            },
          );
    },
    onCancel: () {
      timer?.cancel();
      return source.cancel();
    },
  );
  return output.stream;
}

/// A repeat can select a row or confirm a selection, never both.
class Choice {
  int? selected;
  int? press(Stroke stroke, int count) {
    if (stroke.key == Key.enter) return selected;
    if (stroke.key == Key.text) {
      final digit = int.tryParse(stroke.text);
      if (digit != null && digit > 0 && digit <= count) selected = digit - 1;
    }
    if (count > 0 && (stroke.key == Key.up || stroke.key == Key.down)) {
      final step = stroke.key == Key.up ? -1 : 1;
      selected = ((selected ?? (step > 0 ? -1 : 0)) + step) % count;
    }
    return null;
  }
}

class Composer {
  final _history = <String>[];
  var _position = 0;
  var _draft = '';
  String before = '', after = '';
  String get text => before + after;
  void clear() {
    before = after = _draft = '';
    _position = _history.length;
  }

  String? press(Stroke stroke) {
    switch (stroke.key) {
      case Key.text || Key.paste:
        before += stroke.text;
      case Key.newline:
        before += '\n';
      case Key.left || Key.wordLeft:
        final suffix = stroke.key == Key.left
            ? before.characters.lastOrNull ?? ''
            : RegExp(r'\S+\s*$|^\s+$').firstMatch(before)?.group(0) ?? '';
        before = before.substring(0, before.length - suffix.length);
        after = suffix + after;
      case Key.right || Key.wordRight:
        final prefix = stroke.key == Key.right
            ? after.characters.firstOrNull ?? ''
            : RegExp(r'^\s*\S+|^\s+$').firstMatch(after)?.group(0) ?? '';
        before += prefix;
        after = after.substring(prefix.length);
      case Key.home:
        after = text;
        before = '';
      case Key.end:
        before = text;
        after = '';
      case Key.erase:
        if (before.isNotEmpty)
          before = before.characters.skipLast(1).toString();
      case Key.delete:
        if (after.isNotEmpty) after = after.characters.skip(1).toString();
      case Key.up || Key.down:
        if (_position == _history.length) _draft = text;
        _position = (_position + (stroke.key == Key.up ? -1 : 1)).clamp(
          0,
          _history.length,
        );
        before = _position == _history.length ? _draft : _history[_position];
        after = '';
      case Key.enter:
        final message = text;
        if (message.trim().isEmpty) return null;
        _history.add(message);
        clear();
        return message;
      default:
        break;
    }
    return null;
  }
}
