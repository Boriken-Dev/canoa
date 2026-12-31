import 'dart:ui' show Size;

import 'package:caney/playback.dart';
import 'package:flutter/foundation.dart';

import 'values.dart';

/// How far the headers of a way go with an engine: not sent at all, sent to the way's origin alone, or sent with whatever the
/// way leads to.
enum HeaderReach { never, atOrigin, everywhere }

/// One way, as the player asks an engine to open it.
final class EngineRequest {
  const EngineRequest({
    required this.way,
    required this.start,
    this.carried = false,
    this.wholePieces = false,
    this.paused = false,
    this.hasPicture = true,
    this.sound,
    this.subtitles,
    this.linkBitsPerSecond,
    this.beginAtBitsPerSecond,
    this.speed = 1,
    this.volume = 1,
    this.muted = false,
  });

  final PlayerWay way;

  /// Null: a live item's newest, any other's beginning.
  final Duration? start;

  /// [start] is the place an earlier way had reached: a live item goes to its newest instead.
  final bool carried;

  /// A list in parts of this way's server has stood a short while ago: read it in whole pieces from its start, where it
  /// may be read so.
  final bool wholePieces;
  final bool paused, hasPicture;

  /// Null: the item's own.
  final TrackChoice? sound;

  /// Null: none.
  final TrackChoice? subtitles;
  final int? linkBitsPerSecond;

  /// The largest size to begin at, by its bit rate; null where the link is known, and where the app says none.
  final int? beginAtBitsPerSecond;
  final double speed, volume;
  final bool muted;
}

/// How the open way is going.
enum StreamPhase { playing, paused, waiting, ended }

/// What an engine knows of the open way. It reports the whole of it each time something changes.
final class EngineFacts {
  const EngineFacts({
    this.phase = StreamPhase.paused,
    this.length,
    this.isLive = false,
    this.silenced = false,
    this.tracks = const [],
    this.sizes = const [],
    this.size,
    this.pictureSize,
    this.held = false,
    this.bitsPerSecond,
  });

  final StreamPhase phase;
  final Duration? length;
  final bool isLive, silenced;
  final List<PlayerTrack> tracks;
  final List<PlayerSize> sizes;
  final PlayerSize? size;
  final Size? pictureSize;
  final bool held;
  final int? bitsPerSecond;
}

/// Where an engine says what happens to the way it was given. Reports made after the next `open`, `close` or `dispose` are
/// ignored.
abstract interface class EngineReports {
  /// The way shows or is heard, or, opened paused, stands where it was asked to.
  void shown();

  /// The way is over for good. [detail] may hold addresses: the player takes them out.
  void failed(PlayerProblem problem, {int? status, String detail = ''});

  void facts(EngineFacts facts);

  /// The way's picture is [there], begun or not: true at the latest just before [shown], which is when an engine that
  /// cannot tell earlier says it, and never for a way without a picture. False: one that had not begun is loading again.
  void pictured(bool there);

  /// The way has its picture and waits, [atMost] at most, before it begins: its patience counts anew after that wait.
  void holding(Duration atMost);

  /// A live list in parts has stood and is read in whole pieces: said again each time it stands so.
  void tookWholePieces();

  /// [blank]: there is nothing to show or hear at [position], or the engine is on its way there unasked.
  void position(Duration position, {bool blank = false});
  void buffered(PlayerStretch? stretch);
  void seekable(PlayerStretch? stretch);

  /// The lines of the engine's own chosen subtitles now.
  void subtitles(List<String> lines);

  /// A finished media piece fetched from [from]: [asked] when requested, [firstByte] when the first byte arrived,
  /// [lastByte] when the last arrived, and [bytes] its size. [serverWaited] is true where the server may have held the
  /// response rather than the link being slow.
  void piece({
    required Uri from,
    required DateTime asked,
    required DateTime firstByte,
    required DateTime lastByte,
    required int bytes,
    bool serverWaited = false,
  });
}

/// One engine: it opens one way at a time and reports. What to try, for how long and what next is the player's.
abstract interface class PlayerEngine {
  PlayerPicture get picture;

  /// Called by the picture's host after a move made a browser load the element again.
  PictureResume? get resume;

  Future<Plays> plays(Packaging packaging, String? codecs);
  PackagingUse use(Packaging packaging);
  HeaderReach headerReach(PlayerWay way);

  /// Where the open way is this moment, as the engine reads it; null where it has no reading, and the player counts on
  /// from the last [EngineReports.position].
  Duration? get positionNow;

  /// The system's own full screen of the picture: null where it is not offered now, else whether it shows.
  ValueListenable<bool?> get pictureFullscreen;

  /// Asks for it, or to leave it; called inside the person's press.
  void requestPictureFullscreen(bool on);

  void open(EngineRequest request, EngineReports reports);
  void play();
  void pause();
  void seek(Duration to);
  void setSpeed(double speed);
  void setVolume(double volume);
  void setMuted(bool muted);

  /// A track of this engine's, by its id.
  void choose(PlayerTrack track);
  void withoutSubtitles();

  /// Null: automatic.
  void hold(String? sizeId);

  /// Sound back; called inside the person's press.
  void hear();
  Future<Map<PlayerDetail, String>> details();

  /// A small text file, for subtitles beside an item; null where it cannot be had. [headers] go to [address]'s origin
  /// alone: none of them follows a redirect elsewhere, whatever a way says of its own addresses.
  Future<String?> readText(Uri address, {required Map<String, String> headers});

  /// Lets the stream go and keeps the engine.
  void close();
  void dispose();
}
