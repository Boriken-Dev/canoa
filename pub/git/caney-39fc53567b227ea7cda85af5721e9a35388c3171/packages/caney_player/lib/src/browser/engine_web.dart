import 'dart:async';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';
import 'dart:math' as math;
import 'dart:ui' show Size;

import 'package:caney/playback.dart';
import 'package:flutter/foundation.dart';
import 'package:web/web.dart' as web;

import '../engine.dart';
import '../picture_gone.dart';
import '../subtitle_text.dart';
import '../values.dart';
import 'dash_source.dart';
import 'element_source.dart';
import 'hls_source.dart';
import 'platform_web.dart';
import 'scripts.dart';
import 'source.dart';

/// The browser's element, fed by itself, by hls.js or by dash.js.
final class BrowserEngine implements PlayerEngine {
  BrowserEngine({
    this.aheadToRise = const Duration(seconds: 10),
    this.scriptAddress,
  }) {
    video
      ..preload = 'auto'
      ..playsInline = true
      // A cast button of the browser's would be laid over the picture.
      ..setAttribute('disableremoteplayback', '');
    for (final type in _fullscreenTells) {
      video.addEventListener(type, _fullscreenTold);
    }
  }

  /// When the element may have come to have a full screen of its own, or shows it or no longer.
  static const _fullscreenTells = [
    'loadedmetadata',
    'resize',
    'emptied',
    'webkitbeginfullscreen',
    'webkitendfullscreen',
  ];
  late final JSFunction _fullscreenTold = ((web.Event _) {
    pictureFullscreen.value = _fullscreenNow();
  }).toJS;

  final Duration aheadToRise;

  /// Where the scripts are fetched, when not from the app's assets.
  final String Function(PlayerScript)? scriptAddress;

  final web.HTMLVideoElement video =
      web.document.createElement('video') as web.HTMLVideoElement;

  BrowserSession? _session;

  @override
  late final PlayerPicture picture = ElementPicture(video);

  @override
  PictureResume? get resume =>
      (restart) async => _session?.reload(restart.at, restart.playing);

  @override
  Future<Plays> plays(Packaging packaging, String? codecs) =>
      platformPlays(packaging, codecs);

  @override
  PackagingUse use(Packaging packaging) => platformUse(packaging);

  /// An element sends no header. The libraries ask for each request and send them to the way's origin alone, but a browser
  /// follows a redirect by itself and takes every header except `Authorization` along.
  @override
  HeaderReach headerReach(PlayerWay way) => switch (way.packaging) {
    Packaging.file || Packaging.stream => HeaderReach.never,
    Packaging.hls || Packaging.dash =>
      onlyAuthorization(way.headers)
          ? HeaderReach.atOrigin
          : HeaderReach.everywhere,
  };

  @override
  Duration? get positionNow => _session?.positionNow;

  @override
  final ValueNotifier<bool?> pictureFullscreen = ValueNotifier(null);

  /// WebKit's full screen of the element alone, offered where the element's page has none: an iPhone's.
  bool? _fullscreenNow() {
    final element = video as JSObject;
    bool says(JSObject of, String name) =>
        (of[name] as JSBoolean?)?.toDart ?? false;
    if (says(element, 'webkitDisplayingFullscreen')) return true;
    final page = video.ownerDocument! as JSObject;
    return !says(page, 'fullscreenEnabled') &&
            video.videoWidth > 0 &&
            says(element, 'webkitSupportsFullscreen')
        ? false
        : null;
  }

  @override
  void requestPictureFullscreen(bool on) {
    if (pictureFullscreen.value != !on) return;
    try {
      (video as JSObject).callMethod<JSAny?>(
        (on ? 'webkitEnterFullscreen' : 'webkitExitFullscreen').toJS,
      );
    } on Object {
      // Refused: the value stays.
    }
  }

  @override
  void open(EngineRequest request, EngineReports reports) {
    close();
    final session = _session = BrowserSession(this, request, reports);
    session.start();
  }

  @override
  void play() => _session?.play();
  @override
  void pause() => _session?.pause();
  @override
  void seek(Duration to) => _session?.seek(to);

  @override
  void setSpeed(double speed) {
    video
      ..defaultPlaybackRate = _taken(speed)
      ..playbackRate = _taken(speed);
  }

  @override
  void setVolume(double volume) => video.volume = volume;

  @override
  void setMuted(bool muted) => _session?.setMuted(muted);

  @override
  void choose(PlayerTrack track) => _session?.choose(track);
  @override
  void withoutSubtitles() => _session?.withoutSubtitles();
  @override
  void hold(String? sizeId) => _session?.hold(sizeId);
  @override
  void hear() => _session?.hear();

  @override
  Future<Map<PlayerDetail, String>> details() async =>
      _session?.details() ?? const {};

  @override
  Future<String?> readText(
    Uri address, {
    required Map<String, String> headers,
  }) async {
    try {
      final response = await web.window
          .fetch(
            address.toString().toJS,
            web.RequestInit(
              headers: headers.jsify()! as web.HeadersInit,
              // A browser strips Authorization alone, and shows a page no redirect to judge: with another header, none.
              redirect: onlyAuthorization(headers) ? 'follow' : 'error',
            ),
          )
          .toDart;
      if (!response.ok) return null;
      return (await response.text().toDart).toDart;
    } on Object {
      return null;
    }
  }

  @override
  void close() {
    final session = _session;
    _session = null;
    session?.end();
  }

  @override
  void dispose() {
    close();
    for (final type in _fullscreenTells) {
      video.removeEventListener(type, _fullscreenTold);
    }
  }
}

/// The words of a TTML cue of dash.js, which has a tree and no text: a line for each paragraph and break.
List<String> _treeLines(JSObject tree) {
  final words = StringBuffer();
  void walk(JSObject node) {
    final kind = (node['kind'] as JSString?)?.toDart;
    if (kind == 'br') words.write('\n');
    final inside = node['contents'];
    if (inside != null) {
      (inside as JSArray<JSObject>).toDart.forEach(walk);
    } else {
      words.write((node['text'] as JSString?)?.toDart ?? '');
    }
    if (kind == 'p') words.write('\n');
  }

  walk(tree);
  return [
    for (final line in words.toString().split('\n'))
      if (line.trim().isNotEmpty) line.trim(),
  ];
}

/// [speed] held to what every browser takes: outside it an element throws.
double _taken(double speed) => speed.clamp(0.0625, 16).toDouble();

/// Whether a browser keeps every one of [headers] from following a redirect to another origin.
bool onlyAuthorization(Map<String, String> headers) =>
    headers.keys.every((name) => name.toLowerCase() == 'authorization');

/// One way open in the element: what is common to the three sources.
final class BrowserSession {
  BrowserSession(this.engine, this.request, this.reports)
    : wantPaused = request.paused,
      startAt = request.start,
      sound = request.sound,
      subtitles = request.subtitles;

  final BrowserEngine engine;
  final EngineRequest request;
  final EngineReports reports;

  bool wantPaused;
  Duration? startAt;

  /// What is to be heard, read and held, as last chosen: a way loaded again takes it.
  TrackChoice? sound, subtitles;
  String? heldSize;

  /// A list in parts that is read in whole pieces stays so when loaded again.
  bool wholePieces = false;

  bool shown = false;
  bool ended = false;
  bool _pictured = false;
  bool silenced = false;
  late bool _muted = request.muted;

  void setMuted(bool muted) {
    _muted = muted;
    video.muted = muted || silenced;
  }

  bool _waiting = false;

  /// The picture stands while the sound goes on, which the element does not say; and the source is still to be told,
  /// the element not having said `waiting` of it.
  bool _gone = false, _untold = false;
  bool _played = false;
  bool _openingSeek = false;

  /// A seek under way that the app asked for.
  bool _sought = false;
  Source? source;
  Timer? _tick;

  /// What an opening way waits for before it begins; null: nothing.
  bool Function()? _enough;

  /// The longest it waits once it shows its picture, and the timer of that; null: until [_enough].
  Duration? _atMost;
  Timer? _longest;

  /// Whether one asked to stand paused is said to be there only after the wait.
  bool _keepsBack = false;

  /// Whether [pause] was the last pressed: one pressed before a way knows that it has to wait ends that wait too.
  bool _pausePressed = false;

  /// Keeps an opening way from beginning until [enough] says so, or for [atMost] after its picture is there. Its picture
  /// shows meanwhile. Nothing once the way has been shown.
  void waitFor(
    bool Function() enough, {
    Duration? atMost,
    bool keepsBack = false,
  }) {
    if (shown) return;
    _stopWaiting();
    _enough = enough;
    _atMost = atMost;
    _keepsBack = keepsBack && !_pausePressed;
    _allow();
  }

  /// Calls `play()` while the press that opened or asked may still be being handled, and pauses at once: a browser that
  /// gives sound to a press alone, as WebKit does element by element, then lets the element start when the wait is over.
  void _allow() {
    if (wantPaused) return;
    unawaited(video.play().toDart.then<void>((_) {}, onError: (Object _) {}));
    video.pause();
  }

  /// Whether a way still waits to begin.
  bool get waits => _enough != null;

  /// Looks whether the wait is over: called when something it goes by may have changed.
  void check() {
    final enough = _enough;
    if (ended || enough == null) return;
    if (enough()) return _goAhead();
    final atMost = _atMost;
    if (atMost == null || _longest != null || video.readyState < 2) return;
    _longest = Timer(atMost, _goAhead);
    reports.holding(atMost);
  }

  void _goAhead() {
    if (ended) return;
    _stopWaiting();
    unawaited(begin());
    _ready(playing: false);
  }

  void _stopWaiting() {
    _longest?.cancel();
    _longest = null;
    _enough = null;
  }

  /// Text tracks a script left in the element for an earlier way: an element lets none of them go.
  final left = <web.TextTrack>{};

  /// Loading again, until the element stands at [startAt]: what it says till then is of no place in the item.
  bool _anew = false;
  int _elsewhere = 0;

  /// How often an opening way was asked again for its place and moved from one with nothing at it, and the looks it has
  /// had nothing where it stands.
  int _asked = 0, _moved = 0, _bare = 0;

  /// The most of either. A source can put a place of its own over the one asked for, but what still moves the element
  /// after this many asks will do so again; and a live item's window goes on past a piece that is slow to come.
  static const _asks = 2;

  /// How far short of its end an item is held, in seconds: at the end itself there is nothing to show.
  static const _short = 0.25;

  EngineFacts _told = const EngineFacts();
  final _listening = <(web.EventTarget, String, JSFunction)>[];
  final _cueTracks = <web.TextTrack>{};

  web.HTMLVideoElement get video => engine.video;
  Duration get aheadToRise => engine.aheadToRise;

  /// Set while the element is sent an event for a library's listeners alone.
  bool _deaf = false;

  void listen(
    web.EventTarget target,
    String type,
    void Function(web.Event) heard,
  ) {
    final listener = ((web.Event event) {
      if (!ended && !_deaf) heard(event);
    }).toJS;
    target.addEventListener(type, listener);
    _listening.add((target, type, listener));
  }

  /// Sends the element a [type] that this session does not hear.
  void tellLibrary(String type) {
    _deaf = true;
    video.dispatchEvent(web.Event(type));
    _deaf = false;
  }

  void start() {
    final present = video.textTracks;
    for (var i = 0; i < present.length; i++) {
      left.add(present[i]);
    }
    video
      ..muted = _muted
      ..volume = request.volume
      ..defaultPlaybackRate = _taken(request.speed)
      ..playbackRate = _taken(request.speed);
    listen(video, 'playing', (_) {
      // One of [_allow]'s, paused at once.
      if (_enough != null && video.paused) return;
      _waiting = false;
      _ready(playing: true);
      report();
    });
    listen(video, 'waiting', (_) {
      _waiting = true;
      // A library hears this one itself.
      _untold = false;
      report();
    });
    for (final type in const [
      'loadedmetadata',
      'loadeddata',
      'canplay',
      'seeked',
    ]) {
      listen(video, type, (_) {
        if (type != 'loadedmetadata') _waiting = false;
        if (type == 'seeked' && !video.seeking) _sought = false;
        _picture();
        // Who was told of the picture may have opened another way.
        if (ended) return;
        check();
        _ready(playing: false);
        report();
      });
    }
    listen(video, 'progress', (_) => check());
    // A picture whose size comes after its first data.
    listen(video, 'resize', (_) => _picture());
    // Loaded again before it had begun, as after a move: its picture is gone until it comes anew.
    listen(video, 'emptied', (_) {
      if (shown || !_pictured) return;
      _pictured = false;
      reports.pictured(false);
    });
    for (final type in const [
      'pause',
      'ended',
      'durationchange',
      'resize',
      'ratechange',
    ]) {
      listen(video, type, (_) => report());
    }
    listen(video, 'error', (_) {
      if (video.error != null) source?.elementFailed(video.error!);
    });
    final tracks = video.textTracks;
    listen(tracks, 'addtrack', (_) => _textTracks());
    listen(tracks, 'change', (_) => _textTracks());
    _textTracks();
    _tick = Timer.periodic(const Duration(milliseconds: 250), (_) => _look());
    source = switch (request.way.packaging) {
      Packaging.file || Packaging.stream => ElementSource(this),
      Packaging.hls => HlsSource(this),
      Packaging.dash => DashSource(this),
    };
    unawaited(_attach(source!));
  }

  Future<void> _attach(Source source) async {
    try {
      await source.attach();
    } on ScriptNotLoaded {
      if (!ended) {
        fail(
          PlayerProblem.scriptNotLoaded,
          detail: 'the player script did not load',
        );
      }
    } on Object catch (error) {
      if (!ended) fail(PlayerProblem.broken, detail: '$error');
    }
  }

  /// Starts what the person did not ask to be held. A browser that gives a page no sound before a press gets it muted.
  Future<void> begin() async {
    if (ended || wantPaused || _enough != null) return;
    try {
      await video.play().toDart;
    } on Object catch (error) {
      if (ended || !_notAllowed(error)) return;
      video.muted = true;
      silenced = true;
      try {
        await video.play().toDart;
      } on Object catch (again) {
        if (ended || !_notAllowed(again)) return;
        wantPaused = true;
        _ready(playing: false);
      }
      report();
    }
  }

  bool _notAllowed(Object error) => '$error'.contains('NotAllowedError');

  /// Says that the element has a frame of the way's picture, once until it is emptied.
  void _picture() {
    if (_pictured || video.videoWidth == 0 || video.readyState < 2) return;
    _pictured = true;
    reports.pictured(true);
  }

  /// Says once that the way shows: playing, or held where it was asked to stand.
  void _ready({required bool playing}) {
    if (shown) return;
    if (playing) _played = true;
    if (_openingSeek && startAt != null) {
      if (video.seeking || video.readyState < 2) return;
      final at = _held(startAt!);
      // A source can still apply its own initial position after a seek.
      if ((video.currentTime - at).abs() > 0.25 && _asked < _asks) {
        _asked++;
        video.currentTime = at;
        return;
      }
      playing = _played && !wantPaused && !video.paused;
    }
    if (!playing) {
      if (!wantPaused || video.seeking || video.readyState < 2) return;
      if (_enough != null && _keepsBack) return;
      // One that stays elsewhere for some two seconds is shown where it is.
      final start = startAt;
      if (start != null &&
          !(source?.isLive ?? false) &&
          (video.currentTime - _held(start)).abs() > 1.5 &&
          ++_elsewhere <= 8) {
        return;
      }
    }
    _picture();
    if (ended || shown) return;
    shown = true;
    _stopWaiting();
    reports.position(_now);
    report();
    reports.shown();
  }

  /// [start] in seconds, held short of the end where the element knows a length.
  double _held(Duration start) {
    final at = start.inMicroseconds / 1e6;
    final length = video.duration;
    return length.isFinite && at > length - _short
        ? math.max(0, length - _short)
        : at;
  }

  /// An opening element that has had nothing for two seconds where it was asked to stand is moved to what there is: past
  /// a gap in the pieces, or up to the oldest a live item keeps. A library does that by itself only while it plays.
  void _reach() {
    if (startAt == null ||
        video.readyState == 0 ||
        (video.readyState >= 2 && !video.seeking)) {
      _bare = 0;
      return;
    }
    if (++_bare < 8 || _moved >= _asks) return;
    final kept = (source?.isLive ?? false) ? source?.seekable() : null;
    final oldest = kept == null ? 0.0 : kept.from.inMicroseconds / 1e6;
    var to = video.currentTime;
    if (to < oldest) to = oldest + 0.5;
    final read = video.buffered;
    for (var i = 0; i < read.length; i++) {
      if (read.end(i) <= to) continue;
      if (read.start(i) > to) to = read.start(i) + 0.1;
      break;
    }
    if (to == video.currentTime) return;
    _bare = 0;
    _moved++;
    _goOn(to);
  }

  /// An opening way asked for a place in the piece from [from] to [to], which is not there, goes on after it.
  void passOver(double from, double to) {
    final at = video.currentTime;
    if (!shown && startAt != null && at >= from - 0.1 && at < to) {
      _goOn(to + 0.1);
    }
  }

  void _goOn(double to) {
    startAt = seconds(to);
    source?.moveTo(to);
  }

  /// Whether the element has data where it was asked to stand. One that cannot be moved there is taken where it is after
  /// two seconds of having data.
  bool _stands() {
    if (video.readyState < 2 || video.seeking) return false;
    final start = startAt;
    return start == null ||
        video.currentTime >= _held(start) - 1.5 ||
        ++_elsewhere > 8;
  }

  Duration get _now =>
      Duration(microseconds: (video.currentTime * 1e6).round());

  /// The element's own place, where that is the item's.
  Duration? get positionNow => shown && !_anew && !ended ? _now : null;

  void _look() {
    if (ended) return;
    source?.tick();
    if (!shown) {
      check();
      _reach();
      _ready(playing: false);
      return;
    }
    if (_anew) {
      if (!_stands()) {
        report();
        return;
      }
      _anew = false;
    }
    _lookAtPicture();
    // Below HAVE_CURRENT_DATA there is nothing at the place, and a library that seeks goes on to no picture.
    reports.position(
      _now,
      blank: _gone || video.readyState < 2 || (video.seeking && !_sought),
    );
    reports.buffered(_stretch(video.buffered));
    reports.seekable(source?.seekable());
    _lines();
    report();
  }

  /// Where hls.js or dash.js feed it, the element holds to the sound and goes on past a picture that has run out.
  void _lookAtPicture() {
    final ranges = video.buffered;
    final gone =
        request.hasPicture &&
        video.videoWidth > 0 &&
        (request.way.packaging == Packaging.hls ||
            request.way.packaging == Packaging.dash) &&
        pictureGone(
          at: video.currentTime,
          read: [
            for (var i = 0; i < ranges.length; i++)
              (ranges.start(i), ranges.end(i)),
          ],
          stood: _gone,
          paused: video.paused,
          seeking: video.seeking,
          ended: video.ended,
        );
    if (gone && !_gone) _untold = true;
    _gone = gone;
    // Once it is over: an element that gives up on it later says so itself, and that is one stand.
    if (!gone && _untold) {
      _untold = false;
      source?.pictureStood();
    }
  }

  /// The unbroken stretch around the position.
  PlayerStretch? _stretch(web.TimeRanges ranges) {
    final at = video.currentTime;
    for (var i = 0; i < ranges.length; i++) {
      if (ranges.start(i) - 0.1 <= at && at <= ranges.end(i) + 0.1) {
        return PlayerStretch(seconds(ranges.start(i)), seconds(ranges.end(i)));
      }
    }
    return null;
  }

  /// How much is in hand past the position.
  double get ahead {
    final around = _stretch(video.buffered);
    return around == null
        ? 0
        : around.to.inMicroseconds / 1e6 - video.currentTime;
  }

  void report() {
    final source = this.source;
    if (ended || source == null) return;
    // While loading again the new source knows nothing yet: what was told stays, but for whether it is to play.
    final phase = _anew
        ? (wantPaused ? StreamPhase.paused : StreamPhase.waiting)
        : video.ended
        ? StreamPhase.ended
        : video.paused
        ? StreamPhase.paused
        : _waiting || _gone
        ? StreamPhase.waiting
        : StreamPhase.playing;
    _told = EngineFacts(
      phase: phase,
      length: _anew ? _told.length : source.length,
      isLive: _anew ? _told.isLive : source.isLive,
      silenced: silenced,
      tracks: _anew ? _told.tracks : source.tracks(),
      sizes: _anew ? _told.sizes : source.sizes(),
      size: _anew ? _told.size : source.size(),
      pictureSize: _anew ? _told.pictureSize : _pictureSize(),
      held: _anew ? _told.held : source.held,
      bitsPerSecond: _anew ? _told.bitsPerSecond : source.bitsPerSecond,
    );
    reports.facts(_told);
    if (!_anew) reports.seekable(source.seekable());
  }

  /// An element's own size is the one to show it at: it has the shape of the pixels and the turn reckoned in.
  Size? _pictureSize() => video.videoWidth == 0 || video.videoHeight == 0
      ? null
      : Size(video.videoWidth.toDouble(), video.videoHeight.toDouble());

  void fail(PlayerProblem problem, {int? status, String detail = ''}) {
    if (!ended) reports.failed(problem, status: status, detail: detail);
  }

  /// Every text track is kept unshown, and the cues of those in use are the lines.
  void _textTracks() {
    final tracks = video.textTracks;
    for (var i = 0; i < tracks.length; i++) {
      final track = tracks[i];
      if (track.kind != 'subtitles' && track.kind != 'captions') continue;
      if (track.mode == 'showing') track.mode = 'hidden';
      if (_cueTracks.add(track)) listen(track, 'cuechange', (_) => _lines());
    }
    _lines();
  }

  void _lines() {
    final lines = <String>[];
    for (final track in _cueTracks) {
      if (!(source?.reads(track) ?? false)) continue;
      final cues = track.activeCues;
      if (cues == null) continue;
      for (var i = 0; i < cues.length; i++) {
        final cue = (cues as JSObject).getProperty<JSObject>(i.toJS);
        final text = (cue['text'] as JSString?)?.toDart ?? '';
        final tree = cue['isd'];
        lines.addAll(
          text.isEmpty && tree != null
              ? _treeLines(tree as JSObject)
              : plainLines(text),
        );
      }
    }
    reports.subtitles(lines);
  }

  void play() {
    wantPaused = false;
    _pausePressed = false;
    // Paused for longer than a live item is kept: go on at the oldest there is.
    final kept = source?.seekable();
    if ((source?.isLive ?? false) &&
        kept != null &&
        video.currentTime < kept.from.inMicroseconds / 1e6) {
      _sought = true;
      video.currentTime = kept.from.inMicroseconds / 1e6 + 0.5;
    }
    // One that waits is not begun here, but this may be its press.
    if (_enough != null) _allow();
    unawaited(begin());
  }

  void pause() {
    wantPaused = true;
    _pausePressed = true;
    video.pause();
    // Whoever pauses has what there is to see at once.
    _keepsBack = false;
    _ready(playing: false);
  }

  void seek(Duration to) {
    if (!shown) {
      _openingSeek = true;
      _asked = 0;
      _moved = 0;
    }
    if (!shown || _anew) {
      startAt = to;
      _elsewhere = 0;
    }
    _sought = true;
    _gone = _untold = false;
    video.currentTime = shown ? to.inMicroseconds / 1e6 : _held(to);
  }

  void choose(PlayerTrack track) {
    final chosen = TrackChoice.at(int.parse(track.id.substring(1)));
    if (track.kind == TrackKind.sound) {
      sound = chosen;
    } else {
      subtitles = chosen;
    }
    source?.choose(track);
    report();
  }

  void withoutSubtitles() {
    subtitles = null;
    source?.withoutSubtitles();
    _lines();
    report();
  }

  void hold(String? sizeId) {
    heldSize = sizeId;
    source?.hold(sizeId);
    report();
  }

  /// Inside the person's press: nothing is awaited before the element is told.
  void hear() {
    video.muted = _muted;
    silenced = false;
    if (video.paused && !wantPaused) unawaited(begin());
    report();
  }

  /// The browser dropped what the element had loaded (it moved to another window): the way again from [at].
  void reload(Duration at, bool playing) {
    final old = source;
    if (ended || old == null) return;
    // An element that had not begun stands because it waited: what was asked of the way holds.
    if (shown) wantPaused = !playing;
    _played = false;
    _loadingAgain(at);
    _stopWaiting();
    source = old.anew();
    old.destroy();
    unawaited(_attach(source!));
  }

  /// The source retakes the same element after a media error.
  void recovering() => _loadingAgain(_now);

  void _loadingAgain(Duration at) {
    // Before anything showed, and while loading again already, the element's place is not the item's.
    if (shown && !_anew) startAt = (source?.isLive ?? false) ? null : at;
    _anew = shown;
    _sought = false;
    _gone = _untold = false;
    _elsewhere = 0;
  }

  Map<PlayerDetail, String> details() {
    final quality = video.getVideoPlaybackQuality();
    return {
      if (video.videoWidth > 0)
        PlayerDetail.pictureSize: '${video.videoWidth}x${video.videoHeight}',
      if (video.videoWidth > 0)
        PlayerDetail.droppedFrames: '${quality.droppedVideoFrames}',
      ...?source?.details(),
    };
  }

  void end() {
    if (ended) return;
    ended = true;
    _tick?.cancel();
    _stopWaiting();
    for (final (target, type, listener) in _listening) {
      target.removeEventListener(type, listener);
    }
    _listening.clear();
    try {
      source?.destroy();
    } on Object {
      // Leave the element clean even if the script threw while tearing down.
    }
    source = null;
    final tracks = video.textTracks;
    for (var i = 0; i < tracks.length; i++) {
      final track = tracks[i];
      try {
        // Cues can be reached only in a track that is not disabled, and an element keeps the tracks a script added.
        track.mode = 'hidden';
        final cues = track.cues;
        for (var j = (cues?.length ?? 0) - 1; j >= 0; j--) {
          track.removeCue(
            (cues! as JSObject).getProperty<web.TextTrackCue>(j.toJS),
          );
        }
        track.mode = 'disabled';
      } on Object {
        // Ignore browser tracks that refuse cue removal.
      }
    }
    video
      ..pause()
      ..removeAttribute('src')
      ..load();
  }
}

Duration seconds(num value) => Duration(microseconds: (value * 1e6).round());
