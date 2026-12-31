@TestOn('browser')
library;

import 'dart:js_interop';

import 'package:caney_player/caney_player.dart';
import 'package:caney_player/src/browser/engine_web.dart';
import 'package:caney_player/src/player.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:web/web.dart' as web;

import 'browser_engine_web_test.dart'
    show film, list, manifest, media, pass, until;

void main() {
  const skip = media == ''
      ? 'Run with dart tool/browser_tests.dart and ffmpeg'
      : null;
  final violations = <(String, String)>[];
  late EnginePlayer player;

  setUpAll(() async {
    final response = await web.window.fetch('$media/player-policy'.toJS).toDart;
    expect(response.ok, isTrue);
    final policy = (await response.text().toDart).toDart
        .replaceAll('MEDIA_ORIGINS', media)
        .replaceAll(RegExp(r'\s+'), ' ')
        // The test runner serves the app, engine scripts and test socket separately.
        .replaceFirst('script-src ', 'script-src $media ')
        .replaceFirst('connect-src ', 'connect-src ws: ');
    final listen = ((web.SecurityPolicyViolationEvent event) {
      violations.add((event.effectiveDirective, event.blockedURI));
    }).toJS;
    web.document.addEventListener('securitypolicyviolation', listen);
    addTearDown(
      () => web.document.removeEventListener('securitypolicyviolation', listen),
    );
    web.document.head!.append(
      (web.document.createElement('meta') as web.HTMLMetaElement)
        ..httpEquiv = 'Content-Security-Policy'
        ..content = "default-src 'none'; $policy",
    );
  });

  setUp(() {
    violations.clear();
    player = EnginePlayer(
      BrowserEngine(
        scriptAddress: (script) =>
            '$media/${script.asset.substring('packages/caney_player/'.length)}',
      ),
    );
  });
  tearDown(() => player.dispose());

  Future<void> plays(PlayerWay way, {String? language}) async {
    expect(
      await player.open([
        way,
      ], subtitles: language == null ? null : TrackChoice.language(language)),
      way,
    );
    if (language != null) await until(() => player.subtitles.value.isNotEmpty);
    await pass(250);
  }

  test(
    'the README policy allows the data source of HLS subtitle tracks',
    () async {
      await plays(list, language: 'es');
      expect(violations.where((entry) => entry.$1 == 'media-src'), isEmpty);
    },
    skip: skip,
  );

  test('the README gives a page its player directives', () async {
    await plays(film);
    await plays(list);
    await plays(manifest, language: 'en');
    expect(violations, isEmpty);
  }, skip: skip);
}
