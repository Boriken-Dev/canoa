import 'dart:async';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';
import 'dart:math' as math;

import 'package:web/web.dart' as web;

import '../live_start.dart';
import '../values.dart';
import 'engine_web.dart';
import 'scripts.dart';
import 'source.dart';

extension type _Player._(JSObject _) implements JSObject {
  external void attachTTMLRenderingDiv(web.Element place);
  external void initialize(
    web.HTMLMediaElement view,
    String address,
    bool autoPlay, [
    num? startTime,
  ]);
  external void destroy();
  external void updateSettings(JSObject settings);
  external void clearDefaultUTCTimingSources();
  external void addRequestInterceptor(JSFunction interceptor);
  external void addResponseInterceptor(JSFunction interceptor);
  external void on(String event, JSFunction heard);
  external bool isDynamic();
  external void seekToOriginalLive();
  external double getTargetLiveDelay();
  external void refreshManifest();
  external void seek(double time);
  external double duration();
  external _Window getDvrWindow();
  external JSArray<_Info> getTracksFor(String type);
  external _Info? getCurrentTrackFor(String type);
  external void setCurrentTrack(_Info track);
  external void setTextTrack(int index);
  external int? getCurrentTextTrackIndex();
  external JSArray<_Representation> getRepresentationsByType(String type);
  external _Representation? getCurrentRepresentationForType(String type);
  external void setRepresentationForTypeById(String type, String id);
  external double getAverageThroughput(String type);
}

extension type _Window._(JSObject _) implements JSObject {
  external double? get start;
  external double? get end;
}

extension type _Info._(JSObject _) implements JSObject {
  external JSAny? get id;
  external int get index;
  external String? get lang;
  external JSArray<_Label>? get labels;
}

extension type _Label._(JSObject _) implements JSObject {
  external String get text;
}

extension type _Representation._(JSObject _) implements JSObject {
  external String get id;

  /// Not a number where the manifest gives none.
  external double? get width;
  external double? get height;
  external int get bandwidth;
  external String? get codecs;
  external double? get frameRate;
}

/// A DASH manifest, played by dash.js.
final class DashSource extends Source {
  DashSource(super.session);

  _Player? _player;
  bool _destroyed = false;
  bool _ready = false;
  bool _measured = false;
  bool _held = false;

  /// The pieces missing in a row, of the picture and of the sound each: a gap is missing in both.
  final _missed = <String?, int>{};

  /// Whether a missing piece is asked for again only once: while opening at a place, where dash.js's own three times can
  /// take up the whole patience.
  bool _brief = false;
  String? _version;

  /// The length of the last segment that came whole, in seconds.
  double? _segmentLength;

  /// Whether the manifest's segments are had in pieces, each sent as it is made, and how long the longest piece is, in
  /// seconds; null where the manifest does not say.
  bool _inPieces = false;
  double? _piece;

  /// While a live item in pieces waits to begin: what it goes by, and what looks often enough to say when a piece came.
  LiveStart? _start;
  Timer? _watch;

  /// The ticks a channel just tuned has been held.
  int _ticksHeld = 0;

  /// Whether the element has said that it was told to play: from then on dash.js reads a live manifest again by itself.
  /// Not in one opened paused, nor where the browser refused the `play`.
  bool _toldToPlay = false;

  /// The longest its picture stands while it is held: a manifest may ask for a delay of many seconds.
  static const _longest = Duration(seconds: 5);

  /// What dash.js adds to this computer's clock to have the server's, on which a manifest's times are.
  int _serverAheadMs = 0;

  @override
  Future<void> attach() async {
    final library = await loadScript(
      PlayerScript.dash,
      address: session.engine.scriptAddress,
    );
    if (_destroyed) return;
    final factory = library['MediaPlayer']! as JSFunction;
    final events = (factory as JSObject)['events']! as JSObject;
    String event(String name) => (events[name]! as JSString).toDart;
    final created = factory.callAsFunction()! as JSObject;
    final player = _player = created.callMethod<_Player>('create'.toJS);
    _version = (library['Version'] as JSString?)?.toDart;
    // dash.js begins at the largest size of this rate or less, else at the smallest.
    final begin =
        session.request.linkBitsPerSecond ??
        session.request.beginAtBitsPerSecond;
    final edge = way.liveEdge;
    player.updateSettings(
      {
            'debug': {'logLevel': 0},
            'streaming': {
              // Else it is asked for again at each change of size and each seek. Kept by period and representation, which
              // DASH gives one init segment each.
              'cacheInitSegments': true,
              'text': {'defaultEnabled': session.subtitles != null},
              if (begin != null)
                'abr': {
                  // In kilobits, and zero is none said.
                  'initialBitrate': {'video': math.max(1, begin ~/ 1000)},
                },
              if (edge != null) ..._near(edge),
            },
          }.jsify()!
          as JSObject,
    );
    if (liveDelay case (final wished, final most)) _further(wished, most);
    // Its own is a time server elsewhere; the manifest's and the server's clock are enough.
    player.clearDefaultUTCTimingSources();
    player.addRequestInterceptor(
      ((JSObject request) {
        // It fetches a piece in parts with 'omit': no cookie goes then, even to the page's own server.
        if ((request['credentials'] as JSString?)?.toDart == 'omit') {
          request['credentials'] = 'same-origin'.toJS;
        }
        if (way.headers.isNotEmpty &&
            atOrigin((request['url']! as JSString).toDart)) {
          final headers = (request['headers'] ?? JSObject()) as JSObject;
          for (final header in way.headers.entries) {
            headers[header.key] = header.value.toJS;
          }
          request['headers'] = headers;
        }
        return Future.value(request).toJS;
      }).toJS,
    );
    final responseUrls = (globalContext['WeakMap']! as JSFunction)
        .callAsConstructor<JSObject>();
    player.addResponseInterceptor(
      ((JSObject response) {
        final url = _nonEmpty(response['url']);
        final req = response['request'];
        if (url != null && req != null && req.isA<JSObject>()) {
          final custom = (req as JSObject)['customData'];
          if (custom != null && custom.isA<JSObject>()) {
            final frag = (custom as JSObject)['request'];
            if (frag != null && frag.isA<JSObject>()) {
              responseUrls.callMethod('set'.toJS, frag, url.toJS);
            }
          }
        }
        return Future.value(response).toJS;
      }).toJS,
    );
    void on(String name, void Function(JSObject data) heard) {
      player.on(
        event(name),
        ((JSObject data) {
          if (!_destroyed && !session.ended) heard(data);
        }).toJS,
      );
    }

    session.listen(video, 'play', (_) => _toldToPlay = true);
    on('STREAM_INITIALIZED', (_) {
      _ready = true;
      // A place carried from another way means nothing in a live item.
      if (session.request.carried &&
          session.startAt != null &&
          player.isDynamic()) {
        session.startAt = null;
        player.seekToOriginalLive();
      }
      _applySound();
      if (session.heldSize case final size?) hold(size);
      // A window by the clock does not tell how much of it is there: in pieces, the element is asked.
      if (_inPieces && player.isDynamic() && session.startAt == null) {
        _waitForPieces();
      } else if (_justTuned(player)) {
        session.waitFor(_mayBegin, atMost: _longest, keepsBack: true);
      }
      unawaited(session.begin());
      session.report();
    });
    on('MANIFEST_LOADED', _readPieces);
    on('TEXT_TRACKS_ADDED', (_) => _applySubtitles());
    on('FRAGMENT_LOADING_STARTED', _asking);
    on('QUALITY_CHANGE_RENDERED', (_) => session.report());
    on('TRACK_CHANGE_RENDERED', (_) => session.report());
    on('FRAGMENT_LOADING_COMPLETED', (data) {
      if (data['error'] == null) {
        // An init segment is no piece that came.
        final request = data['request'] as JSObject?;
        if ((request?['type'] as JSString?)?.toDart == 'MediaSegment') {
          _missed.remove((request?['mediaType'] as JSString?)?.toDart);
          _segmentLength = _doubleOf(request?['duration']) ?? _segmentLength;
          _reportPiece(data, responseUrls);
        }
        _measured = true;
        session.report();
      }
    });
    on('ERROR', _failed);
    on('PLAYBACK_ERROR', _failed);
    // Not among the events `MediaPlayer.events` names.
    player.on(
      'updateTimeSyncOffset',
      ((JSObject data) {
        final offset = _doubleOf(data['offset']);
        if (offset != null && offset.isFinite) _serverAheadMs = offset.round();
      }).toJS,
    );
    final start = session.startAt;
    if (start != null) _retry(1);
    _brief = start != null;
    player.initialize(
      video,
      way.address.toString(),
      false,
      start == null ? null : start.inMicroseconds / 1e6,
    );
    // Without a place to draw them it keeps no TTML cue at all. This one is in no page.
    player.attachTTMLRenderingDiv(web.document.createElement('div'));
  }

  /// Whether a live manifest has less than its delay to show, as of a channel just tuned. Begun there it stands at once.
  bool _justTuned(_Player player) {
    if (!player.isDynamic()) return false;
    final window = player.getDvrWindow();
    final from = window.start, to = window.end;
    return from != null &&
        to != null &&
        to - from < player.getTargetLiveDelay() - 0.05;
  }

  /// Whether the delay of a held channel is in hand: the manifest has gone that far on, and the pieces up to there are in
  /// the element but for one, as dash.js reads no further while paused.
  bool _mayBegin() {
    final player = _player;
    if (player == null) return false;
    if (!player.isDynamic()) return true;
    _showStart();
    final segment = _segmentLength;
    final end = player.getDvrWindow().end;
    if (segment == null || end == null) return false;
    final delay = player.getTargetLiveDelay();
    return end - video.currentTime >= delay - 0.05 &&
        session.ahead > 0 &&
        session.ahead >= delay - segment - 0.1;
  }

  /// Chromium shows nothing of a start other than 0 that was set before the data came, until it is moved there again.
  void _showStart() {
    if (video.readyState == 1 && !video.seeking && session.ahead > 0) {
      video.currentTime = video.currentTime;
    }
  }

  void _waitForPieces() {
    _start = LiveStart();
    session.waitFor(_piecesMayBegin, atMost: _longest, keepsBack: true);
    _watch?.cancel();
    _watch = Timer.periodic(const Duration(milliseconds: 50), (watch) {
      if (!session.waits) return watch.cancel();
      session.check();
    });
  }

  /// Whether what is in the element outlasts the next piece, late as they have come. One that has run a while is the
  /// whole delay behind now as it has its first data, and begins with that.
  bool _piecesMayBegin() {
    final player = _player, start = _start;
    if (player == null || start == null) return false;
    if (!player.isDynamic()) return true;
    _showStart();
    final read = video.buffered;
    if (read.length == 0) return false;
    final now = web.window.performance.now() / 1000;
    start.saw(now, read.end(read.length - 1));
    final end = player.getDvrWindow().end;
    final edge = way.liveEdge;
    return start.mayBegin(
      now: now,
      position: video.currentTime,
      inHand: session.ahead,
      delay: player.getTargetLiveDelay(),
      behind: end == null ? null : end - video.currentTime,
      // Where nothing slows the play, it stays as near now as it began: it is begun at its delay.
      piece: edge == null || edge.catchUp > 1 ? _piece : null,
    );
  }

  /// A piece is as long as its segment less the time before the segment's end from which that may be asked for.
  void _readPieces(JSObject loaded) {
    var inPieces = false;
    double? longest;
    for (final period in _each((loaded['data'] as JSObject?)?['Period'])) {
      for (final set in _each(period['AdaptationSet'])) {
        for (final at in [set, ..._each(set['Representation'])]) {
          final template = at['SegmentTemplate'] as JSObject?;
          if (template == null ||
              '${template['availabilityTimeComplete']?.dartify()}' != 'false') {
            continue;
          }
          inPieces = true;
          final scale = _doubleOf(template['timescale']) ?? 1;
          final offset = _doubleOf(template['availabilityTimeOffset']);
          if (offset == null) continue;
          final timeline = template['SegmentTimeline'] as JSObject?;
          for (final length in [
            _doubleOf(template['duration']),
            for (final each in _each(timeline?['S'])) _doubleOf(each['d']),
          ].nonNulls) {
            final piece = length / scale - offset;
            if (piece > 0 && piece.isFinite) {
              longest = math.max(longest ?? piece, piece);
            }
          }
        }
      }
    }
    _inPieces = inPieces;
    _piece = longest;
  }

  /// A manifest's element, or elements, as dash.js has them.
  static List<JSObject> _each(JSAny? value) {
    if (value == null) return const [];
    return value.isA<JSArray>()
        ? (value as JSArray<JSObject>).toDart
        : [value as JSObject];
  }

  /// Reports a finished media segment from `FRAGMENT_LOADING_COMPLETED` to the player's link measure.
  void _reportPiece(JSObject data, JSObject responseUrls) {
    final requestAny = data['request'];
    if (requestAny == null || !requestAny.isA<JSObject>()) return;
    final request = requestAny as JSObject;
    final mediaType = _nonEmpty(request['mediaType']);
    if (mediaType != 'video' && mediaType != 'audio') return;
    if ((request['isPartialSegmentRequest'] as JSBoolean?)?.toDart == true) {
      return;
    }

    final startDate = request['startDate'];
    final startMs = _dateMs(startDate);
    // In a live manifest, skip any segment asked for before its end (low-latency manifests with
    // availabilityTimeComplete=false or availabilityTimeOffset > 0).
    if (_player?.isDynamic() ?? false) {
      final complete =
          (request['availabilityTimeComplete'] as JSBoolean?)?.toDart ?? true;
      final rep = request['representation'];
      final ato = rep != null && rep.isA<JSObject>()
          ? _doubleOf((rep as JSObject)['availabilityTimeOffset'])
          : null;
      if (!complete || (ato != null && (!ato.isFinite || ato > 0))) {
        final availMs = _dateMs(request['availabilityStartTime']);
        if (ato == null ||
            !ato.isFinite ||
            ato <= 0 ||
            availMs == null ||
            startMs == null) {
          return;
        }
        // dash.js sets availabilityStartTime = mpd.AST + presentationEndTime - availabilityTimeOffset, on the server's
        // clock; startDate is on this computer's. The server's may be known by a `Date` header alone, to the second.
        final completeMs = availMs + (ato * 1000).round() + 1000;
        if (startMs + _serverAheadMs < completeMs) return;
      }
    }

    final bytes = _bytesOf(data, request);
    if (bytes == null || bytes <= 0) return;

    final rawUrl =
        _nonEmpty(responseUrls.callMethod<JSAny?>('get'.toJS, request)) ??
        _nonEmpty(request['url']);
    if (rawUrl == null) return;
    final from = _resolveUri(rawUrl);
    if (from == null) return;

    // Prefer ResourceTiming when exposed (same-origin or Timing-Allow-Origin): it has exact responseStart even for
    // single-chunk responses. A cached entry (transferSize == 0) falls to the dates, whose few ms LinkMeasure leaves out.
    final rtAny = request['resourceTimingValues'];
    if (rtAny != null && rtAny.isA<JSObject>()) {
      final rt = rtAny as JSObject;
      final transfer = (rt['transferSize'] as JSNumber?)?.toDartDouble ?? 0;
      final reqStart = (rt['requestStart'] as JSNumber?)?.toDartDouble ?? 0;
      final rtStartTime = (rt['startTime'] as JSNumber?)?.toDartDouble ?? 0;
      final respStart = (rt['responseStart'] as JSNumber?)?.toDartDouble ?? 0;
      final respEnd = (rt['responseEnd'] as JSNumber?)?.toDartDouble ?? 0;
      final rtStart = reqStart > 0 ? reqStart : rtStartTime;
      if (transfer > 0 &&
          rtStart > 0 &&
          respStart >= rtStart &&
          respEnd >= respStart) {
        final origin = web.window.performance.timeOrigin;
        DateTime at(double ms) => DateTime.fromMicrosecondsSinceEpoch(
          ((origin + ms) * 1000).round(),
          isUtc: true,
        );
        session.reports.piece(
          from: from,
          asked: at(rtStart),
          firstByte: at(respStart),
          lastByte: at(respEnd),
          bytes: bytes,
        );
        return;
      }
    }

    final firstByteDate = request['firstByteDate'];
    final endDate = request['endDate'];
    if (startDate == null || firstByteDate == null || endDate == null) return;
    // dash.js falls back to `firstByteDate = startDate` (the same Date object) when no separate progress event fired
    // before completion; skip those so TTFB is not reported as 0 ms and merged into transfer time.
    final sameDate = (globalContext['Object']! as JSObject)
        .callMethod<JSBoolean>('is'.toJS, firstByteDate, startDate)
        .toDart;
    if (sameDate) return;

    final firstMs = _dateMs(firstByteDate);
    final endMs = _dateMs(endDate);
    if (startMs == null ||
        firstMs == null ||
        endMs == null ||
        firstMs < startMs ||
        endMs < firstMs) {
      return;
    }

    session.reports.piece(
      from: from,
      asked: DateTime.fromMillisecondsSinceEpoch(startMs, isUtc: true),
      firstByte: DateTime.fromMillisecondsSinceEpoch(firstMs, isUtc: true),
      lastByte: DateTime.fromMillisecondsSinceEpoch(endMs, isUtc: true),
      bytes: bytes,
    );
  }

  static int? _bytesOf(JSObject data, JSObject request) {
    final response = data['response'];
    if (response != null && response.isA<JSObject>()) {
      final len = (response as JSObject)['byteLength'];
      if (len != null && len.isA<JSNumber>()) {
        final count = (len as JSNumber).toDartInt;
        if (count > 0) return count;
      }
    }
    final loaded = request['bytesLoaded'];
    if (loaded != null && loaded.isA<JSNumber>()) {
      final count = (loaded as JSNumber).toDartDouble;
      if (count.isFinite && count > 0) return count.round();
    }
    return null;
  }

  static double? _doubleOf(JSAny? value) {
    if (value == null) return null;
    if (value.isA<JSNumber>()) return (value as JSNumber).toDartDouble;
    if (value.isA<JSString>()) {
      return double.tryParse((value as JSString).toDart);
    }
    return null;
  }

  static int? _dateMs(JSAny? value) {
    if (value == null || !value.isA<JSObject>()) return null;
    final raw = (value as JSObject).callMethod<JSAny?>('getTime'.toJS);
    if (raw == null || !raw.isA<JSNumber>()) return null;
    final ms = (raw as JSNumber).toDartDouble;
    return ms.isFinite ? ms.round() : null;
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

  static const _noTime = 16;
  static const _segment = 27;

  /// How often a piece is asked for again: dash.js's own, or enough to outlast a link gone for a few seconds.
  int get _retries => way.liveEdge == null ? 3 : 8;

  /// [edge] in dash.js's settings. Its own waits are short in a stream in parts, which gives up within two seconds.
  Map<String, Object?> _near(LiveEdge edge) => {
    'liveCatchup': {
      'enabled': edge.catchUp > 1,
      'playbackRate': {'min': 1 - edge.catchUp, 'max': edge.catchUp - 1},
    },
    if (liveDelay case (final wished, _)) 'delay': {'liveDelay': wished},
    'retryAttempts': {
      'MPD': 12,
      'MediaSegment': _retries,
      'InitializationSegment': 8,
      'lowLatencyMultiplyFactor': 2,
    },
    'retryIntervals': {'lowLatencyReductionFactor': 2},
  };

  /// Plays a live item a second further from its newest, as far as it may; null where it has no delay of its own.
  void Function()? _back;

  @override
  void pictureStood() => _back?.call();

  /// A live item that stands is too near its end for the link: each time, a second further, up to [most].
  void _further(double wished, double most) {
    var at = wished;
    var moved = false;
    final back = _back = () {
      if (_destroyed || at >= most) return;
      at = math.min(most, at + 1);
      _player?.updateSettings(
        {
              'streaming': {
                'delay': {'liveDelay': at},
              },
            }.jsify()!
            as JSObject,
      );
    };
    session.listen(video, 'playing', (_) {
      if (!video.paused) moved = true;
    });
    session.listen(video, 'waiting', (_) {
      if (!moved || video.seeking) return;
      moved = false;
      back();
    });
  }

  void _retry(int times) => _player?.updateSettings(
    {
          'streaming': {
            'retryAttempts': {'MediaSegment': times},
          },
        }.jsify()!
        as JSObject,
  );

  /// What [error] tells of the request that failed, where one did: of its `request` or its `response`.
  static JSAny? _about(JSAny? error, String part, String name) {
    var found = error;
    for (final step in ['data', part, name]) {
      if (found == null || !found.isA<JSObject>()) return null;
      found = (found as JSObject)[step];
    }
    return found;
  }

  void _failed(JSObject data) {
    final error = data['error'];
    final rawCode = error != null && error.isA<JSObject>()
        ? (error as JSObject)['code']
        : null;
    final code = rawCode != null && rawCode.isA<JSNumber>()
        ? (rawCode as JSNumber).toDartInt
        : null;
    final rawMessage = error != null && error.isA<JSObject>()
        ? (error as JSObject)['message']
        : null;
    final message = rawMessage != null && rawMessage.isA<JSString>()
        ? (rawMessage as JSString).toDart
        : null;
    // Neither the manifest nor the server's answer names a time: it goes on by the computer's clock.
    if (code == _noTime) return;
    final detail = 'dash.js ${code ?? ''}: ${message ?? ''}';
    final kind = (_about(error, 'request', 'mediaType') as JSString?)?.toDart;
    // Lines that do not come end nothing: the item goes on without them.
    if (kind == 'text') return;
    final status =
        (_about(error, 'response', 'status') as JSNumber?)?.toDartInt;
    // A piece that stays away may be passed over; three in a row are the end. Before anything shows, only one that is
    // not there, on the way to a place asked for, with more of the item after it.
    if (code == _segment) {
      final from =
          (_about(error, 'request', 'startTime') as JSNumber?)?.toDartDouble;
      final lasts =
          (_about(error, 'request', 'duration') as JSNumber?)?.toDartDouble;
      final end = from == null || lasts == null ? null : from + lasts;
      final whole = length;
      final gone = status == 404 || status == 410;
      final more =
          end != null &&
          (whole == null || end < whole.inMicroseconds / 1e6 - 0.5);
      if (session.shown || session.startAt != null && gone && more) {
        final missed = _missed[kind] = (_missed[kind] ?? 0) + 1;
        if (missed < 3) {
          // dash.js asks for the piece under the element again and again, and reads none after it.
          if (from != null && end != null) session.passOver(from, end);
          return;
        }
      }
    }
    if (status != null && status >= 400) {
      session.fail(PlayerProblem.refused, status: status, detail: detail);
    } else if (code != null && code >= 25 && code <= 29) {
      session.fail(
        session.shown ? PlayerProblem.stalled : PlayerProblem.unreachable,
        detail: detail,
      );
    } else {
      session.fail(PlayerProblem.broken, detail: detail);
    }
  }

  void _applySound() {
    final player = _player;
    final wanted = session.sound;
    if (player == null || wanted == null) return;
    for (final (i, track) in player.getTracksFor('audio').toDart.indexed) {
      if (wanted.fits(place: i, language: track.lang)) {
        player.setCurrentTrack(track);
        return;
      }
    }
  }

  void _applySubtitles() {
    final player = _player;
    if (player == null) return;
    final wanted = session.subtitles;
    if (wanted == null) {
      player.setTextTrack(-1);
      return;
    }
    for (final (i, track) in player.getTracksFor('text').toDart.indexed) {
      if (wanted.fits(place: i, language: track.lang)) {
        player.setTextTrack(i);
        break;
      }
    }
    session.report();
  }

  @override
  Source anew() => DashSource(session);

  @override
  void destroy() {
    _destroyed = true;
    _ready = false;
    _watch?.cancel();
    final player = _player;
    if (player == null) return;
    _player = null;
    // dash.js puts a change of speed off to `canplay` while the element has too little, and its `destroy` leaves that
    // listener, which then throws on the next item's. It runs now, the player still whole. Sent whatever `readyState`
    // says: the element's own `canplay` may be on its way, and loading the element anew drops it.
    session.tellLibrary('canplay');
    player.destroy();
    video.playbackRate = video.defaultPlaybackRate;
  }

  _Player? get _started => _ready ? _player : null;

  @override
  bool get isLive => _started?.isDynamic() ?? false;

  @override
  Duration? get length {
    final player = _started;
    if (player == null || player.isDynamic()) return null;
    final length = player.duration();
    return length.isFinite && length > 0 ? seconds(length) : null;
  }

  @override
  PlayerStretch? seekable() {
    final player = _started;
    if (player == null) return null;
    if (!player.isDynamic()) {
      final end = length;
      return end == null ? null : PlayerStretch(Duration.zero, end);
    }
    final window = player.getDvrWindow();
    final from = window.start, to = window.end;
    return from == null || to == null || !(to > from)
        ? null
        : PlayerStretch(seconds(from), seconds(to));
  }

  String? _text(String? value) => value == null || value.isEmpty ? null : value;

  @override
  List<PlayerTrack> tracks() {
    final player = _started;
    if (player == null) return const [];
    final sound = player.getCurrentTrackFor('audio')?.index;
    final text = player.getCurrentTextTrackIndex() ?? -1;
    PlayerTrack of(
      int i,
      _Info info,
      TrackKind kind,
      String mark,
      bool chosen,
    ) => PlayerTrack(
      id: '$mark$i',
      kind: kind,
      place: i,
      language: _text(info.lang),
      title: _text(info.labels?.toDart.firstOrNull?.text),
      chosen: chosen,
    );
    return [
      for (final (i, info) in player.getTracksFor('audio').toDart.indexed)
        of(i, info, TrackKind.sound, 'a', info.index == sound),
      for (final (i, info) in player.getTracksFor('text').toDart.indexed)
        of(i, info, TrackKind.subtitles, 's', i == text),
    ];
  }

  /// dash.js leaves a track that was chosen before as it was, cues and all: the chosen one is known by the name it gave it.
  @override
  bool reads(web.TextTrack track) {
    final player = _started;
    if (player == null) return false;
    final at = player.getCurrentTextTrackIndex() ?? -1;
    final tracks = player.getTracksFor('text').toDart;
    if (at < 0 || at >= tracks.length) return false;
    final info = tracks[at];
    final name = info.id;
    final language = info.lang;
    final label = name == null
        ? language
        : globalContext.callMethod<JSString>('String'.toJS, name).toDart;
    return (label == null || track.label == label) &&
        (language == null || track.language == language);
  }

  @override
  void choose(PlayerTrack track) {
    final player = _started;
    if (player == null) return;
    final at = int.parse(track.id.substring(1));
    if (track.kind == TrackKind.sound) {
      player.setCurrentTrack(player.getTracksFor('audio').toDart[at]);
    } else {
      player.setTextTrack(at);
    }
  }

  @override
  void withoutSubtitles() {
    _started?.setTextTrack(-1);
  }

  static int? _pixels(double? side) =>
      side == null || !side.isFinite || side <= 0 ? null : side.round();

  PlayerSize _size(_Representation each) => PlayerSize(
    id: each.id,
    width: _pixels(each.width),
    height: _pixels(each.height),
    bitsPerSecond: each.bandwidth,
  );

  @override
  List<PlayerSize> sizes() => [
    for (final each
        in _started?.getRepresentationsByType('video').toDart ??
            const <_Representation>[])
      _size(each),
  ];

  @override
  PlayerSize? size() {
    final current = _started?.getCurrentRepresentationForType('video');
    return current == null ? null : _size(current);
  }

  @override
  bool get held => _held;

  void _abr(Map<String, Object?> settings) => _player?.updateSettings(
    {
          'streaming': {'abr': settings},
        }.jsify()!
        as JSObject,
  );

  @override
  void hold(String? sizeId) {
    final player = _started;
    if (player == null) return;
    _held = sizeId != null;
    _abr({
      'autoSwitchBitrate': {'video': sizeId == null},
      'maxBitrate': {'video': -1},
    });
    _cap = -1;
    if (sizeId != null) player.setRepresentationForTypeById('video', sizeId);
  }

  @override
  int? get bitsPerSecond {
    final player = _started;
    if (player == null || !_measured) return null;
    final kilobits = player.getAverageThroughput('video');
    return kilobits.isFinite && kilobits > 0 ? (kilobits * 1000).round() : null;
  }

  int _cap = -1;

  /// dash.js hears of no seek of the element's after one of its own, until there is data where that one went: it is
  /// asked itself. A live item's places it reckons from its window, so there the element is moved.
  @override
  void moveTo(double at) {
    final player = _started;
    if (player == null || player.isDynamic()) return super.moveTo(at);
    player.seek(at);
  }

  /// No larger size until there is enough in hand.
  @override
  void tick() {
    // Until then a timeline names nothing further unless the manifest is asked for here, twice a second.
    if (session.waits && !_toldToPlay && (++_ticksHeld).isEven) {
      _started?.refreshManifest();
    }
    if (_brief && session.shown) {
      _brief = false;
      _retry(_retries);
    }
    final player = _started;
    if (player == null || _held) return;
    var most = double.infinity;
    if (!player.isDynamic()) {
      final length = player.duration();
      if (length.isFinite) most = length - video.currentTime - 1;
    } else {
      final end = player.getDvrWindow().end;
      if (end != null) most = (end - video.currentTime) * 0.7;
    }
    final current = player.getCurrentRepresentationForType('video');
    _capAt(
      session.ahead >= needed(most) || current == null
          ? -1
          : current.bandwidth ~/ 1000 + 1,
    );
  }

  /// A piece is asked for. On a fast link the next size is chosen before a tick, and the first piece is asked for
  /// before the stream is said to be ready, so its own size is the one held to.
  void _asking(JSObject data) {
    if (_held) return;
    if (_started != null) return tick();
    final request = data['request'] as JSObject?;
    final picture = request?['representation'] as _Representation?;
    if ((request?['mediaType'] as JSString?)?.toDart == 'video' &&
        picture != null &&
        session.ahead < needed(double.infinity)) {
      _capAt(picture.bandwidth ~/ 1000 + 1);
    }
  }

  void _capAt(int cap) {
    if (cap == _cap) return;
    _cap = cap;
    _abr({
      'maxBitrate': {'video': cap},
    });
  }

  @override
  Map<PlayerDetail, String> details() {
    final picture = _started?.getCurrentRepresentationForType('video');
    final sound = _started?.getCurrentRepresentationForType('audio');
    return {
      PlayerDetail.pictureCodec: ?_text(picture?.codecs),
      PlayerDetail.soundCodec: ?_text(sound?.codecs),
      if ((picture?.frameRate ?? 0) > 0)
        PlayerDetail.framesPerSecond: '${picture!.frameRate}',
      PlayerDetail.engine: 'dash.js ${_version ?? ''}'.trim(),
    };
  }
}
