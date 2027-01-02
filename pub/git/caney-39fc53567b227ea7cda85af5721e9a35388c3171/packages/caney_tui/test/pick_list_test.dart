import 'package:caney_core/chords.dart';
import 'package:caney_tui/caney_tui.dart';
import 'package:test/test.dart';

const _down = Stroke.chord(Chord('Down'));
const _up = Stroke.chord(Chord('Up'));
const _enter = Stroke.chord(Chord('Enter'));

List<String> _text(PickList<Object?> list, {int columns = 40, int rows = 10}) =>
    [
      for (final line in list.lines(columns: columns, rows: rows).skip(1))
        line.map((span) => span.text).join(),
    ];

PickList<int> _numbers(int count, {int? at}) => PickList([
  for (var i = 1; i <= count; i++) PickItem(i, label: 'n$i'),
], at: at);

void main() {
  test('typing narrows by every word, and the best label is marked', () {
    final list = PickList([
      const PickItem('a', label: 'Open the camión', keywords: ['truck']),
      const PickItem('b', label: 'Camión', detail: 'red'),
      const PickItem('c', label: 'Close'),
    ], prompt: '/ ');
    expect(list.marked!.value, 'a');
    list.press(const Stroke.typed('camion'));
    expect(_text(list), ['> Camión  red', '  Open the camión']);
    expect(list.lines(columns: 40).first.first.text, '/ camion');
    list.press(const Stroke.pasted('\ntruck'));
    expect(list.query, 'camion truck');
    expect(list.press(_enter)!.value, 'a');
    list.press(const Stroke.chord(Chord('U', control: true)));
    expect(list.query, '');
    expect(_text(list), hasLength(3));
  });

  test('digits are looked for, and nothing found picks nothing', () {
    final list = PickList([
      const PickItem(1, label: 'one'),
    ], nothing: 'Nothing');
    list.press(const Stroke.typed('1'));
    expect(_text(list), ['Nothing']);
    for (final stroke in [
      _up,
      _down,
      const Stroke.chord(Chord('PageUp')),
      const Stroke.chord(Chord('PageDown')),
      _enter,
    ]) {
      expect(list.press(stroke), isNull);
    }
    list.press(const Stroke.chord(Chord('Backspace')));
    expect(list.press(_enter)!.value, 1);
  });

  test('the marked row stays among the rows shown, both ways round', () {
    final list = _numbers(20);
    for (final (stroke, times) in [(_down, 45), (_up, 45)]) {
      for (var i = 0; i < times; i++) {
        list.press(stroke);
        final rows = _text(list, rows: 5);
        expect(rows, hasLength(5));
        expect(rows.where((row) => row.startsWith('> ')), [
          '> n${list.marked!.value}',
        ]);
      }
    }
    expect(_text(_numbers(20, at: 20), rows: 5), [
      '  n17',
      '  n18',
      '  n19',
      '> n20',
      '  17-20 / 20',
    ]);
    expect(_text(_numbers(5), rows: 5), hasLength(5));
    expect(_text(_numbers(5, at: 4), rows: 1), ['> n4']);
  });

  test('a page is the rows shown and stops at the ends', () {
    final list = _numbers(20);
    _text(list, rows: 5);
    list.press(const Stroke.chord(Chord('PageDown')));
    expect(list.marked!.value, 5);
    for (var i = 0; i < 9; i++) {
      list.press(const Stroke.chord(Chord('PageDown')));
    }
    expect(list.marked!.value, 20);
    for (var i = 0; i < 9; i++) {
      list.press(const Stroke.chord(Chord('PageUp')));
    }
    expect(list.marked!.value, 1);
  });

  test('headings are passed over and come into view with their first row', () {
    final list = PickList([
      const PickItem(1, label: 'one', group: 'Low'),
      const PickItem(9, label: 'nine', group: 'High'),
      const PickItem(2, label: 'two', group: 'Low'),
      const PickItem(0, label: 'none'),
    ]);
    expect(_text(list), ['> none', 'Low', '  one', '  two', 'High', '  nine']);
    list.press(_up);
    expect(list.marked!.value, 9);
    expect(_text(list, rows: 3), ['High', '> nine', '  4-4 / 4']);
    list.press(_up);
    list.press(_up);
    expect(_text(list, rows: 3), ['Low', '> one', '  2-2 / 4']);
  });

  test('new items keep the mark on its value', () {
    final list = _numbers(3, at: 2);
    list.items = [
      const PickItem(7, label: 'n7'),
      const PickItem(2, label: 'renamed'),
    ];
    expect(list.marked!.label, 'renamed');
    list.items = [const PickItem(7, label: 'n7')];
    expect(list.marked!.value, 7);
    list.items = [];
    expect(list.marked, isNull);
  });

  test('a row is one row of the terminal', () {
    final list = PickList([
      const PickItem(1, label: 'a\nlong name', detail: 'and more'),
    ]);
    expect(_text(list, columns: 8), ['> a long']);
  });
}
