import 'dart:async';
import 'dart:math';

import 'package:caney_player/caney_player.dart';
import 'package:caney_player/testing.dart';
import 'package:clock/clock.dart';
import 'package:fake_async/fake_async.dart';
import 'package:flutter_test/flutter_test.dart';

const _limit = Duration(seconds: 3);
const _place = PlaybackPlace(position: Duration(seconds: 84));
const _later = PlaybackPlace(position: Duration(seconds: 90));

final class _Side {
  _Side(this.name, this.events, this.check, {this.playing = false})
    : audible = playing;

  final String name;
  final List<String> events;
  final void Function() check;
  PlaybackPlace? at = _place;
  PlaybackPlace? loadedAt;
  bool playing, audible;
  bool paused = false, playsAtOnce = false, hasIt = true, silenced = false;

  /// It goes on while the other side is still heard.
  bool overlaps = false;

  /// It was told to stop and has not said it did.
  bool unconfirmed = false;
  int _generation = 0;
  FutureOr<String?> Function()? loadAnswer, stopAnswer, goAnswer;

  MoveEndpoint<Object> get endpoint => MoveEndpoint(
    place: () => at,
    paused: () => paused,
    has: (_) => hasIt,
    silenced: () => silenced,
    load: (item, place) async {
      events.add('$name load');
      loadedAt = place;
      final generation = ++_generation;
      final refusal = await loadAnswer?.call();
      if (generation != _generation) {
        return const MoveLoad.refused('Superseded');
      }
      if (refusal != null) return MoveLoad.refused(refusal);
      playing = true;
      audible = playsAtOnce;
      if (!playsAtOnce) check();
      return playsAtOnce ? const MoveLoad.playing() : const MoveLoad.paused();
    },
    stop: (item) async {
      events.add('$name stop');
      unconfirmed = true;
      final refusal = await stopAnswer?.call();
      if (refusal == null) {
        unconfirmed = false;
        _generation++;
        playing = audible = false;
      }
      return refusal;
    },
    goOn: (item, {required paused}) async {
      events.add('$name ${paused ? 'pause' : 'go'}');
      final generation = _generation;
      final refusal = await goAnswer?.call();
      if (generation != _generation) return 'Superseded';
      if (refusal == null) {
        audible = !paused;
        if (!overlaps) check();
      }
      return refusal;
    },
  );
}

final class _Pair {
  _Pair() {
    void check() {
      // A side that did not confirm it stopped is said to be still there.
      if (here.stopAnswer == null && there.stopAnswer == null) {
        expect(here.audible && there.audible, isFalse, reason: '$events');
      }
    }

    here = _Side('here', events, check, playing: true);
    there = _Side('there', events, check);
    move = PlayMove(
      here: here.endpoint,
      there: there.endpoint,
      patience: _limit,
    );
  }

  final events = <String>[];
  late final _Side here, there;
  late final PlayMove<Object> move;
  MoveResult? result;

  void toThere({bool feedsBoth = true}) {
    result = null;
    there.overlaps = feedsBoth;
    move.there(Object(), feedsBoth: feedsBoth).then((value) => result = value);
  }

  void toHere({bool feedsBoth = true}) {
    result = null;
    there.overlaps = false;
    move.back(Object(), feedsBoth: feedsBoth).then((value) => result = value);
  }
}

Future<String?> _never() => Completer<String?>().future;

/// The example of `ELSEWHERE.md`: what an app gives for a film to go to a device and back.
PlayMove<String> example(
  AppPlayer player,
  ElsewherePlayer tv, {
  required Future<ElsewhereLoad> Function(
    String film,
    PlaybackPlace? place, {
    required bool replace,
  })
  load,
  required Future<String?> Function(String film) stop,
}) => PlayMove<String>(
  here: MoveEndpoint.player(
    player,
    open: (film, {start, required paused}) => player.open(
      [
        PlayerWay(
          name: film,
          address: Uri.https('example.com', '/$film.m3u8'),
          packaging: Packaging.hls,
        ),
      ],
      start: start,
      paused: paused,
    ),
  ),
  there: MoveEndpoint.elsewhere(tv, load: load, stop: stop),
);

/// The example's "Play here".
Future<void> playHere(
  PlayMove<String> move,
  String film,
  void Function(String words) say,
) async {
  final home = await move.back(film, feedsBoth: true);
  if (home.outcome == MoveOutcome.failed) say('It did not move');
  if (home.reasons.contains(MoveReason.stillThere)) {
    say('The television may still be playing');
  }
}

/// The example's two sides over a stand-in player and a scripted device.
final class _Rig {
  _Rig() {
    move = example(
      player,
      script.player,
      load: (film, place, {required replace}) async {
        asked.add('load $film ${place?.position?.inSeconds ?? 0}');
        return inUse
            ? const ElsewhereLoad.inUse()
            : ElsewhereLoad.taken(from: from);
      },
      stop: (film) {
        asked.add('stop $film');
        return stopAnswer ?? Future.value();
      },
    );
  }

  final player = StandInPlayer();
  final script = ScriptedElsewhere();
  final asked = <String>[];
  late final PlayMove<String> move;
  Future<String?>? stopAnswer;
  int? from;
  bool inUse = false;

  void show(
    PlayerPhase phase, {
    String item = 'film',
    int age = 0,
    int? order,
  }) => script.show(
    ElsewhereState(
      phase: phase,
      item: item,
      order: order,
      age: Duration(seconds: age),
      position: const Duration(seconds: 84),
      length: const Duration(seconds: 600),
      can: const {PlayerAction.pause},
    ),
  );
}

void main() {
  test('there goes on while here plays, then stops here; back stops first', () {
    fakeAsync((time) {
      final pair = _Pair();
      final ready = Completer<String?>(), going = Completer<String?>();
      pair.there.loadAnswer = () => ready.future;
      pair.there.goAnswer = () => going.future;
      pair.toThere();
      time.flushMicrotasks();
      expect(pair.events, ['there load']);
      expect(pair.here.audible, isTrue);
      expect(pair.move.stage.value, MoveStage.loading);
      pair.here.at = _later;
      ready.complete(null);
      time.flushMicrotasks();
      expect(pair.events, ['there load', 'there go']);
      expect(pair.here.audible, isTrue, reason: 'nothing plays there yet');
      expect(pair.move.stage.value, MoveStage.starting);
      going.complete(null);
      time.flushMicrotasks();
      expect(pair.result?.outcome, MoveOutcome.moved);
      expect(pair.result?.reasons, isEmpty);
      expect(pair.events, ['there load', 'there go', 'here stop']);
      expect(pair.there.loadedAt, same(_place), reason: 'where it was pressed');
      expect(pair.move.stage.value, isNull);

      pair.events.clear();
      pair.toHere();
      time.flushMicrotasks();
      expect(pair.result?.outcome, MoveOutcome.moved);
      expect(pair.events, ['here load', 'there stop', 'here go']);
      expect(pair.here.audible, isTrue);
      expect(pair.there.playing, isFalse);
    });
  });

  test('a device that can only play at once goes the same way', () {
    fakeAsync((time) {
      final pair = _Pair()..there.playsAtOnce = true;
      final stopped = Completer<String?>();
      pair.here.stopAnswer = () => stopped.future;
      pair.there.overlaps = true;
      pair.toThere();
      time.flushMicrotasks();
      expect(pair.events, ['there load', 'there go', 'here stop']);
      expect(pair.move.cancel(), isFalse, reason: 'it is heard there');
      stopped.complete(null);
      time.flushMicrotasks();
      expect(pair.result?.outcome, MoveOutcome.moved);
    });
  });

  test('what the person paused stays paused, moved or put back', () {
    fakeAsync((time) {
      for (final atOnce in [false, true]) {
        final pair = _Pair()
          ..here.paused = true
          ..here.audible = false
          ..there.playsAtOnce = atOnce;
        pair.toThere();
        time.flushMicrotasks();
        expect(pair.result?.outcome, MoveOutcome.moved);
        expect(pair.events, ['there load', 'there pause', 'here stop']);
        expect(pair.there.audible, isFalse);
      }

      // Paused here while the device filled its buffer.
      final meanwhile = _Pair();
      final going = Completer<String?>();
      meanwhile.there.goAnswer = () => going.future;
      meanwhile.toThere();
      time.flushMicrotasks();
      meanwhile.here
        ..paused = true
        ..audible = false;
      going.complete(null);
      time.flushMicrotasks();
      expect(meanwhile.result?.outcome, MoveOutcome.moved);
      expect(meanwhile.events, [
        'there load',
        'there go',
        'there pause',
        'here stop',
      ]);
      expect(meanwhile.there.audible, isFalse);

      // Played again while it filled: not heard there yet, so still to be given up.
      final again = _Pair()
        ..here.paused = true
        ..here.audible = false;
      final paused = Completer<String?>();
      again.there.goAnswer = () => paused.future;
      again.toThere();
      time.flushMicrotasks();
      again.here
        ..paused = false
        ..audible = true;
      again.there.goAnswer = _never;
      paused.complete(null);
      time.flushMicrotasks();
      expect(again.events, ['there load', 'there pause', 'there go']);
      expect(again.move.cancel(), isTrue);
      time.flushMicrotasks();
      expect(again.result?.outcome, MoveOutcome.cancelled);
      expect(again.result?.sourceGoesOn, isTrue);

      final pair = _Pair()
        ..here.paused = true
        ..here.audible = false
        ..there.loadAnswer = () => 'No';
      pair.toThere(feedsBoth: false);
      time.flushMicrotasks();
      expect(pair.events, [
        'here stop',
        'there load',
        'here load',
        'here pause',
      ]);
      expect(pair.here.audible, isFalse);
      expect(pair.result?.sourceGoesOn, isTrue);
    });
  });

  test('play here does not wait for a device that says nothing', () {
    fakeAsync((time) {
      for (final feedsBoth in [true, false]) {
        final pair = _Pair()
          ..here.playing = false
          ..here.audible = false
          ..there.stopAnswer = _never;
        pair.toHere(feedsBoth: feedsBoth);
        time.elapse(const Duration(milliseconds: 1900));
        expect(pair.here.audible, isFalse);
        time.elapse(const Duration(milliseconds: 100));
        expect(pair.here.audible, isTrue);
        expect(pair.result?.outcome, MoveOutcome.moved);
        expect(pair.result?.reasons, {MoveReason.stillThere});
      }
    });
  });

  test('a device that answers nothing is named a step and given up', () {
    fakeAsync((time) {
      final pair = _Pair()
        ..there.loadAnswer = _never
        ..there.stopAnswer = _never;
      pair.toThere(feedsBoth: false);
      time.flushMicrotasks();
      expect(pair.move.stage.value, MoveStage.loading);
      expect(pair.here.audible, isFalse);
      time.elapse(_limit + const Duration(seconds: 2));
      expect(pair.result?.outcome, MoveOutcome.failed);
      expect(pair.result?.reasons, {
        MoveReason.noAnswer,
        MoveReason.stillThere,
      });
      expect(pair.result?.sourceGoesOn, isTrue);
      expect(pair.here.audible, isTrue);
    });
  });

  test('a cancel gives the player back at once', () {
    fakeAsync((time) {
      for (final feedsBoth in [true, false]) {
        final pair = _Pair()
          ..there.loadAnswer = _never
          ..there.stopAnswer = _never;
        pair.toThere(feedsBoth: feedsBoth);
        time.flushMicrotasks();
        expect(pair.move.cancel(), isTrue);
        time.flushMicrotasks();
        if (!feedsBoth) {
          expect(pair.result, isNull, reason: 'the host feeds one');
          expect(pair.events.last, 'there stop');
          time.elapse(const Duration(seconds: 2));
          expect(pair.result?.reasons, {MoveReason.stillThere});
        }
        expect(pair.result?.outcome, MoveOutcome.cancelled);
        expect(pair.here.audible, isTrue);
        pair.there.loadAnswer = null;
        pair.there.stopAnswer = null;
        pair.toThere();
        time.flushMicrotasks();
        expect(pair.result?.outcome, MoveOutcome.moved);
      }
    });
  });

  test('a cancel works until the destination plays', () {
    fakeAsync((time) {
      final pair = _Pair();
      final going = Completer<String?>();
      pair.there.goAnswer = () => going.future;
      pair.toThere();
      time.flushMicrotasks();
      expect(pair.move.stage.value, MoveStage.starting);
      expect(pair.move.cancel(), isTrue);
      time.flushMicrotasks();
      expect(pair.result?.outcome, MoveOutcome.cancelled);
      expect(pair.result?.sourceGoesOn, isTrue);
      expect(pair.events, ['there load', 'there go', 'there stop']);
      expect(pair.here.audible, isTrue);
      going.complete(null);
      time.flushMicrotasks();
      expect(pair.there.audible, isFalse);

      // A host that cannot send to both: here has stopped, and it is told to play.
      final one = _Pair()..there.goAnswer = _never;
      one.toThere(feedsBoth: false);
      time.flushMicrotasks();
      expect(one.move.cancel(), isFalse);
      time.elapse(_limit);
    });
  });

  test('put back, the device is where it got to while here loaded', () {
    fakeAsync((time) {
      final pair = _Pair()
        ..here.playing = false
        ..here.audible = false
        ..there.playing = true
        ..there.audible = true;
      final ready = Completer<String?>();
      pair.here.loadAnswer = () => ready.future;
      pair.here.goAnswer = () => 'No';
      pair.toHere();
      time.flushMicrotasks();
      pair.there.at = _later;
      ready.complete(null);
      time.flushMicrotasks();
      expect(pair.result?.outcome, MoveOutcome.failed);
      expect(pair.result?.reasons, {MoveReason.refused});
      expect(pair.result?.detail, 'No');
      expect(pair.there.loadedAt, same(_later));
      expect(pair.there.audible, isTrue);
    });
  });

  test('a device told to go on that will not say it stopped is told of', () {
    fakeAsync((time) {
      for (final feedsBoth in [true, false]) {
        final pair = _Pair()
          ..there.goAnswer = _never
          ..there.stopAnswer = _never;
        pair.toThere(feedsBoth: feedsBoth);
        time.elapse(const Duration(seconds: 10));
        expect(pair.result?.reasons, {
          MoveReason.noAnswer,
          MoveReason.stillThere,
        });
        // Where here never stopped it goes on; where it had, it stays off.
        expect(pair.result?.sourceGoesOn, feedsBoth);
        expect(pair.here.playing, feedsBoth);
      }
    });
  });

  test('a source that does not stop is not moved', () {
    fakeAsync((time) {
      for (final refuses in [true, false]) {
        final pair = _Pair()..here.stopAnswer = refuses ? () => 'Busy' : _never;
        pair.toThere();
        time.elapse(const Duration(seconds: 10));
        expect(pair.result?.outcome, MoveOutcome.failed);
        expect(pair.result?.sourceGoesOn, refuses);
        expect(pair.events, [
          'there load',
          'there go',
          'here stop',
          'there stop',
        ]);
        expect(pair.there.audible, isFalse);
      }
    });
  });

  test('nothing of another item is touched', () {
    fakeAsync((time) {
      final pair = _Pair()..there.hasIt = false;
      pair.toHere();
      time.flushMicrotasks();
      expect(pair.result?.outcome, MoveOutcome.failed);
      expect(pair.result?.reasons, {MoveReason.anotherItem});
      expect(pair.events, isEmpty);

      // Taken over while here loads: it plays here, and their item is left alone.
      pair.there.hasIt = true;
      pair.here
        ..playing = false
        ..audible = false;
      final ready = Completer<String?>();
      pair.here.loadAnswer = () => ready.future;
      pair.toHere();
      time.flushMicrotasks();
      pair.there.hasIt = false;
      ready.complete(null);
      time.flushMicrotasks();
      expect(pair.result?.outcome, MoveOutcome.moved);
      expect(pair.events, ['here load', 'here go']);
    });
  });

  test('a disposed move calls nothing here, and the film still arrives', () {
    fakeAsync((time) {
      final pair = _Pair();
      final ready = Completer<String?>();
      pair.there.loadAnswer = () => ready.future;
      pair.toThere();
      time.flushMicrotasks();
      pair.move.dispose();
      pair.here.playing = pair.here.audible = false; // disposed with its page
      ready.complete(null);
      time.flushMicrotasks();
      expect(pair.result?.outcome, MoveOutcome.moved);
      expect(pair.events, ['there load', 'there go']);
      expectLater(pair.move.there(1, feedsBoth: true), throwsStateError);
      time.flushMicrotasks();

      final back = _Pair();
      back.here.loadAnswer = _never;
      back.toHere();
      time.flushMicrotasks();
      back.move.dispose();
      time.elapse(const Duration(seconds: 10));
      expect(back.result?.outcome, MoveOutcome.cancelled);
      expect(back.result?.sourceGoesOn, isTrue);
      expect(back.events, ['here load']);
    });
  });

  test('a picture that plays without its sound is said to', () {
    fakeAsync((time) {
      final pair = _Pair()..here.silenced = true;
      pair.toHere();
      time.flushMicrotasks();
      expect(pair.result?.outcome, MoveOutcome.moved);
      expect(pair.result?.reasons, {MoveReason.silenced});

      final back = _Pair()
        ..here.silenced = true
        ..there.goAnswer = () => 'No';
      back.toThere(feedsBoth: false);
      time.flushMicrotasks();
      expect(back.result?.reasons, {MoveReason.refused, MoveReason.silenced});
      expect(back.result?.sourceGoesOn, isTrue);
    });
  });

  test('random delays, cancels and losses never give both sides sound', () {
    fakeAsync((time) {
      final random = Random(1029);
      FutureOr<String?> vary() {
        final delay = Duration(milliseconds: random.nextInt(5000));
        return switch (random.nextInt(5)) {
          0 => _never(),
          1 => Future<String?>.delayed(delay, () => 'Refused'),
          _ => Future<String?>.delayed(delay, () => null),
        };
      }

      for (var i = 0; i < 200; i++) {
        final feedsBoth = random.nextBool();
        final pair = _Pair();
        for (final side in [pair.here, pair.there]) {
          side.loadAnswer = vary;
          side.goAnswer = vary;
          side.stopAnswer = vary;
        }
        if (i.isOdd) {
          pair.here.playing = pair.here.audible = false;
          pair.there.playing = pair.there.audible = true;
          pair.toHere(feedsBoth: feedsBoth);
        } else {
          pair.toThere(feedsBoth: feedsBoth);
        }
        MoveResult? second;
        pair.move
            .back(Object(), feedsBoth: true)
            .then((value) => second = value);
        time.elapse(Duration(milliseconds: random.nextInt(6000)));
        expect(second?.outcome, MoveOutcome.busy);
        if (random.nextBool()) pair.move.cancel();
        time.elapse(const Duration(seconds: 30));
        final result = pair.result;
        expect(result, isNotNull, reason: '$i');
        final source = i.isOdd ? pair.there : pair.here;
        final destination = i.isOdd ? pair.here : pair.there;
        if (pair.here.audible && pair.there.audible) {
          expect(
            pair.here.unconfirmed || pair.there.unconfirmed,
            isTrue,
            reason: '$i',
          );
          if (result!.outcome == MoveOutcome.moved) {
            expect(result.reasons, contains(MoveReason.stillThere));
          }
        }
        if (result!.outcome == MoveOutcome.moved) {
          expect(destination.audible, isTrue, reason: '$i');
          if (!result.reasons.contains(MoveReason.stillThere)) {
            expect(source.playing, isFalse, reason: '$i');
          }
        } else if (result.sourceGoesOn) {
          expect(source.audible, isTrue, reason: '$i');
        }
      }
    });
  });

  test('a device in use, with nobody to ask, is a refusal', () {
    fakeAsync((time) {
      final rig = _Rig()..inUse = true;
      rig.player.show(const PlayerState(phase: PlayerPhase.playing));
      MoveResult? result;
      rig.move.there('film', feedsBoth: true).then((r) => result = r);
      time.flushMicrotasks();
      expect(result?.outcome, MoveOutcome.failed);
      expect(result?.reasons, {MoveReason.inUse});
      expect(result?.sourceGoesOn, isTrue);
      // Nothing was loaded: nothing is stopped there.
      expect(rig.asked, ['load film 0']);
      rig.move.dispose();
    });
  });

  test('the page\'s example takes a film to a device and back', () {
    fakeAsync((time) {
      final rig = _Rig()
        ..player.show(const PlayerState(phase: PlayerPhase.playing))
        ..player.at(const Duration(seconds: 84));
      MoveResult? result;
      rig.move.there('film', feedsBoth: true).then((value) => result = value);
      time.flushMicrotasks();
      expect(rig.asked, ['load film 84']);
      rig.show(PlayerPhase.paused, item: 'other');
      time.flushMicrotasks();
      expect(rig.player.asked, isEmpty, reason: 'another item is not ours');
      rig.show(PlayerPhase.paused);
      time.elapse(const Duration(milliseconds: 500));
      expect(rig.script.asked.single, isA<ElsewherePlay>());
      expect(rig.player.asked, isEmpty);
      rig.show(PlayerPhase.playing);
      time.flushMicrotasks();
      expect(rig.player.asked, ['close']);
      expect(result?.outcome, MoveOutcome.moved);

      rig.player.asked.clear();
      final said = <String>[];
      playHere(rig.move, 'film', said.add);
      time.flushMicrotasks();
      expect(rig.player.asked, [
        'open film start 0:01:24.000000 paused',
        'play',
      ]);
      expect(rig.asked.last, 'stop film');
      rig.player.show(const PlayerState(phase: PlayerPhase.playing));
      time.flushMicrotasks();
      expect(said, isEmpty);

      // The television answers no stop.
      rig
        ..show(PlayerPhase.playing)
        ..stopAnswer = _never();
      playHere(rig.move, 'film', said.add);
      time.elapse(const Duration(seconds: 3));
      rig.player.show(const PlayerState(phase: PlayerPhase.playing));
      time.flushMicrotasks();
      expect(said, ['The television may still be playing']);
      rig.script.dispose();
    });
  });

  test('a takeover without a name is left alone, at each step', () {
    fakeAsync((time) {
      // Before "play here": nothing of theirs is read or stopped.
      var rig = _Rig()..show(PlayerPhase.playing);
      rig.script.show(const ElsewhereState(phase: PlayerPhase.playing));
      MoveResult? result;
      rig.move.back('film', feedsBoth: true).then((value) => result = value);
      time.flushMicrotasks();
      expect(result?.reasons, {MoveReason.anotherItem});
      expect(rig.asked, isEmpty);

      // While ours loads there: theirs playing is not our load, and the stop names ours.
      rig = _Rig()..player.show(const PlayerState(phase: PlayerPhase.playing));
      rig.move.there('film', feedsBoth: true).then((value) => result = value);
      time.flushMicrotasks();
      rig.script.show(const ElsewhereState(phase: PlayerPhase.playing));
      time.flushMicrotasks();
      expect(rig.player.asked, isEmpty);
      time.elapse(const Duration(seconds: 35));
      expect(result?.reasons, {MoveReason.noAnswer});
      expect(rig.asked, ['load film 0', 'stop film']);

      // As ours is told to go on.
      rig = _Rig()..player.show(const PlayerState(phase: PlayerPhase.playing));
      rig.script.take = (_) => Completer<bool>().future;
      rig.move.there('film', feedsBoth: true).then((value) => result = value);
      time.flushMicrotasks();
      rig.show(PlayerPhase.paused);
      time.elapse(const Duration(milliseconds: 500));
      rig.script.show(const ElsewhereState(phase: PlayerPhase.playing));
      time.flushMicrotasks();
      expect(result?.outcome, MoveOutcome.failed);
      expect(result?.reasons, {MoveReason.anotherItem});
    });
  });

  test('filling its buffer is not yet played, where here still plays', () {
    fakeAsync((time) {
      for (final feedsBoth in [true, false]) {
        final rig = _Rig()
          ..player.show(const PlayerState(phase: PlayerPhase.playing));
        MoveResult? result;
        rig.move
            .there('film', feedsBoth: feedsBoth)
            .then((value) => result = value);
        time.flushMicrotasks();
        rig.show(PlayerPhase.paused);
        time.elapse(const Duration(seconds: 1));
        rig.show(PlayerPhase.waiting);
        time.flushMicrotasks();
        if (feedsBoth) {
          expect(result, isNull);
          expect(rig.player.asked, isEmpty);
          time.elapse(const Duration(seconds: 8));
          rig.show(PlayerPhase.playing);
          time.flushMicrotasks();
        }
        // With one feed here stopped first: nothing is left to go back to.
        expect(result?.outcome, MoveOutcome.moved);
        expect(rig.player.asked, ['close']);
        time.elapse(const Duration(seconds: 30));
        expect(rig.asked, isNot(contains('stop film')));
        rig.script.dispose();
      }
    });
  });

  test('a load and a going on have thirty seconds, however long it fills', () {
    fakeAsync((time) {
      for (final plays in [true, false]) {
        final rig = _Rig()
          ..player.show(const PlayerState(phase: PlayerPhase.playing));
        MoveResult? result;
        rig.move.there('film', feedsBoth: true).then((value) => result = value);
        time.elapse(const Duration(seconds: 29));
        rig.show(PlayerPhase.paused);
        for (var i = 0; i < 5; i++) {
          time.elapse(const Duration(seconds: 5));
          rig.show(PlayerPhase.waiting);
        }
        time.elapse(const Duration(seconds: 4));
        expect(result, isNull);
        if (plays) {
          rig.show(PlayerPhase.playing);
          time.flushMicrotasks();
          expect(result?.outcome, MoveOutcome.moved);
        } else {
          time.elapse(const Duration(seconds: 1));
          expect(result?.outcome, MoveOutcome.failed);
          expect(result?.reasons, {MoveReason.noAnswer});
          expect(result?.sourceGoesOn, isTrue);
          expect(rig.player.asked, isEmpty, reason: 'here never stopped');
          expect(rig.asked, ['load film 0', 'stop film']);
        }
        rig.script.dispose();
      }
    });
  });

  test(
    'another item taking the device as it gets going leaves here playing',
    () {
      fakeAsync((time) {
        for (final feedsBoth in [true, false]) {
          final rig = _Rig()
            ..player.show(const PlayerState(phase: PlayerPhase.playing))
            ..stopAnswer = _never();
          MoveResult? result;
          rig.move
              .there('film', feedsBoth: feedsBoth)
              .then((value) => result = value);
          time.flushMicrotasks();
          rig.show(PlayerPhase.paused);
          time.elapse(const Duration(seconds: 1));
          // With one feed a device that fills its buffer has moved: taken before it says so.
          if (feedsBoth) rig.show(PlayerPhase.waiting);
          rig.show(PlayerPhase.waiting, item: 'other');
          time.elapse(const Duration(seconds: 2));
          expect(result?.outcome, MoveOutcome.failed);
          // What the device has now is not this film: it is not said to play on there.
          expect(result?.reasons, {MoveReason.anotherItem});
          expect(result?.sourceGoesOn, isTrue);
          if (feedsBoth) {
            expect(rig.player.asked, isEmpty);
          } else {
            expect(rig.player.asked.last, 'play');
          }
          rig.script.dispose();
        }
      });
    },
  );

  test('a pause pressed as here is told to play does not undo the move', () {
    fakeAsync((time) {
      final rig = _Rig()
        ..show(PlayerPhase.playing)
        ..player.show(const PlayerState(phase: PlayerPhase.paused));
      MoveResult? result;
      rig.move.back('film', feedsBoth: true).then((value) => result = value);
      time.flushMicrotasks();
      expect(rig.player.asked.last, 'play');
      // The person's pause leaves the player as it was: it never says it plays.
      time.elapse(const Duration(seconds: 1));
      expect(result?.outcome, MoveOutcome.moved);
      expect(rig.asked, ['stop film']);
      rig.script.dispose();
    });
  });

  test('a state from before the load is not its answer', () {
    fakeAsync((time) {
      final rig = _Rig()
        ..player.show(const PlayerState(phase: PlayerPhase.playing))
        ..from = 7;
      MoveResult? result;
      rig.move.there('film', feedsBoth: true).then((value) => result = value);
      time.elapse(const Duration(seconds: 1));
      // One the host numbers as before the load, then one made before it was asked for.
      rig.show(PlayerPhase.paused, order: 6);
      rig.show(PlayerPhase.paused, age: 2, order: 9);
      time.flushMicrotasks();
      expect(rig.player.asked, isEmpty);
      rig.show(PlayerPhase.paused, order: 10);
      time.flushMicrotasks();
      expect(rig.script.asked.single, isA<ElsewherePlay>());
      rig.show(PlayerPhase.playing, order: 11);
      time.flushMicrotasks();
      expect(rig.player.asked, ['close']);
      expect(result?.outcome, MoveOutcome.moved);
      rig.script.dispose();
    });
  });

  test('sound and subtitles come back with the same item', () {
    fakeAsync((time) {
      const es = PlayerTrack(
        id: '2',
        kind: TrackKind.sound,
        place: 1,
        chosen: true,
      );
      const words = PlayerTrack(
        id: 's',
        kind: TrackKind.subtitles,
        language: 'es',
        chosen: true,
      );
      final rig = _Rig()
        ..player.show(
          const PlayerState(phase: PlayerPhase.playing, tracks: [es, words]),
        );
      rig.move.there('film', feedsBoth: true);
      time.flushMicrotasks();
      rig.show(PlayerPhase.paused);
      time.elapse(const Duration(milliseconds: 500));
      rig.show(PlayerPhase.playing);
      time.flushMicrotasks();
      // As a new open has them: the item's own, under new ids.
      rig.player
        ..show(
          const PlayerState(
            phase: PlayerPhase.paused,
            tracks: [
              PlayerTrack(
                id: 'a',
                kind: TrackKind.sound,
                place: 0,
                chosen: true,
              ),
              PlayerTrack(id: 'b', kind: TrackKind.sound, place: 1),
              PlayerTrack(id: 't', kind: TrackKind.subtitles, language: 'es'),
            ],
          ),
        )
        ..asked.clear();
      rig.move.back('film', feedsBoth: true);
      time.flushMicrotasks();
      expect(rig.player.asked, [
        'open film start 0:01:24.000000 paused',
        'choose b',
        'choose t',
        'play',
      ]);
      rig.script.dispose();
    });
  });

  test('a browser that refuses sound later is said to', () {
    fakeAsync((time) {
      final rig = _Rig()..show(PlayerPhase.playing);
      MoveResult? result;
      rig.move.back('film', feedsBoth: true).then((value) => result = value);
      time.flushMicrotasks();
      expect(rig.player.asked.last, 'play');
      time.elapse(const Duration(seconds: 1));
      expect(result, isNull, reason: 'neither plays nor refused yet');
      rig.player.show(
        const PlayerState(phase: PlayerPhase.playing, silenced: true),
      );
      time.flushMicrotasks();
      expect(result?.reasons, {MoveReason.silenced});
      rig.script.dispose();
    });
  });

  test('a live item is as far behind here as it was there', () {
    fakeAsync((time) {
      // By the distance, by the time of day alone, and by one the range here does not reach.
      for (final (behind, ago, seek) in [
        (30, null, 'seek 0:07:50.000000'),
        (null, 20, 'seek 0:08:00.000000'),
        (null, 900, null),
      ]) {
        final rig = _Rig()
          ..player.reaches(
            const PlayerStretch(Duration.zero, Duration(seconds: 500)),
          );
        rig.script.show(
          ElsewhereState(
            phase: PlayerPhase.playing,
            item: 'film',
            isLive: true,
            position: const Duration(seconds: 970),
            behind: behind == null ? null : Duration(seconds: behind),
            shownAt: ago == null
                ? null
                : clock.now().subtract(Duration(seconds: ago)),
          ),
        );
        MoveResult? result;
        rig.move.back('film', feedsBoth: true).then((value) => result = value);
        time.flushMicrotasks();
        rig.player.show(const PlayerState(phase: PlayerPhase.playing));
        time.flushMicrotasks();
        expect(rig.player.asked, ['open film paused', ?seek, 'play']);
        expect(result?.reasons, {if (seek == null) MoveReason.atNewest});
        rig.script.dispose();
      }
    });
  });
}
