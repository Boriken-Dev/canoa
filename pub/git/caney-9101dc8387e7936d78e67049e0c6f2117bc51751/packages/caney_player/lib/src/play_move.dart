import 'dart:async';

import 'package:clock/clock.dart';
import 'package:flutter/foundation.dart';

import 'app_player.dart';
import 'elsewhere_command.dart';
import 'elsewhere_player.dart';
import 'elsewhere_state.dart';
import 'values.dart';

/// How a side got an item going.
final class MoveLoad {
  /// It stands at the place, paused: nothing is heard until it is told to go on. [atNewest]: a live item whose
  /// place could not be had stands at its newest.
  const MoveLoad.paused({this.atNewest = false})
    : plays = false,
      refusal = null,
      replace = null;

  /// It could not be made to wait, and plays already.
  const MoveLoad.playing()
    : plays = true,
      atNewest = false,
      refusal = null,
      replace = null;

  /// It has nothing of it, and will not.
  const MoveLoad.refused(String reason)
    : plays = false,
      atNewest = false,
      refusal = reason,
      replace = null;

  /// Somebody else has it, and nothing was loaded. [replace] asks again, once the person has agreed to replace what
  /// is there.
  const MoveLoad.inUse(FutureOr<MoveLoad> Function() this.replace)
    : plays = false,
      atNewest = false,
      refusal = null;

  final bool plays, atNewest;
  final String? refusal;
  final FutureOr<MoveLoad> Function()? replace;
}

/// A host's answer to a load asked of a device.
final class ElsewhereLoad {
  /// It took it. [from]: the [ElsewhereState.order] of the first state that counts for this load, where the host
  /// tells it.
  const ElsewhereLoad.taken({this.from}) : refusal = null, inUse = false;

  const ElsewhereLoad.refused(String reason)
    : refusal = reason,
      from = null,
      inUse = false;

  /// Somebody else has the device, found only as it was asked, and nothing was loaded: the person is asked, and on
  /// yes the load is asked again with `replace` true.
  const ElsewhereLoad.inUse() : refusal = null, from = null, inUse = true;

  final int? from;
  final String? refusal;
  final bool inUse;
}

const _another = 'the device has another item';

/// A player here still paused this long after a play was paused by the person: an engine says sooner that it plays.
const _settles = Duration(seconds: 1);

/// What a move does at one of the two places an item plays. A `String?` answer is null for done, or why not.
final class MoveEndpoint<T> {
  const MoveEndpoint({
    required this.place,
    required this.load,
    required this.goOn,
    required this.stop,
    this.has,
    this.paused,
    this.silenced,
  }) : _goOnAlone = null;

  const MoveEndpoint._({
    required this.place,
    required this.load,
    required this.goOn,
    required this._goOnAlone,
    required this.stop,
    this.has,
    this.paused,
    this.silenced,
  });

  /// The player here. It is closed to stop it, and [open] opens an item on it again, with the `start` and `paused`
  /// it is given. The sound and subtitles the person had as it was stopped are chosen again for the same item.
  /// A pause pressed as it is told to play counts: the move is made, and it stands paused.
  /// [has]: whether the player has an item now, for an app that may open another during a move; a move then reads its
  /// place and closes it only while it does. Null: always.
  factory MoveEndpoint.player(
    AppPlayer player, {
    required FutureOr<PlayerWay?> Function(
      T item, {
      Duration? start,
      required bool paused,
    })
    open,
    bool Function(T item)? has,
  }) {
    ({T item, PlayerTrack? sound, PlayerTrack? subtitles})? chosen;
    var loading = false;
    // Ends a wait that the stop after it overtook.
    void Function()? over;

    PlayerTrack? had(TrackKind kind) => player.state.value.tracks
        .where((track) => track.kind == kind && track.chosen)
        .firstOrNull;

    Future<void> chooseAgain(T item) async {
      final kept = chosen;
      if (kept == null || kept.item != item) return;
      for (final wanted in [kept.sound, kept.subtitles].nonNulls) {
        // An id is good for one open: the place among its kind, else the words.
        final same = player.state.value.tracks.where(
          (track) => track.kind == wanted.kind,
        );
        final track =
            same
                .where((t) => wanted.place != null && t.place == wanted.place)
                .firstOrNull ??
            same
                .where(
                  (t) =>
                      t.language == wanted.language && t.title == wanted.title,
                )
                .firstOrNull;
        if (track != null && !track.chosen) await player.choose(track);
      }
      if (kept.subtitles == null && had(TrackKind.subtitles) != null) {
        await player.withoutSubtitles();
      }
    }

    String? failure() {
      final state = player.state.value;
      return state.phase == PlayerPhase.failed
          ? state.failures.lastOrNull?.detail ?? ''
          : null;
    }

    Future<String?> going(
      T item, {
      required bool paused,
      required bool alone,
    }) async {
      if (paused) {
        await player.pause();
        return failure();
      }
      // A browser says later that it plays, or plays only without its sound.
      final answer = Completer<String?>();
      void say(String? refusal) {
        if (!answer.isCompleted) answer.complete(refusal);
      }

      // A pause pressed before it was heard to play may change nothing in the state.
      var settled = false;
      void look() {
        final state = player.state.value;
        if (state.silenced ||
            state.phase == PlayerPhase.playing ||
            (alone && state.phase == PlayerPhase.waiting) ||
            (settled && state.phase == PlayerPhase.paused) ||
            state.phase == PlayerPhase.ended ||
            state.phase == PlayerPhase.failed) {
          say(failure());
        }
      }

      void end() {
        player.state.removeListener(look);
        say(null);
      }

      over = end;
      player.state.addListener(look);
      Timer? settle;
      try {
        await player.play();
        look();
        settle = Timer(_settles, () {
          settled = true;
          look();
        });
        return await answer.future;
      } finally {
        settle?.cancel();
        player.state.removeListener(look);
      }
    }

    return MoveEndpoint._(
      place: () {
        final state = player.state.value;
        if (state.phase == PlayerPhase.idle ||
            state.phase == PlayerPhase.failed) {
          return null;
        }
        final at = player.position.value;
        if (!state.isLive) return PlaybackPlace(position: at);
        final range = player.seekable.value;
        return PlaybackPlace(
          position: at,
          isLive: true,
          behind: range == null || range.to < at ? null : range.to - at,
        );
      },
      load: (item, place) async {
        final live = place?.isLive ?? false;
        loading = true;
        try {
          final way = await open(
            item,
            start: live ? null : place?.position,
            paused: true,
          );
          if (way == null) {
            return MoveLoad.refused(
              player.state.value.failures.lastOrNull?.detail ?? '',
            );
          }
          var atNewest = false;
          if (live) {
            // A live item opens at its newest: as far behind it as it was.
            final range = player.seekable.value;
            var behind = place?.behind;
            final shown = place?.shownAt;
            if (behind == null && shown != null && range != null) {
              final since = clock.now().difference(shown);
              if (since >= Duration.zero && since <= range.to - range.from) {
                behind = since;
              }
            }
            if (behind != null && range != null) {
              await player.seek(range.to - behind);
            } else {
              atNewest = true;
            }
          }
          await chooseAgain(item);
          return MoveLoad.paused(atNewest: atNewest);
        } finally {
          loading = false;
        }
      },
      goOn: (item, {required paused}) =>
          going(item, paused: paused, alone: false),
      goOnAlone: (item, {required paused}) =>
          going(item, paused: paused, alone: true),
      stop: (item) async {
        over?.call();
        if (has != null && !has(item)) return null;
        // One stopped as it loads shows the item's own choices, not the person's.
        if (!loading && player.state.value.tracks.isNotEmpty) {
          chosen = (
            item: item,
            sound: had(TrackKind.sound),
            subtitles: had(TrackKind.subtitles),
          );
        }
        await player.close();
        return null;
      },
      paused: () => player.state.value.phase == PlayerPhase.paused,
      silenced: () => player.state.value.silenced,
      has: has,
    );
  }

  /// The device behind [device]. [load] asks the host for the item at the place, standing paused; [stop] has the
  /// host end that item there, and no other. How it stands is read from the device's states, which name the item.
  /// `replace` of [load] is false until the person has agreed to replace what somebody else has there: a host that
  /// finds the device in use then answers [ElsewhereLoad.inUse].
  factory MoveEndpoint.elsewhere(
    ElsewherePlayer device, {
    required FutureOr<ElsewhereLoad> Function(
      T item,
      PlaybackPlace? place, {
      required bool replace,
    })
    load,
    required FutureOr<String?> Function(T item) stop,
  }) {
    // Ends a wait that the stop after it overtook.
    void Function()? over;

    Future<String?> going(
      T item, {
      required bool paused,
      required bool alone,
    }) async {
      if (!device.has(item)) return _another;
      final want = paused ? PlayerPhase.paused : PlayerPhase.playing;
      final now = device.reported.value;
      if (now.presence == ElsewherePresence.present && now.phase == want) {
        return null;
      }
      final action = paused ? PlayerAction.pause : PlayerAction.play;
      final since = clock.stopwatch()..start();
      final answer = Completer<String?>();
      void say([String? refusal]) {
        if (!answer.isCompleted) answer.complete(refusal);
      }

      void look() {
        final report = device.reported.value;
        if (!device.has(item)) {
          say(_another);
        } else if (report.presence == ElsewherePresence.gone) {
          say(report.reason ?? '');
        } else if (report.presence == ElsewherePresence.present &&
            report.age <= since.elapsed) {
          // With nothing left playing elsewhere, one that fills its buffer to play has moved.
          if (report.phase == want ||
              (alone && !paused && report.phase == PlayerPhase.waiting)) {
            say();
          } else if (report.phase == PlayerPhase.failed) {
            say(report.reason ?? '');
          }
        }
      }

      final results = device.commandResults.listen((result) {
        if (result.command.action != action) return;
        switch (result.outcome) {
          case ElsewhereCommandOutcome.refused:
          case ElsewhereCommandOutcome.unavailable:
            say('the device did not ${action.name}');
          // The person pressed the other of the two meanwhile: it is as they say.
          case ElsewhereCommandOutcome.superseded
              when device.state.value.phase != want:
            say();
          default:
        }
      });
      over = () {
        device.reported.removeListener(look);
        say();
      };
      device.reported.addListener(look);
      try {
        unawaited(paused ? device.pause() : device.play());
        return await answer.future;
      } finally {
        device.reported.removeListener(look);
        unawaited(results.cancel());
      }
    }

    Future<MoveLoad> loaded(
      T item,
      PlaybackPlace? place, {
      required bool replace,
    }) async {
      final since = clock.stopwatch()..start();
      final stands = Completer<MoveLoad>();
      void end(MoveLoad load) {
        if (!stands.isCompleted) stands.complete(load);
      }

      ElsewhereState? said;
      ElsewhereLoad? answer;
      void judge() {
        final report = said;
        final taken = answer;
        if (report == null || taken == null) return;
        final first = taken.from;
        if (first != null && (report.order ?? first) < first) return;
        switch (report.phase) {
          case PlayerPhase.paused:
            end(const MoveLoad.paused());
          case PlayerPhase.playing:
            end(const MoveLoad.playing());
          case PlayerPhase.failed:
            end(MoveLoad.refused(report.reason ?? ''));
          default:
        }
      }

      void look() {
        final report = device.reported.value;
        if (report.presence == ElsewherePresence.gone) {
          end(MoveLoad.refused(report.reason ?? ''));
        } else if (report.presence == ElsewherePresence.present &&
            report.item == item &&
            // One made before the load was asked for says nothing of it.
            report.age <= since.elapsed) {
          said = report;
          judge();
        }
      }

      over = () {
        device.reported.removeListener(look);
        end(const MoveLoad.refused('stopped'));
      };
      device.reported.addListener(look);
      try {
        final taken = await load(item, place, replace: replace);
        if (taken.inUse) {
          return MoveLoad.inUse(() => loaded(item, place, replace: true));
        }
        final refusal = taken.refusal;
        if (refusal != null) return MoveLoad.refused(refusal);
        answer = taken;
        judge();
        return await stands.future;
      } finally {
        device.reported.removeListener(look);
      }
    }

    return MoveEndpoint._(
      place: () => device.playhead,
      has: device.has,
      load: (item, place) => loaded(item, place, replace: false),
      goOn: (item, {required paused}) =>
          going(item, paused: paused, alone: false),
      goOnAlone: (item, {required paused}) =>
          going(item, paused: paused, alone: true),
      stop: (item) {
        over?.call();
        return stop(item);
      },
      paused: () => device.state.value.phase == PlayerPhase.paused,
    );
  }

  /// Where the item is now; null where it has no place.
  final PlaybackPlace? Function() place;

  /// Gets [item] going at [place], a null one being its beginning. It stands paused wherever that can be done:
  /// nothing but [goOn] may then make it heard, however late it comes. Never by muting a device.
  final FutureOr<MoveLoad> Function(T item, PlaybackPlace? place) load;

  /// Has what [load] got going play and be heard, at the volume and mute the person had; [paused]: has it stand
  /// paused, as the person left it. It answers once that is so, and for no other item than [item]. One still filling
  /// its buffer does not play yet.
  final FutureOr<String?> Function(T item, {required bool paused}) goOn;

  /// [goOn] where the other side is already stopped, so that one filling its buffer to play will do. Null: [goOn].
  final FutureOr<String?> Function(T item, {required bool paused})? _goOnAlone;

  /// Stops [item], and nothing else. Null means stopped for good: nothing asked before starts it afterwards. A
  /// device that is gone has nothing to stop, so this answers null.
  final FutureOr<String?> Function(T item) stop;

  /// Whether what is there now may be [item]: false keeps a move from reading its place or stopping it. Null:
  /// always.
  final bool Function(T item)? has;

  /// Whether the person has it paused. Null: never.
  final bool Function()? paused;

  /// Whether it plays without its sound until the person presses again. Null: never.
  final bool Function()? silenced;
}

enum MoveOutcome {
  /// It is at the destination.
  moved,

  /// [PlayMove.cancel] or [PlayMove.dispose] took effect.
  cancelled,

  /// It did not move: [MoveResult.reasons] say why.
  failed,

  /// Another move was under way; nothing was asked.
  busy,
}

/// Why a move failed, or what is to be said of one that was made.
enum MoveReason {
  /// Another item is there: it was left alone.
  anotherItem,

  /// A side said no: [MoveResult.detail] has its words.
  refused,

  /// A side did not answer in time.
  noAnswer,

  /// A callback threw.
  error,

  /// The other side did not confirm it stopped: it may still be playing.
  stillThere,

  /// It plays without its sound until the person presses (`AppPlayer.hear`).
  silenced,

  /// A live item plays at its newest: the place it was at could not be had.
  atNewest,

  /// Somebody else has the device: nobody could be asked whether to replace that, or it was still in use after a yes.
  inUse,
}

/// What a move is doing.
enum MoveStage { loading, stopping, starting, restoring }

final class MoveResult {
  const MoveResult(
    this.outcome, {
    this.reasons = const {},
    this.detail,
    this.sourceGoesOn = false,
  });
  final MoveOutcome outcome;

  /// All there is to say: why it did not move, and what holds of where it is now.
  final Set<MoveReason> reasons;

  /// The endpoint's own words.
  final String? detail;

  /// It was not moved, and is where it was: never stopped, or going again.
  final bool sourceGoesOn;
}

/// How long a stop has to answer before the move goes on without it.
const _stopWait = Duration(seconds: 2);

final class _Stopped implements Exception {
  const _Stopped(this.reason, [this.detail]);
  final MoveReason reason;
  final String? detail;
}

/// Moves one item between the player here and a player elsewhere. The destination loads it standing paused. Going
/// [there] with both fed, it then goes on and the source stops once it plays; else the source stops first. [T] is the
/// app's own id of an item, compared by `==`.
final class PlayMove<T> {
  PlayMove({
    required this._here,
    required this._there,
    this.patience = const Duration(seconds: 30),
  }) {
    if (patience <= Duration.zero) {
      throw ArgumentError.value(patience, 'patience', 'must be above zero');
    }
  }

  final MoveEndpoint<T> _here, _there;

  /// How long each load and each going on has to answer, filling a buffer included. A stop has 2 s.
  final Duration patience;

  final _stage = ValueNotifier<MoveStage?>(null);
  Completer<void>? _cancel;
  bool _toHere = false;
  bool _committed = false;
  bool _disposed = false;

  /// Null while nothing is under way.
  ValueListenable<MoveStage?> get stage => _stage;

  /// From here to elsewhere. With [feedsBoth] the player here plays until the device says it plays; without, for a
  /// host that cannot send to both, it stops first and takes up again if the device fails.
  ///
  /// [mayReplace] is asked where the load finds somebody else on the device, for as long as the person takes: true
  /// loads again over what is there, false cancels the move, and null, as with no [mayReplace], fails it with
  /// [MoveReason.inUse]. Its `over` completes where the move stops waiting for the answer: take the question away.
  Future<MoveResult> there(
    T item, {
    required bool feedsBoth,
    FutureOr<bool?> Function(Future<void> over)? mayReplace,
  }) => _run(item, _here, _there, feedsBoth, mayReplace);

  /// From elsewhere to here. A device that does not answer keeps nobody waiting: it plays here, and the result
  /// says [MoveReason.stillThere].
  Future<MoveResult> back(T item, {required bool feedsBoth}) =>
      _run(item, _there, _here, feedsBoth, null);

  /// The person thought better of it. False where nothing is under way, or it is too late: the destination plays,
  /// or the source is stopped and the destination was told to go on.
  bool cancel() {
    if (!canCancel) return false;
    _cancel!.complete();
    return true;
  }

  /// Whether [cancel] would take now: what a screen offers it by. Read it again as [stage] changes.
  bool get canCancel => !_committed && !(_cancel?.isCompleted ?? true);

  /// The player here is going: call it as you dispose that. Nothing of `here` is called afterwards. A move to
  /// elsewhere goes through; a move back is given up, and the device goes on.
  void dispose() {
    if (_disposed) return;
    _disposed = true;
    final cancel = _cancel;
    if (cancel != null && _toHere && !cancel.isCompleted) cancel.complete();
  }

  bool _gone(MoveEndpoint<T> side) => _disposed && identical(side, _here);

  Future<MoveResult> _run(
    T item,
    MoveEndpoint<T> source,
    MoveEndpoint<T> destination,
    bool feedsBoth,
    FutureOr<bool?> Function(Future<void> over)? mayReplace,
  ) async {
    if (_disposed) throw StateError('the move is disposed');
    if (_cancel != null) return const MoveResult(MoveOutcome.busy);
    final cancel = _cancel = Completer<void>();
    _committed = false;
    _toHere = identical(destination, _here);
    try {
      return await _move(
        cancel,
        item,
        source,
        destination,
        feedsBoth,
        mayReplace,
      );
    } finally {
      _cancel = null;
      _set(null);
    }
  }

  void _set(MoveStage? stage) {
    if (!_disposed) _stage.value = stage;
  }

  Future<R> _call<R>(FutureOr<R> Function() callback, Duration limit) async {
    try {
      return await Future<R>.sync(callback).timeout(limit);
    } on TimeoutException {
      throw const _Stopped(MoveReason.noAnswer);
    } on Object {
      throw const _Stopped(MoveReason.error);
    }
  }

  Future<void> _done(
    FutureOr<String?> Function() callback,
    Duration limit,
  ) async {
    final refusal = await _call(callback, limit);
    if (refusal != null) throw _Stopped(MoveReason.refused, refusal);
  }

  /// The person's answer, waited for as long as they take; false where the move is cancelled first.
  Future<bool?> _answer(
    FutureOr<bool?> Function(Future<void> over) ask,
    Completer<void> cancel,
  ) async {
    try {
      return await Future.any<bool?>([
        Future.sync(() => ask(cancel.future)),
        cancel.future.then((_) => false),
      ]);
    } on Object {
      throw const _Stopped(MoveReason.error);
    }
  }

  Future<MoveResult> _move(
    Completer<void> cancel,
    T item,
    MoveEndpoint<T> source,
    MoveEndpoint<T> destination,
    bool feedsBoth,
    FutureOr<bool?> Function(Future<void> over)? mayReplace,
  ) async {
    bool has() => source.has?.call(item) ?? true;
    PlaybackPlace? saved;
    var paused = false;
    var sourceStopped = false;
    // It did not say it stopped, or another item is there now: not to be loaded there again.
    var sourceLeft = false;
    var stillThere = false;
    var asked = false;
    var heard = false;
    var atNewest = false;
    _Stopped? failure;
    // The source is heard until the destination plays: from here only, where the host feeds both.
    final overlap = feedsBoth && !_toHere;

    Future<bool> pausedNow() =>
        _call(() => source.paused?.call() ?? false, patience);

    // [alone]: the other side is stopped.
    Future<void> goOn(
      MoveEndpoint<T> side, {
      required bool paused,
      required bool alone,
    }) => _done(
      () =>
          ((alone ? side._goOnAlone : null) ?? side.goOn)(item, paused: paused),
      patience,
    );

    Future<void> start({required bool paused}) async {
      try {
        await goOn(destination, paused: paused, alone: !overlap);
      } on _Stopped {
        if (destination.has?.call(item) ?? true) rethrow;
        throw const _Stopped(MoveReason.anotherItem);
      }
    }

    Future<void> stopSource() async {
      if (_gone(source)) return;
      if (!has()) {
        sourceLeft = true;
        return;
      }
      _set(MoveStage.stopping);
      try {
        await _done(() => source.stop(item), _stopWait);
        sourceStopped = true;
      } on _Stopped catch (stopped) {
        // One that said no goes on; one that said nothing may or may not.
        sourceLeft = stopped.reason != MoveReason.refused;
        // Playing here comes first.
        if (!_toHere) rethrow;
        stillThere = true;
      }
    }

    try {
      if (!has()) {
        return const MoveResult(
          MoveOutcome.failed,
          reasons: {MoveReason.anotherItem},
        );
      }
      paused = await pausedNow();
      saved = await _call(source.place, patience);
      if (!feedsBoth && !cancel.isCompleted) await stopSource();
      if (!cancel.isCompleted && !_gone(destination)) {
        _set(MoveStage.loading);
        asked = true;
        Future<MoveLoad?> loading(FutureOr<MoveLoad> Function() load) =>
            Future.any<MoveLoad?>([
              _call(load, patience),
              cancel.future.then((_) => null),
            ]);
        var load = await loading(() => destination.load(item, saved));
        if (load?.replace case final again?) {
          // Nothing was loaded: there is nothing to stop.
          asked = false;
          load = null;
          if (!cancel.isCompleted) {
            final yes = mayReplace == null
                ? null
                : await _answer(mayReplace, cancel);
            if (yes == null) throw const _Stopped(MoveReason.inUse);
            if (!yes) {
              if (!cancel.isCompleted) cancel.complete();
            } else if (!cancel.isCompleted && !_gone(destination)) {
              asked = true;
              load = await loading(again);
              if (load?.replace != null) {
                asked = false;
                throw const _Stopped(MoveReason.inUse);
              }
            }
          }
        }
        if (load?.refusal != null) {
          asked = false;
          throw _Stopped(MoveReason.refused, load!.refusal);
        }
        if (load != null && !cancel.isCompleted) {
          if (load.plays) heard = _committed = true;
          if (feedsBoth) {
            // The source went on meanwhile: how it is now, and the place a failure puts back.
            if (!_gone(source) && has()) {
              if (!overlap) saved = await _call(source.place, patience);
              paused = await pausedNow();
            }
            if (!overlap && !cancel.isCompleted) await stopSource();
          }
          if (!cancel.isCompleted && !_gone(destination)) {
            // With the source still heard, the destination can be given up until it plays.
            if (!overlap) _committed = true;
            _set(MoveStage.starting);
            heard = true;
            while (true) {
              final told = start(paused: paused);
              await (overlap ? Future.any([told, cancel.future]) : told);
              if (!overlap || cancel.isCompleted) break;
              // It plays: too late to think better of it.
              if (!paused) _committed = true;
              if (_gone(source) || !has()) break;
              // A pause or a play pressed here meanwhile: it is told that too.
              final now = await pausedNow();
              if (now == paused) break;
              paused = now;
            }
            if (!overlap || !cancel.isCompleted) {
              _committed = true;
              if (overlap) await stopSource();
              final silenced =
                  !paused &&
                  !_gone(destination) &&
                  (destination.silenced?.call() ?? false);
              return MoveResult(
                MoveOutcome.moved,
                reasons: {
                  if (stillThere) MoveReason.stillThere,
                  if (silenced) MoveReason.silenced,
                  if (load.atNewest) MoveReason.atNewest,
                },
              );
            }
          }
        }
      }
    } on _Stopped catch (stopped) {
      failure = stopped;
    }

    // Put back what was changed.
    final cancelled = failure == null;
    _committed = true;
    var mayBeHeard = false;
    if (asked && !_gone(destination)) {
      if (cancelled && !heard && feedsBoth) {
        // Nothing there can be heard: nobody waits for it.
        unawaited(
          _call(
            () => destination.stop(item),
            _stopWait,
          ).catchError((_) => null),
        );
      } else {
        // A host that cannot send to both is waited for: here loads again only once the other has let go.
        try {
          await _done(() => destination.stop(item), _stopWait);
        } on _Stopped {
          // A device that has another item is not playing this one.
          if (destination.has?.call(item) ?? true) {
            mayBeHeard = heard;
            stillThere = true;
          }
        }
      }
    }
    var goesOn = !sourceStopped && !sourceLeft && !_gone(source);
    var silenced = false;
    if (sourceStopped && !mayBeHeard && !_gone(source) && has()) {
      _set(MoveStage.restoring);
      try {
        final load = await _call(() => source.load(item, saved), patience);
        // One somebody else has taken meanwhile is left to them.
        if (load.refusal == null && load.replace == null) {
          await goOn(source, paused: paused, alone: true);
          goesOn = true;
          atNewest = load.atNewest;
          silenced =
              !paused && !_gone(source) && (source.silenced?.call() ?? false);
        }
      } on _Stopped {
        goesOn = false;
      }
    }
    return MoveResult(
      cancelled ? MoveOutcome.cancelled : MoveOutcome.failed,
      reasons: {
        ?failure?.reason,
        if (stillThere) MoveReason.stillThere,
        if (silenced) MoveReason.silenced,
        if (atNewest) MoveReason.atNewest,
      },
      detail: failure?.detail,
      sourceGoesOn: goesOn,
    );
  }
}
