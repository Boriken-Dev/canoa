import 'package:caney_core/chords.dart';

import 'keys.dart';
import 'renderer.dart';
import 'rows.dart';

/// What may complete the word being written, such as a command or a file name, under an `InputLine`.
///
/// It neither reads the line nor looks anything up: the program [offer]s what it found, as late as it likes.
final class CompletionList<T> {
  final _window = RowWindow();
  String? _token, _closed;
  List<PickItem<T>> _items = const [];
  int _marked = 0, _more = 0;
  var _moved = false;

  /// The [items] for [token], the word being written, in the order shown. [more] is how many were left out. A null
  /// [token] is no word to complete.
  ///
  /// The mark stays on its value while that is still offered, if the person moved it or [token] is the same, and
  /// goes to the first otherwise.
  void offer(
    String? token, [
    List<PickItem<T>> items = const [],
    int more = 0,
  ]) {
    final keep = _items.isNotEmpty && (_moved || token == _token);
    final at = keep
        ? items.indexWhere((item) => item.value == _items[_marked].value)
        : -1;
    if (token != _closed) _closed = null;
    _token = token;
    _items = token == null ? const [] : [...items];
    _more = more;
    _marked = at < 0 || token == null ? 0 : at;
    _moved = _moved && at >= 0 && token != null;
  }

  /// Whether rows are shown: something is offered, and Escape has not closed it for this word.
  bool get open => _items.isNotEmpty && _closed == null;

  /// What Tab would accept, or null when not [open].
  PickItem<T>? get marked => open ? _items[_marked] : null;

  /// While [open], Up and Down move the mark, Tab accepts the marked one and Escape closes the list until the word
  /// changes. Any other stroke, Enter too, and every stroke while closed, is not `used`: it is the line's.
  ({bool used, PickItem<T>? accepted}) press(Stroke stroke) {
    const unused = (used: false, accepted: null);
    if (!open) return unused;
    switch (stroke.chord) {
      case const Chord('Up'):
        _marked = (_marked - 1) % _items.length;
        _moved = true;
      case const Chord('Down'):
        _marked = (_marked + 1) % _items.length;
        _moved = true;
      case const Chord('Tab'):
        final accepted = marked;
        offer(null);
        return (used: true, accepted: accepted);
      case const Chord('Esc'):
        _closed = _token;
      default:
        return unused;
    }
    return (used: true, accepted: null);
  }

  /// At most [rows] rows, each on one row of [columns], and none when not [open].
  List<Line> lines({required int columns, int rows = 8}) => open
      ? _window.lines(
          _items,
          _marked,
          columns: columns,
          rows: rows,
          more: _more,
          aligned: true,
        )
      : const [];
}
