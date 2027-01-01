import 'package:flutter/foundation.dart';

import 'values.dart';

/// What a bar, a menu, keys and the system's media keys need of a player, wherever it plays. Which commands have an effect
/// now is in [PlayerState.can]; the others do nothing.
abstract interface class PlayerControls {
  /// Changes when something happens, never as time passes.
  ValueListenable<PlayerState> get state;

  /// About four times a second while it plays.
  ValueListenable<Duration> get position;

  /// Where it is this moment, for what is drawn in time with it, each frame.
  /// Read as it is asked for: nothing tells of it.
  Duration get positionNow;

  /// The unbroken stretch read around [position]; null: the player does not say.
  ValueListenable<PlayerStretch?> get buffered;

  /// Where [seek] can go; it moves on with a live item. Null: nowhere.
  ValueListenable<PlayerStretch?> get seekable;

  /// How long a picture once shown has not moved, and was not paused; zero when it moves.
  /// Counting starts again when a look was missed.
  ValueListenable<Duration> get stoodStill;

  /// The lines of the chosen subtitles now, plain text, for the app to draw.
  ValueListenable<List<String>> get subtitles;

  Future<void> play();
  Future<void> pause();

  /// Held within [seekable]. [position] is the place asked for at once, until the player says its own: a seek refused or
  /// limited shows what it came to. An opening way starts at the last seek it accepted.
  Future<void> seek(Duration to);

  /// The newest of a live item.
  Future<void> toNewest();

  Future<void> setSpeed(double speed);

  /// 0 to 1.
  Future<void> setVolume(double volume);

  /// The person's own mute: it leaves the volume as it is, and lasts over ways and items.
  Future<void> setMuted(bool muted);

  /// Sound or subtitles inside what is open; another address is another `AppPlayer.open`.
  Future<void> choose(PlayerTrack track);
  Future<void> withoutSubtitles();

  /// One size of this way; null: automatic again.
  Future<void> hold(PlayerSize? size);

  /// Gives the sound back where a browser plays without it ([PlayerState.silenced]). Call it in the press itself. A player
  /// elsewhere has nothing to give back.
  Future<void> hear();
}
