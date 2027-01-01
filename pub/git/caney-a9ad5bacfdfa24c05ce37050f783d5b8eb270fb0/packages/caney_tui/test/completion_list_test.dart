import 'package:caney_core/chords.dart';
import 'package:caney_tui/caney_tui.dart';
import 'package:test/test.dart';

const _down = Stroke.chord(Chord('Down'));
const _up = Stroke.chord(Chord('Up'));
const _tab = Stroke.chord(Chord('Tab'));
const _esc = Stroke.chord(Chord('Esc'));
const _enter = Stroke.chord(Chord('Enter'));

List<PickItem<String>> _items(List<String> names) => [
  for (final name in names) PickItem('$name ', label: name),
];

List<String> _text(
  CompletionList<String> list, {
  int columns = 40,
  int rows = 8,
}) => [
  for (final line in list.lines(columns: columns, rows: rows))
    line.map((span) => span.text).join(),
];

void main() {
  test('the arrows move, Tab accepts, and the word is replaced', () {
    final line = InputLine()..before = 'see /m';
    final list = CompletionList<String>()
      ..offer('/m', _items(['/mode', '/model']));
    expect(_text(list), ['> /mode', '  /model']);
    expect(list.press(_up), (used: true, accepted: null));
    expect(list.marked!.label, '/model');
    final (:used, :accepted) = list.press(_tab);
    expect(used, isTrue);
    line.replaceFrom(4, accepted!.value);
    expect(line.text, 'see /model ');
    expect(list.open, isFalse);
    expect(_text(list), isEmpty);
  });

  test('a stroke that is not the list\'s is not used', () {
    final list = CompletionList<String>()..offer('/m', _items(['/mode']));
    for (final stroke in const [
      _enter,
      Stroke.typed('o'),
      Stroke.pasted('o'),
      Stroke.focus(true),
      Stroke.chord(Chord('Tab', shift: true)),
    ]) {
      expect(list.press(stroke), (used: false, accepted: null));
    }
    list.offer('/x');
    for (final stroke in const [_up, _down, _tab, _esc, _enter]) {
      expect(list.press(stroke), (used: false, accepted: null));
    }
  });

  test('Escape closes it until the word changes', () {
    final list = CompletionList<String>()..offer('/m', _items(['/mode']));
    expect(list.press(_esc).used, isTrue);
    expect(list.press(_esc).used, isFalse);
    expect(list.press(_tab).used, isFalse);
    list.offer('/m', _items(['/mode', '/model']));
    expect(list.open, isFalse);
    expect(list.marked, isNull);
    list.offer('/mo', _items(['/mode']));
    expect(list.open, isTrue);
  });

  test('the mark stays on its value while that is offered', () {
    final list = CompletionList<String>()..offer('@r', _items(['b', 'c']));
    list.offer('@r', _items(['a', 'b', 'c']));
    expect(list.marked!.label, 'b');
    list.offer('@re', _items(['a', 'b', 'c']));
    expect(list.marked!.label, 'a', reason: 'not moved, and another word');
    list.press(_down);
    list.offer('@rea', _items(['c', 'b']));
    expect(list.marked!.label, 'b', reason: 'moved there');
    list.offer('@read', _items(['c']));
    expect(list.marked!.label, 'c');
    list.offer(null);
    list.offer('@r', _items(['a', 'b']));
    expect(list.marked!.label, 'a');
  });

  test('details share a column, and the last row counts what was left out', () {
    final list = CompletionList<String>()
      ..offer('/', const [
        PickItem('a', label: '/a', detail: 'first'),
        PickItem('b', label: '/long', detail: 'second one'),
        PickItem('c', label: '/c'),
      ], 9);
    expect(_text(list), [
      '> /a     first',
      '  /long  second one',
      '  /c',
      '  1-3 / 12',
    ]);
    expect(_text(list, columns: 12), [
      '> /a     fir',
      '  /long  sec',
      '  /c',
      '  1-3 / 12',
    ]);
    list.press(_up);
    expect(_text(list, rows: 2), ['> /c', '  3-3 / 12']);
    expect(list.lines(columns: 40)[1].last.style, Style.dim);
    expect(list.lines(columns: 40)[2].single.style, Style.cursor);
  });
}
