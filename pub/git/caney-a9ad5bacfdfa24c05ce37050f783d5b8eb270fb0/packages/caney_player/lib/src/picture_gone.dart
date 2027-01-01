/// How far past the end of what is read, in seconds, before the picture is taken to stand: less may be the last
/// picture's own time, or a piece a moment late.
const _past = 0.5;

/// Whether a picture stands while its sound goes on, in an element fed piece by piece.
///
/// Such an element's [read] stretches, in seconds, hold what has both picture and sound, so a place it plays past them
/// has the sound alone. Frames are not counted: a hidden page draws none, and a still picture has few. [stood] is the
/// answer of the look before: what stood does so until [at] is read again, though the stretch before it was let go of.
bool pictureGone({
  required double at,
  required List<(double, double)> read,
  required bool stood,
  required bool paused,
  required bool seeking,
  required bool ended,
}) {
  if (paused || seeking || ended) return false;
  double? last;
  for (final (from, to) in read) {
    if (from - 0.1 <= at && at <= to + 0.1) return false;
    if (to < at && (last == null || to > last)) last = to;
  }
  // Nothing read before the place is no sign, as at a start.
  return stood || last != null && at - last > _past;
}
