/// For an app's own tests: a player whose every value a test sets, and no engine.
library;

import 'dart:async';

import 'package:caney/playback.dart';
import 'package:caney_core/links.dart';
import 'package:flutter/foundation.dart';

import 'src/app_player.dart';
import 'src/elsewhere_command.dart';
import 'src/elsewhere_player.dart';
import 'src/elsewhere_state.dart';
import 'src/platform.dart';
import 'src/stand_in_override.dart';
import 'src/values.dart';

/// Drives an [ElsewherePlayer] with a test's states and answers.
final class ScriptedElsewhere {
  ScriptedElsewhere() {
    player = ElsewherePlayer(
      states: _states.stream,
      take: (command) {
        asked.add(command);
        return take(command);
      },
    );
  }

  final _states = StreamController<ElsewhereState>(sync: true);
  late final ElsewherePlayer player;
  final List<ElsewhereCommand> asked = [];
  FutureOr<bool> Function(ElsewhereCommand) take = (_) => true;

  void show(ElsewhereState state) => _states.add(state);

  Future<void> dispose() async {
    await player.dispose();
    await _states.close();
  }
}

/// A player whose every value a test sets, and that keeps what was asked of it. It plays nothing and loads no engine.
final class StandInPlayer implements AppPlayer {
  /// What was asked of it, in order: the call's name, then what it was given ("seek 0:00:05.000000", "open film.mp4").
  final List<String> asked = [];

  @override
  final PictureHost host = PictureHost(
    TexturePicture(ValueNotifier<TextureFrame?>(null)),
  );

  final _state = ValueNotifier(
    // What a player offers with nothing open.
    const PlayerState(
      can: {PlayerAction.speed, PlayerAction.volume, PlayerAction.mute},
    ),
  );
  final _position = ValueNotifier(Duration.zero);
  final _buffered = ValueNotifier<PlayerStretch?>(null);
  final _seekable = ValueNotifier<PlayerStretch?>(null);
  final _stoodStill = ValueNotifier(Duration.zero);
  final _subtitles = ValueNotifier<List<String>>(const []);
  final _pictureThere = ValueNotifier(false);
  final _pictureFullscreen = ValueNotifier<bool?>(null);

  /// What the reading of this moment answers; [at] sets it too.
  @override
  Duration positionNow = Duration.zero;

  /// What [open] completes with: the first of the ways when this is null.
  PlayerWay? opens;

  /// What [details] answers.
  Map<PlayerDetail, String> knows = const {};

  final _links = <String, PlayerLink>{};

  bool _disposed = false;

  void show(PlayerState state) => _state.value = state;
  void at(Duration position) => _position.value = positionNow = position;
  void read(PlayerStretch? stretch) => _buffered.value = stretch;
  void reaches(PlayerStretch? stretch) => _seekable.value = stretch;
  void stands(Duration still) => _stoodStill.value = still;
  void says(List<String> lines) => _subtitles.value = lines;
  void pictured(bool there) => _pictureThere.value = there;

  /// Sets what [pictureFullscreen] says.
  void fullscreened(bool? on) => _pictureFullscreen.value = on;

  /// Sets what [linkTo] answers for [address]'s origin; null clears it.
  void linkOf(Uri address, PlayerLink? link) {
    final origin = originKey(address);
    if (origin == null) return;
    if (link == null) {
      _links.remove(origin);
    } else {
      _links[origin] = link;
    }
  }

  @override
  ValueListenable<bool> get pictureThere => _pictureThere;
  @override
  ValueListenable<bool?> get pictureFullscreen => _pictureFullscreen;
  @override
  void requestPictureFullscreen(bool on) =>
      asked.add('requestPictureFullscreen $on');
  @override
  ValueListenable<PlayerState> get state => _state;
  @override
  ValueListenable<Duration> get position => _position;
  @override
  ValueListenable<PlayerStretch?> get buffered => _buffered;
  @override
  ValueListenable<PlayerStretch?> get seekable => _seekable;
  @override
  ValueListenable<Duration> get stoodStill => _stoodStill;
  @override
  ValueListenable<List<String>> get subtitles => _subtitles;

  @override
  Future<PlayerWay?> open(
    List<PlayerWay> ways, {
    Duration? start,
    bool paused = false,
    bool hasPicture = true,
    TrackChoice? sound,
    TrackChoice? subtitles,
    int? linkBitsPerSecond,
    int? beginAtBitsPerSecond,
  }) {
    asked.add(
      [
        'open',
        ...ways.map((way) => way.name),
        if (start != null) 'start $start',
        if (paused) 'paused',
        if (!hasPicture) 'no picture',
        if (sound != null) 'sound $sound',
        if (subtitles != null) 'subtitles $subtitles',
        if (linkBitsPerSecond != null) 'link $linkBitsPerSecond',
        if (beginAtBitsPerSecond != null) 'begin at $beginAtBitsPerSecond',
      ].join(' '),
    );
    return Future.value(opens ?? ways.firstOrNull);
  }

  Future<void> _asked(String what) {
    asked.add(what);
    return Future.value();
  }

  @override
  Future<void> play() => _asked('play');
  @override
  Future<void> pause() => _asked('pause');
  @override
  Future<void> seek(Duration to) => _asked('seek $to');
  @override
  Future<void> toNewest() => _asked('toNewest');
  @override
  Future<void> setMuted(bool muted) => _asked('setMuted $muted');
  @override
  Future<void> setSpeed(double speed) => _asked('setSpeed $speed');
  @override
  Future<void> setVolume(double volume) => _asked('setVolume $volume');
  @override
  Future<void> choose(PlayerTrack track) => _asked('choose ${track.id}');
  @override
  Future<void> withoutSubtitles() => _asked('withoutSubtitles');
  @override
  Future<void> hold(PlayerSize? size) => _asked('hold ${size?.id}');
  @override
  Future<void> hear() => _asked('hear');
  @override
  Future<Map<PlayerDetail, String>> details() {
    asked.add('details');
    return Future.value(knows);
  }

  @override
  PlayerLink? linkTo(Uri address) {
    final origin = originKey(address);
    return origin == null ? null : _links[origin];
  }

  @override
  Future<void> close() => _asked('close');

  @override
  Future<void> dispose() {
    if (_disposed) return Future.value();
    _disposed = true;
    asked.add('dispose');
    host.dispose();
    return Future.value();
  }
}

/// What `AppPlayer.plays`, `AppPlayer.use` and `AppPlayer()` answer until the returned function is called, which gives all
/// three back to the platform: `addTearDown(standIn(player: ...))`.
void Function() standIn({
  Plays Function(Packaging, String?)? plays,
  PackagingUse Function(Packaging)? use,
  AppPlayer Function()? player,
}) {
  standInPlays = plays;
  standInUse = use;
  standInPlayer = player;
  return () {
    standInPlays = null;
    standInUse = null;
    standInPlayer = null;
  };
}
