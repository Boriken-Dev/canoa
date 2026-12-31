import 'package:caney_core/chords.dart';
import 'package:caney_core/search.dart';

import 'keys.dart';
import 'pieces.dart';
import 'renderer.dart';

/// One thing to pick in a [PickList].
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

/// A long list narrowed by typing: the rules of caney's command palette, on a few rows of a terminal.
///
/// Up and Down move the mark, from the last to the first too, Page Up and Page Down by the rows shown. Enter picks.
/// Everything else edits the text looked for.
final class PickList<T> {
  /// The mark begins on [at] where it is among the [items], and on the first otherwise. [nothing] is written when no
  /// item has the words typed.
  PickList(
    List<PickItem<T>> items, {
    String prompt = '',
    this.nothing = '',
    T? at,
  }) : _items = [...items],
       _query = InputLine(prompt: prompt) {
    _narrow(at);
  }

  final String nothing;
  final InputLine _query;
  List<PickItem<T>> _items;
  List<PickItem<T>> _found = const [];
  int _marked = 0, _top = 0, _page = 1;

  String get query => _query.text;

  /// The items as they are now. The mark stays on its value while that is still found.
  set items(List<PickItem<T>> items) {
    final kept = marked?.value;
    _items = [...items];
    _narrow(kept);
  }

  /// What Enter would pick, or null when nothing is found.
  PickItem<T>? get marked => _found.isEmpty ? null : _found[_marked];

  /// The item picked when [stroke] is Enter, otherwise null.
  PickItem<T>? press(Stroke stroke) {
    final last = _found.length - 1;
    switch (stroke.chord) {
      case const Chord('Enter'):
        return marked;
      case const Chord('Up'):
        _marked = _marked > 0 ? _marked - 1 : (last < 0 ? 0 : last);
      case const Chord('Down'):
        _marked = _marked < last ? _marked + 1 : 0;
      case const Chord('PageUp'):
        _marked = (_marked - _page).clamp(0, last < 0 ? 0 : last);
      case const Chord('PageDown'):
        _marked = (_marked + _page).clamp(0, last < 0 ? 0 : last);
      case Chord(key: 'Enter' || 'Tab'):
        break;
      default:
        final before = query;
        _query.press(
          stroke.chord != null
              ? stroke
              : Stroke.typed(stroke.text.replaceAll(RegExp(r'\s'), ' ')),
        );
        if (query != before) _narrow(null);
    }
    return null;
  }

  void _narrow(T? kept) {
    _found = inGroups(
      SearchWords(query).best(
        _items,
        label: (item) => item.label,
        also: (item) => '${item.detail} ${item.keywords.join(' ')}',
      ),
      (item) => item.group,
    );
    final at = kept == null
        ? -1
        : _found.indexWhere((item) => item.value == kept);
    _marked = at < 0 ? 0 : at;
  }

  /// The text looked for, then at most [rows] rows of the list with its headings, the marked one among them, each on
  /// one row of [columns]. When not all fit, a last row says which are shown: `3-9 / 40`.
  List<Line> lines({required int columns, int rows = 10}) {
    if (_found.isEmpty) {
      return [
        ..._query.lines(),
        if (nothing.isNotEmpty) [Span(oneRow(nothing, columns))],
      ];
    }
    // The place of an item, or null and its heading.
    final all = <(int?, String)>[];
    var mark = 0;
    for (final (index, item) in _found.indexed) {
      if (item.group != null &&
          (index == 0 || _found[index - 1].group != item.group)) {
        all.add((null, item.group!));
      }
      if (index == _marked) mark = all.length;
      all.add((
        index,
        item.detail.isEmpty ? item.label : '${item.label}  ${item.detail}',
      ));
    }
    final cut = all.length > rows;
    final room = cut && rows > 1 ? rows - 1 : (rows < 1 ? 1 : rows);
    // The heading over the marked row is shown with it.
    final first = mark > 0 && all[mark - 1].$1 == null && room > 1
        ? mark - 1
        : mark;
    if (_top > first) _top = first;
    if (_top <= mark - room) _top = mark - room + 1;
    final furthest = all.length > room ? all.length - room : 0;
    if (_top > furthest) _top = furthest;
    final shown = all.skip(_top).take(room).toList();
    final places = [for (final (place, _) in shown) ?place];
    _page = places.length;
    return [
      ..._query.lines(),
      for (final (place, text) in shown)
        [
          if (place == null)
            Span(oneRow(text, columns), Style.bold)
          else
            Span(
              oneRow('${place == _marked ? '> ' : '  '}$text', columns),
              place == _marked ? Style.cursor : Style.normal,
            ),
        ],
      if (cut && rows > 1)
        [
          Span(
            oneRow(
              '  ${places.first + 1}-${places.last + 1} / ${_found.length}',
              columns,
            ),
          ),
        ],
    ];
  }
}
