import 'dart:async';

import 'package:caney/playback.dart';
import 'package:caney_player/caney_player.dart';
import 'package:caney_player/src/engine.dart';
import 'package:flutter/foundation.dart';

/// An engine a test drives: it keeps what it was asked and reports what the test says.
final class FakeEngine implements PlayerEngine {
  FakeEngine({this.reach = HeaderReach.atOrigin});

  HeaderReach reach;

  /// Packagings it does not read.
  final Set<Packaging> cannot = {};

  /// Codecs it answers no to.
  final Set<String> noCodecs = {};

  final List<EngineRequest> opened = [];
  final List<String> asked = [];
  EngineReports? reports;
  final Map<String, String?> files = {};
  final List<(Uri, Map<String, String>)> read = [];
  int closed = 0;

  /// What the engine reads of the place this moment; null: it has no reading.
  @override
  Duration? positionNow;

  @override
  final ValueNotifier<bool?> pictureFullscreen = ValueNotifier(null);

  @override
  void requestPictureFullscreen(bool on) => asked.add('fullscreen $on');

  /// Ways `open` throws for, by name.
  final Set<String> throwing = {};
  Object? openError;

  /// Whether `close`, `plays`, `use`, `headerReach` or `readText` throws.
  bool throwOnClose = false;
  bool throwOnPlays = false;
  bool throwOnUse = false;
  bool throwOnHeaderReach = false;
  bool throwOnReadText = false;

  /// What an engine does inside `withoutSubtitles`, such as report.
  void Function()? whileWithoutSubtitles;

  /// The next `readText` answers with this, when a test completes it.
  Completer<String?>? reading;
  bool disposed = false;

  EngineRequest get request => opened.last;
  String get opening => request.way.name;

  @override
  final PlayerPicture picture = TexturePicture(
    ValueNotifier<TextureFrame?>(null),
  );

  @override
  PictureResume? get resume => null;

  @override
  Future<Plays> plays(Packaging packaging, String? codecs) {
    if (throwOnPlays) return Future.error(StateError('plays threw'));
    return Future.value(
      codecs == null
          ? Plays.unknown
          : noCodecs.contains(codecs)
          ? Plays.no
          : Plays.yes,
    );
  }

  @override
  PackagingUse use(Packaging packaging) {
    if (throwOnUse) throw StateError('use threw');
    return PackagingUse(reads: !cannot.contains(packaging));
  }

  @override
  HeaderReach headerReach(PlayerWay way) {
    if (throwOnHeaderReach) throw StateError('headerReach threw');
    return reach;
  }

  @override
  void open(EngineRequest request, EngineReports reports) {
    opened.add(request);
    this.reports = reports;
    if (openError case final error?) {
      openError = null;
      throw error;
    }
    if (throwing.contains(request.way.name)) throw StateError('no');
  }

  @override
  void play() => asked.add('play');
  @override
  void pause() => asked.add('pause');

  /// What an engine does inside `seek`, such as say where it came to.
  void Function()? whileSeeking;

  @override
  void seek(Duration to) {
    asked.add('seek ${to.inSeconds}');
    whileSeeking?.call();
  }

  @override
  void setSpeed(double speed) => asked.add('speed $speed');
  @override
  void setVolume(double volume) => asked.add('volume $volume');
  @override
  void setMuted(bool muted) => asked.add('muted $muted');
  @override
  void choose(PlayerTrack track) => asked.add('choose ${track.id}');
  @override
  void withoutSubtitles() {
    asked.add('withoutSubtitles');
    whileWithoutSubtitles?.call();
  }

  @override
  void hold(String? sizeId) => asked.add('hold $sizeId');
  @override
  void hear() => asked.add('hear');

  @override
  Future<Map<PlayerDetail, String>> details() =>
      Future.value({PlayerDetail.engine: 'fake'});

  @override
  Future<String?> readText(
    Uri address, {
    required Map<String, String> headers,
  }) {
    read.add((address, headers));
    if (throwOnReadText) return Future.error(StateError('readText threw'));
    final later = reading;
    reading = null;
    return later?.future ?? Future.value(files[address.toString()]);
  }

  @override
  void close() {
    closed++;
    if (throwOnClose) throw StateError('close threw');
  }

  @override
  void dispose() => disposed = true;
}
