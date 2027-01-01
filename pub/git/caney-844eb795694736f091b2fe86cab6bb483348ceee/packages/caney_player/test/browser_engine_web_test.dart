// The browser's engine against real media:
//   dart tool/browser_tests.dart -- flutter test --platform chrome test/browser_engine_web_test.dart
@TestOn('browser')
library;

import 'dart:async';
import 'dart:convert';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';
import 'dart:ui' show Size;

import 'package:caney/playback.dart';
import 'package:caney_player/caney_player.dart';
import 'package:caney_player/src/browser/engine_web.dart';
import 'package:caney_player/src/browser/hls_source.dart';
import 'package:caney_player/src/browser/platform_web.dart';
import 'package:caney_player/src/browser/scripts.dart';
import 'package:caney_player/src/engine.dart';
import 'package:caney_player/src/player.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:web/web.dart' as web;

const media = String.fromEnvironment('CANEY_PLAYER_MEDIA');
const elsewhere = String.fromEnvironment('CANEY_PLAYER_ELSEWHERE');
const nobody = String.fromEnvironment('CANEY_PLAYER_NOBODY');

PlayerWay way(
  String path, {
  Packaging packaging = Packaging.hls,
  String base = media,
  Map<String, String> headers = const {},
  bool allAtOrigin = false,
  List<SubtitleFile> subtitles = const [],
  Duration? patience,
  String? name,
  LiveEdge? liveEdge,
}) => PlayerWay(
  name: name ?? path,
  address: Uri.parse('$base$path'),
  packaging: packaging,
  headers: headers,
  allAtOrigin: allAtOrigin,
  subtitles: subtitles,
  patience: patience,
  liveEdge: liveEdge,
);

final film = way('/film.mp4', packaging: Packaging.file);
final list = way('/hls/master.m3u8');
final manifest = way('/dash/manifest.mpd', packaging: Packaging.dash);

Future<void> until(
  bool Function() done, {
  Duration within = const Duration(seconds: 20),
  Object? what,
}) async {
  final end = DateTime.now().add(within);
  while (!done()) {
    if (DateTime.now().isAfter(end)) {
      // A function is asked when the time is up.
      final said = what is String Function() ? what() : what;
      fail('still not after $within: ${said ?? ''}');
    }
    await Future<void>.delayed(const Duration(milliseconds: 100));
  }
}

/// The frames the element presents in [span].
Future<int> frames(
  web.HTMLVideoElement video, [
  Duration span = const Duration(seconds: 2),
]) async {
  var count = 0;
  var counting = true;
  late final JSFunction each;
  void ask() =>
      (video as JSObject).callMethod('requestVideoFrameCallback'.toJS, each);
  each = ((JSNumber _, JSObject _) {
    if (!counting) return;
    count++;
    ask();
  }).toJS;
  ask();
  await Future<void>.delayed(span);
  counting = false;
  return count;
}

/// The loudest sample heard from the element, 0 where there is silence. An element can be tapped once only.
final _analysers = Expando<web.AnalyserNode>();
web.AudioContext? _audio;

Future<double> loudness(web.HTMLVideoElement video) async {
  final context = _audio ??= web.AudioContext();
  await context.resume().toDart.timeout(const Duration(seconds: 3));
  final analyser = _analysers[video] ??= () {
    final node = context.createAnalyser();
    context.createMediaElementSource(video).connect(node);
    node.connect(context.destination);
    return node;
  }();
  var loudest = 0.0;
  final samples = Float32List(analyser.fftSize);
  final held = samples.toJS;
  for (var i = 0; i < 20; i++) {
    await Future<void>.delayed(const Duration(milliseconds: 50));
    analyser.getFloatTimeDomainData(held);
    for (final sample in held.toDart) {
      if (sample.abs() > loudest) loudest = sample.abs();
    }
  }
  return loudest;
}

Future<List<Map<String, Object?>>> requests() async {
  final response = await web.window.fetch('$media/log?clear'.toJS).toDart;
  final text = (await response.text().toDart).toDart;
  return (jsonDecode(text) as List).cast<Map<String, Object?>>();
}

/// What an engine reports, kept: for what a test asks of the engine alone.
class Reported implements EngineReports {
  final positions = <Duration>[];
  EngineFacts? last;
  bool isShown = false;
  String? failure;

  @override
  void shown() => isShown = true;
  @override
  void failed(PlayerProblem problem, {int? status, String detail = ''}) =>
      failure ??= '${problem.name} $status $detail';
  @override
  void facts(EngineFacts facts) => last = facts;
  @override
  void pictured(bool there) {}
  @override
  void holding(Duration atMost) {}
  @override
  void tookWholePieces() {}
  @override
  void position(Duration position, {bool blank = false}) =>
      positions.add(position);
  @override
  void buffered(PlayerStretch? stretch) {}
  PlayerStretch? reach;
  @override
  void seekable(PlayerStretch? stretch) => reach = stretch;
  @override
  void subtitles(List<String> lines) {}
  @override
  void piece({
    required Uri from,
    required DateTime asked,
    required DateTime firstByte,
    required DateTime lastByte,
    required int bytes,
    bool serverWaited = false,
  }) {}
}

Future<void> pass(int milliseconds) =>
    Future<void>.delayed(Duration(milliseconds: milliseconds));

/// Until the returned function is called, a media source of this page says it is open [late] after it is.
void Function() sourceOpensLate(Duration late) {
  JSObject prototype(String name) =>
      (globalContext[name]! as JSObject)['prototype']! as JSObject;
  final source = prototype('MediaSource');
  final add = prototype('EventTarget')['addEventListener']! as JSFunction;
  source['addEventListener'] =
      ((JSObject self, JSString type, JSFunction heard, [JSAny? options]) {
        final listener = type.toDart != 'sourceopen'
            ? heard
            : ((web.Event event) {
                Timer(late, () => heard.callAsFunction(self, event));
              }).toJS;
        add.callAsFunction(self, type, listener, options);
      }).toJSCaptureThis;
  return () => source.delete('addEventListener'.toJS);
}

const long = Timeout(Duration(minutes: 2));

final class _Unheard implements EngineReports {
  @override
  dynamic noSuchMethod(Invocation invocation) => null;
}

void main() {
  const skip = media == ''
      ? 'NO MEDIA SERVER: run by dart tool/browser_tests.dart -- flutter test ... (it needs ffmpeg)'
      : null;

  late BrowserEngine engine;
  late EnginePlayer player;

  setUp(() {
    // Flutter's test server gives no assets: the server of the media gives the same files.
    engine = BrowserEngine(
      scriptAddress: (script) =>
          '$media/${script.asset.substring('packages/caney_player/'.length)}',
    );
    player = EnginePlayer(engine, patience: const Duration(seconds: 15));
  });
  tearDown(() async => player.dispose());

  web.HTMLVideoElement video() => engine.video;

  String failures() => '${player.state.value.failures}';

  Future<void> opens(
    PlayerWay way, {
    TrackChoice? sound,
    TrackChoice? subtitles,
    Duration? start,
    bool paused = false,
  }) async {
    final played = await player.open(
      [way],
      sound: sound,
      subtitles: subtitles,
      start: start,
      paused: paused,
    );
    expect(played, way, reason: failures());
  }

  test('what this browser says it plays', () async {
    // Under flutter test the platform's player is not made: StandInPlayer stands for it.
    expect(AppPlayer.new, throwsStateError);
    expect(
      browserPlays(Packaging.file, 'video/mp4; codecs="avc1.42c01e,mp4a.40.2"'),
      Plays.yes,
    );
    expect(
      browserPlays(Packaging.hls, 'video/mp4; codecs="avc1.42c01e,mp4a.40.2"'),
      Plays.yes,
    );
    expect(
      browserPlays(Packaging.dash, 'video/mp4; codecs="nonsense.1"'),
      Plays.no,
    );
    expect(browserPlays(Packaging.file, 'video/x-nothing'), Plays.no);
    expect(browserPlays(Packaging.hls, null), Plays.unknown);
    expect(platformUse(Packaging.hls).movesBetweenSizes, isTrue);
    expect(platformUse(Packaging.file).movesBetweenSizes, isFalse);
  });

  test('a page load full of questions of what plays makes one element', () {
    final page = web.document as JSObject;
    final real = page['createElement']! as JSFunction;
    var made = 0;
    page['createElement'] = ((JSString name) {
      made++;
      return real.callAsFunction(page, name);
    }).toJS;
    addTearDown(() => page.delete('createElement'.toJS));
    for (var i = 0; i < 150; i++) {
      browserPlays(Packaging.file, 'video/mp4; codecs="avc1.42c01e"');
    }
    expect(made, lessThanOrEqualTo(1));
  });

  test("the element shows no cast button of the browser's own", () {
    final engine = BrowserEngine();
    addTearDown(engine.dispose);
    expect(engine.video.hasAttribute('disableremoteplayback'), isTrue);
  });

  test("the state says the picture's own size", () async {
    await opens(film);
    await until(() => player.state.value.pictureSize != null);
    expect(player.state.value.pictureSize, const Size(640, 360));
    await player.close();
    expect(player.state.value.pictureSize, isNull);
  }, skip: skip);

  test('a file moves, seeks and says its length', () async {
    await opens(film);
    expect(player.state.value.phase, PlayerPhase.playing);
    expect(player.state.value.silenced, isFalse);
    expect(player.state.value.length!.inSeconds, 12);
    expect(player.state.value.isLive, isFalse);
    await until(() => player.position.value > const Duration(seconds: 1));
    expect(await frames(video()), greaterThan(20));
    expect(player.seekable.value!.to.inSeconds, 12);
    expect(
      player.positionNow.inMicroseconds,
      closeTo(video().currentTime * 1e6, 50000),
    );
    await player.seek(const Duration(seconds: 8));
    await until(() => player.position.value >= const Duration(seconds: 8));
    await player.pause();
    await until(() => player.state.value.phase == PlayerPhase.paused);
    final details = await player.details();
    expect(details[PlayerDetail.pictureSize], '640x360');
    expect(details[PlayerDetail.engine], 'element');
  }, skip: skip);

  test('a file opened paused stands where it was asked', () async {
    await opens(film, start: const Duration(seconds: 5), paused: true);
    expect(player.state.value.phase, PlayerPhase.paused);
    expect(player.position.value.inSeconds, 5);
    await Future<void>.delayed(const Duration(seconds: 1));
    expect(player.position.value.inSeconds, 5);
    expect(player.stoodStill.value, Duration.zero);
  }, skip: skip);

  for (final source in [film, list, manifest]) {
    for (final paused in [false, true]) {
      for (final start in [null, const Duration(seconds: 2)]) {
        test(
          'opening seek ${source.packaging.name}, paused=$paused, start=$start',
          () async {
            const target = Duration(seconds: 9);
            Future<void>? move;
            PlayerPhase? when;
            void seekWhenPossible() {
              if (move != null || player.seekable.value == null) return;
              when = player.state.value.phase;
              move = player.seek(target);
            }

            player.seekable.addListener(seekWhenPossible);
            addTearDown(() => player.seekable.removeListener(seekWhenPossible));
            await opens(source, start: start, paused: paused);
            expect(when, PlayerPhase.opening);
            await move;
            expect(player.position.value.inMilliseconds, closeTo(9000, 450));
            expect(video().paused, paused);
          },
          skip: skip,
        );
      }
    }
  }

  // Places an element cannot be held at. A way that can play still shows, near the place asked.
  for (final paused in [false, true]) {
    for (final bySeek in [true, false]) {
      final how = 'paused=$paused, ${bySeek ? 'by seek' : 'by start'}';
      for (final (name, source, asked, least, most) in [
        (
          'in a gap of a list',
          way('/gapped/list.m3u8'),
          const Duration(milliseconds: 8200),
          7.9,
          10.6,
        ),
        (
          'in a gap of a manifest',
          way('/hole/dash/manifest.mpd', packaging: Packaging.dash),
          const Duration(milliseconds: 8200),
          7.9,
          10.6,
        ),
        (
          'in two missing pieces of a list',
          way('/gapped/two.m3u8'),
          const Duration(milliseconds: 4200),
          3.9,
          8.6,
        ),
        (
          'in two missing pieces of a manifest',
          way('/holes/dash/manifest.mpd', packaging: Packaging.dash),
          const Duration(milliseconds: 4200),
          3.9,
          8.6,
        ),
        (
          'in the last half second of a list',
          list,
          const Duration(milliseconds: 11800),
          11.0,
          12.2,
        ),
        (
          'in the last half second of a manifest',
          manifest,
          const Duration(milliseconds: 11800),
          11.0,
          12.2,
        ),
        ('at the end of a list', list, const Duration(seconds: 12), 11.0, 12.2),
        (
          'at the end of a manifest',
          manifest,
          const Duration(seconds: 12),
          11.0,
          12.2,
        ),
      ]) {
        test('a place $name shows, $how', () async {
          Future<void>? move;
          PlayerPhase? when;
          // The browser's events call this outside the test's zone, where nothing can be expected.
          void ask() {
            if (move != null || player.seekable.value == null) return;
            when = player.state.value.phase;
            move = player.seek(asked);
          }

          if (bySeek) {
            player.seekable.addListener(ask);
            addTearDown(() => player.seekable.removeListener(ask));
          }
          await opens(source, start: bySeek ? null : asked, paused: paused);
          final at = player.position.value.inMilliseconds / 1000;
          await move;
          expect(when, bySeek ? PlayerPhase.opening : null);
          expect(at, inInclusiveRange(least, most));
          expect(player.state.value.failures, isEmpty);
          if (paused) expect(video().paused, isTrue);
        }, skip: skip);
      }

      for (final live in [
        way('/late/live/list.m3u8'),
        way('/dlive/live.mpd', packaging: Packaging.dash),
      ]) {
        test(
          'a place a live ${live.packaging.name} no longer keeps shows, $how',
          () async {
            // Each list begins when first asked for, and drops its oldest piece every two seconds.
            await web.window.fetch('$media/live/reset'.toJS).toDart;
            const gone = Duration(seconds: 1);
            final said = Reported();
            engine.open(
              EngineRequest(
                way: live,
                start: bySeek ? null : gone,
                paused: paused,
              ),
              said,
            );
            if (bySeek) engine.seek(gone);
            final end = DateTime.now().add(const Duration(seconds: 15));
            while (!said.isShown &&
                said.failure == null &&
                DateTime.now().isBefore(end)) {
              await pass(100);
            }
            final v = video();
            expect(
              said.isShown,
              isTrue,
              reason:
                  '${said.failure}; at ${v.currentTime}, ready ${v.readyState}, '
                  'seeking ${v.seeking}, paused ${v.paused}, ${said.reach}',
            );
            expect(said.failure, isNull);
            // Where it was asked, while the server still gives that piece, and else no further than the oldest it keeps.
            final from = said.reach!.from.inMilliseconds / 1000;
            expect(video().currentTime, inInclusiveRange(0, from + 3));
            if (paused) expect(video().paused, isTrue);
          },
          skip: skip,
          timeout: long,
        );
      }
    }
  }

  test(
    'a list with its sound apart plays, sounds, and lists sizes and tracks',
    () async {
      await opens(list);
      expect(player.state.value.length!.inSeconds, closeTo(12, 1));
      expect(await frames(video()), greaterThan(20), reason: failures());
      expect(player.state.value.sizes.map((s) => s.height), [180, 360]);
      expect(player.state.value.size, isNotNull);
      final sound = player.state.value.tracks
          .where((t) => t.kind == TrackKind.sound)
          .toList();
      expect(sound.map((t) => (t.place, t.language, t.chosen)), [
        (0, 'en', true),
        (1, 'es', false),
      ]);
      // None asked for: the list's own default is not taken.
      final text = player.state.value.tracks.where(
        (t) => t.kind == TrackKind.subtitles,
      );
      expect(text.map((t) => t.chosen), [false, false]);
      expect(player.subtitles.value, isEmpty);
      expect(await loudness(video()), greaterThan(0.05));
      await until(() => player.state.value.bitsPerSecond != null);
      final details = await player.details();
      expect(details[PlayerDetail.engine], startsWith('hls.js 1.7.5'));
    },
    skip: skip,
  );

  test(
    'it begins with the Spanish sound and subtitles, as plain text',
    () async {
      await opens(
        list,
        sound: const TrackChoice.language('es'),
        subtitles: const TrackChoice.language('es'),
      );
      final chosen = player.state.value.tracks.where((t) => t.chosen).toList();
      expect(
        chosen.map((t) => (t.kind, t.language)),
        unorderedEquals([(TrackKind.sound, 'es'), (TrackKind.subtitles, 'es')]),
      );
      await until(() => player.subtitles.value.isNotEmpty, what: 'lines');
      expect(player.subtitles.value, ['Hola mundo']);
      final tracks = video().textTracks;
      for (var i = 0; i < tracks.length; i++) {
        expect(tracks[i].mode, isNot('showing'));
      }
      await player.withoutSubtitles();
      await until(() => player.subtitles.value.isEmpty);
      await player.choose(
        player.state.value.tracks.firstWhere(
          (t) => t.kind == TrackKind.subtitles && t.language == 'en',
        ),
      );
      await until(
        () => player.subtitles.value.contains('Hello world'),
        what: 'English lines',
      );
    },
    skip: skip,
  );

  test('a size is held, and given back', () async {
    await opens(list);
    await player.hold(player.state.value.sizes.last);
    expect(player.state.value.held, isTrue);
    await until(
      () =>
          player.state.value.size?.height == 360 && video().videoHeight == 360,
      what: '360',
    );
    await player.hold(player.state.value.sizes.first);
    await until(
      () =>
          player.state.value.size?.height == 180 && video().videoHeight == 180,
      what: '180',
    );
    await player.hold(null);
    expect(player.state.value.held, isFalse);
  }, skip: skip);

  test(
    'a live list has no length, goes on, and keeps some of itself',
    () async {
      await web.window.fetch('$media/live/reset'.toJS).toDart;
      await opens(way('/live/list.m3u8'));
      expect(player.state.value.isLive, isTrue);
      expect(player.state.value.length, isNull);
      final first = player.position.value;
      await until(
        () => player.position.value > first + const Duration(seconds: 3),
      );
      expect(await frames(video()), greaterThan(20));
      final kept = player.seekable.value!;
      expect(kept.to - kept.from, greaterThan(const Duration(seconds: 3)));
      await Future<void>.delayed(const Duration(seconds: 4));
      expect(player.seekable.value!.to, greaterThan(kept.to));
      expect(player.state.value.failures, isEmpty);
    },
    skip: skip,
  );

  test('a manifest plays, sounds, and lists sizes, tracks and lines', () async {
    await opens(manifest, subtitles: const TrackChoice.language('es'));
    expect(await frames(video()), greaterThan(20), reason: failures());
    expect(player.state.value.length!.inSeconds, closeTo(12, 1));
    expect(player.state.value.sizes.map((s) => s.height), [180, 360]);
    final sound = player.state.value.tracks.where(
      (t) => t.kind == TrackKind.sound,
    );
    expect(sound.map((t) => t.language), ['en', 'es']);
    await until(() => player.subtitles.value.isNotEmpty, what: 'lines');
    expect(player.subtitles.value, ['Hola mundo']);
    expect(await loudness(video()), greaterThan(0.05));
    await player.hold(player.state.value.sizes.last);
    await until(() => video().videoHeight == 360, what: '360');
    expect(
      (await player.details())[PlayerDetail.engine],
      startsWith('dash.js 5.3.0'),
    );
  }, skip: skip);

  test('TTML beside a manifest gives its words, a line for each', () async {
    await opens(manifest, subtitles: const TrackChoice.language('en'));
    await until(
      () => player.subtitles.value.isNotEmpty,
      what: () => 'lines: ${player.state.value.tracks}',
    );
    expect(player.subtitles.value, ['Hello wide', 'world']);
    // One track's lines at a time, whichever dash.js had before.
    for (final (language, lines) in [
      ('es', ['Hola mundo']),
      ('en', ['Hello wide', 'world']),
    ]) {
      final track = player.state.value.tracks.firstWhere(
        (t) => t.kind == TrackKind.subtitles && t.language == language,
      );
      await player.choose(track);
      await until(
        () => listEquals(player.subtitles.value, lines),
        what: () => '$language: ${player.subtitles.value}',
      );
      await Future<void>.delayed(const Duration(seconds: 1));
      expect(player.subtitles.value, lines);
    }
    await player.withoutSubtitles();
    await until(
      () => player.subtitles.value.isEmpty,
      what: () => 'without: ${player.subtitles.value}',
    );
  }, skip: skip);

  test(
    'one after another in the same element: nothing of the one before stays',
    () async {
      await opens(list, subtitles: const TrackChoice.language('es'));
      await until(() => player.subtitles.value.isNotEmpty);
      await opens(manifest);
      await Future<void>.delayed(const Duration(seconds: 1));
      expect(player.subtitles.value, isEmpty);
      await opens(film);
      expect(player.subtitles.value, isEmpty);
      expect(
        await frames(video(), const Duration(seconds: 1)),
        greaterThan(10),
      );
      await opens(list);
      expect(player.subtitles.value, isEmpty);
      await player.close();
      expect(video().getAttribute('src'), isNull);
      expect(player.state.value.phase, PlayerPhase.idle);
    },
    skip: skip,
  );

  test('a file of subtitles beside an item', () async {
    final beside = way(
      '/film.mp4',
      packaging: Packaging.file,
      subtitles: [
        SubtitleFile(address: Uri.parse('$media/beside.srt'), language: 'es'),
      ],
    );
    await opens(beside, subtitles: const TrackChoice.language('es'));
    await until(() => player.subtitles.value.isNotEmpty);
    expect(player.subtitles.value, ['Al lado']);
  }, skip: skip);

  test(
    'a list loaded again keeps the sound and the size that were chosen',
    () async {
      await opens(list);
      final spanish = player.state.value.tracks.firstWhere(
        (t) => t.kind == TrackKind.sound && t.language == 'es',
      );
      await player.choose(spanish);
      await player.hold(player.state.value.sizes.first);
      await until(() => video().videoHeight == 180, what: '180');
      await engine.resume!(
        const PictureRestart(at: Duration(seconds: 6), playing: true),
      );
      await until(
        () => player.position.value > const Duration(seconds: 7),
        what: 'on from 6',
      );
      final sound = player.state.value.tracks.where(
        (t) => t.kind == TrackKind.sound && t.chosen,
      );
      expect(sound.map((t) => t.language), ['es']);
      expect(player.state.value.held, isTrue);
      expect(video().videoHeight, 180);
    },
    skip: skip,
  );

  test('an element that loads again goes on at its place', () async {
    for (final each in [film, list]) {
      await opens(each);
      await engine.resume!(
        const PictureRestart(at: Duration(seconds: 6), playing: true),
      );
      if (each.packaging == Packaging.file) {
        // The browser loads the source again by itself; the engine only places it.
        video()
          ..load()
          ..currentTime = 6;
        unawaited(video().play().toDart);
      }
      await until(
        () =>
            player.position.value >
            const Duration(seconds: 6, milliseconds: 500),
        what: each.name,
      );
      expect(player.position.value, lessThan(const Duration(seconds: 11)));
    }
  }, skip: skip);

  test('where the browser gives no sound without a press it plays without, and hear gives it back', () async {
    // The browser's own refusal, whatever its settings here: sound is refused until the element is muted.
    final element = video();
    final prototype =
        (globalContext['HTMLMediaElement'] as JSObject)['prototype']
            as JSObject;
    final real = prototype['play'] as JSFunction;
    final promise = globalContext['Promise'] as JSObject;
    (element as JSObject)['play'] = (() {
      if (element.muted) return real.callAsFunction(element) as JSPromise;
      return promise.callMethod<JSPromise>(
        'reject'.toJS,
        web.DOMException('refused', 'NotAllowedError'),
      );
    }).toJS;
    await opens(list);
    expect(player.state.value.silenced, isTrue);
    expect(element.muted, isTrue);
    await until(() => player.position.value > const Duration(seconds: 1));
    (element as JSObject).delete('play'.toJS);
    await player.hear();
    expect(player.state.value.silenced, isFalse);
    expect(element.muted, isFalse);
    expect(await loudness(element), greaterThan(0.05));
  }, skip: skip);

  // Needs no media: the element is told before anything of the way has come.
  test('the element has the mute the person chose, and hear keeps it', () {
    final request = EngineRequest(
      way: PlayerWay(
        name: 'nothing',
        address: Uri.parse('http://127.0.0.1:9/film.mp4'),
        packaging: Packaging.file,
      ),
      start: null,
      muted: true,
    );
    for (var way = 0; way < 2; way++) {
      engine.open(request, _Unheard());
      expect(video().muted, isTrue);
      engine.hear();
      expect(video().muted, isTrue);
      engine.setMuted(false);
      expect(video().muted, isFalse);
      engine.setMuted(true);
      expect(video().muted, isTrue);
      engine.close();
    }
  });

  PlayerWay beside(String path, {Packaging packaging = Packaging.file}) => way(
    path,
    packaging: packaging,
    subtitles: [
      SubtitleFile(address: Uri.parse('$media/beside.srt'), language: 'es'),
    ],
  );

  test('a file after a manifest has its own subtitles, and none of the manifest\'s', () async {
    await opens(manifest, subtitles: const TrackChoice.language('es'));
    await until(() => player.subtitles.value.isNotEmpty);
    await opens(
      beside('/film.mp4'),
      subtitles: const TrackChoice.language('es'),
    );
    await until(
      () => player.subtitles.value.isNotEmpty,
      what: () => '${player.state.value.tracks}',
    );
    expect(player.subtitles.value, ['Al lado']);
    expect(player.state.value.tracks.map((t) => (t.id, t.chosen)), [
      ('file:0', true),
    ]);
  }, skip: skip);

  test(
    'a file of subtitles that is not there does not end a manifest',
    () async {
      await requests();
      await opens(
        way('/dash/text-gone.mpd', packaging: Packaging.dash),
        subtitles: const TrackChoice.language('es'),
      );
      await until(
        () =>
            player.position.value > const Duration(seconds: 6) ||
            player.state.value.phase == PlayerPhase.failed,
      );
      expect(player.state.value.failures, isEmpty);
      expect(player.state.value.phase, PlayerPhase.playing);
      expect(
        (await requests()).map((r) => r['path']),
        contains('/dash/gone.vtt'),
      );
    },
    skip: skip,
    timeout: long,
  );

  test(
    'a live item goes to its newest, not to a place carried from elsewhere',
    () async {
      for (final (live, carried, newest) in [
        (
          way('/live/list.m3u8'),
          const Duration(seconds: 1),
          const Duration(seconds: 4),
        ),
        (
          way('/dlive/live.mpd', packaging: Packaging.dash),
          const Duration(seconds: 12),
          const Duration(seconds: 18),
        ),
      ]) {
        await web.window.fetch('$media/live/reset'.toJS).toDart;
        final said = Reported();
        engine.open(
          EngineRequest(way: live, start: carried, carried: true),
          said,
        );
        await until(
          () => said.isShown || said.failure != null,
          what: live.name,
        );
        await pass(1000);
        expect(said.failure, isNull, reason: live.name);
        expect(said.last!.isLive, isTrue, reason: live.name);
        expect(said.positions.last, greaterThan(newest), reason: live.name);
        engine.close();
      }
    },
    skip: skip,
    timeout: long,
  );

  test(
    'a live manifest has no length, goes on, and keeps some of itself',
    () async {
      await web.window.fetch('$media/live/reset'.toJS).toDart;
      await opens(way('/dlive/live.mpd', packaging: Packaging.dash));
      expect(player.state.value.isLive, isTrue);
      expect(player.state.value.length, isNull);
      final first = player.position.value;
      await until(
        () => player.position.value > first + const Duration(seconds: 3),
      );
      final kept = player.seekable.value!;
      expect(kept.to - kept.from, greaterThan(const Duration(seconds: 3)));
      expect(player.state.value.failures, isEmpty);
    },
    skip: skip,
    timeout: long,
  );

  test(
    'a picture that runs out while the sound goes on is waited for',
    () async {
      final library = await loadScript(
        PlayerScript.dash,
        address: engine.scriptAddress,
      );
      final real = library['MediaPlayer'] as JSFunction;
      addTearDown(() => library['MediaPlayer'] = real);
      final delays = <num>[];
      final wrapped = (() {
        final factory = real.callAsFunction() as JSObject;
        final create = factory['create'] as JSFunction;
        factory['create'] = (() {
          final made = create.callAsFunction(factory) as JSObject;
          final update = made['updateSettings'] as JSFunction;
          made['updateSettings'] = ((JSObject settings) {
            final streaming = settings['streaming'] as JSObject?;
            final delay = streaming?['delay'] as JSObject?;
            if (delay != null) {
              delays.add((delay['liveDelay'] as JSNumber).toDartDouble);
            }
            update.callAsFunction(made, settings);
          }).toJS;
          return made;
        }).toJS;
        return factory;
      }).toJS;
      wrapped['events'] = real['events'];
      library['MediaPlayer'] = wrapped;
      var waitings = 0;
      video().addEventListener('waiting', ((web.Event _) => waitings++).toJS);

      await web.window.fetch('$media/live/reset'.toJS).toDart;
      await opens(
        way(
          '/nopicture/dlive/live.mpd',
          packaging: Packaging.dash,
          liveEdge: const LiveEdge(behind: Duration(seconds: 6)),
        ),
      );
      final start = player.position.value;
      await until(
        () => player.position.value > start + const Duration(seconds: 2),
      );
      expect(player.stoodStill.value, Duration.zero);
      final before = (delays.toList(), waitings);
      await web.window.fetch('$media/nopicture/hold'.toJS).toDart;
      await until(
        () => player.stoodStill.value > Duration.zero,
        what: () => '${player.state.value.phase} at ${video().currentTime}',
      );
      // The element says nothing of it itself, and goes on.
      expect(waitings, before.$2);
      expect(video().paused, isFalse);
      expect(player.state.value.phase, PlayerPhase.waiting);
      final at = video().currentTime;
      expect(await loudness(video()), greaterThan(0.05));
      expect(video().currentTime, greaterThan(at));

      await web.window.fetch('$media/nopicture/go'.toJS).toDart;
      await until(
        () =>
            player.state.value.phase == PlayerPhase.playing &&
            player.stoodStill.value == Duration.zero,
      );
      await pass(1000);
      expect(delays.skip(before.$1.length), [7]);
      expect(player.state.value.failures, isEmpty);
    },
    skip: skip,
    timeout: long,
  );

  test('an address from inside a manifest leaves no ticket in a failure', () async {
    // What the scripts print themselves; the browser's own lines of a failed request are not a page's to take.
    final console = globalContext['console'] as JSObject;
    final printed = <String>[];
    for (final name in const ['log', 'info', 'warn', 'error', 'debug']) {
      final real = console[name];
      addTearDown(() => console[name] = real);
      console[name] = ((JSAny? a, JSAny? b, JSAny? c) {
        printed.add('$name: ${a.dartify()} ${b.dartify()} ${c.dartify()}');
      }).toJS;
    }
    // What the engine itself says, which the player takes the addresses out of.
    final said = Reported();
    engine.open(
      EngineRequest(
        way: way('/dash/ticket.mpd', packaging: Packaging.dash),
        start: null,
      ),
      said,
    );
    await until(() => said.failure != null);
    expect(said.failure, contains('TICKETabc'));
    engine.close();
    final played = await player.open([
      way('/dash/ticket.mpd', packaging: Packaging.dash),
    ]);
    expect(played, isNull);
    final failure = player.state.value.failures.single;
    expect(failure.detail, contains('dash.js'));
    expect('$failure ${player.state.value}', isNot(contains('TICKET')));
    expect('$failure ${player.state.value}', isNot(contains('127.0.0.1')));
    expect(printed.join('\n'), isNot(contains('TICKET')));
  }, skip: skip);

  test('loaded again, the position stays until the element is there', () async {
    await opens(way('/lag/list.m3u8'), start: const Duration(seconds: 5));
    await until(() => player.position.value > const Duration(seconds: 6));
    final at = player.position.value;
    final seen = <Duration>[];
    void note() => seen.add(player.position.value);
    player.position.addListener(note);
    await engine.resume!(PictureRestart(at: at, playing: true));
    await until(() => player.position.value > at + const Duration(seconds: 1));
    player.position.removeListener(note);
    expect(seen, everyElement(greaterThan(at - const Duration(seconds: 2))));
    expect(player.state.value.length, isNotNull);
  }, skip: skip);

  test(
    'loaded again before anything showed, it keeps the start that was asked',
    () async {
      final said = Reported();
      engine.open(
        EngineRequest(
          way: way('/lag/list.m3u8'),
          start: const Duration(seconds: 8),
          paused: true,
        ),
        said,
      );
      await pass(300);
      expect(said.isShown, isFalse);
      await engine.resume!(
        const PictureRestart(at: Duration.zero, playing: false),
      );
      await until(() => said.isShown || said.failure != null);
      expect(said.failure, isNull);
      expect(said.positions.first.inMilliseconds, closeTo(8000, 1500));
      engine.close();
    },
    skip: skip,
  );

  test(
    'a list opened past its end stands at its end, playing or paused',
    () async {
      for (final paused in [false, true]) {
        await opens(list, start: const Duration(seconds: 99), paused: paused);
        expect(
          player.position.value,
          greaterThan(const Duration(seconds: 10)),
          reason: 'paused: $paused',
        );
        await player.close();
      }
    },
    skip: skip,
    timeout: long,
  );

  test(
    'a live item goes to its newest where the media source opens late',
    () async {
      addTearDown(sourceOpensLate(const Duration(milliseconds: 500)));
      await web.window.fetch('$media/live/reset'.toJS).toDart;
      final said = Reported();
      engine.open(
        EngineRequest(
          way: way('/live/list.m3u8'),
          start: const Duration(seconds: 1),
          carried: true,
        ),
        said,
      );
      await until(() => said.isShown || said.failure != null);
      await pass(1000);
      expect(said.failure, isNull);
      expect(said.positions.last, greaterThan(const Duration(seconds: 4)));
    },
    skip: skip,
    timeout: long,
  );

  test(
    'a list opened past its end stands at its end where the media source opens late',
    () async {
      addTearDown(sourceOpensLate(const Duration(milliseconds: 500)));
      await opens(list, start: const Duration(seconds: 99));
      expect(player.position.value, greaterThan(const Duration(seconds: 10)));
    },
    skip: skip,
    timeout: long,
  );

  test('a speed the browser does not take is held to what it takes', () async {
    await player.setSpeed(20);
    await opens(film);
    expect(video().playbackRate, 16);
    await player.setSpeed(0.001);
    expect(video().playbackRate, 0.0625);
  }, skip: skip);

  test(
    'a status is of the request that failed, not of an earlier one',
    () async {
      final library = await loadScript(
        PlayerScript.dash,
        address: engine.scriptAddress,
      );
      final real = library['MediaPlayer'] as JSFunction;
      addTearDown(() => library['MediaPlayer'] = real);
      final heard = <String, JSFunction>{};
      final wrapped = (() {
        final factory = real.callAsFunction() as JSObject;
        final create = factory['create'] as JSFunction;
        factory['create'] = (() {
          final made = create.callAsFunction(factory) as JSObject;
          final on = made['on'] as JSFunction;
          made['on'] = ((JSString name, JSFunction listener) {
            heard[name.toDart] = listener;
            on.callAsFunction(made, name, listener);
          }).toJS;
          return made;
        }).toJS;
        return factory;
      }).toJS;
      wrapped['events'] = real['events'];
      library['MediaPlayer'] = wrapped;

      await requests();
      await opens(way('/hole/dash/manifest.mpd', packaging: Packaging.dash));
      // The missing piece has been answered, and is passed over.
      await pass(3000);
      expect(
        (await requests()).map((r) => '${r['path']}'),
        contains(endsWith('-00005.m4s')),
      );
      expect(player.state.value.failures, isEmpty);
      // What dash.js says of a piece that does not decode: no request failed.
      heard['error']!.callAsFunction(
        null,
        {
          'error': {'code': 31, 'message': 'does not decode'},
        }.jsify(),
      );
      final failure = player.state.value.failures.single;
      expect((failure.problem, failure.status), (PlayerProblem.broken, null));
    },
    skip: skip,
  );

  test('an origin is the browser\'s, however its host is written', () async {
    bool at(String ours, String address) => HlsSource(
      BrowserSession(
        engine,
        EngineRequest(
          way: PlayerWay(
            name: 'x',
            address: Uri.parse(ours),
            packaging: Packaging.hls,
          ),
          start: null,
        ),
        Reported(),
      ),
    ).atOrigin(address);
    expect(
      at('https://m\u00fc.example/a', 'https://m\u00fc.example/x'),
      isTrue,
    );
    expect(at('http://[FD00::0:1]/a', 'http://[fd00::1]/x'), isTrue);
    expect(at('https://m.example/a', 'https://M.example:443/x'), isTrue);
    expect(at('https://m.example/a', 'https://m.example:444/x'), isFalse);
    expect(at('https://m.example/a', 'http://m.example/x'), isFalse);
    expect(
      at('https://m.example/a', 'https://m.example@evil.example/x'),
      isFalse,
    );
  }, skip: skip);

  test(
    'headers go to the way\'s origin though the way writes it another way',
    () async {
      const bearer = {'Authorization': 'Bearer test-ticket'};
      final short = media.replaceFirst('127.0.0.1', '127.1');
      for (final (path, packaging) in [
        ('/hls/master.m3u8', Packaging.hls),
        ('/dash/manifest.mpd', Packaging.dash),
      ]) {
        await requests();
        await opens(
          way(
            path,
            base: short,
            packaging: packaging,
            headers: bearer,
            subtitles: [
              SubtitleFile(
                address: Uri.parse('$media/beside.srt'),
                language: 'fr',
              ),
            ],
          ),
          subtitles: const TrackChoice.language('fr'),
        );
        await until(
          () => player.subtitles.value.isNotEmpty,
          what: () => 'the file beside $path',
        );
        // Not the scripts: the engine takes those from the app's own files.
        final seen = (await requests()).where(
          (r) => !'${r['path']}'.startsWith('/assets/'),
        );
        expect(seen.map((r) => r['path']), contains('/beside.srt'));
        expect(
          seen.map((r) => r['authorization']),
          everyElement('Bearer test-ticket'),
          reason: path,
        );
        await player.close();
      }
    },
    skip: skip,
  );

  test(
    'a server that falls silent does not keep a way from failing',
    () async {
      final played = await player
          .open([
            way(
              '/silent/film.mp4',
              packaging: Packaging.file,
              patience: const Duration(seconds: 60),
            ),
          ])
          .timeout(const Duration(seconds: 25));
      expect(played, isNull);
      final failure = player.state.value.failures.single;
      expect(failure.problem, PlayerProblem.unreachable);
      expect(failure.detail, contains('the element gave up'));
    },
    skip: skip,
    timeout: long,
  );

  test('a stream that never ends takes no place carried to it', () async {
    final said = Reported();
    engine.open(
      EngineRequest(
        way: way('/stream/film', packaging: Packaging.stream),
        start: const Duration(seconds: 8),
        carried: true,
      ),
      said,
    );
    await until(() => said.isShown || said.failure != null);
    await pass(500);
    expect(said.failure, isNull);
    expect(said.last!.isLive, isTrue);
    expect(said.positions.last, lessThan(const Duration(seconds: 4)));
    engine.close();
  }, skip: skip);

  test(
    'play after a pause longer than the server keeps goes on at the oldest there is',
    () async {
      await web.window.fetch('$media/live/reset'.toJS).toDart;
      await opens(way('/live/list.m3u8'));
      await player.pause();
      final at = player.position.value;
      await until(
        () => player.seekable.value!.from > at + const Duration(seconds: 2),
        within: const Duration(seconds: 40),
        what: () => 'the list past $at: ${player.seekable.value}',
      );
      await player.play();
      await pass(1500);
      final kept = player.seekable.value!;
      expect(
        player.position.value,
        greaterThan(kept.from - const Duration(seconds: 2)),
      );
      expect(
        player.position.value,
        lessThan(kept.from + const Duration(seconds: 4)),
      );
    },
    skip: skip,
    timeout: long,
  );

  test(
    'opened paused, it is said to show only where it was asked to stand',
    () async {
      // An element that takes a second to go where it is told, with what it has read already there to show.
      final element = video() as JSObject;
      final object = globalContext['Object'] as JSObject;
      final prototype =
          (globalContext['HTMLMediaElement'] as JSObject)['prototype']
              as JSObject;
      final real = object.callMethod<JSObject>(
        'getOwnPropertyDescriptor'.toJS,
        prototype,
        'currentTime'.toJS,
      );
      final get = real['get'] as JSFunction, set = real['set'] as JSFunction;
      final slow = JSObject();
      slow['configurable'] = true.toJS;
      slow['get'] = (() => get.callAsFunction(element)).toJS;
      slow['set'] = ((JSNumber to) {
        Timer(
          const Duration(seconds: 1),
          () => set.callAsFunction(element, to),
        );
      }).toJS;
      object.callMethod(
        'defineProperty'.toJS,
        element,
        'currentTime'.toJS,
        slow,
      );
      final said = Reported();
      engine.open(
        EngineRequest(
          way: film,
          start: const Duration(seconds: 5),
          paused: true,
        ),
        said,
      );
      await until(() => said.isShown || said.failure != null);
      expect(said.positions.first.inMilliseconds, closeTo(5000, 300));
      engine.close();
    },
    skip: skip,
  );

  test('hear starts again what the browser held still', () async {
    await opens(film);
    // As a browser does on its own, to a page it gives no sound.
    video().pause();
    await until(() => player.state.value.phase == PlayerPhase.paused);
    await player.hear();
    await until(
      () => !video().paused,
      within: const Duration(seconds: 5),
      what: 'playing',
    );
  }, skip: skip);

  test('hls.js is asked to recover from a media error, once', () async {
    final library = await loadScript(
      PlayerScript.hls,
      address: engine.scriptAddress,
    );
    final prototype = library['prototype'] as JSObject;
    final real = prototype['loadSource'] as JSFunction;
    addTearDown(() => prototype['loadSource'] = real);
    JSObject? hls;
    prototype['loadSource'] = ((JSObject self, JSString address) {
      hls = self;
      real.callAsFunction(self, address);
    }).toJSCaptureThis;
    await opens(list);
    await player.seek(const Duration(seconds: 6));
    await until(() => video().currentTime > 6.5);
    final source = video().src;
    void breaks() => hls!.callMethod(
      'trigger'.toJS,
      'hlsError'.toJS,
      {
        'type': 'mediaError',
        'details': 'bufferStalledError',
        'fatal': true,
        'error': {'message': 'broken'},
      }.jsify(),
    );
    final before = video().currentTime;
    breaks();
    await until(
      () => video().src != source,
      within: const Duration(seconds: 5),
      what: 'attached anew',
    );
    // From the beginning it would not be there so soon.
    await until(
      () => video().currentTime > before + 1,
      within: const Duration(seconds: 5),
      what: 'gone on from where it was',
    );
    expect(player.state.value.failures, isEmpty);
    breaks();
    expect(player.state.value.failures.single.problem, PlayerProblem.broken);
  }, skip: skip);

  test('HLS recovery keeps its position for the next way', () async {
    final library = await loadScript(
      PlayerScript.hls,
      address: engine.scriptAddress,
    );
    final prototype = library['prototype'] as JSObject;
    final real = prototype['loadSource'] as JSFunction;
    addTearDown(() => prototype['loadSource'] = real);
    late JSObject hls;
    prototype['loadSource'] = ((JSObject self, JSString address) {
      hls = self;
      real.callAsFunction(self, address);
    }).toJSCaptureThis;
    void breaks() => hls.callMethod(
      'trigger'.toJS,
      'hlsError'.toJS,
      {
        'type': 'mediaError',
        'details': 'bufferAppendError',
        'fatal': true,
      }.jsify(),
    );

    expect(
      await player.open([list, film], start: const Duration(seconds: 6)),
      list,
    );
    await until(
      () => player.position.value > const Duration(milliseconds: 6500),
    );
    final at = player.position.value;
    final changes = <Duration>[];
    void record() => changes.add(player.position.value);
    player.position.addListener(record);
    addTearDown(() => player.position.removeListener(record));
    final restore = sourceOpensLate(const Duration(seconds: 2));
    addTearDown(restore);

    breaks();
    await pass(800);
    expect(changes, isEmpty);
    expect(player.position.value, at);
    expect(player.state.value.phase, PlayerPhase.waiting);
    breaks();
    await until(
      () =>
          player.state.value.way == film &&
          player.state.value.phase == PlayerPhase.playing,
    );
    expect(
      player.position.value.inMilliseconds,
      closeTo(at.inMilliseconds, 500),
    );
  }, skip: skip);

  test(
    'a manifest asked for a place where nothing is left is refused',
    () async {
      final played = await player.open([
        way('/gap/dash/manifest.mpd', packaging: Packaging.dash),
      ], start: const Duration(seconds: 8));
      expect(played, isNull);
      final failure = player.state.value.failures.single;
      expect((failure.problem, failure.status), (PlayerProblem.refused, 404));
    },
    skip: skip,
    timeout: long,
  );

  test(
    'a third missing piece in a row ends a manifest',
    () async {
      await opens(way('/gap/dash/manifest.mpd', packaging: Packaging.dash));
      await until(
        () => player.state.value.phase == PlayerPhase.failed,
        within: const Duration(seconds: 45),
        what: () => '${player.state.value.phase} at ${player.position.value}',
      );
      final failure = player.state.value.failures.single;
      expect((failure.problem, failure.status), (PlayerProblem.refused, 404));
    },
    skip: skip,
    timeout: long,
  );

  test(
    'no larger size is asked for until there is enough in hand',
    () async {
      // A fast link, where an engine alone goes up after its first piece, sooner than the next tick.
      for (final each in [
        way('/near/long/master.m3u8'),
        way('/near/long/manifest.mpd', packaging: Packaging.dash),
      ]) {
        for (final (ahead, least, most) in [(1, 0, 13), (40, 14, 99)]) {
          final engine = BrowserEngine(
            aheadToRise: Duration(seconds: ahead),
            scriptAddress: (script) =>
                '$media/${script.asset.substring('packages/caney_player/'.length)}',
          );
          final player = EnginePlayer(engine);
          addTearDown(player.dispose);
          await requests();
          expect(await player.open([each], linkBitsPerSecond: 100000), each);
          final paths = <String>[];
          bool larger(String path) => path.contains('chunk-stream1-');
          for (var tries = 0; tries < 32 && !paths.any(larger); tries++) {
            await pass(250);
            paths.addAll([
              for (final it in await requests()) it['path']! as String,
            ]);
          }
          // The small pieces, two seconds each, asked for before the first larger one. dash.js reads 30 s ahead
          // at most, so with 40 there may be none larger at all.
          final before = paths.any(larger)
              ? paths
                    .takeWhile((path) => !larger(path))
                    .where((path) => path.contains('chunk-stream0-'))
                    .length
              : 99;
          expect(
            before,
            inInclusiveRange(least, most),
            reason: '${each.name} with $ahead s',
          );
          if (ahead == 1) expect(paths.any(larger), isTrue, reason: each.name);
          await player.dispose();
        }
      }
    },
    skip: skip,
    timeout: long,
  );

  test(
    'a live list is played as far behind its newest as the way says',
    () async {
      await web.window.fetch('$media/live/reset'.toJS).toDart;
      await opens(
        way(
          '/live/list.m3u8',
          liveEdge: const LiveEdge(behind: Duration(seconds: 8)),
        ),
      );
      // The list has 12 s as it begins: 8 behind its end is 4, where the library's own three pieces are 6.
      expect(player.position.value, lessThan(const Duration(seconds: 5)));
    },
    skip: skip,
  );

  for (final behind in [Duration.zero, const Duration(seconds: -1)]) {
    test('a live list wished $behind behind its newest is played', () async {
      await web.window.fetch('$media/live/reset'.toJS).toDart;
      await opens(way('/live/list.m3u8', liveEdge: LiveEdge(behind: behind)));
    }, skip: skip);
  }

  /// Opens a live list of one piece, and waits until its picture is there and the list has been read [times] more.
  Future<(Future<void>,)> onePiece({bool paused = false, int times = 2}) async {
    await web.window.fetch('$media/live/reset'.toJS).toDart;
    final opening = opens(way('/young/list.m3u8'), paused: paused);
    await until(() => video().readyState >= 2, what: 'a picture');
    await requests();
    for (var read = 0; read < times;) {
      await pass(200);
      read += (await requests())
          .where((asked) => asked['path'] == '/young/list.m3u8')
          .length;
    }
    return (opening,);
  }

  Future<void> grow() => web.window.fetch('$media/young/grow'.toJS).toDart;

  /// The seconds in the element past its place.
  double inHand() {
    final read = video().buffered;
    return read.length == 0
        ? 0
        : read.end(read.length - 1) - video().currentTime;
  }

  /// The seconds in hand as the element first plays; asked for before it does.
  List<double> heldAtStart() {
    final held = <double>[];
    final listener = ((web.Event _) {
      // Not the `playing` of a `play` that was paused at once.
      if (held.isEmpty && !video().paused) held.add(inHand());
    }).toJS;
    // Ahead of the player's own: its `open` completes between one listener and the next.
    video().addEventListener('playing', listener, true.toJS);
    addTearDown(
      () => video().removeEventListener('playing', listener, true.toJS),
    );
    return held;
  }

  test('a live list of one piece shows it, and begins with a second', () async {
    final (opening,) = await onePiece();
    expect(video().paused, isTrue);
    expect(player.state.value.phase, PlayerPhase.opening);
    expect(player.stoodStill.value, Duration.zero);
    await grow();
    await opening;
    expect(inHand(), greaterThan(3), reason: 'both pieces');
    await until(() => video().currentTime > 0.5);
  }, skip: skip);

  test('a live list of one piece opened paused is there with two', () async {
    var there = false;
    final opening = (await onePiece(paused: true)).$1.then((_) => there = true);
    expect(there, isFalse);
    await grow();
    await opening;
    expect(player.state.value.phase, PlayerPhase.paused);
    expect(video().paused, isTrue);
  }, skip: skip);

  test(
    'a list that never names a second piece gives way to the next',
    () async {
      await web.window.fetch('$media/live/reset'.toJS).toDart;
      final only = way(
        '/young/list.m3u8',
        patience: const Duration(seconds: 3),
      );
      expect(await player.open([only, film]), film, reason: failures());
      final failure = player.state.value.failures.single;
      expect(failure.way, only);
      expect(failure.problem, PlayerProblem.unreachable);
      expect(player.state.value.phase, PlayerPhase.playing);
    },
    skip: skip,
  );

  test('a pause while a list waits for its second piece is taken', () async {
    final (opening,) = await onePiece(times: 1);
    await player.pause();
    await opening;
    expect(player.state.value.phase, PlayerPhase.paused);
    await grow();
    await player.play();
    await until(() => video().currentTime > 0.5);
  }, skip: skip);

  test(
    'a seek while a list waits for its second piece does not end it',
    () async {
      final (opening,) = await onePiece(times: 1);
      await player.seek(const Duration(seconds: 1));
      expect(player.state.value.phase, PlayerPhase.opening);
      expect(video().paused, isTrue);
      await grow();
      await opening;
      await until(() => video().currentTime > 0.5);
    },
    skip: skip,
  );

  /// A manifest of a channel tuned now: pieces of 2 s, and a delay of 4 s asked for.
  Future<PlayerWay> tuned(String name, {Duration? patience}) async {
    await web.window.fetch('$media/live/reset'.toJS).toDart;
    return way('/tuned/$name', packaging: Packaging.dash, patience: patience);
  }

  /// How often the element ran out from now on.
  int Function() ranOut() {
    var times = 0;
    final listener = ((web.Event _) => times++).toJS;
    video().addEventListener('waiting', listener);
    addTearDown(() => video().removeEventListener('waiting', listener));
    return () => times;
  }

  for (final (name, what) in const [
    ('manifest.mpd', 'by the clock'),
    ('timeline.mpd', 'that names its pieces'),
    ('later.mpd', 'whose period begins later than 0'),
  ]) {
    test(
      'a channel just tuned, $what, shows its picture and begins with its delay',
      () async {
        final opening = opens(await tuned(name));
        await until(() => video().readyState >= 2, what: 'a picture');
        final held = heldAtStart();
        expect(video().paused, isTrue);
        expect(player.state.value.phase, PlayerPhase.opening);
        expect(player.stoodStill.value, Duration.zero);
        final from = video().currentTime;
        await opening;
        final waits = ranOut();
        expect(held.single, greaterThan(1.9));
        expect(
          player.seekable.value!.to.inMilliseconds / 1000 - from,
          greaterThan(3.5),
        );
        await until(() => video().currentTime > from + 4);
        expect(waits(), 0);
        expect(player.state.value.failures, isEmpty);
      },
      skip: skip,
    );
  }

  test(
    'a channel just tuned reads its manifest again while it waits',
    () async {
      // A delay that one piece does not fill, in a manifest that names no piece still to be made. Opened paused: an
      // element that was told to play has dash.js read it again by itself.
      await opens(await tuned('timeline.mpd?delay=6'), paused: true);
      expect(inHand(), greaterThan(3.9));
    },
    skip: skip,
  );

  /// How often the manifest has been asked for since the log was last read.
  Future<int> reads() async => (await requests())
      .where((asked) => '${asked['path']}'.endsWith('.mpd'))
      .length;

  test('a channel just tuned that plays is read by dash.js alone', () async {
    final slow = await tuned('timeline.mpd?delay=6');
    await requests();
    await opens(slow);
    // Once a second while some 4 s are waited for; twice a second more would be twice as many again.
    expect(await reads(), lessThan(8));
    expect(inHand(), greaterThan(3.9));
  }, skip: skip);

  test(
    'a channel just tuned that may not play yet is read all the same',
    () async {
      // A browser that gives no sound before a press: it refuses, and the element says nothing of playing.
      final element = video() as JSObject;
      final real = element['play']! as JSFunction;
      element['play'] = ((JSObject self) {
        if (video().muted) return real.callAsFunction(self);
        final refused =
            web.DOMException('no press', 'NotAllowedError') as JSAny;
        return (globalContext['Promise']! as JSObject).callMethod<JSAny>(
          'reject'.toJS,
          refused,
        );
      }).toJSCaptureThis;
      addTearDown(() => element.delete('play'.toJS));
      await opens(await tuned('timeline.mpd?delay=6'));
      expect(inHand(), greaterThan(3.9));
      expect(player.state.value.silenced, isTrue);
    },
    skip: skip,
  );

  test(
    'a channel just tuned that asks for a long delay begins 5 s on',
    () async {
      // A patience shorter than the wait: it counts anew once the picture is there.
      final opening = opens(
        await tuned(
          'manifest.mpd?delay=30',
          patience: const Duration(seconds: 2),
        ),
      );
      await until(() => video().readyState >= 2, what: 'a picture');
      final waited = Stopwatch()..start();
      await opening;
      expect(waited.elapsed, greaterThan(const Duration(seconds: 4)));
      expect(waited.elapsed, lessThan(const Duration(seconds: 7)));
      expect(player.state.value.phase, PlayerPhase.playing);
      expect(player.state.value.failures, isEmpty);
    },
    skip: skip,
  );

  test('a channel just tuned opened paused is there with its delay', () async {
    var there = false;
    final opening = opens(
      await tuned('timeline.mpd'),
      paused: true,
    ).then((_) => there = true);
    await until(() => video().readyState >= 2, what: 'a picture');
    expect(there, isFalse);
    await opening;
    expect(player.state.value.phase, PlayerPhase.paused);
    expect(player.seekable.value!.to, greaterThan(const Duration(seconds: 3)));
    await player.play();
    await until(() => video().currentTime > 4);
  }, skip: skip);

  test('a pause while a channel just tuned waits is taken at once', () async {
    final opening = opens(await tuned('timeline.mpd'));
    await until(() => video().readyState >= 2, what: 'a picture');
    await player.pause();
    await opening;
    expect(player.state.value.phase, PlayerPhase.paused);
    await player.play();
    await until(() => video().currentTime > 4);
  }, skip: skip);

  test(
    'a pause before a tuned channel says what it is ends the wait',
    () async {
      await web.window.fetch('$media/live/reset'.toJS).toDart;
      await requests();
      final slow = way(
        '/shaped/1000/0/tuned/timeline.mpd',
        packaging: Packaging.dash,
      );
      final opening = opens(slow);
      // Asked for, and answered a second later.
      for (var asked = false; !asked;) {
        await pass(50);
        asked = (await requests()).any(
          (it) => '${it['path']}'.endsWith('.mpd'),
        );
      }
      await player.pause();
      await until(() => video().readyState >= 2, what: 'a picture');
      final waited = Stopwatch()..start();
      await opening;
      expect(waited.elapsed, lessThan(const Duration(seconds: 1)));
      expect(player.state.value.phase, PlayerPhase.paused);
    },
    skip: skip,
  );

  test('a channel not just tuned begins with its picture', () async {
    await web.window.fetch('$media/live/reset'.toJS).toDart;
    final waited = Stopwatch();
    final listener = ((web.Event _) => waited.start()).toJS;
    video().addEventListener('loadeddata', listener);
    addTearDown(() => video().removeEventListener('loadeddata', listener));
    await opens(way('/dlive/live.mpd', packaging: Packaging.dash));
    expect(waited.elapsed, lessThan(const Duration(seconds: 1)));
  }, skip: skip);

  /// The channel that comes in pieces of half a second, each as late as [late] says: tuned as it is opened, or [ago]
  /// seconds before; its first segment has [first] pieces. Its manifest keeps a whole window by the clock.
  Future<PlayerWay> parted(
    String late, {
    int first = 2,
    int ago = 0,
    double catchUp = 1.1,
  }) async {
    await web.window.fetch('$media/live/reset'.toJS).toDart;
    return way(
      '/parted/$late/$first/live.mpd?ago=$ago',
      packaging: Packaging.dash,
      liveEdge: LiveEdge(
        behind: const Duration(milliseconds: 1500),
        catchUp: catchUp,
      ),
    );
  }

  /// The times in [span] from now that no new frame came for 200 ms or more, in milliseconds each.
  Future<List<int>> stands([Duration span = const Duration(seconds: 4)]) async {
    final element = video();
    final at = <double>[web.window.performance.now()];
    var counting = true;
    late final JSFunction each;
    void ask() => (element as JSObject).callMethod(
      'requestVideoFrameCallback'.toJS,
      each,
    );
    each = ((JSNumber now, JSObject _) {
      if (!counting) return;
      at.add(now.toDartDouble);
      ask();
    }).toJS;
    ask();
    await Future<void>.delayed(span);
    counting = false;
    at.add(web.window.performance.now());
    return [
      for (var i = 1; i < at.length; i++)
        if (at[i] - at[i - 1] >= 200) (at[i] - at[i - 1]).round(),
    ];
  }

  /// How far behind now the picture is: a live item's window ends at now.
  double behind() =>
      player.seekable.value!.to.inMilliseconds / 1000 - video().currentTime;

  for (final (late, first) in const [('near', 2), ('near', 1), ('far', 2)]) {
    test(
      'a $late channel in pieces, its first segment of $first, does not stand for their lateness',
      () async {
        final waited = Stopwatch();
        final listener = ((web.Event _) => waited.start()).toJS;
        video().addEventListener('loadeddata', listener);
        addTearDown(() => video().removeEventListener('loadeddata', listener));
        await opens(await parted(late, first: first));
        final took = waited.elapsed;
        final from = behind();
        final stood = await stands();
        final seen =
            'begun $from s behind, ${took.inMilliseconds} ms after its picture';
        expect(stood, isEmpty, reason: seen);
        // Never more than the delay asked for, and no long wait.
        expect(from, lessThan(1.65), reason: seen);
        expect(
          took,
          lessThan(const Duration(milliseconds: 1500)),
          reason: seen,
        );
        expect(player.state.value.failures, isEmpty);
      },
      skip: skip,
    );
  }

  test('a channel in pieces that has run a while begins at once', () async {
    final waited = Stopwatch();
    final listener = ((web.Event _) => waited.start()).toJS;
    video().addEventListener('loadeddata', listener);
    addTearDown(() => video().removeEventListener('loadeddata', listener));
    await opens(await parted('near', ago: 10));
    expect(waited.elapsed, lessThan(const Duration(milliseconds: 500)));
    expect(behind(), greaterThan(1.3));
    expect(await stands(), isEmpty);
  }, skip: skip);

  test(
    'a channel in pieces that is never slowed begins at its delay',
    () async {
      await opens(await parted('near', catchUp: 1));
      expect(behind(), greaterThan(1.35));
      expect(behind(), lessThan(1.65));
      expect(await stands(), isEmpty);
    },
    skip: skip,
  );

  /// A stream that sends its first [lead] seconds and no more until [goOn].
  PlayerWay heldStream(double lead, {Duration? patience}) => way(
    '/stream/live?held&lead=$lead',
    packaging: Packaging.stream,
    patience: patience,
  );

  Future<void> goOn() => web.window.fetch('$media/stream/go'.toJS).toDart;

  /// Opens a held stream and waits until its picture is there.
  Future<(Future<void>,)> opensHeld(double lead, {Duration? patience}) async {
    await web.window.fetch('$media/live/reset'.toJS).toDart;
    final opening = opens(heldStream(lead, patience: patience));
    await until(() => video().readyState >= 2, what: 'a picture');
    return (opening,);
  }

  test(
    'a live stream shows its picture, and begins with 2 s in hand',
    () async {
      final (opening,) = await opensHeld(0.5);
      final held = heldAtStart();
      expect(video().paused, isTrue);
      expect(player.state.value.phase, PlayerPhase.opening);
      expect(player.stoodStill.value, Duration.zero);
      await goOn();
      await opening;
      expect(held.single, greaterThanOrEqualTo(1.9));
      expect(player.state.value.phase, PlayerPhase.playing);
    },
    skip: skip,
  );

  test('a live stream that sends no more begins after 3 s', () async {
    // A patience shorter than the wait: it counts anew once the picture is there.
    final (opening,) = await opensHeld(
      0.8,
      patience: const Duration(seconds: 2),
    );
    final waited = Stopwatch()..start();
    final held = heldAtStart();
    await opening;
    expect(waited.elapsed, greaterThan(const Duration(milliseconds: 2500)));
    expect(held.single, lessThan(1.9));
    expect(player.state.value.failures, isEmpty);
  }, skip: skip);

  test('a stream that has ended with less than 2 s does not wait', () async {
    await web.window.fetch('$media/live/reset'.toJS).toDart;
    final waited = Stopwatch()..start();
    await opens(way('/stream/live?lead=1.2&ends', packaging: Packaging.stream));
    expect(waited.elapsed, lessThan(const Duration(seconds: 2)));
    await until(() => player.state.value.phase == PlayerPhase.ended);
  }, skip: skip);

  test('a live stream that sends ahead begins with its picture', () async {
    await web.window.fetch('$media/live/reset'.toJS).toDart;
    final waited = Stopwatch();
    final listener = ((web.Event _) => waited.start()).toJS;
    video().addEventListener('loadeddata', listener);
    addTearDown(() => video().removeEventListener('loadeddata', listener));
    await opens(way('/stream/live?lead=6', packaging: Packaging.stream));
    expect(waited.elapsed, lessThan(const Duration(seconds: 1)));
  }, skip: skip);

  test('a pause while a stream waits is taken at once', () async {
    final (opening,) = await opensHeld(0.8);
    await player.pause();
    await opening;
    expect(player.state.value.phase, PlayerPhase.paused);
    expect(player.stoodStill.value, Duration.zero);
    await goOn();
    await player.play();
    await until(() => video().currentTime > 0.5);
  }, skip: skip);

  test('a pause and a play while a stream waits keep it waiting', () async {
    final (opening,) = await opensHeld(0.8);
    final held = heldAtStart();
    // Play alone, of one that was not paused, begins nothing early.
    await player.play();
    expect(video().paused, isTrue);
    expect(player.state.value.phase, PlayerPhase.opening);
    await goOn();
    await opening;
    expect(held.single, greaterThanOrEqualTo(1.9));
  }, skip: skip);

  /// How often the element is told to play from now on.
  int Function() toldToPlay() {
    var times = 0;
    final element = video() as JSObject;
    final real = element['play']! as JSFunction;
    element['play'] = ((JSObject self) {
      times++;
      return real.callAsFunction(self);
    }).toJSCaptureThis;
    addTearDown(() => element.delete('play'.toJS));
    return () => times;
  }

  test('a stream that waits is told to play in the press, held', () async {
    await web.window.fetch('$media/live/reset'.toJS).toDart;
    final told = toldToPlay();
    var there = false;
    final opening = opens(heldStream(0.8)).then((_) => there = true);
    await until(() => video().readyState >= 2, what: 'a picture');
    // Once, as the element was given its address: where `play` was called before there was a wait.
    expect(told(), 1);
    // A press while it waits; with data in hand the element says it plays, though paused at once.
    await player.play();
    expect(told(), 2);
    await pass(300);
    expect(video().paused, isTrue);
    expect(video().currentTime, 0);
    expect(there, isFalse);
    expect(player.state.value.phase, PlayerPhase.opening);
    expect(player.stoodStill.value, Duration.zero);
    expect(await loudness(video()), 0);
    await goOn();
    await opening;
    expect(video().muted, isFalse);
  }, skip: skip);

  /// Moves the element into a document of its own, where this browser loads it again, and does what the picture's
  /// host does then: asks the engine to go on once the element has its metadata or says that it cannot.
  Future<void> moved() async {
    final frame = web.document.createElement('iframe') as web.HTMLIFrameElement;
    web.document.body!.append(frame);
    addTearDown(() async {
      await player.dispose();
      frame.remove();
    });
    final restart = PictureRestart(
      at: seconds(video().currentTime),
      playing: !video().paused,
    );
    final resumed = Completer<void>();
    late final JSFunction heard;
    heard = ((web.Event _) {
      if (resumed.isCompleted) return;
      resumed.complete(engine.resume!(restart));
    }).toJS;
    // Ahead of the player's own listeners, as the host's are.
    for (final type in const ['loadedmetadata', 'error']) {
      video().addEventListener(type, heard, true.toJS);
      addTearDown(() => video().removeEventListener(type, heard, true.toJS));
    }
    frame.contentDocument!.body!.append(video());
    expect(video().readyState, 0, reason: 'this browser loads it again');
    await resumed.future.timeout(const Duration(seconds: 10));
  }

  for (final (what, open, more) in [
    ('a stream', () => opensHeld(0.8), goOn),
    ('a list of one piece', () => onePiece(times: 1), grow),
    (
      'a channel just tuned',
      () async {
        final opening = opens(await tuned('timeline.mpd'));
        await until(() => video().readyState >= 2, what: 'a picture');
        return (opening,);
      },
      () async {},
    ),
  ]) {
    test('$what moved while it waits begins after the wait', () async {
      final (opening,) = await open();
      await moved();
      await more();
      await opening;
      expect(player.state.value.phase, PlayerPhase.playing);
      final from = video().currentTime;
      await until(() => video().currentTime > from + 0.5);
      expect(player.state.value.failures, isEmpty);
    }, skip: skip);
  }

  test('a list opened paused and moved while it waits stays paused', () async {
    final (opening,) = await onePiece(paused: true, times: 1);
    await moved();
    await grow();
    await opening;
    expect(player.state.value.phase, PlayerPhase.paused);
    expect(video().paused, isTrue);
  }, skip: skip);

  test('a picture moved while it waits is not there while loading', () async {
    final (opening,) = await opensHeld(0.8);
    await until(() => player.pictureThere.value);
    final told = <bool>[];
    player.pictureThere.addListener(() => told.add(player.pictureThere.value));
    await moved();
    await until(() => player.pictureThere.value);
    expect(told, [false, true]);
    await goOn();
    await opening;
    expect(told, [false, true]);
  }, skip: skip);

  test('a picture is there while its way waits to begin', () async {
    final (opening,) = await opensHeld(0.8);
    await until(() => player.pictureThere.value);
    expect(player.state.value.phase, PlayerPhase.opening);
    await goOn();
    await opening;
    expect(player.pictureThere.value, isTrue);
  }, skip: skip);

  test('a way that gives way takes its picture with it', () async {
    await web.window.fetch('$media/live/reset'.toJS).toDart;
    final told = <bool>[];
    player.pictureThere.addListener(() => told.add(player.pictureThere.value));
    final only = way('/young/list.m3u8', patience: const Duration(seconds: 3));
    expect(await player.open([only, film]), film, reason: failures());
    expect(told, [true, false, true]);
  }, skip: skip);

  test('sound alone has no picture, in an element used before', () async {
    await opens(film);
    expect(player.pictureThere.value, isTrue);
    final sound = player.open([way('/hls/en/list.m3u8')]);
    expect(player.pictureThere.value, isFalse);
    player.pictureThere.addListener(() => fail('told of a picture'));
    expect(await sound, isNotNull, reason: failures());
    await until(() => video().currentTime > 0.5);
    expect(player.pictureThere.value, isFalse);
  }, skip: skip);

  test('a stream of sound alone is not kept waiting', () async {
    await web.window.fetch('$media/live/reset'.toJS).toDart;
    final waited = Stopwatch();
    final listener = ((web.Event _) => waited.start()).toJS;
    video().addEventListener('loadeddata', listener);
    addTearDown(() => video().removeEventListener('loadeddata', listener));
    // 1.75 s of it and no more: less than a stream with a picture waits for, and two of the browser's blocks.
    await opens(
      way('/stream/radio?held&lead=1.75', packaging: Packaging.stream),
    );
    expect(waited.elapsed, lessThan(const Duration(seconds: 1)));
    expect(player.pictureThere.value, isFalse);
  }, skip: skip);

  test('a stream opened without a picture is not kept waiting', () async {
    await web.window.fetch('$media/live/reset'.toJS).toDart;
    final waited = Stopwatch();
    final listener = ((web.Event _) => waited.start()).toJS;
    video().addEventListener('loadeddata', listener);
    addTearDown(() => video().removeEventListener('loadeddata', listener));
    final only = heldStream(0.8);
    expect(await player.open([only], hasPicture: false), only);
    expect(waited.elapsed, lessThan(const Duration(seconds: 1)));
  }, skip: skip);

  test('a seek while a stream waits does not end the wait', () async {
    final (opening,) = await opensHeld(0.8);
    await player.seek(const Duration(milliseconds: 200));
    expect(player.state.value.phase, PlayerPhase.opening);
    expect(video().paused, isTrue);
    await goOn();
    await opening;
    await until(() => video().currentTime > 0.8);
  }, skip: skip);

  test('another way takes the place of a stream that waits', () async {
    await web.window.fetch('$media/live/reset'.toJS).toDart;
    final first = player.open([heldStream(0.8)]);
    await until(() => video().readyState >= 2, what: 'a picture');
    await opens(film);
    expect(await first, isNull);
    // Longer than the stream would have waited.
    await pass(3500);
    expect(player.state.value.way, film);
    expect(player.state.value.phase, PlayerPhase.playing);
    expect(player.state.value.failures, isEmpty);
  }, skip: skip);

  test('a dispose while a stream waits ends it', () async {
    await web.window.fetch('$media/live/reset'.toJS).toDart;
    final opening = player.open([heldStream(0.8)]);
    await until(() => video().readyState >= 2, what: 'a picture');
    await player.dispose();
    expect(await opening, isNull);
    // Longer than it would have waited: nothing begins the element again.
    await pass(3500);
    expect(video().paused, isTrue);
    expect(video().getAttribute('src'), isNull);
  }, skip: skip);

  test('a file opened as before begins with its picture', () async {
    final waited = Stopwatch();
    final listener = ((web.Event _) => waited.start()).toJS;
    video().addEventListener('loadeddata', listener);
    addTearDown(() => video().removeEventListener('loadeddata', listener));
    await opens(film);
    expect(waited.elapsed, lessThan(const Duration(seconds: 1)));
  }, skip: skip);

  /// Plays the list in parts, then has its pieces answered late as [held] says.
  Future<void> heldBack(Duration? behind, String held) async {
    await web.window.fetch('$media/live/reset'.toJS).toDart;
    await opens(way('/parts/list.m3u8', liveEdge: LiveEdge(behind: behind)));
    await until(() => video().currentTime > 1);
    await web.window.fetch('$media/parts/held?$held'.toJS).toDart;
  }

  test(
    'a list in parts that cannot keep up stands, though its place moves on',
    () async {
      // Wished at its very newest, hls.js seeks forward at each reading of the list.
      await heldBack(Duration.zero, 'times=1.5');
      DateTime? since;
      var from = 0.0;
      await until(
        () {
          if (video().readyState >= 2) {
            since = null;
            return false;
          }
          if (since == null) {
            since = DateTime.now();
            from = video().currentTime;
          }
          return DateTime.now().difference(since!) > const Duration(seconds: 6);
        },
        within: const Duration(seconds: 40),
        what: 'six seconds with nothing to show',
      );
      expect(video().currentTime, greaterThan(from + 3), reason: 'moved on');
      expect(player.stoodStill.value, greaterThan(const Duration(seconds: 5)));
    },
    skip: skip,
    timeout: long,
  );

  test(
    'a list in parts whose parts come too slowly is played on in whole pieces',
    () async {
      // Each request a second late: a part lasts half of one, a whole piece two.
      await heldBack(const Duration(seconds: 2), 'ms=1000');
      await pass(20000);
      await requests();
      final shown = await frames(video(), const Duration(seconds: 10));
      final asked = [
        for (final it in await requests())
          if ('${it['path']}'.endsWith('.ts')) '${it['path']}',
      ];
      // Of the 300 there are in that time.
      expect(shown, greaterThan(250), reason: '$asked');
      expect(asked, everyElement(startsWith('/parts/w')));
      // Never farther behind than the way allows.
      expect(
        player.seekable.value!.to - player.position.value,
        lessThan(const Duration(seconds: 8)),
      );
      expect(player.state.value.failures, isEmpty);
    },
    skip: skip,
    timeout: long,
  );

  for (final (what, behind, held) in [
    // At most 2 s behind, and a whole piece is 2 s.
    ('where the limit has no room for whole pieces', 500, 'ms=1000'),
    // hls.js would fail on it in whole pieces.
    ('that names no part to come', 2000, 'ms=1000&hint=no'),
  ]) {
    test(
      'a list in parts $what is kept to its parts',
      () async {
        await heldBack(Duration(milliseconds: behind), held);
        await pass(8000);
        await requests();
        await pass(4000);
        expect([
          for (final it in await requests()) '${it['path']}',
        ], contains(startsWith('/parts/s')));
        expect(player.state.value.failures, isEmpty);
      },
      skip: skip,
      timeout: long,
    );
  }

  test('dash.js is told a second further each time a live item stands, up to four times', () async {
    final library = await loadScript(
      PlayerScript.dash,
      address: engine.scriptAddress,
    );
    final real = library['MediaPlayer']! as JSFunction;
    addTearDown(() => library['MediaPlayer'] = real);
    late JSObject dash;
    final kept = (() {
      final factory = real.callAsFunction()! as JSObject;
      final create = factory['create']! as JSFunction;
      factory['create'] =
          (() => dash = create.callAsFunction(factory)! as JSObject).toJS;
      return factory;
    }).toJS;
    kept['events'] = (real as JSObject)['events'];
    library['MediaPlayer'] = kept;
    double behind() {
      var at = dash.callMethod<JSObject>('getSettings'.toJS);
      at = at['streaming']! as JSObject;
      at = at['delay']! as JSObject;
      return (at['liveDelay']! as JSNumber).toDartDouble;
    }

    await web.window.fetch('$media/live/reset'.toJS).toDart;
    await opens(
      way(
        '/dlive/manifest.mpd',
        packaging: Packaging.dash,
        liveEdge: const LiveEdge(behind: Duration(seconds: 2)),
      ),
    );
    await until(() => video().currentTime > 0 && !video().seeking);
    expect(behind(), 2);
    void say(String type) => video().dispatchEvent(web.Event(type));
    final said = <double>[];
    // With no await between, nothing the element says of itself comes in.
    for (var i = 0; i < 8; i++) {
      say('playing');
      say('waiting');
      // One stand, however often the element says so.
      say('waiting');
      said.add(behind());
    }
    expect(said, [3, 4, 5, 6, 7, 8, 8, 8]);
  }, skip: skip);

  for (final (name, what) in [
    ('manifest', 'a live manifest'),
    ('low', 'a live manifest in parts'),
  ]) {
    test(
      '$what with a liveEdge outlasts a link gone for some seconds, and without one gives up',
      () async {
        for (final edge in [const LiveEdge(), null]) {
          await web.window.fetch('$media/live/reset'.toJS).toDart;
          await opens(
            way('/dlive/$name.mpd', packaging: Packaging.dash, liveEdge: edge),
          );
          await until(() => video().currentTime > 0);
          await pass(1000);
          await web.window.fetch('$media/link/gone?seconds=5'.toJS).toDart;
          if (edge == null) {
            await until(
              () => player.state.value.phase == PlayerPhase.failed,
              what: () => 'given up: ${player.state.value.phase}',
            );
          } else {
            await pass(8000);
            final at = player.position.value;
            await until(
              () => player.position.value > at + const Duration(seconds: 2),
              what: () => 'playing on after the link came back: ${failures()}',
            );
            expect(player.state.value.failures, isEmpty);
          }
          await player.close();
        }
      },
      skip: skip,
      timeout: long,
    );
  }

  /// What reaches the window uncaught from here to the end of the test.
  List<String> uncaught() {
    final found = <String>[];
    final heard = ((web.ErrorEvent event) => found.add(event.message)).toJS;
    web.window.addEventListener('error', heard);
    addTearDown(() => web.window.removeEventListener('error', heard));
    return found;
  }

  /// How many listeners for `canplay` the element is given while [act] runs.
  int waitsForCanPlay(void Function() act) {
    final element = video() as JSObject;
    final add = element['addEventListener']! as JSFunction;
    var waits = 0;
    element['addEventListener'] = ((JSString type, JSFunction heard) {
      if (type.toDart == 'canplay') waits++;
      add.callAsFunction(element, type, heard);
    }).toJS;
    act();
    element.delete('addEventListener'.toJS);
    return waits;
  }

  // dash.js puts a change of speed off until `canplay` while the element has too little.
  for (final how in ['replaced by another item', 'closed', 'loaded again']) {
    test(
      'a live manifest that stands while it catches up, $how, throws nothing later',
      () async {
        await web.window.fetch('$media/live/reset'.toJS).toDart;
        await opens(
          way(
            '/dlive/manifest.mpd',
            packaging: Packaging.dash,
            liveEdge: const LiveEdge(
              behind: Duration(seconds: 2),
              catchUp: 1.5,
            ),
          ),
        );
        await until(() => video().currentTime > 0 && !video().seeking);
        await web.window.fetch('$media/link/gone?seconds=30'.toJS).toDart;
        await until(() => video().readyState < 3, what: 'standing');
        // dash.js reckons its speed anew at each `progress`.
        expect(
          waitsForCanPlay(() => video().dispatchEvent(web.Event('progress'))),
          greaterThan(0),
          reason: 'no change of speed was put off',
        );
        final errors = uncaught();
        if (how == 'loaded again') {
          await web.window.fetch('$media/live/reset'.toJS).toDart;
          await engine.resume!(
            const PictureRestart(at: Duration.zero, playing: true),
          );
          await until(() => video().readyState >= 3, what: failures);
        } else {
          if (how == 'closed') await player.close();
          await opens(film);
        }
        await pass(1000);
        expect(errors, isEmpty);
      },
      skip: skip,
      timeout: long,
    );
  }

  test(
    'a way closed before it shows leaves nothing to fail in the next',
    () async {
      final errors = uncaught();
      await web.window.fetch('$media/live/reset'.toJS).toDart;
      for (final first in [
        manifest,
        list,
        way('/late/live/list.m3u8', liveEdge: const LiveEdge(catchUp: 1.5)),
        film,
      ]) {
        for (final later in [0, 200]) {
          unawaited(player.open([first], start: const Duration(seconds: 5)));
          for (
            var i = 0;
            i < 500 &&
                video().networkState == web.HTMLMediaElement.NETWORK_EMPTY;
            i++
          ) {
            await pass(10);
          }
          await pass(later);
          await player.close();
          await opens(film);
          await player.close();
        }
      }
      await pass(1000);
      expect(errors, isEmpty);
    },
    skip: skip,
    timeout: long,
  );

  /// The pieces of the list in parts asked for since the log was last read.
  Future<List<String>> pieces() async => [
    for (final it in await requests())
      if ('${it['path']}' case final path
          when path.startsWith('/parts/') && path.endsWith('.ts'))
        path,
  ];

  /// On a link that answers each piece a second late, a way of the list in parts stands and reads it whole.
  Future<void> stoodOnce() async {
    await heldBack(const Duration(seconds: 2), 'ms=1000');
    final end = DateTime.now().add(const Duration(seconds: 30));
    while (!(await pieces()).any((path) => path.startsWith('/parts/w'))) {
      expect(DateTime.now().isBefore(end), isTrue, reason: 'never whole');
      await pass(500);
    }
  }

  /// Opens another way of that server's list, as an app does that goes down a size, and watches ten seconds of it.
  Future<({List<String> parts, List<String> whole, String figures, int frames})>
  nextWay(LiveEdge? edge) async {
    await requests();
    final began = DateTime.now();
    await opens(way('/parts/list.m3u8?smaller', liveEdge: edge));
    final shownAfter = DateTime.now().difference(began);
    var longest = Duration.zero;
    void look() {
      if (player.stoodStill.value > longest) longest = player.stoodStill.value;
    }

    player.stoodStill.addListener(look);
    final from = video().currentTime;
    final shown = await frames(video(), const Duration(seconds: 10));
    player.stoodStill.removeListener(look);
    final passed = video().currentTime - from;
    final behind = player.seekable.value!.to - player.position.value;
    final asked = await pieces();
    final parts = [
      for (final path in asked)
        if (path.startsWith('/parts/s')) path,
    ];
    final whole = [
      for (final path in asked)
        if (path.startsWith('/parts/w')) path,
    ];
    final figures =
        'shown after ${shownAfter.inMilliseconds} ms; in 10 s $shown of 300 frames, '
        '${passed.toStringAsFixed(1)} s of the item, longest stand ${longest.inMilliseconds} ms; '
        '${parts.length} parts and ${whole.length} whole pieces asked; '
        '${behind.inMilliseconds} ms behind the newest wished';
    debugPrint('NEXT WAY, ${edge?.behind}: $figures');
    expect(player.state.value.failures, isEmpty);
    return (parts: parts, whole: whole, figures: figures, frames: shown);
  }

  const wished = LiveEdge(behind: Duration(seconds: 2));

  for (final (what, edge) in [
    ('2 s behind', wished),
    // 6 s in whole pieces, 1.5 s in parts.
    ('as far behind as the list asks', null),
  ]) {
    test(
      'the next way of a server whose list in parts stood begins in whole pieces, $what',
      () async {
        await stoodOnce();
        final next = await nextWay(edge);
        expect(next.parts, isEmpty, reason: next.figures);
        expect(next.whole, isNotEmpty, reason: next.figures);
        expect(next.frames, greaterThan(250), reason: next.figures);
      },
      skip: skip,
      timeout: long,
    );
  }

  test(
    'a way with no room for whole pieces begins in parts, and the next with room does not',
    () async {
      await stoodOnce();
      // At most 2 s behind, and a whole piece is 2 s.
      final tight = await nextWay(
        const LiveEdge(behind: Duration(milliseconds: 500)),
      );
      expect(tight.parts, isNotEmpty, reason: tight.figures);
      final roomy = await nextWay(wished);
      expect(roomy.parts, isEmpty, reason: roomy.figures);
    },
    skip: skip,
    timeout: long,
  );

  test(
    'a list that names no part to come is begun in parts, and one that does is not',
    () async {
      await stoodOnce();
      // Closed before the list changes: hls.js would fail on it under a way that reads it whole.
      await player.close();
      await web.window.fetch('$media/parts/held?ms=1000&hint=no'.toJS).toDart;
      final bare = await nextWay(wished);
      expect(bare.parts, isNotEmpty, reason: bare.figures);
      await player.close();
      await web.window.fetch('$media/parts/held?ms=1000'.toJS).toDart;
      final named = await nextWay(wished);
      expect(named.parts, isEmpty, reason: named.figures);
    },
    skip: skip,
    timeout: long,
  );

  test(
    'each init segment of a manifest is asked for once, through a stand, seeks and other sizes',
    () async {
      await web.window.fetch('$media/live/reset'.toJS).toDart;
      // Nothing from 10 s on until it is let go.
      await web.window.fetch('$media/stalls/from?piece=6'.toJS).toDart;
      await requests();
      await opens(way('/stalls/long/manifest.mpd', packaging: Packaging.dash));
      await until(
        () => player.stoodStill.value > const Duration(seconds: 2),
        what: () => 'standing at ${player.position.value}',
      );
      await web.window.fetch('$media/stalls/go'.toJS).toDart;
      await until(() => video().currentTime > 12, what: 'on after the stand');

      final sizes = player.state.value.sizes;
      expect(sizes.map((size) => size.width), [160, 320]);
      // Forward and back again, each place read in the other size.
      for (final (size, place) in [(0, 50), (1, 40), (0, 4), (1, 30)]) {
        await player.hold(sizes[size]);
        await player.seek(Duration(seconds: place));
        await until(
          () =>
              video().videoWidth == sizes[size].width &&
              video().currentTime > place + 0.5 &&
              !video().seeking,
          what: () =>
              '${sizes[size].width} at $place s: ${video().videoWidth} at ${video().currentTime} ${failures()}',
        );
      }
      expect(player.state.value.failures, isEmpty);

      final inits = <String, int>{};
      for (final it in await requests()) {
        final path = '${it['path']}';
        if (path.contains('init-stream')) {
          inits[path.split('/').last] = (inits[path.split('/').last] ?? 0) + 1;
        }
      }
      // Two sizes of the picture and the sound.
      expect(inits, {
        'init-stream0.m4s': 1,
        'init-stream1.m4s': 1,
        'init-stream2.m4s': 1,
      });
    },
    skip: skip,
    timeout: long,
  );

  test(
    'each period of a manifest has its own init segments, kept for going back to it',
    () async {
      await requests();
      await opens(way('/periods/manifest.mpd', packaging: Packaging.dash));
      // Into the second period, back to the first, and again. A size that is no period's own would be a wrong init.
      for (final (place, widths) in [
        (10, [320, 640]),
        (2, [160, 320]),
        (12, [320, 640]),
        (4, [160, 320]),
      ]) {
        await player.seek(Duration(seconds: place));
        await until(
          () =>
              widths.contains(video().videoWidth) &&
              video().currentTime > place + 0.5 &&
              !video().seeking,
          what: () =>
              'at $place s: ${video().videoWidth} at ${video().currentTime} ${failures()}',
        );
      }
      expect(player.state.value.failures, isEmpty);

      // A seek cuts off an init segment on its way, which is then asked for again. One that a piece of its stream was
      // asked after has come, and is never asked for again.
      final inits = <String>{}, come = <String>{};
      for (final it in await requests()) {
        final path = '${it['path']}';
        if (path.contains('init-stream')) {
          expect(come, isNot(contains(path)));
          inits.add(path);
        } else if (path.contains('chunk-stream')) {
          final of = path
              .replaceFirst('chunk-stream', 'init-stream')
              .replaceFirst(RegExp(r'-\d+\.m4s$'), '.m4s');
          if (inits.contains(of)) come.add(of);
        }
      }
      // Picture and sound of each.
      for (final folder in ['/long/', '/dash/']) {
        expect(
          come.where((path) => path.startsWith(folder)),
          hasLength(greaterThanOrEqualTo(2)),
          reason: '$inits',
        );
      }
    },
    skip: skip,
    timeout: long,
  );

  test('a manifest in parts is fetched with no fetch that would leave the cookies behind', () async {
    final asked = <String>{};
    final was = globalContext['fetch']! as JSFunction;
    globalContext['fetch'] = ((JSAny input, [JSAny? init]) {
      if (input.isA<web.Request>()) {
        final request = input as web.Request;
        if (request.url.endsWith('.m4s')) asked.add(request.credentials);
      }
      return was.callAsFunction(globalContext, input, init);
    }).toJS;
    addTearDown(() => globalContext['fetch'] = was);
    await web.window.fetch('$media/live/reset'.toJS).toDart;
    await opens(way('/dlive/low.mpd', packaging: Packaging.dash));
    await until(() => asked.isNotEmpty);
    expect(asked, isNot(contains('omit')));
  }, skip: skip);

  group('what fails', () {
    Future<PlayerFailure> failed(PlayerWay bad) async {
      final played = await player.open([bad, film]);
      expect(played, film, reason: failures());
      final failure = player.state.value.failures.single;
      expect(failure.detail, isNot(contains('127.0.0.1')));
      expect(failure.next, film);
      return failure;
    }

    test('a stream that is refused is not asked for a second time', () async {
      await requests();
      final failure = await failed(
        way('/401/film', packaging: Packaging.stream),
      );
      expect((failure.problem, failure.status), (PlayerProblem.refused, 401));
      final asked = [
        for (final r in await requests())
          if (r['path'] == '/401/film') r['method'],
      ];
      expect(asked.where((method) => method == 'GET'), hasLength(1));
      expect(asked, contains('HEAD'));
    }, skip: skip);

    test('a list that answers 401', () async {
      final failure = await failed(way('/401/list.m3u8'));
      expect((failure.problem, failure.status), (PlayerProblem.refused, 401));
    }, skip: skip);

    test('a list that answers 503', () async {
      final failure = await failed(way('/503/list.m3u8'));
      expect((failure.problem, failure.status), (PlayerProblem.refused, 503));
    }, skip: skip);

    test('a manifest that answers 401', () async {
      final failure = await failed(
        way('/401/manifest.mpd', packaging: Packaging.dash),
      );
      expect((failure.problem, failure.status), (PlayerProblem.refused, 401));
    }, skip: skip);

    test('a file that is not there', () async {
      final failure = await failed(
        way('/nothing.mp4', packaging: Packaging.file),
      );
      expect((failure.problem, failure.status), (PlayerProblem.refused, 404));
    }, skip: skip);

    test('a non-UTF-8 address moves on to the next way', () async {
      final failure = await failed(way('/caf%E9.m3u8'));
      expect((failure.problem, failure.status), (PlayerProblem.refused, 404));
    }, skip: skip);

    test('what is no list', () async {
      final failure = await failed(way('/broken/list.m3u8'));
      expect(failure.problem, PlayerProblem.broken);
    }, skip: skip);

    test('an address that never answers', () async {
      final failure = await failed(
        way('/never/list.m3u8', patience: const Duration(seconds: 3)),
      );
      expect(failure.problem, PlayerProblem.unreachable);
    }, skip: skip);

    test('nobody there', () async {
      for (final bad in [
        way('/list.m3u8', base: nobody),
        way('/film.mp4', base: nobody, packaging: Packaging.file),
        way('/manifest.mpd', base: nobody, packaging: Packaging.dash),
      ]) {
        final failure = await failed(bad);
        expect(failure.problem, PlayerProblem.unreachable, reason: '$failure');
        await player.close();
      }
    }, skip: skip);
  });

  group('headers', () {
    const bearer = {'Authorization': 'Bearer test-ticket'};

    test('go to the origin of the list alone: media lists and pieces elsewhere get none', () async {
      for (final path in ['/away/master.m3u8', '/away/pieces/list.m3u8']) {
        await requests();
        await opens(way(path, headers: bearer));
        await until(() => player.position.value > const Duration(seconds: 1));
        final seen = await requests();
        expect(
          seen
              .where((r) => r['server'] == 'ours')
              .map((r) => r['authorization']),
          everyElement('Bearer test-ticket'),
        );
        final away = seen.where((r) => r['server'] == 'elsewhere');
        expect(away, isNotEmpty);
        expect(
          away.map((r) => r['authorization']),
          everyElement(isNull),
          reason: path,
        );
        await player.close();
      }
    }, skip: skip);

    test('a redirect elsewhere gets none', () async {
      await requests();
      await opens(way('/redirect/list.m3u8', headers: bearer));
      await until(() => player.position.value > const Duration(seconds: 1));
      final seen = await requests();
      expect(seen.first['authorization'], 'Bearer test-ticket');
      expect(seen.where((r) => r['server'] == 'elsewhere'), isNotEmpty);
      expect(
        seen
            .where((r) => r['server'] == 'elsewhere')
            .map((r) => r['authorization']),
        everyElement(isNull),
      );
    }, skip: skip);

    test('a manifest sends them too', () async {
      await requests();
      await opens(
        way('/dash/manifest.mpd', packaging: Packaging.dash, headers: bearer),
      );
      await until(() => player.position.value > const Duration(seconds: 1));
      final seen = await requests();
      expect(seen, isNotEmpty);
      expect(
        seen.map((r) => r['authorization']),
        everyElement('Bearer test-ticket'),
      );
    }, skip: skip);

    test(
      'one a browser would take along a redirect needs the app\'s word',
      () async {
        const ticket = {'X-Ticket': 'abcdefgh'};
        final played = await player.open([
          way('/hls/master.m3u8', headers: ticket),
        ]);
        expect(played, isNull);
        expect(
          player.state.value.failures.single.problem,
          PlayerProblem.unsupported,
        );
        await requests();
        await opens(
          way('/hls/master.m3u8', headers: ticket, allAtOrigin: true),
        );
        final seen = await requests();
        expect(seen.map((r) => r['ticket']), everyElement('abcdefgh'));
      },
      skip: skip,
    );

    // Why that word is needed: of a request's headers a browser strips Authorization alone as it follows a redirect.
    test(
      'a browser takes another header along a redirect, and not Authorization',
      () async {
        await requests();
        await opens(
          way(
            '/redirect/list.m3u8',
            headers: {'X-Ticket': 'abcdefgh', ...bearer},
            allAtOrigin: true,
          ),
        );
        await until(() => player.position.value > const Duration(seconds: 1));
        final away = (await requests())
            .where((r) => r['server'] == 'elsewhere')
            .toList();
        expect(away, isNotEmpty);
        expect(away.first['ticket'], 'abcdefgh');
        expect(away.map((r) => r['authorization']), everyElement(isNull));
      },
      skip: skip,
    );

    test('a key elsewhere is asked for without them', () async {
      await requests();
      await opens(way('/enc/away.m3u8', headers: bearer));
      await until(() => player.position.value > const Duration(seconds: 1));
      final seen = await requests();
      final key = seen.where((r) => r['path'] == '/enc/enc.key').toList();
      expect(key.map((r) => (r['server'], r['authorization'])), isNotEmpty);
      expect(
        key.map((r) => (r['server'], r['authorization'])),
        everyElement(('elsewhere', null)),
      );
    }, skip: skip);

    test(
      'a manifest that leads elsewhere, by its base or its location, sends none there',
      () async {
        for (final path in ['/dash/away.mpd', '/dlive/location.mpd']) {
          await web.window.fetch('$media/live/reset'.toJS).toDart;
          await requests();
          await opens(way(path, packaging: Packaging.dash, headers: bearer));
          final seen = <Map<String, Object?>>[];
          final end = DateTime.now().add(const Duration(seconds: 10));
          while (!seen.any((r) => r['server'] == 'elsewhere') &&
              DateTime.now().isBefore(end)) {
            await pass(250);
            seen.addAll(await requests());
          }
          final away = seen.where((r) => r['server'] == 'elsewhere');
          expect(away, isNotEmpty, reason: path);
          expect(
            away.map((r) => r['authorization']),
            everyElement(isNull),
            reason: path,
          );
          expect(
            seen
                .where((r) => r['server'] == 'ours')
                .map((r) => r['authorization']),
            everyElement('Bearer test-ticket'),
            reason: path,
          );
          await player.close();
        }
      },
      skip: skip,
      timeout: long,
    );

    // The player asks for a subtitle file itself: the way's headers at the way's origin, none anywhere else.
    const both = {
      'Authorization': 'Bearer test-ticket',
      'X-Ticket': 'abcdefgh',
    };

    /// Opens a list with no subtitles of its own and the file at [address] beside it; what was asked for that file.
    Future<List<(Object?, Object?, Object?)>> asked(
      String address,
      Map<String, String> headers, {
      required bool read,
    }) async {
      await requests();
      await opens(
        way(
          '/hls/high/list.m3u8',
          headers: headers,
          allAtOrigin: true,
          subtitles: [
            SubtitleFile(address: Uri.parse(address), language: 'es'),
          ],
        ),
        subtitles: const TrackChoice.language('es'),
      );
      if (read) {
        await until(() => player.subtitles.value.isNotEmpty, what: 'lines');
        expect(player.subtitles.value, ['Al lado']);
      } else {
        await until(() => player.position.value > const Duration(seconds: 2));
        expect(player.subtitles.value, isEmpty);
      }
      return [
        for (final r in await requests())
          if ('${r['path']}'.endsWith('.srt'))
            (r['server'], r['authorization'], r['ticket']),
      ];
    }

    test(
      'a subtitle file at the way\'s origin is asked for with its headers',
      () async {
        expect(await asked('$media/beside.srt', both, read: true), [
          ('ours', 'Bearer test-ticket', 'abcdefgh'),
        ]);
      },
      skip: skip,
    );

    test('a subtitle file elsewhere is asked for without them', () async {
      expect(await asked('$elsewhere/beside.srt', both, read: true), [
        ('elsewhere', null, null),
      ]);
    }, skip: skip);

    test(
      'a subtitle file moved elsewhere is followed without Authorization',
      () async {
        expect(await asked('$media/moved/beside.srt', bearer, read: true), [
          ('ours', 'Bearer test-ticket', null),
          ('elsewhere', null, null),
        ]);
      },
      skip: skip,
    );

    test('a subtitle file moved elsewhere is not followed with a header that would go along', () async {
      expect(await asked('$media/moved/beside.srt', both, read: false), [
        ('ours', 'Bearer test-ticket', 'abcdefgh'),
      ]);
    }, skip: skip);

    test(
      'an element sends none, so a file with them is not asked for',
      () async {
        await requests();
        final played = await player.open([
          way('/film.mp4', packaging: Packaging.file, headers: bearer),
        ]);
        expect(played, isNull);
        expect(
          player.state.value.failures.single.problem,
          PlayerProblem.unsupported,
        );
        expect(await requests(), isEmpty);
      },
      skip: skip,
    );
  });

  // A stand-in for an iPhone's element and page: this browser has a full screen of its own.
  group("the system's own full screen", () {
    var full = false;
    var asked = 0;

    void gives(JSObject of, String name, JSFunction get) {
      final how = JSObject();
      how['configurable'] = true.toJS;
      how['get'] = get;
      (globalContext['Object']! as JSObject).callMethod(
        'defineProperty'.toJS,
        of,
        name.toJS,
        how,
      );
    }

    void tells(String type, bool on) {
      full = on;
      video().dispatchEvent(web.Event(type));
    }

    void standsIn({required bool pageHasIts}) {
      full = false;
      asked = 0;
      final page = web.document as JSObject;
      gives(page, 'fullscreenEnabled', (() => pageHasIts.toJS).toJS);
      addTearDown(() => page.delete('fullscreenEnabled'.toJS));
      final element = video() as JSObject;
      gives(element, 'webkitSupportsFullscreen', (() => true.toJS).toJS);
      gives(element, 'webkitDisplayingFullscreen', (() => full.toJS).toJS);
      element['webkitEnterFullscreen'] = (() {
        asked++;
        tells('webkitbeginfullscreen', true);
      }).toJS;
      element['webkitExitFullscreen'] = (() {
        asked++;
        tells('webkitendfullscreen', false);
      }).toJS;
    }

    test('is offered with a picture where the page has none, and told by the '
        'element', () async {
      standsIn(pageHasIts: false);
      expect(player.pictureFullscreen.value, isNull);
      await opens(film);
      expect(player.pictureFullscreen.value, isFalse);
      player.requestPictureFullscreen(true);
      expect(asked, 1);
      expect(player.pictureFullscreen.value, isTrue);
      // Closed by the system's own button.
      tells('webkitendfullscreen', false);
      expect(player.pictureFullscreen.value, isFalse);
      player.requestPictureFullscreen(true);
      await opens(list);
      expect(player.pictureFullscreen.value, isTrue);
      await player.close();
      expect(asked, 3);
      await until(() => player.pictureFullscreen.value == null);
    }, skip: skip);

    test('is not offered where the page has a full screen', () async {
      standsIn(pageHasIts: true);
      await opens(film);
      expect(player.pictureFullscreen.value, isNull);
      player.requestPictureFullscreen(true);
      expect(asked, 0);
    }, skip: skip);
  });

  test(
    "a server's time making a piece is not taken for the link's",
    () async {
      await opens(way('/converts/hls/master.m3u8'));
      await until(
        () =>
            (player.buffered.value?.to ?? Duration.zero) >=
            const Duration(seconds: 11),
        within: const Duration(seconds: 40),
        what: () => 'read to its end: ${player.buffered.value?.to}',
      );
      // Pieces of under 250 kB after two seconds of nothing: under a million bits a second with the wait counted.
      expect(player.state.value.bitsPerSecond, greaterThan(1500000));
    },
    skip: skip,
    timeout: long,
  );

  group('a size to begin with', () {
    /// The address of the first piece of the picture asked for, of those [picture] picks. Each on a player of its own:
    /// what one has measured of the link wins over the size.
    Future<String> firstPiece(PlayerWay asked, RegExp picture, int most) async {
      final fresh = EnginePlayer(
        BrowserEngine(scriptAddress: engine.scriptAddress),
      );
      try {
        await requests();
        expect(
          await fresh.open([asked], beginAtBitsPerSecond: most),
          asked,
          reason: '${fresh.state.value.failures}',
        );
        final seen = <String>[];
        for (
          var tries = 0;
          tries < 40 && !seen.any(picture.hasMatch);
          tries++
        ) {
          await pass(100);
          seen.addAll([for (final each in await requests()) '${each['path']}']);
        }
        return seen.firstWhere(picture.hasMatch);
      } finally {
        await fresh.dispose();
      }
    }

    test('a list begins at the largest size within it', () async {
      // The list has one size of 250 000 bits a second and one of 800 000.
      final pieces = RegExp(r'/(low|high)/s\d+\.ts$');
      expect(await firstPiece(list, pieces, 1000000), contains('/high/'));
      expect(await firstPiece(list, pieces, 300000), contains('/low/'));
      // None is within it: the smallest.
      expect(await firstPiece(list, pieces, 1000), contains('/low/'));
    }, skip: skip);

    test('a manifest begins at the largest size within it', () async {
      // Sizes of 100 000 and 500 000 bits a second.
      final long = way('/long/manifest.mpd', packaging: Packaging.dash);
      final pieces = RegExp(r'chunk-stream[01]-\d+\.m4s$');
      expect(await firstPiece(long, pieces, 200000), contains('stream0'));
      expect(await firstPiece(long, pieces, 600000), contains('stream1'));
    }, skip: skip);
  });

  group('linkTo', () {
    test('the page and what it loaded are read as the browser timed them', () {
      final here = platformLoads(web.window.location.origin);
      expect(here, isNotEmpty);
      for (final load in here) {
        expect(load.bytes, greaterThan(0));
        expect(load.firstByte.isBefore(load.asked), isFalse);
        expect(load.lastByte.isBefore(load.firstByte), isFalse);
        expect(load.lastByte.isAfter(DateTime.now()), isFalse);
      }
      expect(platformLoads('http://nobody.example'), isEmpty);
    });

    for (final (label, path, packaging) in [
      ('hls', '/shaped/200/200000/hls/master.m3u8', Packaging.hls),
      ('dash', '/shaped/200/200000/dash/manifest.mpd', Packaging.dash),
    ]) {
      test(
        '$label measures held-back answers and known speed and lives on after close',
        () async {
          const targetLagMs = 200;
          const targetBps = 1600000.0; // 200,000 B/s
          await opens(way(path, packaging: packaging));
          await until(
            () =>
                player.position.value > const Duration(seconds: 3) &&
                player.linkTo(Uri.parse(media)) != null,
            within: const Duration(seconds: 30),
            what: () => 'measured link for $label',
          );
          final measured = player.linkTo(Uri.parse(media))!;
          final lagMs = measured.lag?.inMilliseconds;
          final speedErr =
              (measured.bitsPerSecond - targetBps) / targetBps * 100;
          final lagErr = lagMs == null ? null : lagMs - targetLagMs;
          debugPrint(
            'LINK MEASURE ($label): speed=${measured.bitsPerSecond.round()} bit/s '
            '(target ${targetBps.round()}, error: ${speedErr.toStringAsFixed(1)}%), '
            'lag=$lagMs ms (target $targetLagMs ms, error: $lagErr ms)',
          );
          expect(lagMs, isNotNull);
          expect(lagMs, inInclusiveRange(140, 350));
          expect(measured.bitsPerSecond, inInclusiveRange(1.1e6, 2.3e6));

          // Lives on after close.
          await player.close();
          expect(player.linkTo(Uri.parse(media)), equals(measured));
        },
        skip: skip,
        timeout: long,
      );
    }

    test('file and stream answer null', () async {
      await opens(film);
      await until(() => player.position.value > const Duration(seconds: 1));
      expect(player.linkTo(film.address), isNull);
      await player.close();

      final stream = way('/stream/film', packaging: Packaging.stream);
      await opens(stream);
      await until(() => player.position.value > const Duration(seconds: 1));
      expect(player.linkTo(stream.address), isNull);
    }, skip: skip);

    test(
      'a list or redirect leading to another server records under the piece origin',
      () async {
        for (final path in [
          '/shaped-away/list.m3u8',
          '/shaped-redirect/list.m3u8',
        ]) {
          final freshEngine = BrowserEngine(
            scriptAddress: (script) =>
                '$media/${script.asset.substring('packages/caney_player/'.length)}',
          );
          final freshPlayer = EnginePlayer(freshEngine);
          addTearDown(freshPlayer.dispose);
          expect(await freshPlayer.open([way(path)]), way(path));
          await until(
            () =>
                freshPlayer.position.value > const Duration(seconds: 2) &&
                freshPlayer.linkTo(Uri.parse(elsewhere)) != null,
            within: const Duration(seconds: 25),
            what: () => 'measured link on elsewhere for $path',
          );
          expect(freshPlayer.linkTo(Uri.parse(media)), isNull, reason: path);
          final link = freshPlayer.linkTo(Uri.parse(elsewhere))!;
          expect(link.lag!.inMilliseconds, inInclusiveRange(140, 350));
          expect(link.bitsPerSecond, inInclusiveRange(1.1e6, 2.3e6));
          await freshPlayer.dispose();
        }
      },
      skip: skip,
      timeout: long,
    );

    for (final (what, name) in [('files', 'list'), ('byte ranges', 'ranged')]) {
      test(
        'a list in parts, its parts $what, measures the link',
        () async {
          await web.window.fetch('$media/live/reset'.toJS).toDart;
          await requests();
          await opens(
            way(
              '/shaped/200/200000/parts/$name.m3u8',
              liveEdge: const LiveEdge(behind: Duration(seconds: 2)),
            ),
          );
          // Some twelve parts, more than the measure keeps.
          await pass(6000);
          final pieces = [
            for (final it in await requests())
              if ('${it['path']}'.endsWith('.ts')) it,
          ];
          expect(pieces, hasLength(greaterThan(8)), reason: failures());
          // Parts alone were read: nothing else was there to measure.
          for (final it in pieces) {
            if (name == 'list') {
              expect(it['path'], contains('/parts/s'));
            } else {
              expect(it['range'], isNotNull, reason: '${it['path']}');
            }
          }
          final link = player.linkTo(Uri.parse(media));
          debugPrint(
            'LINK MEASURE (hls parts, $what): speed=${link?.bitsPerSecond.round()} bit/s (target 1600000), '
            'lag=${link?.lag?.inMilliseconds} ms (target 200 ms)',
          );
          expect(link, isNotNull);
          expect(link!.lag!.inMilliseconds, inInclusiveRange(140, 350));
          expect(link.bitsPerSecond, inInclusiveRange(1.1e6, 2.3e6));
        },
        skip: skip,
        timeout: long,
      );
    }

    for (final (server, manifest) in [
      ('', 'edge'),
      (', on a server whose clock is behind this one', 'behind'),
    ]) {
      test(
        'a DASH low-latency segment asked for before its end does not count$server',
        () async {
          await web.window.fetch('$media/live/reset'.toJS).toDart;
          await opens(
            way(
              '/shaped/50/100000/dlive/$manifest.mpd',
              packaging: Packaging.dash,
              liveEdge: const LiveEdge(behind: Duration(milliseconds: 200)),
            ),
          );
          await until(() => player.position.value > Duration.zero);
          await pass(2500);
          expect(player.linkTo(Uri.parse(media)), isNull);
        },
        skip: skip,
        timeout: long,
      );
    }
  });
}
