import 'dart:async';

import 'package:caney/playback.dart';
import 'package:caney_core/links.dart';
import 'package:clock/clock.dart';
import 'package:flutter/foundation.dart';

import 'app_player.dart';
import 'engine.dart';
import 'platform.dart';
import 'scrub.dart';
import 'subtitle_text.dart';
import 'values.dart';

/// How long a picture must not have moved before it counts as standing: two of the position's steps.
const _standing = Duration(milliseconds: 500);
const _tick = Duration(milliseconds: 250);

/// A gap this long between two looks is the machine's sleep: a hidden page's timers come once a second.
const _asleep = Duration(seconds: 2);

/// What the player keeps whether or not a way is open, so has an effect at any time.
const _kept = {PlayerAction.speed, PlayerAction.volume, PlayerAction.mute};

/// How long after a list in parts last stood the lists of its server are read in whole pieces from the start: long
/// enough for an app that goes down the sizes of an item, short enough that a link slow for a minute does not keep a
/// whole evening further behind.
const _wholeFor = Duration(minutes: 10);

(String, String, int) _originOf(Uri address) =>
    (address.scheme, address.host, address.port);

String _errorDetail(Object error) {
  try {
    return error.toString();
  } on Object {
    return '';
  }
}

/// What is chosen to be heard and read, for every way tried.
final class _Choices {
  _Choices(this.sound, this.subtitles);

  TrackChoice? sound, subtitles;
}

/// One way being tried: its reports count while it is the player's attempt.
final class _Attempt implements EngineReports {
  _Attempt(this.player, this.index);

  final EnginePlayer player;
  final int index;
  Timer? patience;
  bool began = false;
  EngineFacts? known;

  /// Engine subtitle lines, kept while a file's are shown instead.
  List<String> engineLines = const [];

  bool get live => player._attempt == this;

  void over() => patience?.cancel();

  @override
  void failed(PlayerProblem problem, {int? status, String detail = ''}) {
    if (live) player._failed(this, problem, status, detail);
  }

  @override
  void facts(EngineFacts facts) {
    if (live) player._facts(this, facts);
  }

  @override
  void pictured(bool there) {
    if (live && player._hasPicture) player._pictureThere.value = there;
  }

  @override
  void holding(Duration atMost) {
    if (live && !began) player._allow(this, atMost);
  }

  @override
  void tookWholePieces() {
    if (live) player._partsStood(player._ways[index]);
  }

  @override
  void position(Duration position, {bool blank = false}) {
    if (live) player._moved(position, blank);
  }

  @override
  void buffered(PlayerStretch? stretch) {
    if (live) player._buffered.value = stretch;
  }

  @override
  void seekable(PlayerStretch? stretch) {
    if (!live) return;
    final before = player._seekable.value;
    player._seekable.value = stretch;
    if ((before == null) != (stretch == null)) player._publish(this);
  }

  @override
  void subtitles(List<String> lines) {
    if (!live) return;
    engineLines = lines;
    player._lines();
  }

  @override
  void piece({
    required Uri from,
    required DateTime asked,
    required DateTime firstByte,
    required DateTime lastByte,
    required int bytes,
    bool serverWaited = false,
  }) {
    if (live) {
      player._piece(
        from: from,
        asked: asked,
        firstByte: firstByte,
        lastByte: lastByte,
        bytes: bytes,
        serverWaited: serverWaited,
      );
    }
  }

  @override
  void shown() {
    if (live) player._shown(this);
  }
}

/// The way-after-way of an [AppPlayer], over one [PlayerEngine].
final class EnginePlayer implements AppPlayer {
  EnginePlayer(this.engine, {this.patience = const Duration(seconds: 15)})
    : host = PictureHost(engine.picture, resume: engine.resume);

  final PlayerEngine engine;
  final Duration patience;

  @override
  final PictureHost host;

  final _state = ValueNotifier(const PlayerState(can: _kept));
  final _position = ValueNotifier(Duration.zero);
  final _buffered = ValueNotifier<PlayerStretch?>(null);
  final _seekable = ValueNotifier<PlayerStretch?>(null);
  final _stoodStill = ValueNotifier(Duration.zero);
  final _subtitles = ValueNotifier<List<String>>(const []);
  final _pictureThere = ValueNotifier(false);

  @override
  ValueListenable<bool> get pictureThere => _pictureThere;
  @override
  ValueListenable<bool?> get pictureFullscreen => engine.pictureFullscreen;
  @override
  ValueListenable<PlayerState> get state => _state;
  @override
  ValueListenable<Duration> get position => _position;
  @override
  Duration get positionNow {
    final attempt = _attempt;
    final at = _position.value;
    if (attempt == null || !attempt.began) return at;
    final read = engine.positionNow;
    if (read != null) return read;
    if (attempt.known?.phase != StreamPhase.playing ||
        _stoodStill.value > Duration.zero) {
      return at;
    }
    final on = at + clock.now().difference(_saidAt) * _speed;
    final length = _state.value.length;
    return length != null && on > length ? length : on;
  }

  @override
  ValueListenable<PlayerStretch?> get buffered => _buffered;
  @override
  ValueListenable<PlayerStretch?> get seekable => _seekable;
  @override
  ValueListenable<Duration> get stoodStill => _stoodStill;
  @override
  ValueListenable<List<String>> get subtitles => _subtitles;

  bool _disposed = false;

  /// Counts `open`, `close` and `dispose`, so that what one of them left behind stops.
  int _opening = 0;
  Completer<PlayerWay?>? _completer;
  _Attempt? _attempt;
  List<PlayerWay> _ways = const [];
  List<PlayerFailure> _failures = const [];
  _Choices _choices = _Choices(null, null);
  bool _hasPicture = true;
  bool _wantPaused = false;
  int? _link;

  /// The size to begin with while nothing is known of the link.
  int? _beginAt;

  /// The item's length, once a way of this `open` has said it: the next shows it as it opens.
  Duration? _length;

  /// Counts the engine's words on the position, to tell whether it said one as it was asked to seek.
  int _said = 0;

  /// When a list in parts last stood, by the origin of the address the app gave for its way.
  final _stoodAt = <(String, String, int), DateTime>{};

  /// What has been measured of the link to each origin, kept in memory across ways.
  final _links = <String, LinkMeasure>{};
  double _speed = 1, _volume = 1;
  bool _muted = false;

  /// The subtitle file chosen, by its place in the way's [PlayerWay.subtitles].
  int? _file;

  /// Files read, by their place; a list still empty while it is on its way.
  final _cues = <int, List<Cue>>{};

  Timer? _watch;

  /// When the position was last said, or began to move: [positionNow] counts on from there.
  DateTime _saidAt = clock.now();
  DateTime _movedAt = clock.now();
  late DateTime _lastLookAt;
  bool _missedLook = false;
  Duration? _lookedAt;

  @override
  Future<PlayerWay?> open(
    List<PlayerWay> ways, {
    Duration? start,
    bool paused = false,
    bool hasPicture = true,
    TrackChoice? sound,
    TrackChoice? subtitles,
    int? linkBitsPerSecond,
    int? beginAtBitsPerSecond,
  }) {
    _checkAlive();
    if (beginAtBitsPerSecond != null && beginAtBitsPerSecond <= 0) {
      throw ArgumentError.value(
        beginAtBitsPerSecond,
        'beginAtBitsPerSecond',
        'must be above 0',
      );
    }
    final opening = ++_opening;
    _length = null;
    _let(ways.isEmpty ? Duration.zero : start ?? Duration.zero);
    // A listener told just now may have opened or closed: that call has the player.
    if (opening != _opening) return Future.value();
    final completer = _completer = Completer<PlayerWay?>();
    _ways = List.unmodifiable(ways);
    _failures = const [];
    _choices = _Choices(sound, subtitles);
    _hasPicture = hasPicture;
    _wantPaused = paused;
    _link = linkBitsPerSecond;
    _beginAt = beginAtBitsPerSecond;
    if (ways.isEmpty) {
      _complete(null);
      _leaveFullscreen();
      _show(
        PlayerState(
          phase: PlayerPhase.failed,
          speed: _speed,
          volume: _volume,
          muted: _muted,
          can: _kept,
        ),
      );
    } else {
      _show(_stateOf(ways.first, PlayerPhase.opening));
      if (opening == _opening) unawaited(_tryFrom(opening, 0, start, false));
    }
    return completer.future;
  }

  void _checkAlive() {
    if (_disposed) throw StateError('the player is disposed');
  }

  void _complete(PlayerWay? way) {
    final completer = _completer;
    _completer = null;
    if (completer != null && !completer.isCompleted) completer.complete(way);
  }

  /// Ends what is open and clears its values, the position to [at]. Listeners are told last, and may open or close while
  /// they are.
  void _let([Duration at = Duration.zero]) {
    _stop();
    _position.value = at;
    _clearPicture();
  }

  /// Ends the `open` that waits, the attempt and its stream; no listener is told.
  void _stop() {
    _complete(null);
    final attempt = _attempt;
    _attempt = null;
    attempt?.over();
    if (attempt != null) _closeEngine();
    _watch?.cancel();
    _watch = null;
    _file = null;
    _cues.clear();
  }

  /// Closes the engine's current stream; an error while tearing down must not stall the next way.
  void _closeEngine() {
    try {
      engine.close();
    } on Object {
      // Nothing to recover: the attempt is already gone.
    }
  }

  void _clearPicture() {
    _pictureThere.value = false;
    _buffered.value = null;
    _seekable.value = null;
    _stoodStill.value = Duration.zero;
    _subtitles.value = const [];
  }

  void _show(PlayerState state) => _state.value = state;

  Future<bool> _unsupported(PlayerWay way) async {
    final scheme = way.address.scheme.toLowerCase();
    if (scheme != 'http' && scheme != 'https') return true;
    if (!engine.use(way.packaging).reads) return true;
    if (way.headers.isNotEmpty) {
      switch (engine.headerReach(way)) {
        case HeaderReach.never:
          return true;
        case HeaderReach.everywhere when !way.allAtOrigin:
          return true;
        case HeaderReach.everywhere || HeaderReach.atOrigin:
          break;
      }
    }
    return await engine.plays(way.packaging, way.codecs) == Plays.no;
  }

  Future<void> _tryFrom(
    int opening,
    int index,
    Duration? start,
    bool carried,
  ) async {
    try {
      for (var i = index; i < _ways.length; i++) {
        final way = _ways[i];
        _show(_stateOf(way, PlayerPhase.opening));
        if (opening != _opening) return;
        final bool unsupported;
        try {
          unsupported = await _unsupported(way);
        } on Object catch (error) {
          if (opening != _opening) return;
          _add(way, PlayerProblem.broken, null, _errorDetail(error), i);
          continue;
        }
        if (opening != _opening) return;
        if (unsupported) {
          _add(way, PlayerProblem.unsupported, null, '', i);
          continue;
        }
        _attempting(opening, i, way, start, carried);
        return;
      }
      if (opening == _opening) _over();
    } on Object {
      if (opening == _opening) _over();
    }
  }

  void _attempting(
    int opening,
    int index,
    PlayerWay way,
    Duration? start,
    bool carried,
  ) {
    _cues.clear();
    _file = null;
    _clearPicture();
    if (opening != _opening) return;
    final attempt = _attempt = _Attempt(this, index);
    _allow(attempt, Duration.zero);
    // What a way that fails at once carries to the next.
    _start = start;
    _carried = carried;
    try {
      // Anything measured, before the first piece too, goes before the app's size to begin with.
      final link = _link ?? _measured(way.address);
      engine.open(
        EngineRequest(
          way: way,
          start: start,
          carried: carried,
          wholePieces: _wholePieces(way),
          paused: _wantPaused,
          hasPicture: _hasPicture,
          sound: _choices.sound,
          subtitles: _choices.subtitles,
          linkBitsPerSecond: link,
          beginAtBitsPerSecond: link == null ? _beginAt : null,
          speed: _speed,
          volume: _volume,
          muted: _muted,
        ),
        attempt,
      );
    } on Object catch (error) {
      attempt.failed(PlayerProblem.broken, detail: _errorDetail(error));
    }
  }

  Duration? _start;
  bool _carried = false;

  /// Gives [attempt] the patience of its way, after [first], to begin in.
  void _allow(_Attempt attempt, Duration first) {
    attempt.patience?.cancel();
    attempt.patience = Timer(
      first + (_ways[attempt.index].patience ?? patience),
      () => attempt.failed(
        PlayerProblem.unreachable,
        detail: 'nothing showed within the patience',
      ),
    );
  }

  void _partsStood(PlayerWay way) =>
      _stoodAt[_originOf(way.address)] = clock.now();

  void _piece({
    required Uri from,
    required DateTime asked,
    required DateTime firstByte,
    required DateTime lastByte,
    required int bytes,
    required bool serverWaited,
  }) {
    final origin = originKey(from);
    if (origin == null) return;
    (_links[origin] ??= LinkMeasure()).piece(
      asked: asked,
      firstByte: firstByte,
      lastByte: lastByte,
      bytes: bytes,
      serverWaited: serverWaited,
    );
  }

  @override
  PlayerLink? linkTo(Uri address) {
    final origin = originKey(address);
    if (origin == null) return null;
    return _links[origin]?.link ?? linkFromLoads(platformLoads(origin));
  }

  /// An address that cannot be read has nothing measured: it fails as any other, in its own time.
  int? _measured(Uri address) {
    try {
      return linkTo(address)?.bitsPerSecond.round();
    } on Object {
      return null;
    }
  }

  bool _wholePieces(PlayerWay way) {
    if (_stoodAt.isEmpty) return false;
    final at = _stoodAt[_originOf(way.address)];
    return at != null && clock.now().difference(at) < _wholeFor;
  }

  /// A state of [way] with nothing known of it yet.
  PlayerState _stateOf(PlayerWay way, PlayerPhase phase) => PlayerState(
    phase: phase,
    way: way,
    length: _length,
    speed: _speed,
    volume: _volume,
    muted: _muted,
    can: const {..._kept, PlayerAction.play, PlayerAction.pause},
    failures: _failures,
  );

  void _add(
    PlayerWay way,
    PlayerProblem problem,
    int? status,
    String detail,
    int index,
  ) {
    _failures = List.unmodifiable([
      ..._failures,
      PlayerFailure(
        way: way,
        problem: problem,
        status: status,
        detail: scrub(detail, way),
        next: index + 1 < _ways.length ? _ways[index + 1] : null,
      ),
    ]);
  }

  /// A full screen with no way left to show in it is left, so that what the app says of that is seen.
  void _leaveFullscreen() {
    if (engine.pictureFullscreen.value ?? false) {
      engine.requestPictureFullscreen(false);
    }
  }

  void _over() {
    _leaveFullscreen();
    _stop();
    _stoodStill.value = Duration.zero;
    _show(
      PlayerState(
        phase: PlayerPhase.failed,
        way: _state.value.way,
        speed: _speed,
        volume: _volume,
        muted: _muted,
        can: _kept,
        failures: _failures,
      ),
    );
  }

  void _failed(
    _Attempt attempt,
    PlayerProblem problem,
    int? status,
    String detail,
  ) {
    final opening = _opening;
    final way = _ways[attempt.index];
    attempt.over();
    var start = _start;
    var carried = _carried;
    if (attempt.began) {
      // One that played gives its place, unless the item is live: then the next goes to the newest.
      final live = attempt.known?.isLive ?? false;
      start = live ? null : _position.value;
      carried = !live;
      _link = attempt.known?.bitsPerSecond ?? _link;
    }
    _add(way, problem, status, detail, attempt.index);
    _attempt = null;
    _closeEngine();
    _watch?.cancel();
    _watch = null;
    _position.value = start ?? Duration.zero;
    _clearPicture();
    if (opening == _opening) {
      unawaited(_tryFrom(opening, attempt.index + 1, start, carried));
    }
  }

  void _shown(_Attempt attempt) {
    if (attempt.began) return;
    attempt.began = true;
    attempt.over();
    _saidAt = _movedAt = _lastLookAt = clock.now();
    _missedLook = false;
    // Before any listener can put another `open` in this one's place.
    _complete(_ways[attempt.index]);
    _watch ??= Timer.periodic(_tick, (_) => _look());
    _subtitleChoice(attempt);
    _publish(attempt);
    _lines();
  }

  void _facts(_Attempt attempt, EngineFacts facts) {
    final before = attempt.known;
    attempt.known = facts;
    // Time stood while paused is not standing still.
    if (before?.phase == StreamPhase.paused) _movedAt = clock.now();
    if (before?.phase != StreamPhase.playing) _saidAt = clock.now();
    _publish(attempt);
  }

  void _publish(_Attempt attempt) {
    if (!attempt.live) return;
    final facts = attempt.known ?? const EngineFacts();
    _length = facts.isLive ? null : facts.length ?? _length;
    final way = _ways[attempt.index];
    final tracks = _tracks(way, facts);
    _show(
      PlayerState(
        phase: !attempt.began
            ? PlayerPhase.opening
            : switch (facts.phase) {
                StreamPhase.playing => PlayerPhase.playing,
                StreamPhase.paused => PlayerPhase.paused,
                StreamPhase.waiting => PlayerPhase.waiting,
                StreamPhase.ended => PlayerPhase.ended,
              },
        way: way,
        length: attempt.began && facts.length == null ? null : _length,
        isLive: facts.isLive,
        speed: _speed,
        volume: _volume,
        muted: _muted,
        silenced: facts.silenced,
        can: Set.unmodifiable({
          PlayerAction.speed,
          PlayerAction.volume,
          PlayerAction.mute,
          if (facts.phase != StreamPhase.playing || !attempt.began)
            PlayerAction.play,
          if (facts.phase != StreamPhase.paused || !attempt.began)
            PlayerAction.pause,
          if (_seekable.value != null) PlayerAction.seek,
          if (_seekable.value != null && facts.isLive) PlayerAction.toNewest,
          if (tracks.any((track) => !track.chosen)) PlayerAction.track,
          if (tracks.any(
            (track) => track.kind == TrackKind.subtitles && track.chosen,
          ))
            PlayerAction.withoutSubtitles,
          if (facts.sizes.isNotEmpty) PlayerAction.hold,
        }),
        tracks: tracks,
        sizes: facts.sizes,
        size: facts.size,
        pictureSize: facts.pictureSize,
        held: facts.held,
        bitsPerSecond: facts.bitsPerSecond,
        failures: _failures,
      ),
    );
    if (facts.phase == StreamPhase.paused || facts.phase == StreamPhase.ended) {
      _stoodStill.value = Duration.zero;
    }
  }

  List<PlayerTrack> _tracks(PlayerWay way, EngineFacts facts) => [
    for (final track in facts.tracks)
      _file != null && track.kind == TrackKind.subtitles && track.chosen
          ? PlayerTrack(
              id: track.id,
              kind: track.kind,
              place: track.place,
              language: track.language,
              title: track.title,
            )
          : track,
    for (final (i, file) in way.subtitles.indexed)
      PlayerTrack(
        id: '$_fileId$i',
        kind: TrackKind.subtitles,
        language: file.language,
        title: file.title,
        chosen: _file == i,
      ),
  ];

  static const _fileId = 'file:';

  /// Takes a file beside the item when the language asked for is in none of the tracks inside it.
  void _subtitleChoice(_Attempt attempt) {
    final choice = _choices.subtitles;
    if (_file != null || choice == null || choice.language == null) return;
    final inside = attempt.known?.tracks ?? const <PlayerTrack>[];
    final found = inside.any(
      (track) =>
          track.kind == TrackKind.subtitles &&
          choice.fits(place: track.place, language: track.language),
    );
    if (found) return;
    final files = _ways[attempt.index].subtitles;
    final at = files.indexWhere((file) => choice.fits(language: file.language));
    if (at < 0) return;
    try {
      engine.withoutSubtitles();
    } on Object {
      return;
    }
    _useFile(attempt, at);
  }

  void _useFile(_Attempt attempt, int at) {
    // What was just asked of the engine may have ended this way.
    if (!attempt.live) return;
    _file = at;
    if (!_cues.containsKey(at)) {
      _cues[at] = const [];
      unawaited(_read(attempt, at));
    }
    _lines();
  }

  Future<void> _read(_Attempt attempt, int at) async {
    List<Cue>? cues;
    try {
      final way = _ways[attempt.index];
      final file = way.subtitles[at];
      final scheme = file.address.scheme.toLowerCase();
      if (scheme != 'http' && scheme != 'https') return;
      final text = await engine.readText(
        file.address,
        headers: sameOrigin('${file.address}', '${way.address}')
            ? way.headers
            : const {},
      );
      if (text != null && attempt.live) cues = parseCues(text);
    } on Object {
      cues = null;
    }
    if (!attempt.live) return;
    if (cues == null) {
      // Asked for again when it is chosen again.
      _cues.remove(at);
      return;
    }
    _cues[at] = cues;
    _lines();
  }

  /// The lines shown now: the chosen file's at [position], else the engine's.
  void _lines() {
    final attempt = _attempt;
    final at = _file;
    final lines = attempt == null || !attempt.began
        ? const <String>[]
        : at == null
        ? attempt.engineLines
        : linesAt(_cues[at] ?? const [], _position.value);
    if (!listEquals(lines, _subtitles.value)) {
      _subtitles.value = List.unmodifiable(lines);
    }
  }

  void _moved(Duration position, bool blank) {
    _said++;
    _saidAt = clock.now();
    if (position != _position.value) {
      _position.value = position;
      // A place gone to with nothing to show is not moving. Sound alone goes by its place only.
      if (blank && _hasPicture) {
        _lookedAt = position;
      } else {
        _movedAt = clock.now();
        _stoodStill.value = Duration.zero;
      }
    }
    if (_file != null) _lines();
  }

  void _look() {
    final attempt = _attempt;
    if (attempt == null || !attempt.began) return;
    final now = clock.now();
    final gap = now.difference(_lastLookAt);
    // Overdue callbacks can arrive together. Wait for a separate observation to restart.
    if (_missedLook && gap >= Duration.zero && gap < _tick ~/ 2) return;
    _lastLookAt = now;
    // A missed look breaks the run of observations.
    if (gap < Duration.zero || gap >= _asleep) {
      _missedLook = true;
      _stoodStill.value = Duration.zero;
      return;
    }
    if (_missedLook) {
      _missedLook = false;
      _movedAt = now;
    }
    final phase = attempt.known?.phase;
    if (phase == StreamPhase.paused || phase == StreamPhase.ended) return;
    // Standing is what two looks saw: a timer held back can come before the engine's own has told the new place.
    final same = _position.value == _lookedAt;
    _lookedAt = _position.value;
    final stood = now.difference(_movedAt);
    _stoodStill.value = !same || stood < _standing ? Duration.zero : stood;
  }

  @override
  Future<void> play() async {
    _checkAlive();
    _wantPaused = false;
    _movedAt = clock.now();
    if (_attempt != null) engine.play();
  }

  @override
  Future<void> pause() async {
    _checkAlive();
    _wantPaused = true;
    _movedAt = clock.now();
    _stoodStill.value = Duration.zero;
    if (_attempt != null) engine.pause();
  }

  @override
  Future<void> seek(Duration to) async {
    _checkAlive();
    final range = _seekable.value;
    final attempt = _attempt;
    if (attempt == null || range == null) return;
    final held = to < range.from
        ? range.from
        : to > range.to
        ? range.to
        : to;
    _movedAt = clock.now();
    _stoodStill.value = Duration.zero;
    if (!attempt.live) return;
    // A way that has not begun starts where the app last asked, and so does the one after it.
    if (!attempt.began) {
      _start = held;
      _carried = false;
    }
    final said = _said;
    engine.seek(held);
    if (!attempt.live || said != _said) return;
    // The place asked for, until the engine says its own.
    _saidAt = clock.now();
    _position.value = held;
    if (_file != null) _lines();
  }

  @override
  Future<void> toNewest() async {
    _checkAlive();
    final range = _seekable.value;
    if (_state.value.isLive && range != null) await seek(range.to);
  }

  @override
  Future<void> setSpeed(double speed) async {
    _checkAlive();
    if (speed <= 0) {
      throw ArgumentError.value(speed, 'speed', 'must be above 0');
    }
    _speed = speed;
    if (_attempt != null) engine.setSpeed(speed);
    _again();
  }

  @override
  Future<void> setVolume(double volume) async {
    _checkAlive();
    _volume = volume.clamp(0, 1).toDouble();
    if (_attempt != null) engine.setVolume(_volume);
    _again();
  }

  @override
  Future<void> setMuted(bool muted) async {
    _checkAlive();
    _muted = muted;
    if (_attempt != null) engine.setMuted(muted);
    _again();
  }

  /// The state with what the player itself changed.
  void _again() {
    final attempt = _attempt;
    if (attempt != null) {
      _publish(attempt);
      return;
    }
    final now = _state.value;
    _show(
      PlayerState(
        phase: now.phase,
        way: now.way,
        length: now.length,
        speed: _speed,
        volume: _volume,
        muted: _muted,
        can: now.can,
        failures: now.failures,
      ),
    );
  }

  @override
  Future<void> choose(PlayerTrack track) async {
    _checkAlive();
    if (track.kind == TrackKind.picture) return;
    final attempt = _attempt;
    if (attempt == null) return;
    final choice = track.place != null
        ? TrackChoice.at(track.place!)
        : track.language != null
        ? TrackChoice.language(track.language!)
        : null;
    if (track.kind == TrackKind.sound) {
      _choices.sound = choice ?? _choices.sound;
      engine.choose(track);
      return;
    }
    if (track.id.startsWith(_fileId)) {
      final at = int.parse(track.id.substring(_fileId.length));
      // A file's choice carries to the next way by its language alone: files have no place.
      _choices.subtitles = track.language == null
          ? null
          : TrackChoice.language(track.language!);
      engine.withoutSubtitles();
      _useFile(attempt, at);
    } else {
      _choices.subtitles = choice;
      _file = null;
      engine.choose(track);
    }
    _lines();
    _publish(attempt);
  }

  @override
  Future<void> withoutSubtitles() async {
    _checkAlive();
    _choices.subtitles = null;
    final attempt = _attempt;
    if (attempt == null) return;
    _file = null;
    engine.withoutSubtitles();
    _lines();
    _publish(attempt);
  }

  @override
  Future<void> hold(PlayerSize? size) async {
    _checkAlive();
    if (_attempt != null) engine.hold(size?.id);
  }

  @override
  void requestPictureFullscreen(bool on) {
    _checkAlive();
    engine.requestPictureFullscreen(on);
  }

  @override
  Future<void> hear() {
    _checkAlive();
    // Before anything is awaited: a browser gives the sound to the press alone.
    if (_attempt != null) engine.hear();
    return Future.value();
  }

  @override
  Future<Map<PlayerDetail, String>> details() {
    _checkAlive();
    return _attempt == null ? Future.value(const {}) : engine.details();
  }

  @override
  Future<void> close() async {
    _checkAlive();
    final opening = ++_opening;
    _ways = const [];
    _failures = const [];
    _length = null;
    _leaveFullscreen();
    _let();
    if (opening == _opening) {
      _show(
        PlayerState(speed: _speed, volume: _volume, muted: _muted, can: _kept),
      );
    }
  }

  @override
  Future<void> dispose() async {
    if (_disposed) return;
    _disposed = true;
    _opening++;
    _leaveFullscreen();
    _stop();
    host.dispose();
    engine.dispose();
    _state.dispose();
    _position.dispose();
    _buffered.dispose();
    _seekable.dispose();
    _stoodStill.dispose();
    _subtitles.dispose();
    _pictureThere.dispose();
  }
}
