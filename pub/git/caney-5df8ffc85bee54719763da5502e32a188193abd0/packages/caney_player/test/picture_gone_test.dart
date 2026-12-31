import 'package:caney_player/src/picture_gone.dart';
import 'package:flutter_test/flutter_test.dart';

bool gone(
  double at, {
  List<(double, double)> read = const [(0, 4)],
  bool stood = false,
  bool paused = false,
  bool seeking = false,
  bool ended = false,
}) => pictureGone(
  at: at,
  read: read,
  stood: stood,
  paused: paused,
  seeking: seeking,
  ended: ended,
);

void main() {
  test('a place played past what is read has no picture', () {
    expect(gone(4.6), isTrue);
    expect(gone(12, read: [(0, 4), (20, 24)]), isTrue);
  });

  test('a place that is read, or a moment past it, says nothing', () {
    expect(gone(0), isFalse);
    expect(gone(3.9), isFalse);
    expect(gone(4.4), isFalse);
    expect(gone(12, read: [(0, 4), (8, 16)]), isFalse);
  });

  test('nothing read before the place is no sign', () {
    expect(gone(0, read: []), isFalse);
    expect(gone(4, read: [(10, 14)]), isFalse);
  });

  test('what stood does so until the place is read again', () {
    expect(gone(30, read: [], stood: true), isTrue);
    // Late pieces that have not caught up with the place.
    expect(gone(9, read: [(0, 8.8)], stood: true), isTrue);
    expect(gone(9, read: [(0, 12)], stood: true), isFalse);
  });

  test('paused, seeking and ended are no stand', () {
    expect(gone(9, stood: true, paused: true), isFalse);
    expect(gone(9, stood: true, seeking: true), isFalse);
    expect(gone(9, stood: true, ended: true), isFalse);
  });
}
