import 'renderer.dart';
import 'rows.dart';

/// One part of a [statusLine].
final class StatusPart {
  const StatusPart(this.text, {this.style = Style.normal, this.priority = 0});

  final String text;
  final Style style;

  /// The part with the lowest goes first when not all fit.
  final int priority;
}

/// The [parts] on one row of [columns], in order, ` · ` between them. No line when none has text.
///
/// When they do not fit, the part of the lowest priority is left out, the later one of equals, until they do. The last
/// one left is cut.
List<Line> statusLine(Iterable<StatusPart> parts, {required int columns}) {
  const between = ' · ';
  final left = [
    for (final part in parts)
      if (unbroken(part.text).trim() case final text when text.isNotEmpty)
        (text: text, width: widthOf(text), part: part),
  ];
  if (left.isEmpty) return const [];
  int width() => left.fold(
    (left.length - 1) * between.length,
    (sum, one) => sum + one.width,
  );
  while (left.length > 1 && width() > columns) {
    var least = 0;
    for (final (index, one) in left.indexed) {
      if (one.part.priority <= left[least].part.priority) least = index;
    }
    left.removeAt(least);
  }
  return [
    [
      for (final (index, one) in left.indexed) ...[
        if (index > 0) const Span(between, Style.dim),
        Span(oneRow(one.text, columns), one.part.style),
      ],
    ],
  ];
}
