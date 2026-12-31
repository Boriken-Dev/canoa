import 'dart:io' show Platform;

import 'package:caney/playback.dart';
import 'package:caney_core/links.dart';
import 'package:flutter/foundation.dart';

import 'engine.dart';
import 'values.dart';

/// `flutter test` sets it: a test loads no engine.
final inTest = Platform.environment.containsKey('FLUTTER_TEST');

Future<Plays> platformPlays(Packaging packaging, String? codecs) =>
    Future.value(codecs == null ? Plays.unknown : Plays.no);

PackagingUse platformUse(Packaging packaging) =>
    const PackagingUse(reads: false);

/// No library is fetched here.
Future<void> platformPrepare(Iterable<Packaging> packagings) => Future.value();

/// Canonical key for an http or https origin; null for any other scheme or an empty host.
String? originKey(Uri address) {
  final scheme = address.scheme.toLowerCase();
  if (scheme != 'http' && scheme != 'https') return null;
  final host = address.host.toLowerCase();
  if (host.isEmpty) return null;
  return '$scheme://$host:${address.port}';
}

/// What the page loaded from this origin. Off the web there is no page.
List<LoadTiming> platformLoads(String origin) => const [];

/// Whether two addresses have one origin.
bool sameOrigin(String a, String b) {
  try {
    final one = Uri.parse(a), other = Uri.parse(b);
    return one.scheme == other.scheme &&
        one.host.toLowerCase() == other.host.toLowerCase() &&
        one.port == other.port;
  } on FormatException {
    return false;
  }
}

/// This platform has no engine yet: every way is unsupported.
PlayerEngine platformEngine({required Duration aheadToRise}) => NoEngine();

final class NoEngine implements PlayerEngine {
  @override
  final PlayerPicture picture = TexturePicture(
    ValueNotifier<TextureFrame?>(null),
  );

  @override
  PictureResume? get resume => null;

  @override
  Future<Plays> plays(Packaging packaging, String? codecs) =>
      platformPlays(packaging, codecs);

  @override
  PackagingUse use(Packaging packaging) => platformUse(packaging);

  @override
  HeaderReach headerReach(PlayerWay way) => HeaderReach.never;

  @override
  Duration? get positionNow => null;

  @override
  final ValueListenable<bool?> pictureFullscreen = ValueNotifier(null);

  @override
  void requestPictureFullscreen(bool on) {}

  @override
  void open(EngineRequest request, EngineReports reports) =>
      reports.failed(PlayerProblem.unsupported);

  @override
  Future<String?> readText(
    Uri address, {
    required Map<String, String> headers,
  }) => Future.value();

  @override
  Future<Map<PlayerDetail, String>> details() => Future.value(const {});

  @override
  void play() {}
  @override
  void pause() {}
  @override
  void seek(Duration to) {}
  @override
  void setSpeed(double speed) {}
  @override
  void setVolume(double volume) {}
  @override
  void setMuted(bool muted) {}
  @override
  void choose(PlayerTrack track) {}
  @override
  void withoutSubtitles() {}
  @override
  void hold(String? sizeId) {}
  @override
  void hear() {}
  @override
  void close() {}
  @override
  void dispose() {}
}
