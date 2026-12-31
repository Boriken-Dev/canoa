import 'dart:ui' show Size;

import 'package:flutter/foundation.dart';

/// How an item is wrapped. [stream] is one response that never ends.
enum Packaging { file, hls, dash, stream }

/// Whether a device plays something.
enum Plays { yes, no, unknown }

/// What this platform's engine does with a [Packaging].
@immutable
final class PackagingUse {
  const PackagingUse({
    required this.reads,
    this.movesBetweenSizes = false,
    this.readsParts = false,
  });

  /// Whether the engine plays it at all.
  final bool reads;

  /// Whether it changes size by itself as the link changes.
  final bool movesBetweenSizes;

  /// Whether it has pieces as they are made.
  final bool readsParts;

  @override
  bool operator ==(Object other) =>
      other is PackagingUse &&
      other.reads == reads &&
      other.movesBetweenSizes == movesBetweenSizes &&
      other.readsParts == readsParts;

  @override
  int get hashCode => Object.hash(reads, movesBetweenSizes, readsParts);

  @override
  String toString() =>
      'PackagingUse(reads: $reads, movesBetweenSizes: $movesBetweenSizes, readsParts: $readsParts)';
}

/// How near its newest a live item is kept, in a browser by hls.js or dash.js; an engine with no say in it takes no notice.
/// A way that has it also waits longer for a link that is gone before it gives up.
@immutable
final class LiveEdge {
  const LiveEdge({this.behind, this.catchUp = 1}) : assert(catchUp >= 1);

  /// How far behind the newest it is played; null: as the list or manifest asks. It takes the place of what the list asks
  /// for (`PART-HOLD-BACK`), and one shorter than that leaves too little in hand. With one, each time it stands it may be
  /// played a second further behind, and is never left more than four times this, or a second where that is more.
  final Duration? behind;

  /// The fastest it is played to get back there (1.1: a tenth faster); 1: never hurried.
  final double catchUp;

  @override
  bool operator ==(Object other) =>
      other is LiveEdge && other.behind == behind && other.catchUp == catchUp;

  @override
  int get hashCode => Object.hash(behind, catchUp);

  @override
  String toString() => 'LiveEdge(behind: $behind, catchUp: $catchUp)';
}

/// One way to get an item. [toString] names it and its packaging, never the address or the headers.
@immutable
final class PlayerWay {
  const PlayerWay({
    required this.name,
    required this.address,
    required this.packaging,
    this.codecs,
    this.headers = const {},
    this.allAtOrigin = false,
    this.subtitles = const [],
    this.patience,
    this.liveEdge,
  });

  /// The app's own name for it, for its messages.
  final String name;

  /// http or https; anything else is unsupported.
  final Uri address;
  final Packaging packaging;

  /// 'video/mp4; codecs="avc1.640028,mp4a.40.2"'; null: not known, and the way is tried.
  final String? codecs;

  /// Sent to the origin of [address] alone.
  final Map<String, String> headers;

  /// The app says that no list, piece, key or redirect leads elsewhere than [address]'s origin.
  final bool allAtOrigin;

  /// Text beside the item: tracks like those inside it, after them.
  final List<SubtitleFile> subtitles;

  /// Of this way alone: a conversion may begin later than a file.
  final Duration? patience;

  /// Of a live list or manifest; null: the library's own ways.
  final LiveEdge? liveEdge;

  @override
  bool operator ==(Object other) =>
      other is PlayerWay &&
      other.name == name &&
      other.address == address &&
      other.packaging == packaging &&
      other.codecs == codecs &&
      mapEquals(other.headers, headers) &&
      other.allAtOrigin == allAtOrigin &&
      listEquals(other.subtitles, subtitles) &&
      other.patience == patience &&
      other.liveEdge == liveEdge;

  @override
  int get hashCode => Object.hash(
    name,
    address,
    packaging,
    codecs,
    Object.hashAllUnordered(headers.keys),
    allAtOrigin,
    Object.hashAll(subtitles),
    patience,
    liveEdge,
  );

  @override
  String toString() => 'PlayerWay($name, ${packaging.name})';
}

/// Subtitles in a file of their own, SubRip or WebVTT. [toString] never gives the address.
@immutable
final class SubtitleFile {
  const SubtitleFile({required this.address, this.language, this.title});

  /// The player asks for it itself.
  final Uri address;
  final String? language, title;

  @override
  bool operator ==(Object other) =>
      other is SubtitleFile &&
      other.address == address &&
      other.language == language &&
      other.title == title;

  @override
  int get hashCode => Object.hash(address, language, title);

  @override
  String toString() => 'SubtitleFile(${language ?? ''})';
}

/// Which track of its kind: the one at a place, or the first in a language.
@immutable
final class TrackChoice {
  const TrackChoice.at(int this.place) : language = null;
  const TrackChoice.language(String this.language) : place = null;

  final int? place;

  /// BCP 47; "es" fits "es-MX".
  final String? language;

  /// Whether a track of this place and language is the one wanted.
  bool fits({int? place, String? language}) {
    if (this.place != null) return place == this.place;
    final wanted = this.language!.toLowerCase();
    final have = language?.toLowerCase();
    return have != null && (have == wanted || have.startsWith('$wanted-'));
  }

  @override
  bool operator ==(Object other) =>
      other is TrackChoice &&
      other.place == place &&
      other.language == language;

  @override
  int get hashCode => Object.hash(place, language);

  @override
  String toString() => place != null
      ? 'TrackChoice.at($place)'
      : 'TrackChoice.language($language)';
}

/// What the player is doing.
enum PlayerPhase { idle, opening, playing, paused, waiting, ended, failed }

/// A command of `PlayerControls`.
enum PlayerAction {
  play,
  pause,
  seek,
  toNewest,
  speed,
  volume,
  mute,
  track,
  withoutSubtitles,
  hold,
}

/// Everything of the player that changes when something happens. Equal by all.
@immutable
final class PlayerState {
  const PlayerState({
    this.phase = PlayerPhase.idle,
    this.way,
    this.length,
    this.isLive = false,
    this.speed = 1,
    this.volume = 1,
    this.silenced = false,
    this.muted = false,
    this.can = const {},
    this.choosing = const {},
    this.tracks = const [],
    this.sizes = const [],
    this.size,
    this.pictureSize,
    this.held = false,
    this.bitsPerSecond,
    this.failures = const [],
  });

  final PlayerPhase phase;

  /// The one that plays, or is tried now.
  final PlayerWay? way;

  /// Null: live, or not known yet ([isLive] tells).
  final Duration? length;
  final bool isLive;
  final double speed, volume;

  /// Plays without its sound until `AppPlayer.hear`.
  final bool silenced;

  /// The person's mute choice, independent of [volume] and [silenced].
  final bool muted;

  /// What has an effect now: a control for anything else is hidden or disabled.
  final Set<PlayerAction> can;

  /// Kinds with a choice waiting for the device's state.
  final Set<TrackKind> choosing;
  final List<PlayerTrack> tracks;

  /// Of this way; empty where the engine does not say.
  final List<PlayerSize> sizes;

  /// The one of [sizes] shown now.
  final PlayerSize? size;

  /// The size the picture has as it is shown, in its own pixels: square ones, a turned film turned. Null: no picture
  /// yet, sound alone, or a player that does not say.
  final Size? pictureSize;

  /// `AppPlayer.hold` chose it.
  final bool held;

  /// The link as measured; null: not known.
  final int? bitsPerSecond;

  /// Since `AppPlayer.open`, oldest first.
  final List<PlayerFailure> failures;

  @override
  bool operator ==(Object other) =>
      other is PlayerState &&
      other.phase == phase &&
      other.way == way &&
      other.length == length &&
      other.isLive == isLive &&
      other.speed == speed &&
      other.volume == volume &&
      other.silenced == silenced &&
      other.muted == muted &&
      setEquals(other.can, can) &&
      setEquals(other.choosing, choosing) &&
      listEquals(other.tracks, tracks) &&
      listEquals(other.sizes, sizes) &&
      other.size == size &&
      other.pictureSize == pictureSize &&
      other.held == held &&
      other.bitsPerSecond == bitsPerSecond &&
      listEquals(other.failures, failures);

  @override
  int get hashCode => Object.hash(
    phase,
    way,
    length,
    isLive,
    speed,
    volume,
    silenced,
    muted,
    Object.hashAllUnordered(can),
    Object.hashAllUnordered(choosing),
    Object.hashAll(tracks),
    Object.hashAll(sizes),
    size,
    pictureSize,
    held,
    bitsPerSecond,
    Object.hashAll(failures),
  );

  @override
  String toString() =>
      'PlayerState(${phase.name}, way: $way, length: $length, isLive: $isLive, speed: $speed, volume: $volume, '
      'silenced: $silenced, muted: $muted, can: $can, tracks: $tracks, sizes: $sizes, size: $size, '
      'pictureSize: $pictureSize, held: $held, bitsPerSecond: $bitsPerSecond, failures: $failures)';
}

/// A stretch of an item, from one place to another.
@immutable
final class PlayerStretch {
  const PlayerStretch(this.from, this.to);

  final Duration from, to;

  @override
  bool operator ==(Object other) =>
      other is PlayerStretch && other.from == from && other.to == to;

  @override
  int get hashCode => Object.hash(from, to);

  @override
  String toString() => 'PlayerStretch($from, $to)';
}

/// What a [PlayerTrack] carries.
enum TrackKind { sound, subtitles, picture }

/// One sound or subtitle track.
@immutable
final class PlayerTrack {
  const PlayerTrack({
    required this.id,
    required this.kind,
    this.place,
    this.language,
    this.title,
    this.chosen = false,
  });

  /// The engine's own, good for this `AppPlayer.open`.
  final String id;
  final TrackKind kind;

  /// Among those of its kind in the item, from 0; null: the engine cannot say, or it is a file beside it.
  final int? place;
  final String? language, title;
  final bool chosen;

  @override
  bool operator ==(Object other) =>
      other is PlayerTrack &&
      other.id == id &&
      other.kind == kind &&
      other.place == place &&
      other.language == language &&
      other.title == title &&
      other.chosen == chosen;

  @override
  int get hashCode => Object.hash(id, kind, place, language, title, chosen);

  @override
  String toString() =>
      'PlayerTrack(${kind.name} $id, place: $place, language: $language${chosen ? ', chosen' : ''})';
}

/// One size of a way, in coded pixels, which need not be square.
@immutable
final class PlayerSize {
  const PlayerSize({
    required this.id,
    this.width,
    this.height,
    this.bitsPerSecond,
  });

  final String id;
  final int? width, height, bitsPerSecond;

  @override
  bool operator ==(Object other) =>
      other is PlayerSize &&
      other.id == id &&
      other.width == width &&
      other.height == height &&
      other.bitsPerSecond == bitsPerSecond;

  @override
  int get hashCode => Object.hash(id, width, height, bitsPerSecond);

  @override
  String toString() =>
      'PlayerSize($id, ${width}x$height, $bitsPerSecond bit/s)';
}

/// What `AppPlayer.details` may say. Numbers have a point ("29.97"), a size is "1920x1080".
enum PlayerDetail {
  pictureCodec,
  soundCodec,
  pictureSize,
  framesPerSecond,
  soundChannels,
  soundRate,
  decodedBy,
  droppedFrames,
  engine,
}

/// Why a way failed.
enum PlayerProblem {
  /// This device does not play it, or may not ask for it so; it was not asked for.
  unsupported,

  /// The server answered, and not with the item.
  refused,

  /// No answer: no such name, no connection, a bad certificate, nothing within the patience.
  unreachable,

  /// What came is not what it was said to be, or does not decode.
  broken,

  /// It played, and the engine gave up waiting for more.
  stalled,

  /// A script the player needs, of the app's own files, did not load; the item was not asked for. A browser's alone.
  scriptNotLoaded,
}

/// One way that failed.
@immutable
final class PlayerFailure {
  const PlayerFailure({
    this.way,
    required this.problem,
    this.status,
    this.detail = '',
    this.next,
  });

  final PlayerWay? way;
  final PlayerProblem problem;

  /// HTTP's, where the engine tells it.
  final int? status;

  /// The engine's words, with every address and header taken out; or, with no [way], a host's.
  final String detail;

  /// What is tried now; null: none is left.
  final PlayerWay? next;

  @override
  bool operator ==(Object other) =>
      other is PlayerFailure &&
      other.way == way &&
      other.problem == problem &&
      other.status == status &&
      other.detail == detail &&
      other.next == next;

  @override
  int get hashCode => Object.hash(way, problem, status, detail, next);

  @override
  String toString() =>
      'PlayerFailure($way, ${problem.name}${status == null ? '' : ' $status'}, "$detail", next: $next)';
}
