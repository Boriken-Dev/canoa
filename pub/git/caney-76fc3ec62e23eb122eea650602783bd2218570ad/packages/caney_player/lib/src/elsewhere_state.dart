import 'values.dart';

enum ElsewherePresence { present, away, gone }

/// One observation from the device. [age] is its age when the app received it.
final class ElsewhereState {
  const ElsewhereState({
    this.phase = PlayerPhase.idle,
    this.item,
    this.order,
    this.position,
    this.age = Duration.zero,
    this.length,
    this.isLive = false,
    this.liveRange,
    this.liveMoves = true,
    this.behind,
    this.shownAt,
    this.speed = 1,
    this.volume = 1,
    this.muted = false,
    this.tracks = const [],
    this.sizes = const [],
    this.size,
    this.held = false,
    this.can = const {},
    this.inHandsOf,
    this.reason,
  }) : presence = ElsewherePresence.present,
       assert(speed > 0 && speed < double.infinity),
       assert(volume >= 0 && volume <= 1);

  const ElsewhereState.away(String? reason)
    : this._absent(ElsewherePresence.away, reason);

  const ElsewhereState.gone(String reason)
    : this._absent(ElsewherePresence.gone, reason);

  const ElsewhereState._absent(this.presence, this.reason)
    : phase = PlayerPhase.idle,
      item = null,
      order = null,
      position = null,
      age = Duration.zero,
      length = null,
      isLive = false,
      liveRange = null,
      liveMoves = true,
      behind = null,
      shownAt = null,
      speed = 1,
      volume = 1,
      muted = false,
      tracks = const [],
      sizes = const [],
      size = null,
      held = false,
      can = const {},
      inHandsOf = null;

  final PlayerPhase phase;

  /// The app's own id of the item this is about, compared by `==`. Null where [phase] is idle: the one it had.
  /// Null with anything on: somebody else's.
  final Object? item;

  /// A number that grows from one state to the next, where the host's link sends one. A lower one is passed over.
  final int? order;

  /// From the item's own beginning. Null when the device gives no place.
  final Duration? position;
  final Duration age;
  final Duration? length;
  final bool isLive;
  final PlayerStretch? liveRange;

  /// Whether the oldest of [liveRange] moves on with its newest: false for a recording still being made.
  final bool liveMoves;
  final Duration? behind;
  final DateTime? shownAt;
  final double speed, volume;
  final bool muted;
  final List<PlayerTrack> tracks;
  final List<PlayerSize> sizes;
  final PlayerSize? size;
  final bool held;
  final Set<PlayerAction> can;

  /// The host's label for the person or device holding the session, if given.
  final String? inHandsOf;
  final ElsewherePresence presence;

  /// The host's words: why it is away or gone, or why it failed.
  final String? reason;
}

/// Where an item is, by all that is known of it, for playing it somewhere else.
final class PlaybackPlace {
  const PlaybackPlace({
    this.position,
    this.isLive = false,
    this.behind,
    this.shownAt,
  });

  /// From the item's own beginning.
  final Duration? position;
  final bool isLive;

  /// How far behind the newest, of a live item: what another player can go by.
  final Duration? behind;

  /// The time of day of the picture.
  final DateTime? shownAt;

  @override
  String toString() =>
      'PlaybackPlace(position: $position, isLive: $isLive, behind: $behind, shownAt: $shownAt)';
}
