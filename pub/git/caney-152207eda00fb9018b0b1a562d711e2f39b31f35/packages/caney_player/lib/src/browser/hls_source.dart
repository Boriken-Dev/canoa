import 'dart:async';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';
import 'dart:math' as math;

import 'package:web/web.dart' as web;

import '../values.dart';
import 'engine_web.dart';
import 'scripts.dart';
import 'source.dart';

extension type _Hls._(JSObject _) implements JSObject {
  external void loadSource(String address);
  external void attachMedia(web.HTMLMediaElement media);
  external void startLoad(num position);
  external void destroy();
  external void recoverMediaError();
  external void on(String event, JSFunction heard);
  external JSArray<_Level> get levels;
  external int get currentLevel;
  external int get loadLevel;
  external set nextLevel(int level);
  external set autoLevelCapping(int level);
  external bool get autoLevelEnabled;
  external double? get bandwidthEstimate;
  external JSArray<_Track> get audioTracks;
  external int get audioTrack;
  external set audioTrack(int id);
  external JSArray<_Track> get subtitleTracks;
  external int get subtitleTrack;
  external set subtitleTrack(int id);
  external set subtitleDisplay(bool shown);
  external set lowLatencyMode(bool on);
  external _Details? get latestLevelDetails;
  external double? get liveSyncPosition;
}

extension type _Level._(JSObject _) implements JSObject {
  external int? get width;
  external int? get height;
  external int get bitrate;
  external String? get videoCodec;
  external String? get audioCodec;
  external double? get frameRate;
}

extension type _Track._(JSObject _) implements JSObject {
  external String? get lang;
  external String? get name;
  external String? get channels;
}

extension type _Details._(JSObject _) implements JSObject {
  external bool get live;
  external double get targetduration;
  external double get totalduration;
  external JSArray<_Fragment> get fragments;
  external JSAny? get partList;
  external JSAny? get preloadHint;
}

extension type _Fragment._(JSObject _) implements JSObject {
  external double get start;
  external double get duration;
  external bool? get gap;
}

extension type _ErrorData._(JSObject _) implements JSObject {
  external String get type;
  external String get details;
  external bool get fatal;
  external _Response? get response;
  external JSObject? get error;
}

extension type _Response._(JSObject _) implements JSObject {
  external int? get code;
}

/// An HLS list, played by hls.js.
final class HlsSource extends Source {
  HlsSource(super.session);

  _Hls? _hls;
  bool _destroyed = false;
  bool _measured = false;
  bool _recovered = false;
  bool _placed = false;
  bool _attached = false;
  String? _version;

  @override
  Future<void> attach() async {
    final library = await loadScript(
      PlayerScript.hls,
      address: session.engine.scriptAddress,
    );
    if (_destroyed) return;
    _version = (library['version'] as JSString?)?.toDart;
    final events = library['Events']! as JSObject;
    String event(String name) => (events[name]! as JSString).toDart;
    final link = session.request.linkBitsPerSecond;
    final edge = way.liveEdge;
    final delay = liveDelay;
    final config =
        <String, Object?>{
              'autoStartLoad': false,
              // Its player of inserted items keeps the first start place, and loads from it over a later one when the
              // media source opens after the list has come.
              'enableInterstitialPlayback': false,
              'enableCEA708Captions': false,
              'liveDurationInfinity': true,
              if (session.wholePieces) 'lowLatencyMode': false,
              // Begun on its only piece, a live list runs dry before the next is listed, and a browser may then stand
              // with that next one buffered. A way that says how near the end to be has asked for the one.
              'initialLiveManifestSize': delay == null ? 2 : 1,
              'abrEwmaDefaultEstimate': ?link,
              'maxLiveSyncPlaybackRate': ?edge?.catchUp,
              if (delay case (final wished, final most)) ...{
                'liveSyncDuration': wished,
                'liveMaxLatencyDuration': most,
              },
            }.jsify()!
            as JSObject;
    if (way.headers.isNotEmpty) {
      config['xhrSetup'] = ((web.XMLHttpRequest request, JSString address) {
        if (!atOrigin(address.toDart)) return;
        if (request.readyState == 0) request.open('GET', address.toDart, true);
        for (final header in way.headers.entries) {
          request.setRequestHeader(header.key, header.value);
        }
      }).toJS;
    }
    final hls = _hls = (library as JSFunction).callAsConstructor<_Hls>(config);
    hls.subtitleDisplay = false;
    void on(String name, void Function(JSObject? data) heard) {
      hls.on(
        event(name),
        ((JSString _, JSObject? data) {
          if (!_destroyed && !session.ended) heard(data);
        }).toJS,
      );
    }

    on('MANIFEST_PARSED', (_) {
      if (session.heldSize case final size?) hold(size);
      final start = session.startAt;
      hls.startLoad(start == null ? -1 : start.inMicroseconds / 1e6);
      unawaited(session.begin());
    });
    // Held as each request starts: on a fast link the next size is chosen sooner than a tick.
    on('FRAG_LOADING', (_) => tick());
    // A recovery, asked for here or of its own accord, takes the media off and puts it back, which stops the element.
    on('MEDIA_ATTACHED', (_) {
      if (_attached) unawaited(session.begin());
      _attached = true;
    });
    // After hls.js has picked its own default, which it does right after saying what there is.
    on('AUDIO_TRACKS_UPDATED', (_) => scheduleMicrotask(_applySound));
    on('SUBTITLE_TRACKS_UPDATED', (_) => scheduleMicrotask(_applySubtitles));
    on('LEVEL_LOADED', (_) {
      _place();
      session.report();
    });
    for (final name in const [
      'LEVEL_SWITCHED',
      'AUDIO_TRACK_SWITCHED',
      'SUBTITLE_TRACK_SWITCH',
    ]) {
      on(name, (_) => session.report());
    }
    on('FRAG_LOADED', (_) {
      _measured = true;
      session.report();
    });
    on('ERROR', (data) => _failed(data! as _ErrorData));
    hls.loadSource(way.address.toString());
    hls.attachMedia(video);
  }

  /// How far within its end a list is begun that was asked to begin at or past it.
  static const _within = 0.5;

  /// Once the list is read: a place carried to a live item gives way to its newest, one in pieces the list says are not
  /// there goes on after them, and one at or past the end of an item that is not live is held within it.
  void _place() {
    final hls = _hls, details = _details;
    if (_placed || hls == null || details == null) return;
    _placed = true;
    final start = session.startAt;
    if (start == null) return;
    if (details.live && session.request.carried) {
      session.startAt = null;
      hls.startLoad(hls.liveSyncPosition ?? -1);
      return;
    }
    // hls.js asks for no piece at all where it begins in two or more that are not there.
    final asked = start.inMicroseconds / 1e6;
    var at = asked;
    for (final piece in details.fragments.toDart) {
      final end = piece.start + piece.duration;
      if ((piece.gap ?? false) && piece.start <= at + 0.01 && at < end) {
        at = end;
      }
    }
    if (!details.live) {
      at = math.min(at, math.max(0, details.totalduration - _within));
    }
    if (at != asked) {
      session.startAt = seconds(at);
      hls.startLoad(at);
    }
  }

  int? _find(JSArray<_Track> tracks, TrackChoice choice) {
    for (final (i, track) in tracks.toDart.indexed) {
      if (choice.fits(place: i, language: track.lang)) return i;
    }
    return null;
  }

  void _applySound() {
    final hls = _hls;
    final wanted = session.sound;
    if (hls == null || _destroyed || wanted == null) return;
    final at = _find(hls.audioTracks, wanted);
    if (at != null && at != hls.audioTrack) hls.audioTrack = at;
    session.report();
  }

  void _applySubtitles() {
    final hls = _hls;
    if (hls == null || _destroyed) return;
    final wanted = session.subtitles;
    var at = -1;
    if (wanted != null) {
      // None fits: the item's own default, which hls.js has set.
      final found = _find(hls.subtitleTracks, wanted);
      if (found == null) return;
      at = found;
    }
    if (at != hls.subtitleTrack) hls.subtitleTrack = at;
    session.report();
  }

  /// A list in parts that has stood is read in whole pieces from then on: each part waits for a round trip of its own,
  /// so parts can come slower than they play on a link that carries the item. Not where the limit of the way leaves no
  /// room for two whole pieces, nor for a list that names no part to come: hls.js 1.7.5 fails on one that ends with a
  /// whole piece when it reads whole pieces.
  void _wholePieces() {
    final hls = _hls, details = _details;
    if (hls == null || details == null || session.wholePieces) return;
    if (!session.shown || !details.live) return;
    if (details.partList == null || details.preloadHint == null) return;
    final most = liveDelay?.$2;
    if (most != null && most < 2 * details.targetduration) return;
    session.wholePieces = true;
    hls.lowLatencyMode = false;
    // It may have been hurrying to its newest, which it does in parts only and so would not end.
    video.playbackRate = video.defaultPlaybackRate;
  }

  void _failed(_ErrorData data) {
    if (!data.fatal) {
      if (data.details == 'bufferStalledError') _wholePieces();
      return;
    }
    final code = data.response?.code;
    final message = data.error?['message'];
    final detail =
        '${data.details}: ${message != null && message.isA<JSString>() ? (message as JSString).toDart : ''}';
    switch (data.type) {
      case 'networkError':
        if (code != null && code >= 400) {
          session.fail(PlayerProblem.refused, status: code, detail: detail);
        } else if (data.details.contains('Parsing')) {
          session.fail(PlayerProblem.broken, detail: detail);
        } else {
          session.fail(
            session.shown ? PlayerProblem.stalled : PlayerProblem.unreachable,
            detail: detail,
          );
        }
      case 'mediaError' when !_recovered:
        _recovered = true;
        session.recovering();
        // A fatal error has stopped the loading, so hls.js starts none again after it.
        final at = session.startAt;
        try {
          _hls
            ?..recoverMediaError()
            ..startLoad(at == null ? -1 : at.inMicroseconds / 1e6);
        } on Object {
          session.fail(PlayerProblem.broken, detail: detail);
        }
      default:
        session.fail(PlayerProblem.broken, detail: detail);
    }
  }

  @override
  Source anew() => HlsSource(session);

  @override
  void destroy() {
    _destroyed = true;
    _hls?.destroy();
    _hls = null;
  }

  _Details? get _details => _hls?.latestLevelDetails;

  @override
  bool get isLive => _details?.live ?? false;

  @override
  Duration? get length {
    final details = _details;
    if (details == null || details.live) return null;
    return video.duration.isFinite
        ? seconds(video.duration)
        : seconds(details.totalduration);
  }

  @override
  PlayerStretch? seekable() {
    final details = _details;
    if (details == null) return null;
    final fragments = details.fragments.toDart;
    if (fragments.isEmpty) return null;
    if (!details.live) {
      final end = length;
      return end == null ? null : PlayerStretch(Duration.zero, end);
    }
    final from = fragments.first.start;
    final edge = _hls?.liveSyncPosition ?? from + details.totalduration;
    return PlayerStretch(seconds(from), seconds(edge < from ? from : edge));
  }

  String? _text(String? value) => value == null || value.isEmpty ? null : value;

  @override
  List<PlayerTrack> tracks() {
    final hls = _hls;
    if (hls == null) return const [];
    List<PlayerTrack> of(
      JSArray<_Track> list,
      TrackKind kind,
      String mark,
      int chosen,
    ) => [
      for (final (i, track) in list.toDart.indexed)
        PlayerTrack(
          id: '$mark$i',
          kind: kind,
          place: i,
          language: _text(track.lang),
          title: _text(track.name),
          chosen: i == chosen,
        ),
    ];
    return [
      ...of(hls.audioTracks, TrackKind.sound, 'a', hls.audioTrack),
      ...of(hls.subtitleTracks, TrackKind.subtitles, 's', hls.subtitleTrack),
    ];
  }

  @override
  void choose(PlayerTrack track) {
    final hls = _hls;
    if (hls == null) return;
    final at = int.parse(track.id.substring(1));
    if (track.kind == TrackKind.sound) {
      hls.audioTrack = at;
    } else {
      hls.subtitleTrack = at;
    }
  }

  @override
  void withoutSubtitles() {
    _hls?.subtitleTrack = -1;
  }

  PlayerSize _size(int i, _Level level) => PlayerSize(
    id: '$i',
    width: level.width == 0 ? null : level.width,
    height: level.height == 0 ? null : level.height,
    bitsPerSecond: level.bitrate,
  );

  @override
  List<PlayerSize> sizes() => [
    for (final (i, level) in (_hls?.levels.toDart ?? const <_Level>[]).indexed)
      _size(i, level),
  ];

  /// The level on screen, else the one being read.
  int get _shownLevel {
    final hls = _hls;
    if (hls == null) return -1;
    return hls.currentLevel >= 0 ? hls.currentLevel : hls.loadLevel;
  }

  @override
  PlayerSize? size() {
    final at = _shownLevel;
    final levels = _hls?.levels.toDart;
    return levels == null || at < 0 || at >= levels.length
        ? null
        : _size(at, levels[at]);
  }

  bool _held = false;

  @override
  bool get held => _held;

  @override
  void hold(String? sizeId) {
    final hls = _hls;
    if (hls == null) return;
    _held = sizeId != null;
    hls.autoLevelCapping = -1;
    hls.nextLevel = sizeId == null ? -1 : int.parse(sizeId);
  }

  @override
  int? get bitsPerSecond => _measured ? _hls?.bandwidthEstimate?.round() : null;

  /// No larger size until there is enough in hand: hls.js alone rises on the last piece's speed.
  @override
  void tick() {
    final hls = _hls;
    if (hls == null || _held) return;
    final details = _details;
    var most = double.infinity;
    if (details != null && details.live) {
      // A live item is played a few pieces behind its newest: more than that is never in hand.
      final sync = hls.liveSyncPosition;
      final end = details.fragments.toDart.isEmpty
          ? null
          : details.fragments.toDart.first.start + details.totalduration;
      if (sync != null && end != null) {
        most = end - sync - details.targetduration;
      }
    } else if (video.duration.isFinite) {
      most = video.duration - video.currentTime - 1;
    }
    final level = hls.loadLevel;
    hls.autoLevelCapping = session.ahead >= needed(most) || level < 0
        ? -1
        : level;
  }

  @override
  Map<PlayerDetail, String> details() {
    final levels = _hls?.levels.toDart;
    final at = _shownLevel;
    final level = levels == null || at < 0 || at >= levels.length
        ? null
        : levels[at];
    final sounds = _hls?.audioTracks.toDart;
    final sound = _hls?.audioTrack ?? -1;
    final channels = sounds == null || sound < 0 || sound >= sounds.length
        ? null
        : sounds[sound].channels;
    return {
      PlayerDetail.pictureCodec: ?_text(level?.videoCodec),
      PlayerDetail.soundCodec: ?_text(level?.audioCodec),
      if ((level?.frameRate ?? 0) > 0)
        PlayerDetail.framesPerSecond: '${level!.frameRate}',
      PlayerDetail.soundChannels: ?_text(channels),
      PlayerDetail.engine: 'hls.js ${_version ?? ''}'.trim(),
    };
  }
}
