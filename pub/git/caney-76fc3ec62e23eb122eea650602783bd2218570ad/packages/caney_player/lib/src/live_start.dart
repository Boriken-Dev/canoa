import 'dart:math' as math;

/// When a live item that comes in pieces, each sent as it is made, may begin without standing for one that is late.
///
/// It stands when it is nearer now than one piece's length and that piece's lateness. Both sides are read off the
/// element alone, so that no clock of the server's enters: what it had past the position when a piece came, and the time
/// since then, is how much nearer now than that the picture is.
final class LiveStart {
  /// What is waited for over the latest piece seen, in seconds: the next may be later, and a decoder shows its last
  /// pictures only once more has come.
  static const margin = 0.2;

  /// Growth this close together is one piece: its picture and its sound are appended apart.
  static const _together = 0.1;

  /// Where the element's buffer ends, in the item's seconds, and when it last grew.
  double _end = double.negativeInfinity, _grew = double.negativeInfinity;

  /// How long after its end the latest piece came, by [saw]'s clock, and the worst of those before it but the first.
  double? _latest, _worst;

  /// The pieces that have come.
  var _pieces = 0;

  /// The element's buffer ends at [end], in the item's seconds, at [now], in seconds by a clock that only goes on.
  /// Asked often enough to say when a piece came.
  void saw(double now, double end) {
    if (!(end > _end + 0.001)) return;
    if (now - _grew > _together) {
      // The first was made before it was asked for, maybe long before: it counts until another has come.
      if (_pieces > 1) _worst = math.max(_worst ?? _latest!, _latest!);
      _pieces++;
    }
    _latest = now - end;
    _end = end;
    _grew = now;
  }

  /// Whether to begin at [now], at [position] with [inHand] seconds past it. [piece]: one piece's length in seconds,
  /// null where not known. [behind]: how far behind now the position is, null where not known, and [delay] the most it
  /// is waited to be.
  bool mayBegin({
    required double now,
    required double position,
    required double inHand,
    required double delay,
    double? behind,
    double? piece,
  }) {
    if (!(inHand > 0)) return false;
    if (behind != null && behind >= delay - 0.05) return true;
    final latest = _latest;
    if (piece == null || latest == null) return false;
    final late = math.max(_worst ?? latest, latest);
    return now - late - position >= piece + margin;
  }
}
