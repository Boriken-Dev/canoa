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
  external void trigger(String event, JSObject data);
  external void on(String event, JSFunction heard);
  external JSArray<_Level> get levels;
  external int get currentLevel;
  external int get loadLevel;
  external set startLevel(int level);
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
  external int get endSN;
  external double get targetduration;
  external double get totalduration;
  external JSArray<_Fragment> get fragments;
  external JSAny? get partList;
  external JSAny? get preloadHint;
}

extension type _Fragment._(JSObject _) implements JSObject {
  external int get sn;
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

  /// hls.js's name of its error event.
  String? _errorEvent;
  bool _destroyed = false;
  bool _measured = false;
  bool _recovered = false;
  bool _placed = false;
  bool _read = false;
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
    _errorEvent = event('ERROR');
    void on(String name, void Function(JSObject? data) heard) {
      hls.on(
        event(name),
        ((JSString _, JSObject? data) {
          if (!_destroyed && !session.ended) heard(data);
        }).toJS,
      );
    }

    on('MANIFEST_PARSED', (_) {
      if (session.heldSize case final size?) {
        hold(size);
      } else if (session.request.beginAtBitsPerSecond case final most?) {
        // Given a level to start at, hls.js tests the link with no piece of its smallest.
        hls.startLevel = _levelWithin(hls, most);
      }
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
    // A way that says how near the end to be is begun on whatever its list names.
    if (delay == null) session.waitFor(_mayBegin, keepsBack: true);
    // Said at each reading of a list before hls.js asks for a piece of it, which LEVEL_LOADED comes too late for.
    on('LEVEL_UPDATED', (_) {
      _beginWhole();
      session.check();
    });
    on('FRAG_BUFFERED', (data) {
      if (data != null) _buffered(data);
    });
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
    on('FRAG_LOADED', (data) {
      _measured = true;
      if (data != null) {
        _reportPiece(data);
        _fromFirstByte(data);
      }
      session.report();
    });
    on('ERROR', (data) => _failed(data! as _ErrorData));
    hls.loadSource(way.address.toString());
    hls.attachMedia(video);
  }

  /// The largest level of [most] bits a second or less, as the list states them, else the smallest.
  int _levelWithin(_Hls hls, int most) {
    final rates = [for (final level in hls.levels.toDart) level.bitrate];
    final within = rates.where((rate) => rate <= most);
    return rates.indexOf(
      within.isEmpty ? rates.reduce(math.min) : within.reduce(math.max),
    );
  }

  /// The number of the one piece a live list named when first read; -1: it named more. Null: not read yet.
  int? _only;

  /// Whether a piece after [_only] is in the element.
  bool _next = false;

  /// hls.js is left to fetch a live list's only piece, whose picture then shows, but it is not begun on it alone: it
  /// would run dry before the next is listed, and a browser may then stand with that next one buffered.
  bool _mayBegin() {
    final details = _details;
    if (details == null) return false;
    if (!details.live || _next) return true;
    final pieces = details.fragments.toDart;
    if (pieces.isEmpty) return false;
    return (_only ??= pieces.length == 1 ? pieces.first.sn : -1) == -1;
  }

  void _buffered(JSObject data) {
    final only = _only;
    final frag = data['frag'];
    if (only == null || frag == null || !frag.isA<JSObject>()) return;
    final fragment = frag as JSObject;
    if ((fragment['type'] as JSString?)?.toDart != 'main') return;
    final sn = fragment['sn'];
    if (sn == null || !sn.isA<JSNumber>()) return;
    if ((sn as JSNumber).toDartInt <= only) return;
    _next = true;
    session.check();
  }

  /// Reports a finished media piece from `FRAG_LOADED` to the player's link measure: a whole fragment, or one part of a
  /// list in parts. hls.js asks only for parts that `EXT-X-PART` names, which the server has whole, and not for the one
  /// `EXT-X-PRELOAD-HINT` says is coming.
  void _reportPiece(JSObject data) {
    // In-memory replays have no networkDetails.
    final net = data['networkDetails'];
    if (net == null || !net.isA<JSObject>()) return;
    final frag = data['frag'];
    if (frag == null || !frag.isA<JSObject>()) return;
    final fragment = frag as JSObject;
    // Init segments carry the string 'initSegment' as `sn`; whole media fragments carry a number.
    final sn = fragment['sn'];
    if (sn == null || !sn.isA<JSNumber>()) return;
    final type = (fragment['type'] as JSString?)?.toDart;
    if (type != 'main' && type != 'audio') return;
    final part = data['part'];
    final isPart = part != null && part.isA<JSObject>();
    if (!isPart) {
      // A fragmentHint (not yet named as whole in the playlist) has an empty relurl and sn > endSN.
      final relurl = (fragment['relurl'] as JSString?)?.toDart;
      if (relurl == null || relurl.isEmpty) return;
      final details = _details;
      if (type == 'main' &&
          details != null &&
          (sn as JSNumber).toDartInt > details.endSN) {
        return;
      }
    }

    // What was asked for. A part has its own times and bytes: its fragment's are those of all its parts, added up.
    final asked = isPart ? part as JSObject : fragment;
    final statsAny = asked['stats'];
    if (statsAny == null || !statsAny.isA<JSObject>()) return;
    final stats = statsAny as JSObject;
    if ((stats['aborted'] as JSBoolean?)?.toDart == true) return;
    final loadingAny = stats['loading'];
    if (loadingAny == null || !loadingAny.isA<JSObject>()) return;
    final loading = loadingAny as JSObject;
    final start = (loading['start'] as JSNumber?)?.toDartDouble;
    final first = (loading['first'] as JSNumber?)?.toDartDouble;
    final end = (loading['end'] as JSNumber?)?.toDartDouble;
    final bytes = (stats['loaded'] as JSNumber?)?.toDartInt;
    if (start == null ||
        first == null ||
        end == null ||
        bytes == null ||
        bytes <= 0 ||
        !start.isFinite ||
        !first.isFinite ||
        !end.isFinite ||
        start <= 0 ||
        first < start ||
        end < first) {
      return;
    }

    final netObj = net as JSObject;
    final rawUrl =
        _nonEmpty(netObj['responseURL']) ??
        _nonEmpty(netObj['url']) ??
        _nonEmpty(asked['url']);
    if (rawUrl == null) return;
    final from = _resolveUri(rawUrl);
    if (from == null) return;

    final origin = web.window.performance.timeOrigin;
    DateTime at(double ms) => DateTime.fromMicrosecondsSinceEpoch(
      ((origin + ms) * 1000).round(),
      isUtc: true,
    );
    session.reports.piece(
      from: from,
      asked: at(start),
      firstByte: at(first),
      lastByte: at(end),
      bytes: bytes,
    );
  }

  /// hls.js counts a wait for the first byte that is longer than it has come to expect as time on the link, so that a
  /// server that makes a piece when asked looks like a slow link. It reads these times once the piece is in the element:
  /// there they are made to begin at the first byte. After [_reportPiece], which wants the time of asking.
  void _fromFirstByte(JSObject data) {
    final part = data['part'];
    final asked = part != null && part.isA<JSObject>() ? part : data['frag'];
    if (asked == null || !asked.isA<JSObject>()) return;
    final stats = (asked as JSObject)['stats'];
    if (stats == null || !stats.isA<JSObject>()) return;
    final loading = (stats as JSObject)['loading'];
    if (loading == null || !loading.isA<JSObject>()) return;
    final times = loading as JSObject;
    final start = (times['start'] as JSNumber?)?.toDartDouble ?? 0;
    final first = (times['first'] as JSNumber?)?.toDartDouble ?? 0;
    if (start > 0 && first > start) times['start'] = first.toJS;
  }

  static String? _nonEmpty(JSAny? value) {
    if (value == null || !value.isA<JSString>()) return null;
    final text = (value as JSString).toDart;
    return text.isEmpty ? null : text;
  }

  static Uri? _resolveUri(String raw) {
    try {
      return Uri.tryParse(web.URL(raw, web.document.baseURI).href);
    } on Object {
      return Uri.tryParse(raw);
    }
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

  /// Whether [details] may be read in whole pieces: a live list in parts. Not where the limit of the way leaves no room
  /// for two whole pieces, nor for a list that names no part to come: hls.js 1.7.5 fails on one that ends with a whole
  /// piece when it reads whole pieces.
  bool _mayReadWhole(_Details details) {
    if (!details.live) return false;
    if (details.partList == null || details.preloadHint == null) return false;
    final most = liveDelay?.$2;
    return most == null || most >= 2 * details.targetduration;
  }

  void _readWhole(_Hls hls) {
    session.wholePieces = true;
    hls.lowLatencyMode = false;
  }

  /// A list of a server whose lists in parts have stood is begun in whole pieces, as its first reading allows.
  void _beginWhole() {
    final hls = _hls, details = _details;
    if (_read || hls == null || details == null) return;
    _read = true;
    if (!session.request.wholePieces || session.wholePieces) return;
    if (!_mayReadWhole(details)) return;
    _readWhole(hls);
    // hls.js has chosen its place already, one for parts: in whole pieces the newest there is to ask for is further back.
    if (session.startAt == null) hls.startLoad(hls.liveSyncPosition ?? -1);
  }

  /// hls.js sees a stand by its place alone, which goes on here: it is told as it tells itself, so that it keeps further
  /// from the newest and reads a list in parts in whole pieces.
  @override
  void pictureStood() {
    final name = _errorEvent;
    if (name == null) return;
    _hls?.trigger(
      name,
      {
            'type': 'mediaError',
            'details': 'bufferStalledError',
            'fatal': false,
            'buffer': session.ahead,
          }.jsify()!
          as JSObject,
    );
  }

  /// A list in parts that stands is read in whole pieces from then on: each part waits for a round trip of its own, so
  /// parts can come slower than they play on a link that carries the item. The player is told each time it stands.
  void _stood() {
    final hls = _hls, details = _details;
    if (hls == null || details == null || !session.shown) return;
    if (!session.wholePieces) {
      if (!_mayReadWhole(details)) return;
      _readWhole(hls);
      // It may have been hurrying to its newest, which it does in parts only and so would not end.
      video.playbackRate = video.defaultPlaybackRate;
    }
    session.reports.tookWholePieces();
  }

  void _failed(_ErrorData data) {
    if (!data.fatal) {
      if (data.details == 'bufferStalledError') _stood();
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
