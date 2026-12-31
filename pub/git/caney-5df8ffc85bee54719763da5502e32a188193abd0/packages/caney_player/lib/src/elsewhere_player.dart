import 'dart:async';

import 'package:clock/clock.dart';
import 'package:flutter/foundation.dart';

import 'elsewhere_command.dart';
import 'elsewhere_state.dart';
import 'player_controls.dart';
import 'values.dart';

const _step = Duration(milliseconds: 250);
const _deadline = Duration(seconds: 5);

/// For a track, which a device may load anew, and for a command it is still at work on.
const _longDeadline = Duration(seconds: 15);
const _small = Duration(seconds: 1);

/// A state made this long after the device took a command is its word on it.
const _settled = Duration(seconds: 2);

/// A state with no order made this much before the last one is out of date.
const _older = Duration(milliseconds: 500);

/// What the device has where it has something on that no state names: somebody else's.
final _theirs = Object();

const _playAndPause = {PlayerAction.play, PlayerAction.pause};

Duration _nonnegative(Duration value) =>
    value < Duration.zero ? Duration.zero : value;

Duration _scaled(Duration value, double speed) =>
    Duration(microseconds: (value.inMicroseconds * speed).round());

Duration _inside(Duration at, PlayerStretch? range) {
  if (range == null) return _nonnegative(at);
  if (at < range.from) return range.from;
  return at > range.to ? range.to : at;
}

/// The place shown while a command waits for the device.
final class _Motion {
  const _Motion(this.position, this.since, this.runs, this.speed);

  final Duration? position;
  final Duration since;
  final bool runs;
  final double speed;

  Duration? at(Duration now) {
    final start = position;
    if (start == null || !runs) return start;
    return start + _scaled(now - since, speed);
  }
}

final class _Pending {
  _Pending(this.command, this.oldTrack);
  final ElsewhereCommand command;
  final PlayerTrack? oldTrack;
  final done = Completer<void>();
  late Timer deadline;

  /// When it went out, and when the app's callback said the device took it.
  Duration? sentAt, takenAt;

  /// How far behind the newest it was as the command was asked.
  Duration? behind;

  /// A state from after it went out has come, and the latest one says the device is at work.
  bool answered = false, working = false;

  /// The device's latest word is what was asked.
  bool seen = false;
}

// Set all readings before telling any of their listeners.
final class _Reading<T> extends ChangeNotifier implements ValueListenable<T> {
  _Reading(this._value);
  T _value;
  @override
  T get value => _value;

  void tell() => notifyListeners();

  bool put(T next) {
    if (_value == next) return false;
    _value = next;
    return true;
  }
}

/// Playback controls for a device managed by the app.
final class ElsewherePlayer implements PlayerControls {
  ElsewherePlayer({
    required Stream<ElsewhereState> states,
    required this._take,
  }) {
    _subscription = states.listen(
      _receive,
      onError: (Object error, StackTrace stack) => _unavailable(),
      onDone: _unavailable,
    );
  }

  final FutureOr<bool> Function(ElsewhereCommand) _take;
  late final StreamSubscription<ElsewhereState> _subscription;
  final _clock = clock.stopwatch()..start();
  final _reported = _Reading(const ElsewhereState());
  final _state = _Reading(const PlayerState());
  final _position = _Reading(Duration.zero);
  final _seekable = _Reading<PlayerStretch?>(null);
  final _stoodStill = _Reading(Duration.zero);
  final _buffered = _Reading<PlayerStretch?>(null);
  final _subtitles = _Reading<List<String>>(const []);
  final _results = StreamController<ElsewhereCommandResult>.broadcast();

  final _pending = <Object, _Pending>{};
  Timer? _ticker;
  Timer? _send;
  Duration _nextSend = Duration.zero;
  bool _disposed = false;

  /// The latest state of any kind, and the latest the device itself was in.
  ElsewhereState _observed = const ElsewhereState();
  ElsewhereState _last = const ElsewhereState();
  Duration? _madeAt;
  int? _order;
  Object? _item;

  /// The latest state that had a place: it stays until another comes. Counting on from it stopped at
  /// [_stopped], where it has.
  ElsewhereState? _placed;
  Duration _placedAt = Duration.zero;
  Duration? _stopped;

  Duration? _waitingSince;
  bool _played = false;

  /// How far ahead of the device's word the place still is, as of [_biasedAt]; it eases away.
  Duration _bias = Duration.zero;
  Duration _biasedAt = Duration.zero;
  _Motion? _motion;

  /// What the app's states said last: presence, reason, whose hands.
  ValueListenable<ElsewhereState> get reported => _reported;

  /// The app's id of what the device has on, or had before it went idle. Null: none yet, or somebody else's.
  Object? get item => identical(_item, _theirs) ? null : _item;

  /// Whether what the device has may be [item]: false once it has had something else on, named or not.
  bool has(Object? item) => _item == null || _item == item;

  /// One for every command asked for.
  Stream<ElsewhereCommandResult> get commandResults => _results.stream;

  @override
  ValueListenable<PlayerState> get state => _state;
  @override
  ValueListenable<Duration> get position => _position;
  @override
  Duration get positionNow => _visibleAt(_clock.elapsed) ?? Duration.zero;
  @override
  ValueListenable<PlayerStretch?> get buffered => _buffered;
  @override
  ValueListenable<PlayerStretch?> get seekable => _seekable;
  @override
  ValueListenable<Duration> get stoodStill => _stoodStill;
  @override
  ValueListenable<List<String>> get subtitles => _subtitles;

  bool get _present => _observed.presence == ElsewherePresence.present;

  bool get _live {
    final placed = _placed ?? _last;
    return placed.isLive || placed.liveRange != null;
  }

  /// How long [_placed] is counted on at [now].
  Duration _ageAt(Duration now) =>
      _nonnegative(_placed!.age) + _nonnegative((_stopped ?? now) - _placedAt);

  PlayerStretch? _rangeAt(Duration now) {
    final placed = _placed;
    if (placed == null) return null;
    if (!_live) {
      final length = placed.length;
      return length == null
          ? null
          : PlayerStretch(Duration.zero, _nonnegative(length));
    }
    final range = placed.liveRange;
    if (range == null || range.from > range.to) return null;
    final age = placed.phase == PlayerPhase.ended ? Duration.zero : _ageAt(now);
    return PlayerStretch(
      placed.liveMoves ? range.from + age : range.from,
      range.to + age,
    );
  }

  /// The place by the device's word alone.
  Duration? _actualAt(Duration now) {
    final placed = _placed;
    if (placed == null) return null;
    final advance = placed.phase == PlayerPhase.playing
        ? _scaled(_ageAt(now), placed.speed)
        : Duration.zero;
    return _inside(placed.position! + advance, _rangeAt(now));
  }

  Duration? _visibleAt(Duration now) {
    final motion = _motion;
    if (motion != null) {
      final at = motion.at(now);
      return at == null ? null : _inside(at, _rangeAt(now));
    }
    final actual = _actualAt(now);
    if (actual == null) return null;
    final eased = _scaled(
      _nonnegative((_stopped ?? now) - _biasedAt),
      _placed!.speed / 4,
    );
    final magnitude = _nonnegative(_bias.abs() - eased);
    final correction = _bias.isNegative ? -magnitude : magnitude;
    return _inside(actual + correction, _rangeAt(now));
  }

  Duration? _behindAt(Duration now, Duration? at) {
    final placed = _placed;
    if (placed == null || at == null) return null;
    final behind = placed.behind;
    if (behind != null) {
      return _nonnegative(behind + _ageAt(now) - (at - placed.position!));
    }
    final range = _rangeAt(now);
    return range == null ? null : _nonnegative(range.to - at);
  }

  /// Where the item is, for a move: by what the device last said, or where a seek still out sends it.
  /// Kept when it is away or gone. Null: it has no place.
  PlaybackPlace? get playhead {
    final placed = _placed;
    if (placed == null) return null;
    final now = _clock.elapsed;
    final asked = switch (_request(_seekLane)) {
      ElsewhereSeek(:final to) => to,
      ElsewhereNewest() => _rangeAt(now)?.to,
      _ => null,
    };
    final at = asked ?? _actualAt(now)!;
    if (!_live) return PlaybackPlace(position: at);
    return PlaybackPlace(
      position: at,
      isLive: true,
      behind: _behindAt(now, at),
      shownAt: placed.shownAt?.add(at - placed.position!),
    );
  }

  void _unavailable() {
    if (_present) _receive(const ElsewhereState.away(null));
  }

  void _drop() {
    for (final entry in _pending.entries.toList()) {
      _finish(entry.key, entry.value, ElsewhereCommandOutcome.unavailable);
    }
    _motion = null;
    _waitingSince = null;
  }

  void _receive(ElsewhereState report) {
    if (_disposed || _observed.presence == ElsewherePresence.gone) return;
    final now = _clock.elapsed;
    if (report.presence != ElsewherePresence.present) {
      _observed = report;
      _stopped ??= now;
      // A link that comes again may number from the start.
      _madeAt = null;
      _order = null;
      _drop();
      _publish(now);
      return;
    }
    final madeAt = now - _nonnegative(report.age);
    final latest = _madeAt;
    final order = report.order;
    if (order == null) {
      if (latest != null && madeAt < latest - _older) return;
    } else {
      if (_order != null && order < _order!) return;
      _order = order;
    }
    _madeAt = latest == null || madeAt > latest ? madeAt : latest;

    // Only an idle device that names nothing still has what it had.
    final item =
        report.item ?? (report.phase == PlayerPhase.idle ? _item : _theirs);
    final another = _item != null && item != _item;
    _item = item;
    if (another) {
      _drop();
      _placed = null;
      _played = false;
    }
    var from = _present && !another ? _visibleAt(now) : null;
    final held = from ?? _actualAt(now);
    _observed = report;
    _last = report;
    _bias = Duration.zero;
    if (report.position != null) {
      _placed = report;
      _placedAt = now;
      _stopped = null;
    } else {
      // The last place stays, and nothing is counted on from it.
      _stopped ??= now;
    }

    if (report.phase == PlayerPhase.playing ||
        report.phase == PlayerPhase.paused) {
      _played = true;
    } else if (report.phase != PlayerPhase.waiting) {
      _played = false;
    }
    _waitingSince = _played && report.phase == PlayerPhase.waiting
        ? _waitingSince ?? now
        : null;

    for (final entry in _pending.entries.toList()) {
      final outcome = _word(entry.value, madeAt, now);
      if (outcome == null) continue;
      _finish(entry.key, entry.value, outcome);
      if (entry.key == _seekLane &&
          outcome != ElsewhereCommandOutcome.applied) {
        from = _actualAt(now);
      }
    }
    _rebaseMotion(now, from ?? held);
    _ease(now, from);
    _publish(now);
    _scheduleSend();
  }

  /// What a state made at [madeAt] settles about [pending]; null: it waits on.
  ElsewhereCommandOutcome? _word(
    _Pending pending,
    Duration madeAt,
    Duration now,
  ) {
    final sentAt = pending.sentAt;
    if (sentAt == null) {
      pending.seen = pending.seen && _matches(pending, madeAt, now);
      return _canSend(pending.command, now)
          ? null
          : ElsewhereCommandOutcome.unavailable;
    }
    // Made before the command went out, it says nothing of it.
    if (madeAt < sentAt) return null;
    pending.answered = true;
    pending.working =
        _last.phase == PlayerPhase.waiting ||
        _last.phase == PlayerPhase.opening;
    pending.seen = _matches(pending, madeAt, now);
    final takenAt = pending.takenAt;
    if (takenAt == null) return null;
    if (pending.seen) return ElsewhereCommandOutcome.applied;
    // A track may take the device a while to load: it waits for its word or the deadline.
    if (pending.command is ElsewhereTrack ||
        pending.working ||
        madeAt - takenAt < _settled) {
      return null;
    }
    // A device's own newest is the newest it has, however far behind.
    return pending.command is ElsewhereNewest
        ? ElsewhereCommandOutcome.applied
        : ElsewhereCommandOutcome.corrected;
  }

  bool _matches(_Pending pending, Duration madeAt, Duration now) =>
      switch (pending.command) {
        ElsewherePlay() => _last.phase == PlayerPhase.playing,
        ElsewherePause() => _last.phase == PlayerPhase.paused,
        ElsewhereSpeed(:final speed) => (speed - _last.speed).abs() < .001,
        ElsewhereVolume(:final volume) => (volume - _last.volume).abs() < .005,
        ElsewhereMute(:final muted) => _last.muted == muted,
        ElsewhereTrack(:final kind, :final id) =>
          _last.tracks
                  .where((track) => track.kind == kind && track.chosen)
                  .firstOrNull
                  ?.id ==
              id,
        ElsewhereHold(:final size) =>
          size == null ? !_last.held : _last.held && _last.size?.id == size.id,
        // At the target, or as far on from it as it can have played since.
        ElsewhereSeek(:final to) => switch (_last.position) {
          final at? =>
            at > to - _small &&
                at <
                    to +
                        _small +
                        (_last.phase == PlayerPhase.playing
                            ? _scaled(
                                madeAt - (pending.sentAt ?? madeAt),
                                _last.speed,
                              )
                            : Duration.zero),
          null => false,
        },
        ElsewhereNewest() => switch (_behindAt(now, _actualAt(now))) {
          final behind? =>
            behind < _small ||
                (pending.behind != null && behind < pending.behind! - _small),
          null => false,
        },
      };

  /// Lets a place under a second from the device's word run slower or faster until it is right, in place of a jump.
  void _ease(Duration now, Duration? from) {
    _bias = Duration.zero;
    final actual = _actualAt(now);
    if (_motion != null ||
        _stopped != null ||
        _placed?.phase != PlayerPhase.playing ||
        from == null ||
        actual == null) {
      return;
    }
    final difference = from - actual;
    if (difference.abs() >= _small) return;
    _bias = difference;
    _biasedAt = now;
  }

  static const _phaseLane = PlayerAction.play;
  static const _seekLane = PlayerAction.seek;

  Object _lane(ElsewhereCommand command) => switch (command) {
    ElsewherePlay() || ElsewherePause() => _phaseLane,
    ElsewhereSeek() || ElsewhereNewest() => _seekLane,
    ElsewhereTrack(:final kind) => kind,
    _ => command.action,
  };

  ElsewhereCommand? _request(Object lane) => _pending[lane]?.command;

  PlayerPhase get _phase => switch (_request(_phaseLane)) {
    ElsewherePlay() => PlayerPhase.playing,
    ElsewherePause() => PlayerPhase.paused,
    _ => _last.phase,
  };

  double get _speed => switch (_request(PlayerAction.speed)) {
    ElsewhereSpeed(:final speed) => speed,
    _ => _last.speed,
  };

  /// While a seek, a play or a pause is out the place holds: the device has not said that it moves.
  void _rebaseMotion(Duration now, Duration? at) {
    final holds =
        _pending.containsKey(_phaseLane) || _pending.containsKey(_seekLane);
    _motion = holds || _pending.containsKey(PlayerAction.speed)
        ? _Motion(
            at ?? _actualAt(now),
            now,
            !holds && _stopped == null && _last.phase == PlayerPhase.playing,
            _speed,
          )
        : null;
  }

  Set<PlayerAction> _actions(Duration now) => {
    if (_present)
      // A host may list only the one of play and pause that would change something now.
      for (final action in {
        ..._last.can,
        if (_last.can.any(_playAndPause.contains)) ..._playAndPause,
      })
        if ((action != PlayerAction.seek || _rangeAt(now) != null) &&
            (action != PlayerAction.toNewest || _live))
          action,
  };

  bool _canSend(ElsewhereCommand command, Duration now) =>
      _actions(now).contains(command.action) &&
      (command is! ElsewhereTrack ||
          command.id == null ||
          _last.tracks.any(
            (track) => track.kind == command.kind && track.id == command.id,
          ));

  List<PlayerTrack> _shownTracks() {
    final choices = <TrackKind, PlayerTrack?>{
      for (final entry in _pending.entries)
        if (entry.key case final TrackKind kind) kind: entry.value.oldTrack,
    };
    return [
      for (final track in _last.tracks)
        if (!choices.containsKey(track.kind) ||
            track.chosen == (choices[track.kind]?.id == track.id))
          track
        else
          PlayerTrack(
            id: track.id,
            kind: track.kind,
            place: track.place,
            language: track.language,
            title: track.title,
            chosen: choices[track.kind]?.id == track.id,
          ),
      for (final track in choices.values.nonNulls)
        if (!_last.tracks.any(
          (other) => other.kind == track.kind && other.id == track.id,
        ))
          track,
    ];
  }

  Future<void> _ask(ElsewhereCommand command) {
    if (_disposed) throw StateError('the player is disposed');
    final now = _clock.elapsed;
    if (!_canSend(command, now)) {
      _results.add(
        ElsewhereCommandResult(command, ElsewhereCommandOutcome.unavailable),
      );
      return Future.value();
    }
    final lane = _lane(command);
    final visible = _visibleAt(now);
    final oldTrack = lane is TrackKind
        ? _shownTracks()
              .where((track) => track.kind == lane && track.chosen)
              .firstOrNull
        : null;
    final old = _pending[lane];
    if (old != null) _finish(lane, old, ElsewhereCommandOutcome.superseded);
    final pending = _Pending(command, oldTrack)
      ..behind = _behindAt(now, _actualAt(now));
    // A device that already says what is asked may have nothing to report.
    pending.seen =
        old == null && lane != _seekLane && _matches(pending, now, now);
    _pending[lane] = pending;
    _wait(
      lane,
      pending,
      command is ElsewhereTrack ? _longDeadline : _deadline,
      mayBeLonger: command is! ElsewhereTrack,
    );
    final place = switch (command) {
      ElsewhereSeek(:final to) => to,
      ElsewhereNewest() => _rangeAt(now)?.to,
      _ => visible,
    };
    _rebaseMotion(now, place);
    _publish(now);
    _scheduleSend();
    return pending.done.future;
  }

  void _wait(
    Object lane,
    _Pending pending,
    Duration time, {
    required bool mayBeLonger,
  }) {
    pending.deadline = Timer(time, () {
      // A device at work on it, or one that has said nothing since a seek, may still do it.
      if (mayBeLonger &&
          pending.takenAt != null &&
          (pending.working || (lane == _seekLane && !pending.answered))) {
        _wait(lane, pending, _longDeadline - time, mayBeLonger: false);
        return;
      }
      _settle(lane, pending, switch (pending) {
        _Pending(takenAt: null) ||
        _Pending(answered: false) => ElsewhereCommandOutcome.timedOut,
        _Pending(command: ElsewhereNewest()) => ElsewhereCommandOutcome.applied,
        _ => ElsewhereCommandOutcome.corrected,
      });
    });
  }

  void _finish(Object lane, _Pending pending, ElsewhereCommandOutcome outcome) {
    _pending.remove(lane);
    pending.deadline.cancel();
    _results.add(ElsewhereCommandResult(pending.command, outcome));
    pending.done.complete();
  }

  void _settle(Object lane, _Pending pending, ElsewhereCommandOutcome outcome) {
    if (_pending[lane] != pending) return;
    final now = _clock.elapsed;
    final back =
        lane == _seekLane && outcome != ElsewhereCommandOutcome.applied;
    final from = back ? _actualAt(now) : _visibleAt(now);
    _finish(lane, pending, outcome);
    _rebaseMotion(now, from);
    _ease(now, back ? null : from);
    _publish(now);
    _scheduleSend();
  }

  void _scheduleSend() {
    if (_disposed || !_present || _send != null) return;
    final waiting = _pending.entries
        .where((entry) => entry.value.sentAt == null)
        .firstOrNull;
    if (waiting == null) return;
    final left = _nextSend - _clock.elapsed;
    if (left > Duration.zero) {
      _send = Timer(left, () {
        _send = null;
        _scheduleSend();
      });
      return;
    }
    final pending = waiting.value;
    pending.sentAt = _clock.elapsed;
    _nextSend = _clock.elapsed + _step;
    unawaited(_deliver(waiting.key, pending));
    _scheduleSend();
  }

  Future<void> _deliver(Object lane, _Pending pending) async {
    bool taken;
    try {
      taken = await _take(pending.command);
    } on Object {
      taken = false;
    }
    if (_pending[lane] != pending) return;
    if (!taken) {
      _settle(lane, pending, ElsewhereCommandOutcome.refused);
    } else {
      pending.takenAt = _clock.elapsed;
      if (pending.seen) _settle(lane, pending, ElsewhereCommandOutcome.applied);
    }
  }

  void _publish(Duration now) {
    final gone = _observed.presence == ElsewherePresence.gone;
    final phase = gone ? PlayerPhase.ended : _phase;
    final reason = gone ? _observed.reason : _last.reason;
    final waiting = _waitingSince;
    final place = _visibleAt(now);
    final range = _rangeAt(now);
    final next = PlayerState(
      phase: phase,
      length: _live ? null : _placed?.length,
      isLive: _live,
      speed: _speed,
      volume: switch (_request(PlayerAction.volume)) {
        ElsewhereVolume(:final volume) => volume,
        _ => _last.volume,
      },
      muted: switch (_request(PlayerAction.mute)) {
        ElsewhereMute(:final muted) => muted,
        _ => _last.muted,
      },
      can: Set.unmodifiable(_actions(now)),
      tracks: List.unmodifiable(_shownTracks()),
      choosing: Set.unmodifiable(_pending.keys.whereType<TrackKind>()),
      sizes: List.unmodifiable(_last.sizes),
      size: switch (_request(PlayerAction.hold)) {
        ElsewhereHold(:final size) => size ?? _last.size,
        _ => _last.size,
      },
      held: switch (_request(PlayerAction.hold)) {
        ElsewhereHold(:final size) => size != null,
        _ => _last.held,
      },
      failures: gone || _last.phase == PlayerPhase.failed
          ? [
              PlayerFailure(
                problem: gone
                    ? PlayerProblem.unreachable
                    : PlayerProblem.broken,
                detail: reason ?? '',
              ),
            ]
          : const [],
    );

    final tick =
        _present && ((_placed != null && _stopped == null) || waiting != null);
    if (!tick) {
      _ticker?.cancel();
      _ticker = null;
    } else {
      _ticker ??= Timer.periodic(_step, (_) => _publish(_clock.elapsed));
    }

    final changed = [
      if (_reported.put(_observed)) _reported,
      if (_state.put(next)) _state,
      if (_seekable.put(range)) _seekable,
      if (_position.put(place ?? Duration.zero)) _position,
      if (_stoodStill.put(
        waiting == null || phase != PlayerPhase.waiting
            ? Duration.zero
            : now - waiting,
      ))
        _stoodStill,
    ];
    for (final reading in changed) {
      if (_disposed) break;
      reading.tell();
    }
  }

  @override
  Future<void> play() => _ask(const ElsewherePlay());
  @override
  Future<void> pause() => _ask(const ElsewherePause());
  @override
  Future<void> seek(Duration to) =>
      _ask(ElsewhereSeek(_inside(to, _rangeAt(_clock.elapsed))));
  @override
  Future<void> toNewest() => _ask(const ElsewhereNewest());
  @override
  Future<void> setSpeed(double speed) async {
    if (!speed.isFinite || speed <= 0) {
      throw ArgumentError.value(speed, 'speed', 'must be above 0');
    }
    return _ask(ElsewhereSpeed(speed));
  }

  @override
  Future<void> setVolume(double volume) async {
    if (!volume.isFinite) throw ArgumentError.value(volume, 'volume');
    return _ask(ElsewhereVolume(volume.clamp(0, 1).toDouble()));
  }

  @override
  Future<void> setMuted(bool muted) => _ask(ElsewhereMute(muted));
  @override
  Future<void> choose(PlayerTrack track) =>
      _ask(ElsewhereTrack(track.kind, track.id));
  @override
  Future<void> withoutSubtitles() =>
      _ask(const ElsewhereTrack.withoutSubtitles());
  @override
  Future<void> hold(PlayerSize? size) => _ask(ElsewhereHold(size));

  /// Nothing to give back: a device gives its sound no press.
  @override
  Future<void> hear() {
    if (_disposed) throw StateError('the player is disposed');
    return Future.value();
  }

  /// Releases the subscription and resolves commands still waiting.
  Future<void> dispose() async {
    if (_disposed) return;
    _disposed = true;
    _ticker?.cancel();
    _send?.cancel();
    _drop();
    final cancel = _subscription.cancel();
    unawaited(_results.close());
    await cancel;
    for (final reading in [
      _reported,
      _state,
      _position,
      _buffered,
      _seekable,
      _stoodStill,
      _subtitles,
    ]) {
      reading.dispose();
    }
  }
}
