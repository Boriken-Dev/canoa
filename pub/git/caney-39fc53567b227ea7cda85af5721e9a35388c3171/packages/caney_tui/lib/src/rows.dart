import 'dart:math';

import 'package:characters/characters.dart';

import 'renderer.dart';

/// One thing to pick in a `PickList`, a `CompletionList` or a `NumberedList`.
final class PickItem<T> {
  const PickItem(
    this.value, {
    required this.label,
    this.detail = '',
    this.keywords = const [],
    this.group,
  });

  final T value;
  final String label;

  /// Written after the label, and searched.
  final String detail;

  /// Searched, never shown.
  final List<String> keywords;

  /// The heading it is listed under.
  final String? group;
}

/// [text] with its tabs and line ends as spaces, at any length.
String unbroken(String text) => oneRow(text, 0x7fffffff);

/// The columns [text] takes on one row.
int widthOf(String text) =>
    unbroken(text).characters.fold(0, (sum, cluster) => sum + cells(cluster));

/// The part of a list that is on the screen: it follows the marked row.
final class RowWindow {
  var _top = 0;

  /// The items drawn last.
  int page = 1;

  /// At most [rows] rows, the one at [marked] among them. When not all fit, or [more] were left out of [items], the
  /// last row says which are shown. With [aligned] the details begin in one column.
  List<Line> lines(
    List<PickItem<Object?>> items,
    int marked, {
    required int columns,
    required int rows,
    int more = 0,
    bool aligned = false,
  }) {
    // The place of an item, or null and its heading.
    final all = <(int?, String)>[];
    var mark = 0;
    for (final (index, item) in items.indexed) {
      if (item.group != null &&
          (index == 0 || items[index - 1].group != item.group)) {
        all.add((null, item.group!));
      }
      if (index == marked) mark = all.length;
      all.add((index, item.label));
    }
    final cut = all.length > rows || more > 0;
    final room = cut && rows > 1 ? rows - 1 : max(1, rows);
    // The heading over the marked row is shown with it.
    final first = mark > 0 && all[mark - 1].$1 == null && room > 1
        ? mark - 1
        : mark;
    if (_top > first) _top = first;
    if (_top <= mark - room) _top = mark - room + 1;
    _top = min(_top, max(0, all.length - room));
    final shown = all.skip(_top).take(room).toList();
    final places = [for (final (place, _) in shown) ?place];
    page = places.length;
    var column = 0;
    if (aligned) {
      for (final item in items) {
        final width = widthOf(item.label);
        if (width <= columns ~/ 2) column = max(column, width);
      }
    }
    return [
      for (final (place, text) in shown)
        if (place == null)
          [Span(oneRow(text, columns), Style.bold)]
        else
          _row(items[place], place == marked, columns, column),
      if (cut && rows > 1)
        [
          Span(
            oneRow(
              '  ${places.first + 1}-${places.last + 1} / ${items.length + more}',
              columns,
            ),
          ),
        ],
    ];
  }

  Line _row(PickItem<Object?> item, bool marked, int columns, int column) {
    final gap = ' ' * max(0, column - widthOf(item.label));
    final label = oneRow('${marked ? '> ' : '  '}${item.label}', columns);
    final detail = item.detail.isEmpty
        ? ''
        : oneRow('$gap  ${item.detail}', columns - widthOf(label));
    return [
      Span(label, marked ? Style.cursor : Style.normal),
      if (detail.isNotEmpty) Span(detail, marked ? Style.cursor : Style.dim),
    ];
  }
}
