// The libraries fetched ahead, in a page that has none of them yet:
//   dart tool/browser_tests.dart -- flutter test --platform chrome test/prepare_web_test.dart
@TestOn('browser')
library;

import 'dart:js_interop';
import 'dart:js_interop_unsafe';

import 'package:caney_player/caney_player.dart';
import 'package:caney_player/src/browser/engine_web.dart';
import 'package:caney_player/src/browser/platform_web.dart';
import 'package:caney_player/src/browser/scripts.dart';
import 'package:caney_player/src/player.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:web/web.dart' as web;

const media = String.fromEnvironment('CANEY_PLAYER_MEDIA');

/// The script elements of the page whose address names [part].
int scripts(String part) =>
    web.document.querySelectorAll('script[src*="$part"]').length;

void main() {
  const skip = media == ''
      ? 'NO MEDIA SERVER: run by dart tool/browser_tests.dart -- flutter test ... (it needs ffmpeg)'
      : null;

  /// The scripts an address was asked for, once for each fetch.
  final fetched = <PlayerScript>[];
  // Flutter's test server gives no assets: the server of the media gives the same files.
  String address(PlayerScript script) {
    fetched.add(script);
    return '$media/${script.asset.substring('packages/caney_player/'.length)}';
  }

  setUp(fetched.clear);

  EnginePlayer player() {
    final made = EnginePlayer(BrowserEngine(scriptAddress: address));
    addTearDown(made.dispose);
    return made;
  }

  PlayerWay way(String path, Packaging packaging) => PlayerWay(
    name: path,
    address: Uri.parse('$media$path'),
    packaging: packaging,
  );

  test('a kind that needs no library fetches nothing', () async {
    await platformPrepare(const [
      Packaging.file,
      Packaging.stream,
    ], address: address);
    expect(fetched, isEmpty);
    expect(globalContext['Hls'], isNull);
    expect(globalContext['dashjs'], isNull);
  }, skip: skip);

  test('a script that did not load is a problem of its own', () async {
    for (final asked in [
      way('/hls/master.m3u8', Packaging.hls),
      way('/dash/manifest.mpd', Packaging.dash),
    ]) {
      final made = EnginePlayer(
        BrowserEngine(scriptAddress: (_) => '$media/nothing.js'),
      );
      addTearDown(made.dispose);
      expect(await made.open([asked]), isNull);
      expect(
        made.state.value.failures.single.problem,
        PlayerProblem.scriptNotLoaded,
      );
    }
  }, skip: skip);

  test(
    'a library that did not come ahead is no error, and is asked for again',
    () async {
      await platformPrepare(const [
        Packaging.dash,
      ], address: (_) => '$media/nothing.js');
      expect(globalContext['dashjs'], isNull);
      expect(scripts('nothing.js'), 0);
      final asked = way('/dash/manifest.mpd', Packaging.dash);
      expect(await player().open([asked]), asked);
      expect(fetched, [PlayerScript.dash]);
    },
    skip: skip,
  );

  test('a library being fetched ahead is the one an open waits for', () async {
    final asked = way('/hls/master.m3u8', Packaging.hls);
    final ahead = platformPrepare(const [
      Packaging.hls,
      Packaging.hls,
    ], address: address);
    final opened = player().open([asked]);
    await ahead;
    expect(globalContext['Hls'], isNotNull);
    expect(await opened, asked);
    await platformPrepare(const [Packaging.hls], address: address);
    expect(fetched, [PlayerScript.hls]);
    expect(scripts('hls.min.js'), 1);
  }, skip: skip);
}
