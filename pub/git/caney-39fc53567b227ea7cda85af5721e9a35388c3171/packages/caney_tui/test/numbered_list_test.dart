import 'package:caney_core/chords.dart';
import 'package:caney_tui/caney_tui.dart';
import 'package:test/test.dart';

List<String> _text(NumberedList<Object?> list) => [
  for (final line in list.unwritten()) line.map((span) => span.text).join(),
];

PickItem<T>? _answer<T>(NumberedList<T> list, String text) {
  if (text.isNotEmpty) expect(list.press(Stroke.typed(text)), isNull);
  return list.press(const Stroke.chord(Chord('Enter')));
}

NumberedList<int> _numbers(int count, {int rows = 20}) => NumberedList(
  [for (var i = 1; i <= count; i++) PickItem(i * 10, label: 'n$i')],
  again: 'No such number',
  rows: rows,
);

void main() {
  test('rows are written once, and a number answers', () {
    final list = NumberedList(const [
      PickItem('y', label: 'Yes', detail: 'once'),
      PickItem('n', label: 'No\nnever'),
    ], again: 'No such number');
    expect(_text(list), ['1  Yes  once', '2  No never']);
    expect(_text(list), isEmpty);
    expect(_answer(list, ' 2 ')!.value, 'n');
  });

  test('a number out of range is said, and the question stays', () {
    final list = _numbers(3);
    _text(list);
    for (final wrong in ['0', '4', '-1', '99999999999999999999999']) {
      expect(_answer(list, wrong), isNull);
      expect(_text(list), ['No such number']);
      expect(_text(list), isEmpty);
    }
    expect(_answer(list, '3')!.value, 30);
  });

  test('numbers are the same on every page', () {
    final list = _numbers(5, rows: 2);
    expect(_text(list), ['1  n1', '2  n2', '1-2 / 5']);
    expect(_answer(list, ''), isNull);
    expect(_text(list), ['3  n3', '4  n4', '3-4 / 5']);
    _answer(list, '');
    expect(_text(list), ['5  n5', '5-5 / 5']);
    expect(_answer(list, '1')!.value, 10);
    _answer(list, '');
    expect(_text(list).first, '1  n1');
  });

  test('words list what has them, under the same numbers', () {
    final list = NumberedList(const [
      PickItem(1, label: 'red', group: 'Warm'),
      PickItem(2, label: 'blue', group: 'Cold'),
      PickItem(3, label: 'dark blue', group: 'Cold'),
    ], again: 'No such number');
    expect(_text(list), ['Warm', '1  red', 'Cold', '2  blue', '3  dark blue']);
    expect(_answer(list, 'blue'), isNull);
    expect(_text(list), ['Cold', '2  blue', '3  dark blue']);
    expect(_answer(list, 'green'), isNull);
    expect(_text(list), ['No such number']);
    expect(_answer(list, '3')!.value, 3);
  });

  test('new items are written only when a row changed', () {
    final list = _numbers(2);
    _text(list);
    list.items = const [PickItem(7, label: 'n1'), PickItem(8, label: 'n2')];
    expect(_text(list), isEmpty);
    expect(_answer(list, '1')!.value, 7);
    list.items = const [PickItem(7, label: 'n1')];
    expect(_text(list), ['1  n1']);
  });
}
