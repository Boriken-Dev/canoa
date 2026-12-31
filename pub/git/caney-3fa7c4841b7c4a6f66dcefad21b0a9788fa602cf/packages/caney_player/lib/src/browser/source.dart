import 'dart:math' as math;

import 'package:web/web.dart' as web;

import '../values.dart';
import 'engine_web.dart';
import 'platform_web.dart';

/// What feeds the element of one way: the element itself, or a library.
abstract class Source {
  Source(this.session);

  final BrowserSession session;

  web.HTMLVideoElement get video => session.video;
  PlayerWay get way => session.request.way;

  /// How far behind its newest a live item is wished and the farthest it may be left, in seconds; null: not said.
  /// hls.js ends with an error where the second is not above the first.
  (double, double)? get liveDelay {
    final behind = way.liveEdge?.behind;
    if (behind == null) return null;
    final wished = math.max(0, behind.inMicroseconds / 1e6).toDouble();
    return (wished, math.max(wished * 4, wished + 1));
  }

  /// Gives the element the way; it may fetch a library first.
  Future<void> attach();

  /// Another of the same, for the element that loads again.
  Source anew();

  void destroy();

  bool get isLive;
  Duration? get length =>
      video.duration.isFinite && !isLive ? seconds(video.duration) : null;

  PlayerStretch? seekable();
  List<PlayerTrack> tracks() => const [];
  List<PlayerSize> sizes() => const [];
  PlayerSize? size() => null;
  bool get held => false;
  int? get bitsPerSecond => null;

  /// Four times a second.
  void tick() {}

  /// Moves an opening element on from a place with nothing at it to [at], in seconds.
  void moveTo(double at) => video.currentTime = at;

  /// Whether the cues of [track] are lines of the chosen subtitles.
  bool reads(web.TextTrack track) => track.mode != 'disabled';

  void choose(PlayerTrack track) {}
  void withoutSubtitles() {}
  void hold(String? sizeId) {}

  Map<PlayerDetail, String> details();

  /// The picture stood while the sound went on, and the element never said so: what a library does after a stand.
  void pictureStood() {}

  /// The element itself gave up.
  void elementFailed(web.MediaError error) {}

  /// Whether [address] is at the origin the way's headers go to.
  bool atOrigin(String address) => sameOrigin(address, '${way.address}');

  /// How much must be in hand before a larger size is asked for: [most] that can be, where the item is live or near its end.
  double needed(double most) {
    final wanted = session.aheadToRise.inMicroseconds / 1e6;
    return most < wanted ? most : wanted;
  }
}
