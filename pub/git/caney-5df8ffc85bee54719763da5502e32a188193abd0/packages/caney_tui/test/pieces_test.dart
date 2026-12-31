import 'package:caney_core/chords.dart';
import 'package:caney_tui/caney_tui.dart';
import 'package:test/test.dart';

String? press(InputLine line, Stroke stroke) => line.press(stroke);

void main() {
  test('a choice moves or confirms, never both, and a whole number counts', () {
    final choice = Choice(['a', 'b', 'c']);
    expect(choice.press(const Stroke.chord(Chord('Enter'))), isNull);
    expect(choice.press(const Stroke.chord(Chord('Down'))), isNull);
    expect(choice.selected, 0);
    expect(choice.press(const Stroke.chord(Chord('Up'))), isNull);
    expect(choice.selected, 2);
    expect(choice.press(const Stroke.typed('12')), isNull);
    expect(choice.selected, 2);
    final many = Choice([for (var i = 0; i < 12; i++) '$i']);
    expect(many.press(const Stroke.typed('12')), isNull);
    expect(many.selected, 11);
    expect(many.press(const Stroke.pasted('1')), isNull);
    expect(many.selected, 11);
    expect(many.press(const Stroke.chord(Chord('1'))), isNull);
    expect(many.selected, 0);
    expect(many.press(const Stroke.chord(Chord('Enter'))), 0);
    final fresh = Choice(['a', 'b', 'c', 'd']);
    for (final stroke in [
      const Stroke.chord(Chord('Enter')),
      const Stroke.typed('1'),
      const Stroke.chord(Chord('Down')),
      const Stroke.pasted('1'),
    ]) {
      for (var i = 0; i < 8; i++) {
        expect(fresh.press(stroke), isNull);
      }
    }
    final shown = Choice(['a', 'b']);
    shown.press(const Stroke.typed('1'));
    expect(shown.lines().first.single.text, '> 1  a');
    expect(shown.lines().first.single.style, Style.cursor);
    expect(shown.lines()[1].single.text, '  2  b');
  });

  test('up from nothing marks the last row', () {
    final choice = Choice(['a', 'b']);
    choice.press(const Stroke.chord(Chord('Up')));
    expect(choice.selected, 1);
    choice.press(const Stroke.chord(Chord('Down')));
    expect(choice.selected, 0);
  });

  test('an input line edits clusters, recalls and breaks the line', () {
    final line = InputLine();
    press(line, const Stroke.typed('a👩🏽‍💻'));
    press(line, const Stroke.chord(Chord('Backspace')));
    press(line, const Stroke.chord(Chord('Enter', shift: true)));
    press(line, const Stroke.pasted('two words'));
    press(line, const Stroke.chord(Chord('Left', control: true)));
    press(line, const Stroke.typed('more '));
    expect(
      press(line, const Stroke.chord(Chord('Enter'))),
      'a\ntwo more words',
    );
    press(line, const Stroke.typed('draft'));
    press(line, const Stroke.chord(Chord('Up')));
    expect(line.text, 'a\ntwo more words');
    press(line, const Stroke.chord(Chord('Down')));
    expect(line.text, 'draft');
    expect(press(line, const Stroke.chord(Chord('Enter'))), 'draft');
    expect(line.text, '');
    press(line, const Stroke.typed('  '));
    expect(press(line, const Stroke.chord(Chord('Enter'))), isNull);
    expect(line.text, '  ');
  });

  test('Enter breaks the line while nothing is to be confirmed', () {
    final line = InputLine();
    const enter = Stroke.chord(Chord('Enter'));
    line.press(const Stroke.typed('ab'));
    line.press(const Stroke.chord(Chord('Left')));
    expect(line.press(enter, confirm: false), isNull);
    expect(line.before, 'a\n');
    expect(line.after, 'b');
    expect(line.press(enter), 'a\nb');
  });

  test('word keys, line keys and a tab', () {
    final given = ['old'];
    final line = InputLine(prompt: '> ', history: given);
    press(line, const Stroke.typed('ab cd'));
    press(line, const Stroke.chord(Chord('A', control: true)));
    expect(line.before, '');
    expect(line.after, 'ab cd');
    press(line, const Stroke.chord(Chord('E', control: true)));
    expect(line.before, 'ab cd');
    press(line, const Stroke.chord(Chord('B', alt: true)));
    expect(line.before, 'ab ');
    expect(line.after, 'cd');
    press(line, const Stroke.chord(Chord('F', alt: true)));
    expect(line.text, 'ab cd');
    press(line, const Stroke.chord(Chord('W', control: true)));
    expect(line.text, 'ab ');
    press(line, const Stroke.chord(Chord('U', control: true)));
    expect(line.before, '');
    press(line, const Stroke.typed('xy'));
    press(line, const Stroke.chord(Chord('Left')));
    press(line, const Stroke.chord(Chord('K', control: true)));
    expect(line.text, 'x');
    press(line, const Stroke.chord(Chord('Tab')));
    expect(line.text, 'x\t');
    press(line, const Stroke.chord(Chord('Enter', alt: true)));
    expect(press(line, const Stroke.chord(Chord('Enter'))), 'x\t\n');
    expect(given, ['old']);
    press(line, const Stroke.chord(Chord('Up')));
    expect(line.text, 'x\t\n');
    press(line, const Stroke.chord(Chord('Up')));
    expect(line.text, 'old');
    line.clear();
    expect(line.text, '');
    final rows = line.lines().single;
    expect(rows.first.text, '> ');
    expect(rows[1].text, ' ');
    expect(rows[1].style, Style.cursor);
  });
}
