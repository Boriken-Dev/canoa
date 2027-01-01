import 'package:caney_core/chords.dart';
import 'package:caney_core/search.dart';

import 'keys.dart';
import 'pieces.dart';
import 'renderer.dart';
import 'rows.dart';

/// A list for plain lines, answered by a number and Enter: what a `Choice`, a `PickList` and a `CompletionList` are
/// on a screen.
///
/// An item has one number, from 1, on every page and in every search.
final class NumberedList<T> {
  /// [rows] items are a page. [again] is said for a number that is not in the list and for words nothing has.
  NumberedList(List<PickItem<T>> items, {required this.again, this.rows = 20})
    : assert(rows > 0),
      _items = [...items] {
    _all();
  }

  final String again;
  final int rows;
  final _line = InputLine();
  List<PickItem<T>> _items;

  /// The places in [_items] that are listed now.
  List<int> _found = const [];
  var _first = 0, _due = true, _wrong = false;

  /// The items as they are now. They are written again only when a row of them changed.
  set items(List<PickItem<T>> items) {
    final before = _items;
    _items = [...items];
    final same =
        before.length == items.length &&
        before.indexed.every(
          (one) =>
              one.$2.label == items[one.$1].label &&
              one.$2.detail == items[one.$1].detail &&
              one.$2.group == items[one.$1].group,
        );
    if (!same) _all();
  }

  void _all() {
    _found = [for (var i = 0; i < _items.length; i++) i];
    _first = 0;
    _due = true;
  }

  /// The item whose number Enter confirms, on this page or not, otherwise null.
  ///
  /// Enter after words lists the items that have them, and Enter alone the next page, or the first after the last.
  PickItem<T>? press(Stroke stroke) {
    if (stroke.chord != const Chord('Enter')) {
      _line.press(stroke);
      return null;
    }
    final typed = _line.text.trim();
    _line.clear();
    if (typed.isEmpty) {
      _first = _first + rows < _found.length ? _first + rows : 0;
      _due = true;
    } else if (RegExp(r'^[+-]?\d+$').hasMatch(typed)) {
      final number = int.tryParse(typed) ?? 0;
      if (number > 0 && number <= _items.length) return _items[number - 1];
      _wrong = true;
    } else {
      final found = SearchWords(typed).best(
        _items.indexed,
        label: (one) => one.$2.label,
        also: (one) => '${one.$2.detail} ${one.$2.keywords.join(' ')}',
      );
      if (found.isEmpty) {
        _wrong = true;
      } else {
        _found = [for (final (index, _) in found) index]..sort();
        _first = 0;
        _due = true;
      }
    }
    return null;
  }

  /// The lines not handed out yet, for the finished lines of a frame: each page once, then nothing until [press] or
  /// [items] gives more to say.
  List<Line> unwritten() {
    final page = _due ? _found.skip(_first).take(rows).toList() : const <int>[];
    final lines = <Line>[
      if (_wrong) [Span(again)],
      for (final (row, index) in page.indexed) ...[
        if (_items[index].group case final group?
            when row == 0 || _items[page[row - 1]].group != group)
          [Span(unbroken(group), Style.bold)],
        [
          Span(
            unbroken(
              '${index + 1}  ${_items[index].label}'
              '${_items[index].detail.isEmpty ? '' : '  ${_items[index].detail}'}',
            ),
          ),
        ],
      ],
      if (page.isNotEmpty && page.length < _found.length)
        [Span('${_first + 1}-${_first + page.length} / ${_found.length}')],
    ];
    _due = false;
    _wrong = false;
    return lines;
  }
}
