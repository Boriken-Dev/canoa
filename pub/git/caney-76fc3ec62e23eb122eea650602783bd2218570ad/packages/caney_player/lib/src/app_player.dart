import 'package:caney/playback.dart';
import 'package:caney_core/links.dart';
import 'package:flutter/foundation.dart';

import 'platform.dart';
import 'player.dart';
import 'player_controls.dart';
import 'stand_in_override.dart';
import 'values.dart';

/// One video or sound player over this platform's engine.
abstract interface class AppPlayer implements PlayerControls {
  /// This platform's. A way that shows nothing for [patience] has failed, where the way says no other. The player goes up a size
  /// only with [aheadToRise] in hand: a server may make a piece only once it is asked for, so a slow first byte is not taken
  /// for a slow link.
  factory AppPlayer({
    Duration patience = const Duration(seconds: 15),
    Duration aheadToRise = const Duration(seconds: 10),
  }) {
    final stand = standInPlayer;
    if (stand != null) return stand();
    _checkNotInTest('AppPlayer()');
    return EnginePlayer(
      platformEngine(aheadToRise: aheadToRise),
      patience: patience,
    );
  }

  /// Whether this device plays [codecs] ('video/mp4; codecs="avc1.640028,mp4a.40.2"') in [packaging]. Unknown where no codecs
  /// are given.
  static Future<Plays> plays(Packaging packaging, String? codecs) {
    final stand = standInPlays;
    if (stand != null) return Future.value(stand(packaging, codecs));
    _checkNotInTest('AppPlayer.plays');
    return platformPlays(packaging, codecs);
  }

  /// What this platform's engine does with [packaging], for an app that asks its server for one or another.
  static PackagingUse use(Packaging packaging) {
    final stand = standInUse;
    if (stand != null) return stand(packaging);
    _checkNotInTest('AppPlayer.use');
    return platformUse(packaging);
  }

  /// Fetches what [packagings] are played with ahead of the first [open] that needs it, for an app that knows what is coming,
  /// and answers when that has come or failed to: in a browser the library of a list or of a manifest, each once. Elsewhere,
  /// under `flutter test`, and for a kind that needs none, there is nothing to fetch. It throws for no failure: the [open]
  /// that needs a library asks for it again.
  static Future<void> prepare(Iterable<Packaging> packagings) =>
      inTest ? Future.value() : platformPrepare(packagings);

  static void _checkNotInTest(String what) {
    if (inTest) {
      throw StateError(
        '$what does not run under flutter test: use StandInPlayer, from package:caney_player/testing.dart, and standIn',
      );
    }
  }

  /// Its picture, for every [PictureSurface]; the player makes and disposes it.
  PictureHost get host;

  /// Whether the picture of the way being tried is there, for an app that covers it while [state] is opening: a way may
  /// wait with it before it begins. True at the latest as the way begins, where an engine cannot tell earlier, so it
  /// serves on every engine. False from [open] on, as a way gives way to the next, after [close], and for sound alone.
  /// It stays true once the way plays. False again while a way that has not begun loads again, as after a move to
  /// another window.
  ValueListenable<bool> get pictureThere;

  /// The system's own player showing the picture on the whole screen, offered only where a page has no full screen of its
  /// own, so that `WindowFullscreen.of` answers null: an iPhone's browser. Null: not offered, as everywhere else and until
  /// there is a picture it can take. False: offered. True: it shows. It draws the picture alone: subtitles that an app
  /// draws from [subtitles] are not seen in it. It is left at [close] and [dispose], and when no way is left.
  ValueListenable<bool?> get pictureFullscreen;

  /// Asks for [pictureFullscreen], or to leave it; nothing where it is not offered. Call it in the press itself. The
  /// system may refuse: the value then stays.
  void requestPictureFullscreen(bool on);

  /// Plays the first of [ways] that plays, in place of what is open. Completes with it once it shows or is heard ([paused]: once
  /// it stands at [start]); with null when none is left, or when another [open], a [close] or a [dispose] took its place. It
  /// throws for no way that fails: [PlayerState.failures] says why. [start] null: a live item's newest, any other's beginning.
  /// It begins with the tracks that [sound] and [subtitles] name, so that none is heard or read before them; [subtitles] null:
  /// none. [linkBitsPerSecond] is the link to begin with, where the app knows it.
  ///
  /// [beginAtBitsPerSecond] is the size to begin with where nothing is known of the link, for a first start: the largest
  /// one whose bit rate, as the list or manifest states it, is not above this, else the smallest. Sizes change from
  /// there as ever. [linkBitsPerSecond], and what this player has measured of the way's origin ([linkTo]), win over it.
  /// A way with no sizes takes no notice.
  Future<PlayerWay?> open(
    List<PlayerWay> ways, {
    Duration? start,
    bool paused = false,
    bool hasPicture = true,
    TrackChoice? sound,
    TrackChoice? subtitles,
    int? linkBitsPerSecond,
    int? beginAtBitsPerSecond,
  });

  /// Of what plays now, only what the engine knows, in no language.
  Future<Map<PlayerDetail, String>> details();

  /// What this player has measured of the link to [address]'s origin across all ways it has opened; lives on as ways
  /// close. Until a piece came, what the browser timed of the page's own files from there, where they say enough. Null
  /// until known and off the web; `file` and `stream` add nothing to it.
  PlayerLink? linkTo(Uri address);

  /// Lets the stream go, and keeps the player.
  Future<void> close();

  /// Twice does nothing.
  Future<void> dispose();
}
