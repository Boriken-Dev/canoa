import 'dart:async';
import 'dart:convert';

import 'package:caney_core/chords.dart';
import 'package:caney_tui/caney_tui.dart';
import 'package:test/test.dart';

Future<List<Stroke>> decode(String text) =>
    strokes(Stream<List<int>>.value(utf8.encode(text))).toList();

void main() {
  test('bytes become strokes', () async {
    final bytes = StringBuffer()
      ..write('k')
      ..write('\x00')
      ..write('\x01')
      ..write('\x03')
      ..write('\x04')
      ..write('\x08')
      ..write('\t')
      ..write('\n')
      ..write('\r\n')
      ..write('\x1a')
      ..write('\x1b[A')
      ..write('\x1b[B')
      ..write('\x1b[C')
      ..write('\x1b[D')
      ..write('\x1b[H')
      ..write('\x1b[F')
      ..write('\x1bOA')
      ..write('\x1b[1~')
      ..write('\x1b[3~')
      ..write('\x1b[5~')
      ..write('\x1b[6~')
      ..write('\x1b[Z')
      ..write('\x1bOP')
      ..write('\x1b[15~')
      ..write('\x1b[17~')
      ..write('\x1b[24~')
      ..write('\x1b[1;2A')
      ..write('\x1b[1;3A')
      ..write('\x1b[1;5D')
      ..write('\x1b[1;3C')
      ..write('\x1b[1;9H')
      ..write('\x1b[1;6F')
      ..write('\x1b[3;2~')
      ..write('\x1b[5;5~')
      ..write('\x1b[6;3~')
      ..write('\x1b[13u')
      ..write('\x1b[13;1u')
      ..write('\x1b[13;2u')
      ..write('\x1b[13;2:1u')
      ..write('\x1b[13;3u')
      ..write('\x1b[13;2:3u')
      ..write('\x1b[13;2:2u')
      ..write('\x1b[27;2;13~')
      ..write('\x1b[27;3;13~')
      ..write('\x1b[27;5:3;107~')
      ..write('\x1b[27;5;107:3~')
      ..write('\x1b[107;5u')
      ..write('\x1b[107;5:2u')
      ..write('\x1b[44u')
      ..write('\x1b[32u')
      ..write('\x1b[57349u')
      ..write('\x1b[57364u')
      ..write('\x1ba')
      ..write('\x1bb')
      ..write('\x1bf')
      ..write('\x1b\r')
      ..write('界');
    expect(await decode(bytes.toString()), [
      const Stroke.typed('k'),
      const Stroke.chord(Chord('Space', control: true)),
      const Stroke.chord(Chord('A', control: true)),
      const Stroke.chord(Chord('C', control: true)),
      const Stroke.chord(Chord('D', control: true)),
      const Stroke.chord(Chord('Backspace')),
      const Stroke.chord(Chord('Tab')),
      const Stroke.chord(Chord('Enter')),
      const Stroke.chord(Chord('Enter')),
      const Stroke.chord(Chord('Z', control: true)),
      const Stroke.chord(Chord('Up')),
      const Stroke.chord(Chord('Down')),
      const Stroke.chord(Chord('Right')),
      const Stroke.chord(Chord('Left')),
      const Stroke.chord(Chord('Home')),
      const Stroke.chord(Chord('End')),
      const Stroke.chord(Chord('Up')),
      const Stroke.chord(Chord('Home')),
      const Stroke.chord(Chord('Delete')),
      const Stroke.chord(Chord('PageUp')),
      const Stroke.chord(Chord('PageDown')),
      const Stroke.chord(Chord('Tab', shift: true)),
      const Stroke.chord(Chord('F1')),
      const Stroke.chord(Chord('F5')),
      const Stroke.chord(Chord('F6')),
      const Stroke.chord(Chord('F12')),
      const Stroke.chord(Chord('Up', shift: true)),
      const Stroke.chord(Chord('Up', alt: true)),
      const Stroke.chord(Chord('Left', control: true)),
      const Stroke.chord(Chord('Right', alt: true)),
      const Stroke.chord(Chord('Home', meta: true)),
      const Stroke.chord(Chord('End', control: true, shift: true)),
      const Stroke.chord(Chord('Delete', shift: true)),
      const Stroke.chord(Chord('PageUp', control: true)),
      const Stroke.chord(Chord('PageDown', alt: true)),
      const Stroke.chord(Chord('Enter')),
      const Stroke.chord(Chord('Enter')),
      const Stroke.chord(Chord('Enter', shift: true)),
      const Stroke.chord(Chord('Enter', shift: true)),
      const Stroke.chord(Chord('Enter', alt: true)),
      const Stroke.chord(Chord('Enter', shift: true)),
      const Stroke.chord(Chord('Enter', shift: true)),
      const Stroke.chord(Chord('Enter', alt: true)),
      const Stroke.chord(Chord('K', control: true)),
      const Stroke.chord(Chord('K', control: true)),
      const Stroke.chord(Chord(',')),
      const Stroke.chord(Chord('Space')),
      const Stroke.chord(Chord('Delete')),
      const Stroke.chord(Chord('F1')),
      const Stroke.chord(Chord('A', alt: true)),
      const Stroke.chord(Chord('B', alt: true)),
      const Stroke.chord(Chord('F', alt: true)),
      const Stroke.chord(Chord('Enter', alt: true)),
      const Stroke.typed('界'),
    ]);
  });

  test('a paste is one stroke, and UTF-8 may arrive split', () async {
    final input = StreamController<List<int>>();
    final result = strokes(input.stream).toList();
    for (final byte in utf8.encode(
      '界\x1b[A\x1b[B\x1b[C\x1b[D\x1b[H\x1b[F\x1b[1;5D\x1b[1;5C'
      '\x1b[200~1\r\n\x03\x1b[201~\x1b\r\x1b[13;2u\x03\x04\x1b',
    )) {
      input.add([byte]);
    }
    await Future<void>.delayed(const Duration(milliseconds: 80));
    input.add([13]);
    await input.close();
    final events = await result;
    expect(events, [
      const Stroke.typed('界'),
      const Stroke.chord(Chord('Up')),
      const Stroke.chord(Chord('Down')),
      const Stroke.chord(Chord('Right')),
      const Stroke.chord(Chord('Left')),
      const Stroke.chord(Chord('Home')),
      const Stroke.chord(Chord('End')),
      const Stroke.chord(Chord('Left', control: true)),
      const Stroke.chord(Chord('Right', control: true)),
      const Stroke.pasted('1\n\x03'),
      const Stroke.chord(Chord('Enter', alt: true)),
      const Stroke.chord(Chord('Enter', shift: true)),
      const Stroke.chord(Chord('C', control: true)),
      const Stroke.chord(Chord('D', control: true)),
      const Stroke.chord(Chord('Esc')),
      const Stroke.chord(Chord('Enter')),
    ]);
  });

  test('bracketed input stays literal across escape and UTF-8', () async {
    expect(await decode('\x1b[200~1\r界\x1b[A\x1b[201~'), [
      const Stroke.pasted('1\n界\x1b[A'),
    ]);
  });

  test('a lone Escape waits, and an unfinished sequence is dropped', () async {
    final input = StreamController<List<int>>();
    final result = strokes(input.stream).toList();
    input.add([0x1b]);
    await Future<void>.delayed(const Duration(milliseconds: 80));
    input.add(utf8.encode('\x1b['));
    await Future<void>.delayed(const Duration(milliseconds: 150));
    input.add(utf8.encode('z'));
    await input.close();
    expect(await result, [
      const Stroke.chord(Chord('Esc')),
      const Stroke.typed('z'),
    ]);
  });

  test('closing on a lone Escape emits it', () async {
    final input = StreamController<List<int>>();
    final result = strokes(input.stream).toList();
    input.add([0x1b]);
    await input.close();
    expect(await result, [const Stroke.chord(Chord('Esc'))]);
  });

  test('the focus coming and going is a stroke with nothing typed', () async {
    final found = await decode('a\x1b[O\x1b[Ib');
    expect(found, [
      const Stroke.typed('a'),
      const Stroke.focus(false),
      const Stroke.focus(true),
      const Stroke.typed('b'),
    ]);
    expect(
      [for (final stroke in found) stroke.focus],
      [null, false, true, null],
    );
    expect((found[1].text, found[1].chord), ('', null));
  });

  test('a pause drops a sequence that had begun', () async {
    final input = StreamController<List<int>>();
    final found = <Stroke>[];
    final keys = strokes(input.stream).listen(found.add);
    input.add(utf8.encode('a\x1b[200~half'));
    await Future<void>.delayed(const Duration(milliseconds: 5));
    keys.pause();
    await Future<void>.delayed(const Duration(milliseconds: 5));
    expect(input.isPaused, isTrue);
    keys.resume();
    input.add(utf8.encode('b'));
    await Future<void>.delayed(const Duration(milliseconds: 5));
    expect(found, [const Stroke.typed('a'), const Stroke.typed('b')]);
    await keys.cancel();
  });
}
