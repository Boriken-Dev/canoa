import 'dart:async';
import 'dart:ui' show Size;

import 'package:caney_player/caney_player.dart';
import 'package:caney_player/src/engine.dart';
import 'package:caney_player/src/platform.dart';
import 'package:caney_player/src/player.dart';
import 'package:fake_async/fake_async.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fake_engine.dart';

PlayerWay way(
  String name, {
  String? address,
  Packaging packaging = Packaging.hls,
  String? codecs,
  Map<String, String> headers = const {},
  bool allAtOrigin = false,
  List<SubtitleFile> subtitles = const [],
  Duration? patience,
}) => PlayerWay(
  name: name,
  address: Uri.parse(address ?? 'http://media.example/$name.m3u8'),
  packaging: packaging,
  codecs: codecs,
  headers: headers,
  allAtOrigin: allAtOrigin,
  subtitles: subtitles,
  patience: patience,
);

const _playing = EngineFacts(phase: StreamPhase.playing);

final class _UnprintableError {
  @override
  String toString() => throw StateError('no description');
}

final class _UninspectableAddress implements Uri {
  @override
  String get scheme => 'https';

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

void main() {
  late FakeEngine engine;
  late EnginePlayer player;

  /// Runs [body] with a fake clock, where `open` can be started and followed.
  void run(void Function(FakeAsync async) body) => fakeAsync((async) {
    engine = FakeEngine();
    player = EnginePlayer(engine);
    body(async);
    player.dispose();
    async.flushTimers();
  });

  /// Opens [ways] and says what it completed with: `null` in the list is a completion with null.
  List<PlayerWay?> open(
    FakeAsync async,
    List<PlayerWay> ways, {
    Duration? start,
    bool paused = false,
    bool hasPicture = true,
    TrackChoice? sound,
    TrackChoice? subtitles,
  }) {
    final done = <PlayerWay?>[];
    player
        .open(
          ways,
          start: start,
          paused: paused,
          hasPicture: hasPicture,
          sound: sound,
          subtitles: subtitles,
        )
        .then(done.add);
    async.flushMicrotasks();
    return done;
  }

  void report(FakeAsync async, void Function(EngineReports reports) say) {
    say(engine.reports!);
    async.flushMicrotasks();
  }

  void shows(FakeAsync async, [EngineFacts facts = _playing]) => report(
    async,
    (r) => r
      ..facts(facts)
      ..shown(),
  );

  test('the first way plays and is told', () {
    run((async) {
      final a = way('a'), b = way('b');
      final done = open(async, [a, b]);
      expect(player.state.value.phase, PlayerPhase.opening);
      expect(player.state.value.way, a);
      expect(done, isEmpty);
      shows(async);
      expect(done, [a]);
      expect(player.state.value.phase, PlayerPhase.playing);
      expect(player.state.value.failures, isEmpty);
    });
  });

  test('where it is this moment is counted on from the last position with the '
      'speed while it plays', () {
    run((async) {
      Duration ms(int value) => Duration(milliseconds: value);
      expect(player.positionNow, Duration.zero);
      open(async, [way('a')]);
      report(async, (r) => r.position(ms(1000)));
      async.elapse(ms(100));
      expect(player.positionNow, ms(1000), reason: 'not begun');
      shows(async, EngineFacts(phase: StreamPhase.playing, length: ms(1500)));
      expect(player.positionNow, ms(1000));
      async.elapse(ms(100));
      expect(player.positionNow, ms(1100));
      unawaited(player.setSpeed(2));
      expect(player.positionNow, ms(1200));
      async.elapse(ms(100));
      report(async, (r) => r.position(ms(1400)));
      async.elapse(ms(100));
      expect(player.positionNow, ms(1500), reason: 'held to the length');
      expect(player.position.value, ms(1400));

      for (final phase in [
        StreamPhase.waiting,
        StreamPhase.ended,
        StreamPhase.paused,
      ]) {
        report(async, (r) => r.facts(EngineFacts(phase: phase)));
        async.elapse(ms(100));
        expect(player.positionNow, ms(1400), reason: phase.name);
      }
      // What stood is not counted as it plays again.
      async.elapse(const Duration(seconds: 1));
      report(async, (r) => r.facts(_playing));
      async.elapse(ms(100));
      expect(player.positionNow, ms(1600));
      async.elapse(const Duration(seconds: 1));
      expect(player.stoodStill.value, greaterThan(Duration.zero));
      expect(player.positionNow, ms(1400), reason: 'standing');

      engine.positionNow = ms(1401);
      expect(player.positionNow, ms(1401), reason: "the engine's own");
      unawaited(player.close());
      expect(player.positionNow, Duration.zero);
    });
  });

  test('a picture is told before the way begins, apart from playing', () {
    run((async) {
      final done = open(async, [way('a')]);
      expect(player.pictureThere.value, isFalse);
      report(async, (r) => r.pictured(true));
      expect(player.pictureThere.value, isTrue);
      expect(player.state.value.phase, PlayerPhase.opening);
      expect(player.stoodStill.value, Duration.zero);
      expect(done, isEmpty);
      shows(async);
      expect(player.pictureThere.value, isTrue);
      report(
        async,
        (r) => r.facts(const EngineFacts(phase: StreamPhase.ended)),
      );
      expect(player.pictureThere.value, isTrue);
    });
  });

  test('a picture is taken back while its way loads again', () {
    run((async) {
      open(async, [way('a')]);
      report(async, (r) => r.pictured(true));
      report(async, (r) => r.pictured(false));
      expect(player.pictureThere.value, isFalse);
      report(async, (r) => r.pictured(true));
      expect(player.pictureThere.value, isTrue);
    });
  });

  test('a picture is of one way of one open alone', () {
    run((async) {
      open(async, [way('a'), way('b')]);
      final first = engine.reports!;
      report(async, (r) => r.pictured(true));
      report(async, (r) => r.failed(PlayerProblem.broken));
      expect(engine.opening, 'b');
      expect(player.pictureThere.value, isFalse);
      // The way that gave way has nothing more to say.
      first.pictured(true);
      expect(player.pictureThere.value, isFalse);
      shows(async);
      report(async, (r) => r.pictured(true));
      final second = engine.reports!;
      unawaited(player.open([way('c')]));
      expect(player.pictureThere.value, isFalse);
      async.flushMicrotasks();
      second.pictured(true);
      expect(player.pictureThere.value, isFalse);
      report(async, (r) => r.pictured(true));
      unawaited(player.close());
      expect(player.pictureThere.value, isFalse);
    });
  });

  test('a way opened without a picture has none', () {
    run((async) {
      open(async, [way('a')], hasPicture: false);
      report(async, (r) => r.pictured(true));
      shows(async);
      expect(player.pictureThere.value, isFalse);
    });
  });

  test('a way that fails before it showed gives its start to the next', () {
    run((async) {
      final a = way('a'), b = way('b');
      final done = open(async, [a, b], start: const Duration(seconds: 40));
      report(
        async,
        (r) => r.failed(PlayerProblem.refused, status: 503, detail: 'busy'),
      );
      expect(engine.opening, 'b');
      expect(engine.request.start, const Duration(seconds: 40));
      expect(engine.request.carried, isFalse);
      shows(async);
      expect(done, [b]);
      final failure = player.state.value.failures.single;
      expect(failure.way, a);
      expect(failure.next, b);
      expect(failure.status, 503);
      expect(failure.problem, PlayerProblem.refused);
    });
  });

  test('a way that fails later gives the place it had', () {
    run((async) {
      final a = way('a'), b = way('b');
      open(async, [a, b]);
      shows(async);
      report(async, (r) => r.position(const Duration(seconds: 93)));
      report(async, (r) => r.failed(PlayerProblem.stalled));
      expect(engine.opening, 'b');
      expect(engine.request.start, const Duration(seconds: 93));
      expect(engine.request.carried, isTrue);
      expect(player.state.value.phase, PlayerPhase.opening);
      expect(player.position.value, const Duration(seconds: 93));
      // It fails before showing: the third would still go on from there.
      report(async, (r) => r.failed(PlayerProblem.broken));
      expect(player.state.value.phase, PlayerPhase.failed);
      expect(player.state.value.failures.map((f) => f.problem), [
        PlayerProblem.stalled,
        PlayerProblem.broken,
      ]);
      expect(player.state.value.failures.last.next, isNull);
    });
  });

  test('a live item that fails later goes to the newest of the next way', () {
    run((async) {
      open(async, [way('a'), way('b')]);
      shows(async, const EngineFacts(phase: StreamPhase.playing, isLive: true));
      report(async, (r) => r.position(const Duration(seconds: 93)));
      report(async, (r) => r.failed(PlayerProblem.stalled));
      expect(engine.request.start, isNull);
      expect(engine.request.carried, isFalse);
      expect(player.position.value, Duration.zero);
    });
  });

  test('a later way opens paused when the person paused', () {
    run((async) {
      open(async, [way('a'), way('b')]);
      shows(async);
      player.pause();
      report(async, (r) => r.failed(PlayerProblem.stalled));
      expect(engine.request.paused, isTrue);
    });
  });

  test('a way that shows nothing for the patience is unreachable', () {
    run((async) {
      final done = open(async, [
        way('a'),
        way('b', patience: const Duration(seconds: 40)),
      ]);
      async.elapse(const Duration(seconds: 14));
      expect(engine.opened, hasLength(1));
      async.elapse(const Duration(seconds: 2));
      expect(engine.opening, 'b');
      expect(
        player.state.value.failures.single.problem,
        PlayerProblem.unreachable,
      );
      // The way's own patience, not the player's.
      async.elapse(const Duration(seconds: 38));
      expect(done, isEmpty);
      async.elapse(const Duration(seconds: 2));
      expect(done, [null]);
      expect(player.state.value.phase, PlayerPhase.failed);
    });
  });

  test('a way that holds its picture has its patience anew after that', () {
    run((async) {
      final done = open(async, [way('a'), way('b')]);
      async.elapse(const Duration(seconds: 14));
      report(async, (r) => r.holding(const Duration(seconds: 3)));
      expect(player.state.value.phase, PlayerPhase.opening);
      // The wait and then the patience: 18 s from here.
      async.elapse(const Duration(seconds: 17));
      expect(engine.opened, hasLength(1));
      expect(done, isEmpty);
      async.elapse(const Duration(seconds: 2));
      expect(engine.opening, 'b');
      expect(
        player.state.value.failures.single.problem,
        PlayerProblem.unreachable,
      );
    });
  });

  test('a way that showed is not held to the patience', () {
    run((async) {
      open(async, [way('a'), way('b')]);
      shows(async);
      async.elapse(const Duration(minutes: 2));
      expect(engine.opened, hasLength(1));
    });
  });

  test('a second open ends the first with null and ignores its reports', () {
    run((async) {
      final first = open(async, [way('a'), way('b')]);
      final old = engine.reports!;
      final second = open(async, [way('c')]);
      expect(first, [null]);
      expect(second, isEmpty);
      expect(engine.closed, 1);
      old.failed(PlayerProblem.broken);
      old.shown();
      async.flushMicrotasks();
      expect(engine.opening, 'c');
      expect(player.state.value.failures, isEmpty);
      expect(second, isEmpty);
      async.elapse(const Duration(seconds: 14));
      expect(engine.opened, hasLength(2));
    });
  });

  test('a close while opening ends it with null and lets the stream go', () {
    run((async) {
      final done = open(async, [way('a')]);
      player.close();
      async.flushMicrotasks();
      expect(done, [null]);
      expect(engine.closed, 1);
      expect(player.state.value.phase, PlayerPhase.idle);
      expect(player.state.value.way, isNull);
      async.elapse(const Duration(minutes: 1));
      expect(engine.opened, hasLength(1));
    });
  });

  test('a close while the platform is still asked opens nothing', () {
    run((async) {
      final done = <PlayerWay?>[];
      player.open([way('a')]).then(done.add);
      player.close();
      async.flushMicrotasks();
      expect(done, [null]);
      expect(engine.opened, isEmpty);
    });
  });

  test('a dispose while opening ends it, and twice does nothing', () {
    run((async) {
      final done = open(async, [way('a')]);
      player.dispose();
      player.dispose();
      async.flushMicrotasks();
      expect(done, [null]);
      expect(engine.disposed, isTrue);
      expect(() => player.open([way('b')]), throwsStateError);
      async.elapse(const Duration(minutes: 1));
    });
  });

  test('no way at all is a failure that completes with null', () {
    run((async) {
      final done = open(async, []);
      expect(done, [null]);
      expect(player.state.value.phase, PlayerPhase.failed);
    });
  });

  group('what is never asked for', () {
    void unsupported(FakeAsync async, PlayerWay bad) {
      final done = open(async, [bad, way('good')]);
      expect(engine.opened.map((r) => r.way.name), ['good']);
      expect(
        player.state.value.failures.single.problem,
        PlayerProblem.unsupported,
      );
      expect(player.state.value.failures.single.next?.name, 'good');
      shows(async);
      expect(done.single?.name, 'good');
    }

    test('codecs this device does not play', () {
      run((async) {
        engine.noCodecs.add('hevc');
        unsupported(async, way('a', codecs: 'hevc'));
      });
    });

    test('a packaging it does not read', () {
      run((async) {
        engine.cannot.add(Packaging.dash);
        unsupported(async, way('a', packaging: Packaging.dash));
      });
    });

    test('an address that is not http or https', () {
      run((async) {
        unsupported(async, way('a', address: 'file:///etc/passwd'));
      });
    });

    test('headers where they are not sent', () {
      run((async) {
        engine.reach = HeaderReach.never;
        unsupported(async, way('a', headers: {'Authorization': 'x'}));
      });
    });

    test('headers that would go wherever the way leads', () {
      run((async) {
        engine.reach = HeaderReach.everywhere;
        unsupported(async, way('a', headers: {'Authorization': 'x'}));
      });
    });

    test('unless the app says nothing leads elsewhere', () {
      run((async) {
        engine.reach = HeaderReach.everywhere;
        final done = open(async, [
          way('a', headers: {'Authorization': 'x'}, allAtOrigin: true),
        ]);
        shows(async);
        expect(done.single?.name, 'a');
      });
    });

    test('and a way with no codecs is tried', () {
      run((async) {
        engine.noCodecs.add('hevc');
        open(async, [way('a')]);
        expect(engine.opening, 'a');
      });
    });
  });

  test('a failure says nothing of the address or the headers', () {
    run((async) {
      open(async, [
        way(
          'a',
          address: 'https://media.example:8443/live/tickettick1/index.m3u8?key=hunter2secret',
          headers: {'Authorization': 'Bearer sekretsekret'},
        ),
      ]);
      report(
        async,
        (r) => r.failed(
          PlayerProblem.refused,
          detail:
              'GET https://media.example:8443/live/tickettick1/index.m3u8?key=hunter2secret 401 for /live/tickettick1/index.m3u8 '
              'with Bearer sekretsekret, then sekretsekret, host media.example, blob:http://media.example/1234',
        ),
      );
      final said = player.state.value.failures.single;
      for (final secret in [
        'tickettick1',
        'hunter2secret',
        'sekretsekret',
        'media.example',
        'index.m3u8',
      ]) {
        expect(said.detail, isNot(contains(secret)));
        expect(said.toString(), isNot(contains(secret)));
      }
      expect(said.detail, contains('401'));
    });
  });

  test('values do not give an address or a header away', () {
    final w = way(
      'a',
      address: 'https://media.example/x?key=hunter2',
      headers: {'Authorization': 'Bearer sekret'},
      subtitles: [
        SubtitleFile(
          address: Uri.parse('https://media.example/s.vtt?key=hunter2'),
          language: 'es',
        ),
      ],
    );
    for (final said in [w, w.subtitles.single]) {
      expect('$said', isNot(contains('hunter2')));
      expect('$said', isNot(contains('media.example')));
      expect('$said', isNot(contains('sekret')));
    }
    expect(
      w,
      way(
        'a',
        address: 'https://media.example/x?key=hunter2',
        headers: {'Authorization': 'Bearer sekret'},
        subtitles: w.subtitles,
      ),
    );
    expect(w, isNot(way('a', address: 'https://media.example/x?key=hunter3')));
  });

  group('live items and seeking', () {
    test('a live item has no length, and what is asked is held within', () {
      run((async) {
        open(async, [way('a')]);
        shows(
          async,
          const EngineFacts(
            phase: StreamPhase.playing,
            isLive: true,
            length: Duration(seconds: 30),
          ),
        );
        expect(player.state.value.isLive, isTrue);
        expect(player.state.value.length, isNull);
        player.seek(const Duration(seconds: 1));
        expect(engine.asked, isEmpty);
        report(
          async,
          (r) => r.seekable(
            const PlayerStretch(Duration(seconds: 10), Duration(seconds: 30)),
          ),
        );
        player.seek(const Duration(seconds: 1));
        player.seek(const Duration(seconds: 99));
        player.seek(const Duration(seconds: 20));
        expect(engine.asked, ['seek 10', 'seek 30', 'seek 20']);
      });
    });
  });

  group('the place asked for', () {
    const all = PlayerStretch(Duration.zero, Duration(seconds: 60));
    Duration s(int value) => Duration(seconds: value);

    test('is the position at once, until the engine says its own', () {
      run((async) {
        open(async, [way('a')]);
        shows(async);
        report(
          async,
          (r) => r
            ..seekable(all)
            ..position(s(5)),
        );
        final told = <Duration>[];
        player.position.addListener(() => told.add(player.position.value));
        player.seek(s(15));
        expect(player.position.value, s(15));
        expect(player.positionNow, s(15));
        // A second skip starts from the place just asked for.
        player.seek(player.position.value + s(10));
        expect(engine.asked, ['seek 15', 'seek 25']);
        player.seek(s(99));
        expect(player.position.value, s(60), reason: 'held within seekable');
        // What the engine came to, where it took it otherwise.
        report(async, (r) => r.position(s(24)));
        expect(player.position.value, s(24));
        expect(told, [s(15), s(25), s(60), s(24)]);
      });
    });

    test('is not put over what an engine says as it is asked', () {
      run((async) {
        open(async, [way('a')]);
        shows(async);
        report(async, (r) => r.seekable(all));
        engine.whileSeeking = () => engine.reports!.position(s(14));
        player.seek(s(15));
        expect(player.position.value, s(14));
      });
    });

    test('is where an opening way starts, and the one after it', () {
      run((async) {
        open(async, [way('a'), way('b')], start: s(3));
        report(async, (r) => r.seekable(all));
        player.seek(s(40));
        expect(player.position.value, s(40));
        report(async, (r) => r.failed(PlayerProblem.broken));
        expect(engine.request.start, s(40));
        expect(player.position.value, s(40));
      });
    });
  });

  group('while a way opens', () {
    const length = Duration(minutes: 90);
    const start = Duration(minutes: 12);

    test('the position is the start asked for, from the call on', () {
      run((async) {
        open(async, [way('a')], start: start);
        expect(player.state.value.phase, PlayerPhase.opening);
        expect(player.position.value, start);
        expect(player.positionNow, start);
      });
    });

    test('a second way of the item keeps the start and the length', () {
      run((async) {
        open(async, [way('a'), way('b'), way('c')], start: start);
        report(async, (r) => r.facts(const EngineFacts(length: length)));
        report(async, (r) => r.failed(PlayerProblem.broken));
        expect(engine.opening, 'b');
        expect(player.position.value, start);
        expect(player.state.value.length, length);
        // What the next way says of itself before it knows a length takes nothing away.
        report(async, (r) => r.facts(const EngineFacts()));
        expect(player.state.value.length, length);
        player.setVolume(0.5);
        expect(player.state.value.length, length);
      });
    });

    test('a way that played gives its place and length to the next', () {
      run((async) {
        open(async, [way('a'), way('b')]);
        shows(
          async,
          const EngineFacts(phase: StreamPhase.playing, length: length),
        );
        report(async, (r) => r.position(start));
        report(async, (r) => r.failed(PlayerProblem.stalled));
        expect(player.position.value, start);
        expect(player.state.value.length, length);
      });
    });

    test('nothing of another item or a live one is kept', () {
      run((async) {
        open(async, [way('a'), way('b')]);
        shows(
          async,
          const EngineFacts(phase: StreamPhase.playing, length: length),
        );
        open(async, [way('c'), way('d')]);
        expect(player.state.value.length, isNull);
        expect(player.position.value, Duration.zero);
        report(async, (r) => r.facts(const EngineFacts(length: length)));
        report(
          async,
          (r) => r.facts(const EngineFacts(isLive: true, length: length)),
        );
        report(async, (r) => r.failed(PlayerProblem.broken));
        expect(player.state.value.length, isNull);
      });
    });
  });

  group("the system's own full screen", () {
    test('is asked in the call itself, and stays from way to way', () {
      run((async) {
        open(async, [way('a'), way('b')]);
        shows(async);
        expect(player.pictureFullscreen.value, isNull);
        engine.pictureFullscreen.value = false;
        expect(player.pictureFullscreen.value, isFalse);
        player.requestPictureFullscreen(true);
        expect(engine.asked, ['fullscreen true']);
        engine.pictureFullscreen.value = true;
        report(async, (r) => r.failed(PlayerProblem.broken));
        open(async, [way('c'), way('d')]);
        expect(engine.asked, ['fullscreen true']);
        player.close();
        expect(engine.asked, ['fullscreen true', 'fullscreen false']);
      });
    });

    test('is left when no way is left, and at dispose', () {
      run((async) {
        open(async, [way('a')]);
        shows(async);
        engine.pictureFullscreen.value = true;
        report(async, (r) => r.failed(PlayerProblem.broken));
        expect(engine.asked, ['fullscreen false']);
        engine.asked.clear();
        open(async, []);
        expect(engine.asked, ['fullscreen false']);
        engine.asked.clear();
        player.dispose();
        expect(engine.asked, ['fullscreen false']);
      });
    });
  });

  group('a listener that opens or closes', () {
    /// Calls [act] the first time [of] tells what [when] wants.
    void once<T>(
      ValueListenable<T> of,
      bool Function(T) when,
      void Function() act,
    ) {
      var done = false;
      of.addListener(() {
        if (done || !when(of.value)) return;
        done = true;
        act();
      });
    }

    List<PlayerWay?> again(String name) {
      final done = <PlayerWay?>[];
      player.open([way(name)]).then(done.add);
      return done;
    }

    test('open at failed: the new open waits for its way', () {
      run((async) {
        late List<PlayerWay?> second;
        once(
          player.state,
          (s) => s.phase == PlayerPhase.failed,
          () => second = again('b'),
        );
        final first = open(async, [way('a')]);
        report(async, (r) => r.failed(PlayerProblem.broken));
        expect(first, [null]);
        expect(engine.opening, 'b');
        expect(second, isEmpty);
        shows(async);
        expect(second.single?.name, 'b');
      });
    });

    test('open at playing: the new open is not completed by the old way', () {
      run((async) {
        late List<PlayerWay?> second;
        once(
          player.state,
          (s) => s.phase == PlayerPhase.playing,
          () => second = again('b'),
        );
        final first = open(async, [way('a')]);
        shows(async);
        expect(first.single?.name, 'a');
        expect(engine.opening, 'b');
        expect(second, isEmpty);
      });
    });

    test('close at playing does no harm', () {
      run((async) {
        once(player.state, (s) => s.phase == PlayerPhase.playing, player.close);
        final first = open(async, [way('a')]);
        shows(async);
        expect(first.single?.name, 'a');
        expect(player.state.value.phase, PlayerPhase.idle);
      });
    });

    test('close at opening leaves the player idle', () {
      run((async) {
        once(player.state, (s) => s.phase == PlayerPhase.opening, player.close);
        final first = open(async, [way('a')]);
        expect(first, [null]);
        expect(player.state.value.phase, PlayerPhase.idle);
        expect(engine.opened, isEmpty);
      });
    });

    test('open in a listener of seekable as a way fails', () {
      run((async) {
        late List<PlayerWay?> second;
        open(async, [way('a'), way('b')]);
        shows(async);
        report(
          async,
          (r) => r.seekable(
            const PlayerStretch(Duration.zero, Duration(seconds: 9)),
          ),
        );
        once(player.seekable, (s) => s == null, () => second = again('c'));
        report(async, (r) => r.failed(PlayerProblem.stalled));
        expect(engine.opening, 'c');
        expect(player.state.value.phase, PlayerPhase.opening);
        expect(second, isEmpty);
      });
    });

    test('open in a listener of position during another open: the last one asked for has the player', () {
      run((async) {
        late List<PlayerWay?> third;
        open(async, [way('a')]);
        shows(async);
        report(async, (r) => r.position(const Duration(seconds: 5)));
        once(
          player.position,
          (p) => p == Duration.zero,
          () => third = again('c'),
        );
        final second = open(async, [way('b')]);
        expect(second, [null]);
        expect(third, isEmpty);
        expect(engine.opening, 'c');
        expect(player.state.value.way?.name, 'c');
      });
    });

    test('open in a listener of position during close', () {
      run((async) {
        late List<PlayerWay?> second;
        open(async, [way('a')]);
        shows(async);
        report(async, (r) => r.position(const Duration(seconds: 5)));
        once(
          player.position,
          (p) => p == Duration.zero,
          () => second = again('c'),
        );
        player.close();
        async.flushMicrotasks();
        expect(second, isEmpty);
        expect(engine.opening, 'c');
        expect(player.state.value.phase, PlayerPhase.opening);
      });
    });

    test('close while a file beside the item is being taken', () {
      run((async) {
        final file = SubtitleFile(
          address: Uri.parse('http://media.example/es.srt'),
          language: 'es',
        );
        open(async, [
          way('a', subtitles: [file]),
        ], subtitles: const TrackChoice.language('es'));
        engine.whileWithoutSubtitles = () =>
            engine.reports!.facts(const EngineFacts(phase: StreamPhase.paused));
        once(player.state, (s) => s.tracks.isNotEmpty, player.close);
        report(async, (r) => r.shown());
        expect(player.state.value.phase, PlayerPhase.idle);
        expect(engine.read, isEmpty);
      });
    });
  });

  test('every state of an open has the speed and volume that were set', () {
    run((async) {
      player.setSpeed(1.5);
      player.setVolume(0.25);
      final seen = <(double, double)>{};
      player.state.addListener(
        () => seen.add((player.state.value.speed, player.state.value.volume)),
      );
      open(async, [way('a')]);
      expect(seen, {(1.5, 0.25)});
      seen.clear();
      open(async, []);
      expect(seen, {(1.5, 0.25)});
    });
  });

  test('volume and speed set before a way begins keep what was told', () {
    run((async) {
      open(async, [way('a')]);
      report(
        async,
        (r) => r.facts(
          const EngineFacts(
            isLive: true,
            tracks: [
              PlayerTrack(id: 'a0', kind: TrackKind.sound, chosen: true),
            ],
            sizes: [PlayerSize(id: '0', height: 180)],
          ),
        ),
      );
      player.setVolume(0.25);
      player.setSpeed(1.5);
      final state = player.state.value;
      expect(state.phase, PlayerPhase.opening);
      expect((state.volume, state.speed), (0.25, 1.5));
      expect(state.isLive, isTrue);
      expect(state.tracks, hasLength(1));
      expect(state.sizes, hasLength(1));
    });
  });

  test('a way the engine throws for is broken, and the next is tried', () {
    run((async) {
      engine.throwing.add('a');
      final done = open(async, [way('a'), way('b')]);
      expect(engine.opening, 'b');
      expect(player.state.value.failures.single.problem, PlayerProblem.broken);
      shows(async);
      expect(done.single?.name, 'b');
    });
  });

  for (final (label, bad) in [
    ('non-UTF-8 path', way('a', address: 'http://media.example/caf%E9.m3u8')),
    (
      'non-UTF-8 query',
      way('a', address: 'http://media.example/a.m3u8?t=%E9abc'),
    ),
    (
      'stray percent in query',
      way('a', address: 'http://media.example/a.m3u8?t=100%'),
    ),
    (
      'truncated escape in path',
      way('a', address: 'http://media.example/a%2.m3u8'),
    ),
    (
      'non-UTF-8 subtitle address',
      way(
        'a',
        subtitles: [
          SubtitleFile(address: Uri.parse('http://media.example/caf%E9.srt')),
        ],
      ),
    ),
  ]) {
    test('a failing way with $label moves on to the next', () {
      run((async) {
        final done = open(async, [bad, way('b')]);
        report(async, (r) => r.failed(PlayerProblem.refused, status: 404));
        expect(engine.opening, 'b');
        shows(async);
        expect(done.single?.name, 'b');
      });
    });

    test('an unsupported way with $label completes open', () {
      run((async) {
        engine.cannot.add(Packaging.hls);
        final done = open(async, [bad]);
        expect(done, [null]);
        expect(player.state.value.phase, PlayerPhase.failed);
        expect(
          player.state.value.failures.single.problem,
          PlayerProblem.unsupported,
        );
      });
    });
  }

  test('an engine whose close throws when a way fails still tries the next and ends open', () {
    run((async) {
      engine.throwOnClose = true;
      final done = open(async, [way('a'), way('b')]);
      report(async, (r) => r.failed(PlayerProblem.broken));
      expect(engine.opening, 'b');
      engine.throwOnClose = false;
      shows(async);
      expect(done.single?.name, 'b');
    });
  });

  test(
    'an engine error without a description still lets the next way open',
    () {
      run((async) {
        final a = way('a'), b = way('b');
        engine.openError = _UnprintableError();
        final done = open(async, [a, b]);
        expect(engine.opening, 'b');
        shows(async);
        expect(done, [b]);
        expect(
          player.state.value.failures.single.problem,
          PlayerProblem.broken,
        );
      });
    },
  );

  test(
    'an address without a description is safe to report after patience expires',
    () {
      run((async) {
        final a = PlayerWay(
          name: 'a',
          address: _UninspectableAddress(),
          packaging: Packaging.hls,
        );
        final done = open(async, [a]);
        async.elapse(const Duration(seconds: 15));
        expect(done, [null]);
        expect(
          player.state.value.failures.single.problem,
          PlayerProblem.unreachable,
        );
        expect(player.state.value.failures.single.detail, isEmpty);
      });
    },
  );

  test('a refusal to disable engine subtitles leaves the way playing', () {
    run((async) {
      final a = way(
        'a',
        subtitles: [
          SubtitleFile(
            address: Uri.parse('http://media.example/es.srt'),
            language: 'es',
          ),
        ],
      );
      engine.whileWithoutSubtitles = () => throw StateError('cannot disable');
      final done = open(async, [
        a,
      ], subtitles: const TrackChoice.language('es'));
      shows(async);
      expect(done, [a]);
      expect(player.state.value.phase, PlayerPhase.playing);
      expect(player.state.value.failures, isEmpty);
    });
  });

  test('a malformed subtitle time leaves the way playing', () {
    run((async) {
      final file = SubtitleFile(
        address: Uri.parse('http://media.example/es.srt'),
        language: 'es',
      );
      final a = way('a', subtitles: [file]);
      engine.files[file.address.toString()] =
          '${'9' * 400}:00:00.000 --> 00:00:09.000\nHola\n';
      final done = open(async, [
        a,
      ], subtitles: const TrackChoice.language('es'));
      shows(async);
      expect(done, [a]);
      expect(player.state.value.phase, PlayerPhase.playing);
      expect(player.subtitles.value, isEmpty);
    });
  });

  test('an engine whose plays, use or headerReach throws still ends open', () {
    for (final setup in [
      (FakeEngine e) => e.throwOnPlays = true,
      (FakeEngine e) => e.throwOnUse = true,
      (FakeEngine e) => e.throwOnHeaderReach = true,
    ]) {
      run((async) {
        setup(engine);
        final done = open(async, [
          way('a', headers: {'Authorization': 'Bearer x'}),
        ]);
        expect(done, [null]);
        expect(player.state.value.phase, PlayerPhase.failed);
        expect(
          player.state.value.failures.single.problem,
          PlayerProblem.broken,
        );
      });
    }
  });

  test('a subtitle read that throws does not break playback and retries on re-choose', () {
    run((async) {
      final file = SubtitleFile(
        address: Uri.parse('http://media.example/es.srt'),
        language: 'es',
      );
      engine.throwOnReadText = true;
      open(async, [
        way('a', subtitles: [file]),
      ]);
      shows(async);
      player.choose(player.state.value.tracks.single);
      async.flushMicrotasks();
      expect(player.subtitles.value, isEmpty);
      engine.throwOnReadText = false;
      engine.files[file.address.toString()] =
          '00:00:00,000 --> 00:00:09,000\nHola\n';
      player.withoutSubtitles();
      player.choose(player.state.value.tracks.single);
      async.flushMicrotasks();
      expect(player.subtitles.value, ['Hola']);
    });
  });

  test('lines an engine gives before its way shows are kept till then', () {
    run((async) {
      open(async, [way('a')]);
      report(async, (r) => r.subtitles(['early']));
      expect(player.subtitles.value, isEmpty);
      shows(async);
      expect(player.subtitles.value, ['early']);
    });
  });

  test('what a way reports after another open is ignored', () {
    run((async) {
      open(async, [way('a')]);
      final old = engine.reports!;
      shows(async);
      open(async, [way('b')]);
      shows(async);
      old
        ..facts(const EngineFacts(phase: StreamPhase.waiting, isLive: true))
        ..position(const Duration(seconds: 77))
        ..buffered(const PlayerStretch(Duration.zero, Duration(seconds: 7)))
        ..seekable(const PlayerStretch(Duration.zero, Duration(seconds: 8)))
        ..subtitles(['old']);
      async.flushMicrotasks();
      expect(player.state.value.phase, PlayerPhase.playing);
      expect(player.state.value.isLive, isFalse);
      expect(player.position.value, Duration.zero);
      expect(player.buffered.value, isNull);
      expect(player.seekable.value, isNull);
      expect(player.subtitles.value, isEmpty);
    });
  });

  test(
    'a file of subtitles that comes after another open is not used for it',
    () {
      run((async) {
        SubtitleFile file(String name) => SubtitleFile(
          address: Uri.parse('http://media.example/$name.srt'),
          language: 'es',
        );
        String cue(String line) => '00:00:00,000 --> 00:00:09,000\n$line\n';
        final slow = engine.reading = Completer<String?>();
        engine.files['http://media.example/b.srt'] = cue('of b');
        open(async, [
          way('a', subtitles: [file('a')]),
        ], subtitles: const TrackChoice.language('es'));
        shows(async);
        open(async, [
          way('b', subtitles: [file('b')]),
        ], subtitles: const TrackChoice.language('es'));
        shows(async);
        expect(player.subtitles.value, ['of b']);
        slow.complete(cue('of a'));
        async.flushMicrotasks();
        report(async, (r) => r.position(const Duration(seconds: 1)));
        expect(player.subtitles.value, ['of b']);
      });
    },
  );

  test('a file of subtitles that did not come is asked for again when chosen again', () {
    run((async) {
      final file = SubtitleFile(
        address: Uri.parse('http://media.example/es.srt'),
        language: 'es',
      );
      open(async, [
        way('a', subtitles: [file]),
      ]);
      shows(async);
      player.choose(player.state.value.tracks.single);
      async.flushMicrotasks();
      expect(engine.read, hasLength(1));
      engine.files[file.address.toString()] =
          '00:00:00,000 --> 00:00:09,000\nHola\n';
      player.withoutSubtitles();
      player.choose(player.state.value.tracks.single);
      async.flushMicrotasks();
      expect(engine.read, hasLength(2));
      expect(player.subtitles.value, ['Hola']);
    });
  });

  group('standing still', () {
    test('counts what had begun and is not paused', () {
      run((async) {
        open(async, [way('a')]);
        async.elapse(const Duration(seconds: 3));
        expect(player.stoodStill.value, Duration.zero);
        shows(async);
        for (var i = 1; i <= 8; i++) {
          async.elapse(const Duration(milliseconds: 250));
          report(async, (r) => r.position(Duration(milliseconds: 250 * i)));
        }
        expect(player.stoodStill.value, Duration.zero);
        report(
          async,
          (r) => r.facts(const EngineFacts(phase: StreamPhase.waiting)),
        );
        async.elapse(const Duration(seconds: 3));
        expect(player.stoodStill.value, const Duration(seconds: 3));
        expect(player.state.value.phase, PlayerPhase.waiting);
        report(async, (r) => r.position(const Duration(seconds: 5)));
        expect(player.stoodStill.value, Duration.zero);
        report(
          async,
          (r) => r.facts(const EngineFacts(phase: StreamPhase.paused)),
        );
        async.elapse(const Duration(seconds: 30));
        expect(player.stoodStill.value, Duration.zero);
        report(async, (r) => r.facts(_playing));
        async.elapse(const Duration(seconds: 1));
        expect(player.stoodStill.value, const Duration(seconds: 1));
        // The player changes no way because of it.
        async.elapse(const Duration(minutes: 5));
        expect(engine.opened, hasLength(1));
      });
    });

    /// A way that showed and has stood for three seconds.
    void stood(FakeAsync async) {
      open(async, [way('a')]);
      shows(async);
      report(
        async,
        (r) => r.seekable(
          const PlayerStretch(Duration.zero, Duration(seconds: 60)),
        ),
      );
      async.elapse(const Duration(seconds: 3));
      expect(player.stoodStill.value, const Duration(seconds: 3));
    }

    /// The engine's place moves a second every quarter second, with [blank] as given.
    void jumps(FakeAsync async, {required bool blank, int from = 0}) {
      for (var i = from + 1; i <= from + 8; i++) {
        async.elapse(const Duration(milliseconds: 250));
        report(async, (r) => r.position(Duration(seconds: i), blank: blank));
      }
    }

    test('counts a place that moves with nothing to show there', () {
      run((async) {
        open(async, [way('a')]);
        shows(async);
        jumps(async, blank: true);
        expect(player.position.value, const Duration(seconds: 8));
        expect(player.stoodStill.value, const Duration(seconds: 2));
        // There again where it jumped to: it stands until it moves from there.
        report(async, (r) => r.position(const Duration(seconds: 8)));
        async.elapse(const Duration(milliseconds: 250));
        expect(player.stoodStill.value, const Duration(milliseconds: 2250));
        report(async, (r) => r.position(const Duration(seconds: 9)));
        expect(player.stoodStill.value, Duration.zero);
      });
    });

    test('a seek asked for counts from the seek, pause and end not at all', () {
      run((async) {
        stood(async);
        player.seek(const Duration(seconds: 9));
        report(
          async,
          (r) => r.position(const Duration(seconds: 9), blank: true),
        );
        expect(player.stoodStill.value, Duration.zero);
        async.elapse(const Duration(seconds: 1));
        expect(player.stoodStill.value, const Duration(seconds: 1));
        for (final phase in [StreamPhase.paused, StreamPhase.ended]) {
          report(async, (r) => r.facts(EngineFacts(phase: phase)));
          jumps(async, blank: true, from: 9);
          expect(player.stoodStill.value, Duration.zero);
        }
      });
    });

    test('sound alone counts by its place alone', () {
      run((async) {
        open(async, [way('a')], hasPicture: false);
        shows(async);
        jumps(async, blank: true);
        expect(player.stoodStill.value, Duration.zero);
      });
    });

    test('pause ends it at once, and it does not come back before the engine says paused', () {
      run((async) {
        stood(async);
        player.pause();
        expect(player.stoodStill.value, Duration.zero);
        final seen = <Duration>[];
        player.stoodStill.addListener(() => seen.add(player.stoodStill.value));
        async.elapse(const Duration(milliseconds: 250));
        expect(seen, isEmpty);
      });
    });

    test('play and seek count it anew', () {
      run((async) {
        stood(async);
        player.play();
        async.elapse(const Duration(milliseconds: 250));
        expect(player.stoodStill.value, Duration.zero);
        async.elapse(const Duration(seconds: 3));
        player.seek(const Duration(seconds: 9));
        expect(player.stoodStill.value, Duration.zero);
        async.elapse(const Duration(milliseconds: 250));
        expect(player.stoodStill.value, Duration.zero);
      });
    });

    test('timers held back while it plays on do not report standing', () {
      run((async) {
        open(async, [way('a')]);
        final seen = <Duration>[];
        player.stoodStill.addListener(() => seen.add(player.stoodStill.value));
        final start = async.elapsed;
        shows(async);
        // The engine's own look runs a little after the player's in each round.
        async.elapse(const Duration(milliseconds: 100));
        final ticker = Timer.periodic(
          const Duration(milliseconds: 250),
          (_) => engine.reports!.position(async.elapsed - start),
        );
        async.elapse(const Duration(seconds: 2));
        expect(seen, isEmpty);
        async.elapseBlocking(const Duration(minutes: 1));
        async.elapse(const Duration(seconds: 1));
        expect(seen, isEmpty);
        async.elapseBlocking(const Duration(seconds: 1));
        async.elapse(const Duration(seconds: 1));
        expect(seen, isEmpty);
        ticker.cancel();
      });
    });

    test('standing is counted where timers come once a second', () {
      run((async) {
        stood(async);
        for (var i = 0; i < 5; i++) {
          async.elapseBlocking(const Duration(seconds: 1));
          async.elapse(Duration.zero);
        }
        expect(player.stoodStill.value, const Duration(seconds: 8));
      });
    });

    test('a gap while standing starts counting anew', () {
      run((async) {
        stood(async);
        final seen = <Duration>[];
        player.stoodStill.addListener(() => seen.add(player.stoodStill.value));
        async.elapseBlocking(const Duration(minutes: 1));
        async.elapse(const Duration(milliseconds: 250));
        expect(seen, [Duration.zero]);
        expect(player.stoodStill.value, Duration.zero);
        async.elapse(const Duration(seconds: 1));
        expect(player.stoodStill.value, const Duration(seconds: 1));
      });
    });
  });

  group('a server whose list in parts stood', () {
    /// The way [name] at [address], opened and shown; says whether it was to begin in whole pieces.
    bool begins(FakeAsync async, String name, {String? address}) {
      open(async, [way(name, address: address)]);
      shows(async);
      return engine.request.wholePieces;
    }

    void stands(FakeAsync async) => report(async, (r) => r.tookWholePieces());

    test('has its next way begin in whole pieces', () {
      run((async) {
        expect(begins(async, 'a'), isFalse);
        stands(async);
        expect(begins(async, 'b'), isTrue);
        expect(begins(async, 'c'), isTrue);
      });
    });

    test('has the next way tried in the same open begin so', () {
      run((async) {
        open(async, [way('a'), way('b')]);
        shows(async);
        stands(async);
        report(async, (r) => r.failed(PlayerProblem.stalled));
        expect(engine.opening, 'b');
        expect(engine.request.wholePieces, isTrue);
      });
    });

    test('is known by the origin of the address the app gave, alone', () {
      run((async) {
        begins(async, 'a', address: 'https://media.example/a.m3u8');
        stands(async);
        for (final (address, whole) in [
          ('https://Media.example:443/other/b.m3u8?x=1', true),
          ('https://other.example/a.m3u8', false),
          ('https://media.example:8443/a.m3u8', false),
          ('http://media.example/a.m3u8', false),
        ]) {
          expect(begins(async, 'b', address: address), whole, reason: address);
        }
      });
    });

    test('is known to that player alone', () {
      run((async) {
        begins(async, 'a');
        stands(async);
        final other = FakeEngine();
        final second = EnginePlayer(other);
        unawaited(second.open([way('b')]));
        async.flushMicrotasks();
        expect(other.request.wholePieces, isFalse);
        expect(begins(async, 'c'), isTrue);
        unawaited(second.dispose());
      });
    });

    test('is forgotten ten minutes after it last stood', () {
      run((async) {
        begins(async, 'a');
        stands(async);
        async.elapse(const Duration(minutes: 9, seconds: 59));
        expect(begins(async, 'b'), isTrue);
        async.elapse(const Duration(seconds: 1));
        expect(begins(async, 'c'), isFalse);
      });
    });

    test('begins its time anew each time a way stands', () {
      run((async) {
        begins(async, 'a');
        stands(async);
        async.elapse(const Duration(minutes: 8));
        stands(async);
        async.elapse(const Duration(minutes: 8));
        expect(begins(async, 'b'), isTrue);
        async.elapse(const Duration(minutes: 2));
        expect(begins(async, 'c'), isFalse);
      });
    });

    test('is not learnt from a way that is gone', () {
      run((async) {
        begins(async, 'a');
        final gone = engine.reports!;
        unawaited(player.close());
        async.flushMicrotasks();
        gone.tookWholePieces();
        expect(begins(async, 'b'), isFalse);
      });
    });
  });

  group('tracks', () {
    const english = PlayerTrack(
      id: 's0',
      kind: TrackKind.subtitles,
      place: 0,
      language: 'en',
      chosen: true,
    );
    const spanishSound = PlayerTrack(
      id: 'a1',
      kind: TrackKind.sound,
      place: 1,
      language: 'es-MX',
    );

    test('a choice by place or language fits', () {
      expect(const TrackChoice.at(1).fits(place: 1), isTrue);
      expect(
        const TrackChoice.at(1).fits(place: null, language: 'es'),
        isFalse,
      );
      expect(const TrackChoice.language('es').fits(language: 'es-MX'), isTrue);
      expect(const TrackChoice.language('ES').fits(language: 'es'), isTrue);
      expect(const TrackChoice.language('es').fits(language: 'est'), isFalse);
      expect(const TrackChoice.language('es-MX').fits(language: 'es'), isFalse);
      expect(const TrackChoice.language('es').fits(), isFalse);
    });

    test('a choice made in open holds for every way tried', () {
      run((async) {
        open(
          async,
          [way('a'), way('b')],
          sound: const TrackChoice.language('es'),
          subtitles: const TrackChoice.at(0),
        );
        report(async, (r) => r.failed(PlayerProblem.broken));
        expect(engine.request.sound, const TrackChoice.language('es'));
        expect(engine.request.subtitles, const TrackChoice.at(0));
      });
    });

    test('a track chosen later goes to the next way by its place', () {
      run((async) {
        open(async, [way('a'), way('b')]);
        shows(async);
        player.choose(spanishSound);
        expect(engine.asked, ['choose a1']);
        report(async, (r) => r.failed(PlayerProblem.stalled));
        expect(engine.request.sound, const TrackChoice.at(1));
      });
    });

    test('lines of the engine are given, and none after withoutSubtitles', () {
      run((async) {
        open(async, [way('a')], subtitles: const TrackChoice.at(0));
        shows(
          async,
          const EngineFacts(phase: StreamPhase.playing, tracks: [english]),
        );
        report(async, (r) => r.subtitles(['hello', 'there']));
        expect(player.subtitles.value, ['hello', 'there']);
        report(async, (r) => r.subtitles([]));
        expect(player.subtitles.value, isEmpty);
        player.withoutSubtitles();
        expect(engine.asked, ['withoutSubtitles']);
      });
    });

    final spanishFile = SubtitleFile(
      address: Uri.parse('http://media.example/es.srt'),
      language: 'es',
      title: 'Español',
    );
    final elsewhereFile = SubtitleFile(
      address: Uri.parse('http://other.example/fr.vtt'),
      language: 'fr',
    );
    const srt =
        '1\r\n00:00:01,000 --> 00:00:02,500\r\n<i>Hola</i>\r\n{\\an8}mundo\r\n\r\n2\r\n00:00:04,000 --> 00:00:05,000\r\nAdiós\r\n';

    test('a file beside the item is taken by its language and follows the position', () {
      run((async) {
        engine.files[spanishFile.address.toString()] = srt;
        final a = way(
          'a',
          headers: {'Authorization': 'Bearer t'},
          subtitles: [spanishFile, elsewhereFile],
        );
        open(async, [a], subtitles: const TrackChoice.language('es'));
        shows(
          async,
          const EngineFacts(phase: StreamPhase.playing, tracks: [english]),
        );
        expect(engine.asked, ['withoutSubtitles']);
        final tracks = player.state.value.tracks;
        expect(tracks.map((t) => (t.id, t.place, t.chosen)), [
          ('s0', 0, false),
          ('file:0', null, true),
          ('file:1', null, false),
        ]);
        report(async, (r) => r.position(const Duration(milliseconds: 1500)));
        expect(player.subtitles.value, ['Hola', 'mundo']);
        // The engine's own lines do not show over a file's.
        report(async, (r) => r.subtitles(['other']));
        expect(player.subtitles.value, ['Hola', 'mundo']);
        report(async, (r) => r.position(const Duration(seconds: 3)));
        expect(player.subtitles.value, isEmpty);
        report(async, (r) => r.position(const Duration(seconds: 4)));
        expect(player.subtitles.value, ['Adiós']);
        expect(engine.read.single.$2, {'Authorization': 'Bearer t'});
      });
    });

    test(
      'a file elsewhere is asked for without the headers, allAtOrigin or not',
      () {
        run((async) {
          open(async, [
            way(
              'a',
              headers: {'Authorization': 'Bearer t'},
              allAtOrigin: true,
              subtitles: [elsewhereFile],
            ),
          ], subtitles: const TrackChoice.language('fr'));
          shows(async);
          expect(engine.read.single.$1, elsewhereFile.address);
          expect(engine.read.single.$2, isEmpty);
        });
      },
    );

    test('another port or scheme of the way\'s host is elsewhere, its default port is not', () {
      run((async) {
        SubtitleFile at(String address) =>
            SubtitleFile(address: Uri.parse(address));
        open(async, [
          way(
            'a',
            headers: {'Authorization': 'Bearer t'},
            subtitles: [
              at('http://media.example:8080/a.vtt'),
              at('https://media.example/b.vtt'),
              at('http://MEDIA.example:80/c.vtt'),
            ],
          ),
        ]);
        shows(async);
        player.state.value.tracks.toList().forEach(player.choose);
        async.flushMicrotasks();
        expect(engine.read.map((read) => read.$2.isEmpty), [true, true, false]);
      });
    });

    test('a track inside the item comes before a file in its language', () {
      run((async) {
        open(async, [
          way('a', subtitles: [spanishFile]),
        ], subtitles: const TrackChoice.language('en'));
        shows(
          async,
          const EngineFacts(phase: StreamPhase.playing, tracks: [english]),
        );
        expect(engine.read, isEmpty);
        expect(player.state.value.tracks.first.chosen, isTrue);
      });
    });

    test('no choice takes no file, and a file chosen later is read once', () {
      run((async) {
        engine.files[spanishFile.address.toString()] = srt;
        open(async, [
          way('a', subtitles: [spanishFile]),
          way('b', subtitles: [spanishFile]),
        ]);
        shows(async);
        expect(engine.read, isEmpty);
        player.choose(player.state.value.tracks.single);
        async.flushMicrotasks();
        report(async, (r) => r.position(const Duration(seconds: 2)));
        expect(player.subtitles.value, ['Hola', 'mundo']);
        player.withoutSubtitles();
        expect(player.subtitles.value, isEmpty);
        player.choose(player.state.value.tracks.single);
        async.flushMicrotasks();
        expect(engine.read, hasLength(1));
        // The next way takes it again, by its language.
        report(async, (r) => r.failed(PlayerProblem.stalled));
        expect(engine.request.subtitles, const TrackChoice.language('es'));
        expect(player.subtitles.value, isEmpty);
      });
    });
  });

  group('what is passed on', () {
    test('speed, volume and the link go to each way', () {
      run((async) {
        player.setSpeed(1.5);
        player.setVolume(3);
        final done = <PlayerWay?>[];
        player
            .open([way('a'), way('b')], linkBitsPerSecond: 4000000)
            .then(done.add);
        async.flushMicrotasks();
        expect(engine.request.speed, 1.5);
        expect(engine.request.volume, 1);
        expect(engine.request.linkBitsPerSecond, 4000000);
        shows(
          async,
          const EngineFacts(phase: StreamPhase.playing, bitsPerSecond: 9000000),
        );
        expect(player.state.value.speed, 1.5);
        report(async, (r) => r.failed(PlayerProblem.stalled));
        // The link that was measured, not the one said at first.
        expect(engine.request.linkBitsPerSecond, 9000000);
      });
    });

    test('a size to begin with goes to each way while nothing is measured', () {
      run((async) {
        player.open([way('a'), way('b')], beginAtBitsPerSecond: 3000000);
        async.flushMicrotasks();
        expect(engine.request.beginAtBitsPerSecond, 3000000);
        expect(engine.request.linkBitsPerSecond, isNull);
        report(async, (r) => r.failed(PlayerProblem.broken));
        expect(engine.opening, 'b');
        expect(engine.request.beginAtBitsPerSecond, 3000000);
      });
    });

    test('what is known of the link wins over the size to begin with', () {
      run((async) {
        DateTime at(int ms) =>
            DateTime.fromMillisecondsSinceEpoch(ms, isUtc: true);
        void opens(String name, {int? link}) {
          player.open(
            [way(name)],
            linkBitsPerSecond: link,
            beginAtBitsPerSecond: 3000000,
          );
          async.flushMicrotasks();
        }

        void asked(int? link, int? beginAt) => expect(
          (
            engine.request.linkBitsPerSecond,
            engine.request.beginAtBitsPerSecond,
          ),
          (link, beginAt),
        );

        opens('a', link: 4000000);
        asked(4000000, null);
        opens('a');
        asked(null, 3000000);
        shows(async);
        report(
          async,
          (r) => r.piece(
            from: Uri.parse('http://media.example/s0.ts'),
            asked: at(900),
            firstByte: at(1000),
            lastByte: at(2000),
            bytes: 1000000,
          ),
        );
        // Measured by this player: the next way of that server begins by it.
        opens('b');
        asked(8000000, null);
        opens('c', link: 4000000);
        asked(4000000, null);
        player.open([
          way('d', address: 'http://other.example/d.m3u8'),
        ], beginAtBitsPerSecond: 3000000);
        async.flushMicrotasks();
        asked(null, 3000000);
      });
    });

    test('a size to begin with is above zero', () {
      run((async) {
        expect(
          () => player.open([way('a')], beginAtBitsPerSecond: 0),
          throwsArgumentError,
        );
        expect(engine.opened, isEmpty);
      });
    });

    test('hear reaches the engine in the call itself, and hold by id', () {
      run((async) {
        open(async, [way('a')]);
        shows(async);
        player.hear();
        expect(engine.asked, ['hear']);
        player.hold(const PlayerSize(id: '2'));
        player.hold(null);
        expect(engine.asked, ['hear', 'hold 2', 'hold null']);
      });
    });

    test("the picture's own size is told when it alone changes", () {
      run((async) {
        open(async, [way('a'), way('b')]);
        shows(async);
        expect(player.state.value.pictureSize, isNull);
        final told = <Size?>[];
        player.state.addListener(
          () => told.add(player.state.value.pictureSize),
        );
        const small = EngineFacts(
          phase: StreamPhase.playing,
          pictureSize: Size(640, 360),
        );
        report(async, (r) => r.facts(small));
        report(async, (r) => r.facts(small));
        report(
          async,
          (r) => r.facts(
            const EngineFacts(
              phase: StreamPhase.playing,
              pictureSize: Size(1280, 720),
            ),
          ),
        );
        expect(told, const [Size(640, 360), Size(1280, 720)]);
        report(async, (r) => r.failed(PlayerProblem.broken));
        expect(player.state.value.pictureSize, isNull);
      });
    });

    test('state is told only when something happens', () {
      run((async) {
        open(async, [way('a')]);
        shows(async);
        var told = 0;
        player.state.addListener(() => told++);
        report(async, (r) => r.facts(_playing));
        report(async, (r) => r.position(const Duration(seconds: 1)));
        async.elapse(const Duration(seconds: 3));
        expect(told, 0);
      });
    });
  });

  test('a platform with no engine says unsupported for every way', () async {
    final player = EnginePlayer(platformEngine(aheadToRise: Duration.zero));
    addTearDown(player.dispose);
    final ways = [
      for (final packaging in Packaging.values)
        way(packaging.name, packaging: packaging),
    ];
    expect(await player.open(ways), isNull);
    expect(player.state.value.phase, PlayerPhase.failed);
    expect(
      player.state.value.failures.map((failure) => failure.problem),
      List.filled(Packaging.values.length, PlayerProblem.unsupported),
    );
    expect(player.linkTo(ways.first.address), isNull);
    expect(await platformPlays(Packaging.file, null), Plays.unknown);
  });

  group('linkTo', () {
    DateTime at(int ms) => DateTime.fromMillisecondsSinceEpoch(ms, isUtc: true);

    test('measures per origin across ways and lives on after close', () {
      run((async) {
        final media = Uri.parse('http://media.example/a.m3u8');
        expect(player.linkTo(media), isNull);
        expect(player.linkTo(Uri.parse('file:///film.mp4')), isNull);

        open(async, [way('a', address: '$media')]);
        shows(async);
        // Overlapping picture and sound from media.example: 600,000 bytes over [1000, 2000] = 4.8 Mbps, lag 110 ms.
        report(
          async,
          (r) => r
            ..piece(
              from: Uri.parse('http://media.example/v0.ts'),
              asked: at(900),
              firstByte: at(1000),
              lastByte: at(2000),
              bytes: 500000,
            )
            ..piece(
              from: Uri.parse('http://media.example/a0.ts'),
              asked: at(880),
              firstByte: at(1000),
              lastByte: at(1500),
              bytes: 100000,
            ),
        );

        final first = player.linkTo(Uri.parse('http://MEDIA.example:80/other'));
        expect(first, isNotNull);
        expect(first!.bitsPerSecond, closeTo(4.8e6, 1e-3));
        expect(first.lag, const Duration(milliseconds: 110));
        expect(first.measured, at(2000));
        expect(player.linkTo(Uri.parse('http://other.example/x')), isNull);

        // Lives on after close.
        player.close();
        async.flushMicrotasks();
        expect(player.linkTo(media), equals(first));

        // Accumulates across a later open on the same origin.
        open(async, [way('b', address: 'http://media.example/b.m3u8')]);
        shows(async);
        report(
          async,
          (r) => r.piece(
            from: Uri.parse('http://media.example/v1.ts'),
            asked: at(3000),
            firstByte: at(3050),
            lastByte: at(4050),
            bytes: 400000,
          ),
        );
        final second = player.linkTo(media)!;
        // Total 1,000,000 bytes over 2.0 s -> 4.0 Mbps; waits [50, 100, 120] -> median 100 ms.
        expect(second.bitsPerSecond, closeTo(4.0e6, 1e-3));
        expect(second.lag, const Duration(milliseconds: 100));
        expect(second.measured, at(4050));
      });
    });

    test('records by the origin the piece actually came from', () {
      run((async) {
        final listOrigin = Uri.parse('http://list.example/master.m3u8');
        final cdnOrigin = Uri.parse('http://cdn.example/seg0.ts');
        open(async, [way('a', address: '$listOrigin')]);
        shows(async);
        report(
          async,
          (r) => r.piece(
            from: cdnOrigin,
            asked: at(0),
            firstByte: at(80),
            lastByte: at(580),
            bytes: 250000,
          ),
        );
        expect(player.linkTo(listOrigin), isNull);
        final link = player.linkTo(Uri.parse('http://cdn.example/another'))!;
        expect(link.bitsPerSecond, closeTo(4.0e6, 1e-3));
        expect(link.lag, const Duration(milliseconds: 80));
      });
    });

    test('ignores pieces reported after close or replacement and honours serverWaited', () {
      run((async) {
        final origin = Uri.parse('http://media.example/a.m3u8');
        open(async, [way('a', address: '$origin')]);
        final stale = engine.reports!;
        player.close();
        async.flushMicrotasks();
        stale.piece(
          from: Uri.parse('http://media.example/s0.ts'),
          asked: at(0),
          firstByte: at(50),
          lastByte: at(550),
          bytes: 250000,
        );
        expect(player.linkTo(origin), isNull);

        open(async, [way('a', address: '$origin')]);
        shows(async);
        report(
          async,
          (r) => r.piece(
            from: Uri.parse('http://media.example/s1.ts'),
            asked: at(1000),
            firstByte: at(2500),
            lastByte: at(3000),
            bytes: 250000,
            serverWaited: true,
          ),
        );
        final measured = player.linkTo(origin)!;
        expect(measured.lag, isNull);
        expect(measured.bitsPerSecond, closeTo(4.0e6, 1e-3));
      });
    });
  });
  test('controls keep mute through ways and seek to the live end', () {
    run((async) {
      final PlayerControls controls = player;
      const kept = {PlayerAction.speed, PlayerAction.volume, PlayerAction.mute};
      expect(controls.state.value.can, kept);
      controls.setVolume(0.4);
      controls.setMuted(true);
      expect(controls.state.value.can, kept);
      open(async, [way('first'), way('second')]);
      expect(
        controls.state.value.can,
        containsAll([...kept, PlayerAction.play, PlayerAction.pause]),
      );
      expect(engine.request.muted, isTrue);
      expect(engine.request.volume, 0.4);
      engine.reports!.facts(const EngineFacts(isLive: true));
      expect(controls.state.value.can, isNot(contains(PlayerAction.toNewest)));
      engine.reports!.seekable(
        const PlayerStretch(Duration(seconds: 4), Duration(seconds: 12)),
      );
      expect(
        controls.state.value.can,
        containsAll([PlayerAction.seek, PlayerAction.toNewest]),
      );
      controls.toNewest();
      expect(engine.asked.last, 'seek 12');
      engine.reports!.failed(PlayerProblem.broken);
      async.flushMicrotasks();
      expect(engine.request.muted, isTrue);
      expect(controls.state.value.muted, isTrue);
      expect(controls.state.value.silenced, isFalse);
      player.close();
      expect(controls.state.value.muted, isTrue);
      expect(controls.state.value.can, kept);
      controls.setMuted(false);
      expect(controls.state.value.volume, 0.4);
      expect(controls.state.value.muted, isFalse);
    });
  });
}
