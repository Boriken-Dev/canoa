import 'dart:async';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';

import 'package:web/web.dart' as web;

import '../values.dart';
import 'engine_web.dart';
import 'source.dart';

/// A file or a stream that never ends, read by the element itself.
final class ElementSource extends Source {
  ElementSource(super.session);

  bool _placed = false;

  /// The seconds in hand a live stream begins with: about two, which what arrives does not add up to exactly.
  static const _inHand = 1.9;

  /// The longest its picture stands for them: a source that sends no faster than it plays takes that long to give them.
  static const _longest = Duration(seconds: 3);

  @override
  Future<void> attach() {
    session.listen(video, 'loadedmetadata', (_) => _place());
    video
      ..src = way.address.toString()
      ..load();
    // A picture begun on its first bytes has nothing in hand, and stands at once. Sound alone is not kept: waiting
    // saved it little or no standing, and could cost seconds.
    if (way.packaging == Packaging.stream && session.request.hasPicture) {
      session.waitFor(
        () => _soundAlone || _allIn || session.ahead >= _inHand,
        atMost: _longest,
      );
    }
    unawaited(session.begin());
    return Future.value();
  }

  /// Whether the element has found no picture in what it reads.
  bool get _soundAlone => video.readyState >= 1 && video.videoWidth == 0;

  /// Whether the stream has ended and the element has all of it: there is nothing more to wait for.
  bool get _allIn =>
      video.duration.isFinite &&
      session.ahead >= video.duration - video.currentTime - 0.1;

  void _place() {
    final start = session.startAt;
    if (_placed || start == null || (isLive && session.request.carried)) return;
    _placed = true;
    video.currentTime = start.inMicroseconds / 1e6;
  }

  @override
  Source anew() => ElementSource(session);

  @override
  void destroy() {}

  @override
  bool get isLive => video.duration == double.infinity;

  @override
  PlayerStretch? seekable() {
    final length = video.duration;
    if (length.isFinite && length > 0) {
      return PlayerStretch(Duration.zero, seconds(length));
    }
    final ranges = video.seekable;
    if (ranges.length == 0) return null;
    final from = ranges.start(0);
    final to = ranges.end(ranges.length - 1);
    return to.isFinite && to > from
        ? PlayerStretch(seconds(from), seconds(to))
        : null;
  }

  /// Sound tracks, where a browser lists them (Safari), and text tracks of the item's own.
  List<JSObject> _audio() {
    final list = (video as JSObject)['audioTracks'];
    if (list == null) return const [];
    final object = list as JSObject;
    final length = (object['length']! as JSNumber).toDartInt;
    return [for (var i = 0; i < length; i++) object.getProperty(i.toJS)];
  }

  List<web.TextTrack> _text() {
    final list = video.textTracks;
    return [
      for (var i = 0; i < list.length; i++)
        if ((list[i].kind == 'subtitles' || list[i].kind == 'captions') &&
            !session.left.contains(list[i]))
          list[i],
    ];
  }

  static String? _words(JSAny? value) {
    final text = (value as JSString?)?.toDart;
    return text == null || text.isEmpty ? null : text;
  }

  @override
  List<PlayerTrack> tracks() => [
    for (final (i, track) in _audio().indexed)
      PlayerTrack(
        id: 'a$i',
        kind: TrackKind.sound,
        place: i,
        language: _words(track['language']),
        title: _words(track['label']),
        chosen: (track['enabled'] as JSBoolean?)?.toDart ?? false,
      ),
    for (final (i, track) in _text().indexed)
      PlayerTrack(
        id: 's$i',
        kind: TrackKind.subtitles,
        place: i,
        language: track.language.isEmpty ? null : track.language,
        title: track.label.isEmpty ? null : track.label,
        chosen: track.mode != 'disabled',
      ),
  ];

  @override
  void choose(PlayerTrack track) {
    final at = int.parse(track.id.substring(1));
    if (track.kind == TrackKind.sound) {
      for (final (i, sound) in _audio().indexed) {
        sound['enabled'] = (i == at).toJS;
      }
    } else {
      for (final (i, text) in _text().indexed) {
        text.mode = i == at ? 'hidden' : 'disabled';
      }
    }
  }

  @override
  void withoutSubtitles() {
    for (final text in _text()) {
      text.mode = 'disabled';
    }
  }

  bool _chose = false;

  @override
  void tick() {
    if (_chose || video.readyState < 1) return;
    _chose = true;
    for (final kind in [TrackKind.sound, TrackKind.subtitles]) {
      final wanted = kind == TrackKind.sound
          ? session.sound
          : session.subtitles;
      if (wanted == null) continue;
      final fits = tracks().where(
        (track) =>
            track.kind == kind &&
            wanted.fits(place: track.place, language: track.language),
      );
      if (fits.isNotEmpty) choose(fits.first);
    }
    if (session.subtitles == null) withoutSubtitles();
  }

  @override
  Map<PlayerDetail, String> details() => const {PlayerDetail.engine: 'element'};

  /// An element says no status: the server is asked again, to tell a refusal from no answer from a broken item.
  @override
  void elementFailed(web.MediaError error) => unawaited(_why(error.code));

  Future<void> _why(int code) async {
    final stop = web.AbortController();
    // A server that says nothing back must not keep the way from failing.
    final limit = Timer(const Duration(seconds: 10), () => stop.abort());
    try {
      await _asked(code, stop);
    } finally {
      limit.cancel();
    }
  }

  Future<void> _asked(int code, web.AbortController stop) async {
    final detail = 'the element gave up (MediaError $code)';
    final address = way.address.toString().toJS;
    // A stream asked for again is a second one the server makes: its headers are all that is asked.
    final method = way.packaging == Packaging.stream ? 'HEAD' : 'GET';
    try {
      final response = await web.window
          .fetch(address, web.RequestInit(method: method, signal: stop.signal))
          .toDart;
      stop.abort();
      // A server that takes no HEAD has said nothing about the item.
      if (response.status >= 400 &&
          response.status != 405 &&
          response.status != 501) {
        session.fail(
          PlayerProblem.refused,
          status: response.status,
          detail: detail,
        );
        return;
      }
    } on Object {
      // A server that lets no page read it, or none at all: an opaque request tells the two apart.
      try {
        await web.window
            .fetch(
              address,
              web.RequestInit(
                method: method,
                mode: 'no-cors',
                signal: stop.signal,
              ),
            )
            .toDart;
        stop.abort();
      } on Object {
        session.fail(
          session.shown ? PlayerProblem.stalled : PlayerProblem.unreachable,
          detail: detail,
        );
        return;
      }
    }
    session.fail(
      code == web.MediaError.MEDIA_ERR_NETWORK && session.shown
          ? PlayerProblem.stalled
          : PlayerProblem.broken,
      detail: detail,
    );
  }
}
