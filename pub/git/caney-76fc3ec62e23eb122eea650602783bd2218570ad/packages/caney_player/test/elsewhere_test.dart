import 'dart:async';
import 'dart:math';

import 'package:caney_player/caney_player.dart';
import 'package:caney_player/testing.dart';
import 'package:fake_async/fake_async.dart';
import 'package:flutter_test/flutter_test.dart';

Duration ms(int value) => Duration(milliseconds: value);

void main() {
  test(
    'counts the age and speed, moves the live range, and eases corrections',
    () {
      fakeAsync((time) {
        final script = ScriptedElsewhere();
        final player = script.player;
        void show(int at, int from, int to, {int age = 0}) {
          script.show(
            ElsewhereState(
              phase: PlayerPhase.playing,
              position: ms(at),
              liveRange: PlayerStretch(ms(from), ms(to)),
              speed: 2,
              age: ms(age),
            ),
          );
        }

        show(5000, 1000, 10000, age: 500);
        expect(player.position.value, ms(6000));
        expect(player.seekable.value!.to, ms(10500));
        time.elapse(ms(500));
        expect(player.position.value, ms(7000));
        show(6500, 2000, 11000);
        expect(player.position.value, ms(7000));
        time.elapse(ms(250));
        expect(player.position.value, greaterThan(ms(7000)));
        expect(player.position.value, lessThan(ms(7500)));
        time.elapse(ms(2000));
        expect(player.position.value, ms(11000));
        script.dispose();
      });
    },
  );

  test('hear asks a device for nothing: it has its sound', () {
    fakeAsync((time) {
      final script = ScriptedElsewhere();
      final PlayerControls player = script.player;
      script.show(const ElsewhereState(phase: PlayerPhase.playing));
      player.hear();
      time.flushMicrotasks();
      expect(script.asked, isEmpty);
      script.dispose();
      time.flushMicrotasks();
      expect(player.hear, throwsStateError);
    });
  });

  test('says where it is this moment, between its steps too', () {
    fakeAsync((time) {
      final script = ScriptedElsewhere();
      final player = script.player;
      expect(player.positionNow, Duration.zero);
      script.show(
        ElsewhereState(
          phase: PlayerPhase.playing,
          position: ms(1000),
          length: ms(8000),
          speed: 2,
        ),
      );
      time.elapse(ms(100));
      expect(player.position.value, ms(1000));
      expect(player.positionNow, ms(1200));
      script.show(const ElsewhereState.away('Trying again'));
      time.elapse(ms(100));
      expect(player.positionNow, ms(1200));
      script.dispose();
    });
  });

  test('keeps a photo unseekable and freezes away until back or gone', () {
    fakeAsync((time) {
      final script = ScriptedElsewhere();
      final player = script.player;
      script.show(const ElsewhereState(phase: PlayerPhase.playing));
      expect(player.state.value.length, isNull);
      expect(player.seekable.value, isNull);
      expect(player.position.value, Duration.zero);
      script.show(
        ElsewhereState(
          phase: PlayerPhase.playing,
          position: ms(500),
          length: ms(8000),
        ),
      );
      time.elapse(ms(500));
      script.show(const ElsewhereState.away('Trying again'));
      expect(player.reported.value.reason, 'Trying again');
      expect(player.position.value, ms(1000));
      time.elapse(ms(10000));
      expect(player.position.value, ms(1000));
      script.show(
        ElsewhereState(
          phase: PlayerPhase.waiting,
          position: ms(1200),
          length: ms(8000),
        ),
      );
      time.elapse(ms(1000));
      expect(player.stoodStill.value, ms(1000));
      script.show(const ElsewhereState.gone('Finished there'));
      expect(player.state.value.phase, PlayerPhase.ended);
      expect(player.state.value.failures.single.way, isNull);
      expect(player.state.value.failures.single.detail, 'Finished there');
      script.show(const ElsewhereState(phase: PlayerPhase.playing));
      expect(player.state.value.phase, PlayerPhase.ended);
      script.dispose();
    });
  });

  test('coalesces commands, reports loss and waits for the track report', () {
    fakeAsync((time) {
      final script = ScriptedElsewhere();
      final player = script.player;
      final results = <ElsewhereCommandResult>[];
      player.commandResults.listen(results.add);
      const old = PlayerTrack(id: 'old', kind: TrackKind.sound, chosen: true);
      const next = PlayerTrack(id: 'next', kind: TrackKind.sound);
      const selected = PlayerTrack(
        id: 'next',
        kind: TrackKind.sound,
        chosen: true,
      );
      void show(double volume, List<PlayerTrack> tracks) {
        script.show(
          ElsewhereState(
            phase: PlayerPhase.paused,
            volume: volume,
            tracks: tracks,
            can: const {PlayerAction.volume, PlayerAction.track},
          ),
        );
      }

      show(1, [old, next]);
      player.setVolume(.1);
      player.setVolume(.2);
      player.setVolume(.3);
      expect(player.state.value.volume, .3);
      expect(script.asked.length, 1);
      time.elapse(ms(250));
      expect(script.asked.length, 2);
      expect((script.asked.last as ElsewhereVolume).volume, .3);
      show(.3, [old, next]);
      player.choose(next);
      expect(player.state.value.choosing, {TrackKind.sound});
      expect(player.state.value.tracks.first.chosen, isTrue);
      time.elapse(ms(250));
      show(.3, []);
      expect(player.state.value.choosing, {TrackKind.sound});
      expect(player.state.value.tracks.single, old);
      show(.3, [selected]);
      time.flushMicrotasks();
      expect(player.state.value.choosing, isEmpty);
      expect(player.state.value.tracks.single.chosen, isTrue);
      script.take = (_) => Completer<bool>().future;
      player.setVolume(.7);
      time.elapse(ms(5000));
      expect(player.state.value.volume, .3);
      expect(results.map((entry) => entry.outcome), [
        ElsewhereCommandOutcome.superseded,
        ElsewhereCommandOutcome.superseded,
        ElsewhereCommandOutcome.applied,
        ElsewhereCommandOutcome.applied,
        ElsewhereCommandOutcome.timedOut,
      ]);
      script.take = (_) => false;
      player.setVolume(.4);
      time.flushMicrotasks();
      expect(player.state.value.volume, .3);
      expect(results.last.outcome, ElsewhereCommandOutcome.refused);
      script.dispose();
    });
  });

  test('a report of an earlier command does not undo a later one', () {
    fakeAsync((time) {
      final script = ScriptedElsewhere();
      final player = script.player;
      void show(int at, double volume) => script.show(
        ElsewhereState(
          phase: PlayerPhase.paused,
          position: ms(at),
          length: ms(60000),
          volume: volume,
          can: const {PlayerAction.seek, PlayerAction.volume},
        ),
      );
      show(1000, 1);
      player.seek(ms(10000));
      player.setVolume(.3);
      time.elapse(ms(250));
      player.seek(ms(20000));
      player.setVolume(.7);
      time.elapse(ms(500));
      expect(script.asked, hasLength(4));
      show(10000, .3);
      expect(player.position.value, ms(20000));
      expect(player.state.value.volume, .7);
      show(20000, .7);
      expect(player.position.value, ms(20000));
      expect(player.state.value.volume, .7);
      script.dispose();
    });
  });

  test('a device that settles on something else corrects what was asked', () {
    fakeAsync((time) {
      final script = ScriptedElsewhere();
      final player = script.player;
      final outcomes = <ElsewhereCommandOutcome>[];
      player.commandResults.listen((result) => outcomes.add(result.outcome));
      void show(double volume, {Duration age = Duration.zero}) => script.show(
        ElsewhereState(
          phase: PlayerPhase.paused,
          volume: volume,
          age: age,
          can: const {PlayerAction.volume},
        ),
      );
      show(1);
      player.setVolume(.33);
      time.elapse(ms(100));
      show(.3);
      expect(player.state.value.volume, .33);
      time.elapse(ms(2500));
      show(.3, age: ms(1000));
      expect(player.state.value.volume, .33, reason: 'made too soon after');
      show(.3);
      expect(player.state.value.volume, .3);
      time.flushMicrotasks();
      expect(outcomes, [ElsewhereCommandOutcome.corrected]);

      // One report and then silence: the deadline shows it.
      player.setVolume(.66);
      time.elapse(ms(500));
      show(.6);
      time.elapse(ms(4500));
      expect(player.state.value.volume, .6);
      expect(outcomes.last, ElsewhereCommandOutcome.corrected);
      script.dispose();
    });
  });

  test('what the device already says is applied without a report', () {
    fakeAsync((time) {
      final script = ScriptedElsewhere();
      final player = script.player;
      final outcomes = <ElsewhereCommandOutcome>[];
      player.commandResults.listen((result) => outcomes.add(result.outcome));
      script.show(
        const ElsewhereState(
          phase: PlayerPhase.paused,
          can: {PlayerAction.pause, PlayerAction.mute},
        ),
      );
      player.pause();
      player.setMuted(false);
      time.elapse(ms(300));
      expect(outcomes, [
        ElsewhereCommandOutcome.applied,
        ElsewhereCommandOutcome.applied,
      ]);
      script.dispose();
    });
  });

  test('a confirmed place under a second behind does not jump back', () {
    fakeAsync((time) {
      final script = ScriptedElsewhere();
      final player = script.player;
      void show(int at) => script.show(
        ElsewhereState(
          phase: PlayerPhase.playing,
          position: ms(at),
          length: ms(60000),
          can: const {PlayerAction.seek},
        ),
      );
      show(10000);
      player.seek(ms(20000));
      time.elapse(ms(500));
      show(19800);
      expect(player.position.value, ms(20000));
      time.elapse(ms(250));
      expect(player.position.value, greaterThan(ms(20000)));
      expect(player.position.value, lessThan(ms(20250)));
      script.dispose();
    });
  });

  test('a refused seek goes back, and what is not to be had is said', () {
    fakeAsync((time) {
      final script = ScriptedElsewhere()..take = (_) => false;
      final player = script.player;
      final outcomes = <ElsewhereCommandOutcome>[];
      player.commandResults.listen((result) => outcomes.add(result.outcome));
      script.show(
        ElsewhereState(
          phase: PlayerPhase.paused,
          position: ms(1000),
          length: ms(60000),
          can: const {PlayerAction.seek},
          inHandsOf: 'another phone',
        ),
      );
      expect(player.reported.value.inHandsOf, 'another phone');
      player.seek(ms(30000));
      expect(player.position.value, ms(30000));
      time.flushMicrotasks();
      expect(player.position.value, ms(1000));
      player.setVolume(.5);
      time.flushMicrotasks();
      expect(script.asked, hasLength(1));
      expect(outcomes, [
        ElsewhereCommandOutcome.refused,
        ElsewhereCommandOutcome.unavailable,
      ]);
      expectLater(player.setSpeed(0), throwsArgumentError);
      time.flushMicrotasks();
      script.dispose();
    });
  });

  test('the place for a move has all that is known, and stays when gone', () {
    fakeAsync((time) {
      final script = ScriptedElsewhere();
      final player = script.player;
      final shownAt = DateTime.utc(2026, 1, 2, 3);
      ElsewhereState live({DateTime? shown, Duration? behind}) =>
          ElsewhereState(
            phase: PlayerPhase.playing,
            position: ms(8000),
            liveRange: PlayerStretch(ms(0), ms(10000)),
            shownAt: shown,
            behind: behind,
          );
      expect(player.playhead, isNull);
      script.show(
        ElsewhereState(phase: PlayerPhase.paused, position: ms(1500)),
      );
      expect(player.playhead!.position, ms(1500));
      expect(player.playhead!.isLive, isFalse);
      script.show(live(shown: shownAt, behind: ms(2500)));
      time.elapse(ms(1000));
      expect(player.playhead!.shownAt, shownAt.add(ms(1000)));
      expect(player.playhead!.behind, ms(2500));
      script.show(live());
      time.elapse(ms(500));
      expect(player.playhead!.behind, ms(2000));
      script.show(const ElsewhereState.away('Trying again'));
      time.elapse(ms(3000));
      expect(player.playhead!.position, ms(8500), reason: 'frozen while away');
      script.show(const ElsewhereState.gone('Switched off'));
      time.elapse(ms(3000));
      expect(player.playhead!.position, ms(8500));
      expect(player.playhead!.behind, ms(2000));
      script.dispose();
    });
  });

  test('the place stays until a new one comes, or another item', () {
    fakeAsync((time) {
      final script = ScriptedElsewhere();
      final player = script.player;
      script.show(
        ElsewhereState(
          phase: PlayerPhase.playing,
          item: 'film',
          position: ms(3000000),
          length: ms(6000000),
        ),
      );
      time.elapse(ms(2000));
      // Taken over, or a track loading: no place.
      script.show(const ElsewhereState());
      time.elapse(ms(5000));
      expect(player.position.value, ms(3002000));
      expect(player.playhead!.position, ms(3002000));
      expect(player.seekable.value!.to, ms(6000000));
      expect(player.item, 'film');
      script.show(const ElsewhereState(item: 'photo'));
      expect(player.playhead, isNull);
      expect(player.position.value, Duration.zero);
      expect(player.item, 'photo');
      script.dispose();
    });
  });

  test('a seek holds at its target until the device plays', () {
    fakeAsync((time) {
      final script = ScriptedElsewhere();
      final player = script.player;
      final outcomes = <ElsewhereCommandOutcome>[];
      player.commandResults.listen((result) => outcomes.add(result.outcome));
      void show(PlayerPhase phase, int at) => script.show(
        ElsewhereState(
          phase: phase,
          position: ms(at),
          length: ms(6000000),
          can: const {PlayerAction.seek, PlayerAction.play},
        ),
      );
      show(PlayerPhase.playing, 10000);
      player.seek(ms(100000));
      expect(player.playhead!.position, ms(100000), reason: 'at once');
      time.elapse(ms(1500));
      expect(player.position.value, ms(100000));
      show(PlayerPhase.waiting, 10000);
      time.elapse(ms(5000));
      expect(player.position.value, ms(100000), reason: 'at work on it');
      show(PlayerPhase.playing, 100000);
      time.flushMicrotasks();
      expect(outcomes, [ElsewhereCommandOutcome.applied]);

      // No word at all for 6 s: it does not fall back meanwhile.
      player.seek(ms(200000));
      time.elapse(ms(6000));
      expect(player.position.value, ms(200000));
      show(PlayerPhase.playing, 200000);
      time.flushMicrotasks();
      expect(outcomes.last, ElsewhereCommandOutcome.applied);

      show(PlayerPhase.paused, 10000);
      player.play();
      time.elapse(ms(500));
      show(PlayerPhase.waiting, 10000);
      time.elapse(ms(3000));
      expect(player.position.value, ms(10000), reason: 'it does not run ahead');
      script.dispose();
    });
  });

  test('a recording still being made keeps its beginning', () {
    fakeAsync((time) {
      final script = ScriptedElsewhere();
      final player = script.player;
      script.show(
        ElsewhereState(
          phase: PlayerPhase.paused,
          position: ms(60000),
          liveRange: PlayerStretch(Duration.zero, ms(1800000)),
          liveMoves: false,
        ),
      );
      time.elapse(const Duration(minutes: 10));
      expect(player.seekable.value, PlayerStretch(ms(0), ms(2400000)));
      expect(player.position.value, ms(60000));
      expect(player.playhead!.behind, ms(2340000));
      script.dispose();
    });
  });

  test('the place is counted on with no state, and stands once away', () {
    fakeAsync((time) {
      final script = ScriptedElsewhere();
      final player = script.player;
      script.show(
        ElsewhereState(
          phase: PlayerPhase.playing,
          position: ms(1000),
          length: const Duration(hours: 2),
        ),
      );
      time.elapse(const Duration(minutes: 55));
      expect(player.playhead!.position, const Duration(minutes: 55) + ms(1000));
      time.elapseBlocking(const Duration(seconds: 40));
      time.elapse(ms(250));
      final here = player.position.value;
      expect(here, const Duration(minutes: 55) + ms(41250), reason: 'a sleep');
      script.show(const ElsewhereState.away('No link'));
      time.elapse(const Duration(minutes: 30));
      expect(player.position.value, here);
      script.dispose();
    });
  });

  test('an age below zero, an ended live range and a large correction', () {
    fakeAsync((time) {
      final script = ScriptedElsewhere();
      final player = script.player;
      void show(PlayerPhase phase, int at, {int age = 0}) => script.show(
        ElsewhereState(
          phase: phase,
          position: ms(at),
          age: ms(age),
          length: ms(60000),
        ),
      );
      show(PlayerPhase.playing, 10000, age: -5000);
      expect(player.position.value, ms(10000));
      time.elapse(ms(5000));
      show(PlayerPhase.playing, 13500);
      expect(player.position.value, ms(13500), reason: 'over a second: a jump');
      show(PlayerPhase.paused, 12700);
      expect(player.position.value, ms(12700), reason: 'not eased when paused');
      script.show(
        ElsewhereState(
          phase: PlayerPhase.ended,
          position: ms(9000),
          liveRange: PlayerStretch(ms(0), ms(10000)),
        ),
      );
      time.elapse(ms(5000));
      expect(player.seekable.value, PlayerStretch(ms(0), ms(10000)));
      script.dispose();
    });
  });

  test('a live place behind the newest is counted on', () {
    fakeAsync((time) {
      final script = ScriptedElsewhere();
      final player = script.player;
      ElsewhereState state(PlayerPhase phase) => ElsewhereState(
        phase: phase,
        isLive: true,
        position: ms(8000),
        behind: ms(2000),
      );
      script.show(state(PlayerPhase.paused));
      time.elapse(ms(3000));
      expect(player.playhead!.behind, ms(5000), reason: 'paused: further');
      script.show(state(PlayerPhase.playing));
      time.elapse(ms(3000));
      expect(player.playhead!.behind, ms(2000), reason: 'playing: the same');
      script.dispose();
    });
  });

  test('a speed still out already counts', () {
    fakeAsync((time) {
      final script = ScriptedElsewhere()
        ..take = (_) => Completer<bool>().future;
      final player = script.player;
      script.show(
        ElsewhereState(
          phase: PlayerPhase.playing,
          position: ms(10000),
          length: ms(60000),
          can: const {PlayerAction.speed},
        ),
      );
      player.setSpeed(2);
      time.elapse(ms(2000));
      expect(player.position.value, ms(14000));
      script.dispose();
    });
  });

  test('what is not the answer to a command', () {
    fakeAsync((time) {
      final script = ScriptedElsewhere();
      final player = script.player;
      final outcomes = <ElsewhereCommandOutcome>[];
      player.commandResults.listen((result) => outcomes.add(result.outcome));
      void show(
        PlayerPhase phase,
        double volume, {
        int age = 0,
        bool can = true,
      }) => script.show(
        ElsewhereState(
          phase: phase,
          volume: volume,
          age: ms(age),
          can: {if (can) PlayerAction.volume, PlayerAction.mute},
        ),
      );
      show(PlayerPhase.paused, 1);
      time.elapse(ms(1000));
      player.setVolume(.5);
      time.elapse(ms(100));
      // Made before the command went out, though it says what was asked.
      show(PlayerPhase.paused, .5, age: 300);
      time.flushMicrotasks();
      expect(outcomes, isEmpty);
      // A device at work is not held to have answered.
      time.elapse(ms(2500));
      show(PlayerPhase.waiting, 1);
      time.flushMicrotasks();
      expect(outcomes, isEmpty);
      show(PlayerPhase.paused, .5);
      time.flushMicrotasks();
      expect(outcomes, [ElsewhereCommandOutcome.applied]);

      // One still waiting its turn that the device can no longer do.
      time.elapse(ms(1000));
      player.setMuted(true);
      player.setVolume(.2);
      show(PlayerPhase.paused, .5, can: false);
      time.elapse(ms(500));
      expect(outcomes.last, ElsewhereCommandOutcome.unavailable);
      expect(script.asked.whereType<ElsewhereVolume>(), hasLength(1));
      script.dispose();
    });
  });

  test('nothing stands still before anything played', () {
    fakeAsync((time) {
      final script = ScriptedElsewhere();
      final player = script.player;
      script.show(const ElsewhereState(phase: PlayerPhase.opening));
      script.show(const ElsewhereState(phase: PlayerPhase.waiting));
      time.elapse(ms(3000));
      expect(player.stoodStill.value, Duration.zero);
      script.dispose();
    });
  });

  test('a track has 15 s, and is not given up at 5', () {
    fakeAsync((time) {
      final script = ScriptedElsewhere();
      final player = script.player;
      final outcomes = <ElsewhereCommandOutcome>[];
      player.commandResults.listen((result) => outcomes.add(result.outcome));
      const a = PlayerTrack(id: 'a', kind: TrackKind.sound, chosen: true);
      const b = PlayerTrack(id: 'b', kind: TrackKind.sound);
      void show(PlayerPhase phase, List<PlayerTrack> tracks) => script.show(
        ElsewhereState(
          phase: phase,
          tracks: tracks,
          can: const {PlayerAction.track},
        ),
      );
      show(PlayerPhase.playing, const [a, b]);
      player.choose(b);
      time.elapse(ms(1000));
      show(PlayerPhase.opening, const [a, b]);
      time.elapse(ms(6000));
      expect(player.state.value.choosing, {TrackKind.sound});
      show(PlayerPhase.playing, const [
        PlayerTrack(id: 'a', kind: TrackKind.sound),
        PlayerTrack(id: 'b', kind: TrackKind.sound, chosen: true),
      ]);
      time.flushMicrotasks();
      expect(outcomes, [ElsewhereCommandOutcome.applied]);
      script.dispose();
    });
  });

  test(
    'a failure has the host\'s words, and an older state is passed over',
    () {
      fakeAsync((time) {
        final script = ScriptedElsewhere();
        final player = script.player;
        script.show(
          const ElsewhereState(phase: PlayerPhase.failed, reason: 'No codec'),
        );
        expect(player.state.value.failures.single.detail, 'No codec');
        expect(
          player.state.value.failures.single.problem,
          PlayerProblem.broken,
        );
        time.elapse(ms(5000));
        script.show(const ElsewhereState(phase: PlayerPhase.paused));
        expect(player.state.value.failures, isEmpty);
        script.show(ElsewhereState(phase: PlayerPhase.playing, age: ms(2000)));
        expect(player.state.value.phase, PlayerPhase.paused);
        script.dispose();
      });
    },
  );

  test('toNewest takes the device\'s own live place', () {
    fakeAsync((time) {
      for (final behind in [200000, 8000]) {
        final script = ScriptedElsewhere();
        final player = script.player;
        final outcomes = <ElsewhereCommandOutcome>[];
        player.commandResults.listen((result) => outcomes.add(result.outcome));
        void show(int behind) => script.show(
          ElsewhereState(
            phase: PlayerPhase.playing,
            position: ms(1000000 - behind),
            liveRange: PlayerStretch(ms(400000), ms(1000000)),
            can: const {PlayerAction.toNewest},
          ),
        );
        show(behind);
        player.toNewest();
        for (var i = 0; i < 3; i++) {
          time.elapse(ms(1500));
          show(8000);
        }
        time.flushMicrotasks();
        expect(outcomes, [ElsewhereCommandOutcome.applied], reason: '$behind');
        expect(player.playhead!.behind, ms(8000));
        script.dispose();
      }
    });
  });

  test('random states, commands, delays and losses keep what must hold', () {
    for (var seed = 0; seed < 8; seed++) {
      fakeAsync((time) {
        final rnd = Random(seed);
        final script = ScriptedElsewhere();
        final player = script.player;
        final results = <ElsewhereCommandResult>[];
        player.commandResults.listen(results.add);
        final sent = <Duration>[];
        var issued = 0;
        var gone = false;
        script.take = (_) {
          sent.add(time.elapsed);
          return switch (rnd.nextInt(3)) {
            0 => true,
            1 => Future<bool>.delayed(ms(rnd.nextInt(7000)), rnd.nextBool),
            _ => Completer<bool>().future,
          };
        };
        const track = PlayerTrack(id: 'a', kind: TrackKind.sound);
        ElsewhereState state(int at) {
          final start = ms(at);
          return ElsewhereState(
            phase: const [
              PlayerPhase.playing,
              PlayerPhase.paused,
              PlayerPhase.waiting,
              PlayerPhase.ended,
            ][rnd.nextInt(4)],
            position: start + ms(rnd.nextInt(7000) - 1000),
            liveRange: PlayerStretch(start, start + ms(5000)),
            age: ms(rnd.nextInt(1500)),
            speed: rnd.nextBool() ? .5 : 2,
            volume: rnd.nextBool() ? .2 : .8,
            muted: rnd.nextBool(),
            tracks: const [track],
            can: PlayerAction.values.toSet(),
          );
        }

        for (var i = 0; i < 400; i++) {
          time.elapse(ms(rnd.nextInt(500)));
          final act = rnd.nextInt(14);
          if (act < 3) {
            script.show(state(i * 300));
          } else if (act < 11) {
            issued++;
            switch (act) {
              case 3:
                player.seek(ms(rnd.nextInt(200000)));
              case 4:
                player.setVolume(rnd.nextDouble());
              case 5:
                player.toNewest();
              case 6:
                rnd.nextBool() ? player.play() : player.pause();
              case 7:
                player.setSpeed(rnd.nextBool() ? .5 : 2);
              case 8:
                player.setMuted(rnd.nextBool());
              case 9:
                rnd.nextBool()
                    ? player.choose(track)
                    : player.withoutSubtitles();
              default:
                player.hold(null);
            }
          } else if (act == 11) {
            script.show(const ElsewhereState.away('Trying again'));
          } else if (act == 12 && i > 380) {
            script.show(const ElsewhereState.gone('Gone'));
            gone = true;
          }
          final range = player.seekable.value;
          if (range != null) {
            final at = player.position.value;
            expect(at >= range.from && at <= range.to, isTrue, reason: '$seed');
          }
          if (gone) expect(player.state.value.phase, PlayerPhase.ended);
        }
        time.elapse(ms(16000));
        expect(results, hasLength(issued), reason: '$seed');
        expect(player.state.value.choosing, isEmpty);
        for (var i = 1; i < sent.length; i++) {
          expect(sent[i] - sent[i - 1] >= ms(250), isTrue, reason: '$seed');
        }
        if (!gone) {
          final last = state(200000);
          script.show(last);
          expect(player.state.value.volume, last.volume);
          expect(player.state.value.muted, last.muted);
          expect(player.state.value.speed, last.speed);
        }
        script.dispose();
      });
    }
  });

  test('what is on and names no item is somebody else\'s', () {
    fakeAsync((time) {
      final script = ScriptedElsewhere();
      final player = script.player;
      void show(PlayerPhase phase, {String? item, int? at}) => script.show(
        ElsewhereState(
          phase: phase,
          item: item,
          position: at == null ? null : ms(at),
          length: ms(60000),
        ),
      );
      expect(player.has('film'), isTrue, reason: 'nothing has been on');
      show(PlayerPhase.playing, item: 'film', at: 3000);
      show(PlayerPhase.idle);
      expect(player.item, 'film');
      expect(player.has('film'), isTrue);
      expect(player.playhead!.position, ms(3000));
      show(PlayerPhase.playing);
      expect(player.item, isNull);
      expect(player.has('film'), isFalse);
      expect(player.playhead, isNull, reason: 'not their place for ours');
      show(PlayerPhase.idle);
      expect(player.has('film'), isFalse);
      script.dispose();
    });
  });

  test('a growing number says which state is older, in place of age', () {
    fakeAsync((time) {
      final script = ScriptedElsewhere();
      final player = script.player;
      void show(PlayerPhase phase, int order, {int age = 0}) =>
          script.show(ElsewhereState(phase: phase, order: order, age: ms(age)));
      show(PlayerPhase.paused, 5);
      time.elapse(ms(100));
      show(PlayerPhase.playing, 4);
      expect(player.state.value.phase, PlayerPhase.paused, reason: 'older');
      show(PlayerPhase.playing, 6, age: 3000);
      expect(player.state.value.phase, PlayerPhase.playing, reason: 'newer');
      script.show(const ElsewhereState.away('Trying again'));
      show(PlayerPhase.paused, 1);
      expect(player.state.value.phase, PlayerPhase.paused, reason: 'anew');
      script.dispose();
    });
  });

  test('a host that lists play or pause gets both', () {
    fakeAsync((time) {
      final script = ScriptedElsewhere();
      final player = script.player;
      script.show(
        const ElsewhereState(
          phase: PlayerPhase.playing,
          can: {PlayerAction.pause},
        ),
      );
      expect(player.state.value.can, {PlayerAction.play, PlayerAction.pause});
      player.pause();
      player.play();
      time.elapse(ms(300));
      expect(script.asked.last, isA<ElsewherePlay>());
      script.dispose();
    });
  });
}
