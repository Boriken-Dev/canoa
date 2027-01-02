# caney_player

One video and sound player over several engines, whose picture shows in any window through `package:caney/playback.dart`. The app gives
the ways to get an item, in the order it wants them tried; the player takes the first this device plays, says which, and goes on to the
next when one fails. The player itself has no page, no button and no text for a person.

| engine | where | by |
| --- | --- | --- |
| libmpv | Windows, Linux, macOS | `media_kit`, with libmpv from `packages/caney_libmpv` on Windows |
| the system's | Android, iOS | `video_player_android`, `video_player_avfoundation` |
| the browser's element | web, for a file | `package:web` |
| hls.js (the full build: the light one is silent where a list has its sound apart), dash.js | web, for a list or a manifest | pinned text, loaded when first needed, or ahead by `AppPlayer.prepare` |

**Only the web's two rows are here yet:** everywhere else every way is `unsupported`.

The engines are the package's own: none of their types is in this interface, and no app names one.

An app names `caney` and `caney_player` by the same git url and `ref`, the second with `path: packages/caney_player`; with two refs pub finds two
caneys. It shows the picture with `PictureSurface(host: player.host)`.

Playing on a device elsewhere (`ElsewherePlayer`, `PlayMove`, their test double) is in [ELSEWHERE.md](ELSEWHERE.md).
What a person sees of it (button, list, picture's place, bar) is `elsewhere_widgets.dart`, in [ELSEWHERE_WIDGETS.md](ELSEWHERE_WIDGETS.md).

## `package:caney_player/caney_player.dart`

```dart
abstract interface class AppPlayer implements PlayerControls {
  /// This platform's. A way that shows nothing for [patience] has failed, where the way says no other (see "A live item's start"). The player goes up a size only with [aheadToRise] in hand: a server
  /// may make a piece only once it is asked for, so a slow first byte is not taken for a slow link.
  /// dash.js asks for more only when about 16 s are left in hand: with [aheadToRise] of 16 s or more a manifest may never go up a size.
  factory AppPlayer({Duration patience = const Duration(seconds: 15), Duration aheadToRise = const Duration(seconds: 10)});

  /// Whether this device plays [codecs] ('video/mp4; codecs="avc1.640028,mp4a.40.2"') in [packaging]. Unknown where no codecs are given.
  static Future<Plays> plays(Packaging packaging, String? codecs);
  /// What this platform's engine does with [packaging], for an app that asks its server for one or another.
  static PackagingUse use(Packaging packaging);
  /// Fetches what [packagings] are played with ahead of the first [open] that needs it, and answers when that has come or
  /// failed to: in a browser hls.js and dash.js, each once, and an [open] meanwhile waits for the same fetch. Elsewhere, under
  /// `flutter test`, and for `file` and `stream` there is nothing to fetch. It throws for no failure: the [open] that needs a
  /// library asks for it again.
  static Future<void> prepare(Iterable<Packaging> packagings);

  /// Its picture, for every [PictureSurface]; the player makes and disposes it. A browser's element that begins anew in another window goes on
  /// with the same way at the same place, playing or paused as it was, a live item at its newest.
  PictureHost get host;
  /// The picture of the way being tried is there, begun or not: for an app that covers it while [state] is opening. True at
  /// the latest as the way begins, where an engine cannot tell earlier. False from [open] on, as a way gives way to the next,
  /// after [close] and for sound alone; it stays true once the way plays. False again while a way that has not begun loads again.
  ValueListenable<bool> get pictureThere;
  /// The system's own full screen of the picture, where it is the only one: see "Full screen on an iPhone". Null: not offered;
  /// false: offered; true: it shows. The request is for the press itself, and does nothing where it is not offered.
  ValueListenable<bool?> get pictureFullscreen;
  void requestPictureFullscreen(bool on);

  /// Plays the first of [ways] that plays, in place of what is open. Completes with it once it plays, seen or heard ([paused]: once it stands
  /// at [start]); with null when none is left, or when another [open], a [close] or a [dispose] took its place. It throws for no way
  /// that fails: [PlayerState.failures] says why. [start] null: a live item's newest, any other's beginning. It begins with the
  /// tracks that [sound] and [subtitles] name, so that none is heard or read before them; [subtitles] null: none.
  Future<PlayerWay?> open(List<PlayerWay> ways, {Duration? start, bool paused = false, bool hasPicture = true,
      TrackChoice? sound, TrackChoice? subtitles,
      int? linkBitsPerSecond,                      // to begin with, where the app knows it
      int? beginAtBitsPerSecond});                 // the size to begin with where nothing is known: see "The size to begin with"
  Future<Map<PlayerDetail, String>> details();     // of what plays now, only what the engine knows, in no language: see below
  PlayerLink? linkTo(Uri address);                 // measured link to [address]'s origin across all ways opened; re-exported from caney_core/links.dart
  Future<void> close();                            // lets the stream go, and keeps the player
  Future<void> dispose();                          // twice does nothing
}

abstract interface class PlayerControls {
  ValueListenable<PlayerState> get state;          // changes when something happens
  ValueListenable<Duration> get position;          // about four times a second while it plays
  Duration get positionNow;                        // where it is this moment: see "The place this moment"
  ValueListenable<PlayerStretch?> get buffered;    // the unbroken stretch read around position
  ValueListenable<PlayerStretch?> get seekable;    // where seek can go, moving with live
  ValueListenable<Duration> get stoodStill;
  ValueListenable<List<String>> get subtitles;     // plain text
  Future<void> play();
  Future<void> pause();
  Future<void> seek(Duration to);                  // held within seekable; see "The place asked for"
  Future<void> toNewest();                         // live, to the end of seekable
  Future<void> setSpeed(double speed);
  Future<void> setVolume(double volume);           // 0 to 1
  Future<void> setMuted(bool muted);               // kept across ways and items, as volume is
  Future<void> choose(PlayerTrack track);
  Future<void> withoutSubtitles();
  Future<void> hold(PlayerSize? size);             // null: automatic again
  Future<void> hear();                             // the sound back where a browser plays without it ([PlayerState.silenced]);
                                                   // in the press itself. A player elsewhere: nothing
}

enum PlayerAction { play, pause, seek, toNewest, speed, volume, mute, track, withoutSubtitles, hold }

enum Packaging { file, hls, dash, stream }         // stream: one response that never ends
enum Plays { yes, no, unknown }
final class PackagingUse { final bool reads; final bool movesBetweenSizes; final bool readsParts; }   // parts: pieces had as they are made

/// One way to get an item. [toString] names it and its packaging, never the address or the headers.
final class PlayerWay {
  const PlayerWay({required this.name, required this.address, required this.packaging, this.codecs, this.headers = const {},
      this.allAtOrigin = false, this.subtitles = const [], this.patience, this.liveEdge});
  final String name;                               // the app's own, for its messages
  final Uri address;                               // http or https; anything else is unsupported
  final Packaging packaging;
  final String? codecs;
  final Map<String, String> headers;               // see "Headers"
  final bool allAtOrigin;                          // the app says that no list, piece, key or redirect leads elsewhere than [address]'s origin
  final List<SubtitleFile> subtitles;              // text beside the item: tracks like those inside it, after them
  final Duration? patience;                        // of this way alone: a conversion may begin later than a file
  final LiveEdge? liveEdge;                        // of a live list or manifest; null: the library's own ways
}
/// How near its newest a live item is kept: hls.js and dash.js in a browser; an engine with no say in it takes no notice.
/// A manifest that has one waits longer for a link that is gone before it gives up.
final class LiveEdge {                             // == by both
  const LiveEdge({this.behind, this.catchUp = 1});
  final Duration? behind;                          // null: as the list or manifest asks. With one, each time it stands it
                                                   // may be played a second further, never left more than four times this, or 1 s more
  final double catchUp;                            // the fastest it plays to get back (1.1); 1: never hurried
}
/// Subtitles in a file of their own, SubRip or WebVTT. [toString] as a way's. The player asks for [address] itself: see "Headers".
final class SubtitleFile {
  const SubtitleFile({required this.address, this.language, this.title});
  final Uri address;
  final String? language, title;
}
/// The first track of its kind that fits: at [place], else in [language] (BCP 47; "es" fits "es-MX"). None fits: the item's own default.
final class TrackChoice { const TrackChoice.at(int this.place); const TrackChoice.language(String this.language); }

final class PlayerState {                          // == by all
  final PlayerPhase phase;
  final PlayerWay? way;                            // the one that plays, or is tried now
  final Duration? length;                          // null: live, or not known yet ([isLive] tells)
  final bool isLive;
  final double speed, volume;
  final bool muted;                                // the person's choice
  final Set<TrackKind> choosing;                   // choices waiting for the device's state
  final Set<PlayerAction> can;                     // which commands have an effect now
  final bool silenced;                             // plays without its sound until [AppPlayer.hear]
  final List<PlayerTrack> tracks;
  final List<PlayerSize> sizes;                    // of this way; empty where the engine does not say
  final PlayerSize? size;                          // of [sizes], the one shown now
  final Size? pictureSize;                         // the picture's own, as it is shown (dart:ui); null: none yet, sound alone,
                                                   // or not said (a player elsewhere). A change of it alone is told
  final bool held;                                 // [AppPlayer.hold] chose it
  final int? bitsPerSecond;                        // the link as measured; null: not known
  final List<PlayerFailure> failures;              // since [AppPlayer.open], oldest first
}
enum PlayerPhase { idle, opening, playing, paused, waiting, ended, failed }

final class PlayerStretch { final Duration from, to; }
final class PlayerTrack {
  final String id;                                 // the engine's own, good for this [AppPlayer.open]
  final TrackKind kind;
  final int? place;                                // among those of its kind in the item, from 0; null: the engine cannot say, or it is a file beside it
  final String? language, title;
  final bool chosen;
}
enum TrackKind { sound, subtitles, picture }
final class PlayerSize { final String id; final int? width, height, bitsPerSecond; }   // in coded pixels, which need not be square
/// Numbers have a point ("29.97"), codecs their names as in [PlayerWay.codecs], a size is "1920x1080", [decodedBy] the decoder's own name.
enum PlayerDetail { pictureCodec, soundCodec, pictureSize, framesPerSecond, soundChannels, soundRate, decodedBy, droppedFrames, engine }

final class PlayerFailure {
  final PlayerWay? way;                            // null when there is no way here
  final PlayerProblem problem;
  final int? status;                               // HTTP's, where the engine tells it: 401, 404 and 503 want different things of an app
  final String detail;                             // the engine's words, with every header and every word that holds an address taken out
  final PlayerWay? next;                           // what is tried now; null: none is left
}
enum PlayerProblem {
  unsupported,                                     // this device does not play it, or may not ask for it so; it was not asked for
  refused,                                         // the server answered, and not with the item
  unreachable,                                     // no answer: no such name, no connection, a certificate that is not good, nothing within the patience
  broken,                                          // what came is not what it was said to be, or does not decode
  stalled,                                         // it played, and the engine gave up waiting for more
  scriptNotLoaded,                                 // a browser's: hls.js or dash.js did not come from the app's own files (or a policy
                                                   // of the page kept it out). The item was not asked for; the next open asks again
}
```

## `package:caney_player/testing.dart`

```dart
/// A player whose every value a test sets, and that keeps what was asked of it. It plays nothing and loads no engine.
final class StandInPlayer implements AppPlayer { final List<String> asked; void show(PlayerState state); void at(Duration position); Duration positionNow; void pictured(bool there); void fullscreened(bool? on); void linkOf(Uri address, PlayerLink? link); ... }
/// What [AppPlayer.plays], [AppPlayer.use] and [AppPlayer.new] answer until the returned function is called, which gives all three
/// back to the platform: `addTearDown(standIn(player: ...))`. It imports no test library, so what it sets lasts until that call.
void Function() standIn({Plays Function(Packaging, String?)? plays, PackagingUse Function(Packaging)? use, AppPlayer Function()? player});
```

Under `flutter test` `AppPlayer()` throws a `StateError` that names `StandInPlayer`, and `plays` and `use` do too, unless `standIn` answers for them. `prepare` does nothing there.

## What it promises

- **Which way.** A way whose packaging or codecs this device does not play is `unsupported` without being asked for; one with no codecs is
  tried. A way that fails before it showed anything gives its `start` to the next; one that fails later gives the position it had, where the next is
  no live item. A failure ends that way for this `open`; the app opens again to try it anew.
- **The size to begin with.** With nothing known of the link, hls.js begins at the smallest size and dash.js by a guess of its own.
  `beginAtBitsPerSecond` is what an app says for such a start: the largest size of that many bits a second or less, as the list or
  manifest states them (`BANDWIDTH`, `bandwidth`), else the smallest. Sizes change from there as ever. What is known of the link wins
  over it: `linkBitsPerSecond`, the estimate a way of the same `open` that played had, and what the player has measured of the way's
  origin (`linkTo`).
- **A place with nothing at it.** A way opened in a gap of its pieces, at the very end, or where a live item no longer keeps it shows at a
  place near that it has. A manifest passes over a missing piece then, as it does once it shows; a third in a row, of the picture or of the
  sound, ends the way.
- **Full screen on an iPhone.** A page there has no full screen of its own, so `WindowFullscreen.of` answers null; the system's player
  has one for the picture, `pictureFullscreen`. It is offered only there, once there is a picture. One button serves both:

  ```dart
  final window = WindowFullscreen.of(context);      // package:caney/windows.dart
  ListenableBuilder(
    listenable: Listenable.merge([window, player.pictureFullscreen]),
    builder: (context, _) {
      final on = window?.value ?? player.pictureFullscreen.value;
      if (on == null) return const SizedBox.shrink();                 // neither can
      return IconButton(
        tooltip: on ? 'Leave full screen' : 'Full screen',            // the app's words
        icon: Icon(on ? Icons.fullscreen_exit : Icons.fullscreen),
        onPressed: () => window != null ? window.request(!on) : player.requestPictureFullscreen(!on),
      );
    },
  );
  ```

  It shows the element alone, with the system's controls: nothing the app draws is in it, **subtitles from `subtitles` among them**.
  The person leaves by the system's button, which the value tells. It stays from way to way and from item to item, and is left at
  `close`, at `dispose` and when no way is left. Tried against a stand-in element in Chrome only, **not on an iPhone or in Safari**.
- **The place this moment.** `positionNow` is for what an app draws in time with the item, subtitles of its own or the word being said: read it each frame
  (a `Ticker`), nothing tells of it and it costs nothing unread. A browser's element is asked; an engine with no reading of its own, and a device
  elsewhere, count on from the last place with the speed while it plays. While nothing plays, stands or loads again it is `position`, or where a command out sends a device.
- **The place asked for.** After `seek` or `toNewest`, `position` and `positionNow` are that place (held within `seekable`) at once, so
  that a second skip starts from it, until the player says its own: one refused or limited shows what it came to. An opening way starts at
  the last seek it accepted, and so does the one after it.
- **While a way opens,** `position` is where it was asked to start (zero where nothing was, as for a live item's newest) and
  `PlayerState.length` is what an earlier way of the same `open` said: a second way takes neither away. Nothing is kept from one `open`
  to the next.
- **Loading again.** While an element loads its way again or HLS recovers from a media error, `position` keeps the last place it reported.
- **What standing still means.** `stoodStill` counts only a picture (or sound, with `hasPicture: false`) that had begun, and is the app's to act on: the
  player changes no way because of it. A picture stands also where its place moves on with nothing to show there, or with the engine seeking unasked
  (a library going after a live item's newest); sound alone goes by its place only.
  - In a browser, `hls` and `dash` can run out of picture while the sound goes on, and the element says nothing: its place goes on.
    Once it is half a second past what the element has read, `phase` is `waiting` and `stoodStill` counts, until the element has that
    place again. Nothing is paused. When it is over, `liveEdge.behind` grows as after any other stand. Not looked for in `file` and
    `stream`. Seen in Chrome; **not tried in Firefox or Safari**.
  - It counts in a hidden page too; counting starts again after a gap of two seconds or more (the machine slept). An engine
    that gives up says `stalled`.
- **A live list in parts that stands** is read by hls.js in whole pieces from then on: each part waits for a round trip of its own, so parts can
  come slower than they play on a link that carries the item. It is then some seconds further behind, and is no longer hurried to catch up. Not where
  the most `liveEdge` allows is under two whole pieces, nor for a list that names no part to come (`EXT-X-PRELOAD-HINT`).
  The next way opened on that player at the same origin (of the address the app gave) begins so, on the same terms, until ten minutes after one last stood.
- **A live item's start** in a browser may wait with its first picture showing: the state stays `opening`, `open` has not completed and `stoodStill`
  counts nothing. An app that covers the picture while a way opens uncovers it on `pictureThere`.
  - `stream`: it begins once about two seconds are in the element, at once if the stream has ended with less, or three seconds after its picture with
    what there is; the patience counts anew after that. Sound alone, as the element finds it or `hasPicture: false` says, does not wait; nor does `file`.
    A server sends such a stream in short fragments, a quarter of a second or so: Chrome shows the picture of a fragmented MP4 about one fragment
    late, so on a channel just tuned fragments of a second begin it most of a second later. Seen in Chrome only, headless on Windows.
  - `hls`: a list that names one piece when first read is begun once a later one is in the element, opened paused too; one that names more, or a
    way with `liveEdge.behind`, at once.
  - `dash`, segments sent whole: a live manifest that has less than its delay to show when it opens, as of a channel just tuned, is begun once
    that delay is in hand (`liveEdge.behind`, else what the manifest asks). dash.js reads the manifest again meanwhile once the element was told
    to play; where it was not (opened paused, or the browser refused), the player asks for it twice a second.
  - `dash`, segments in pieces (`availabilityTimeComplete="false"`): it begins once the picture is as far behind now as one piece's length, the
    latest a piece has come and 0.2 s, or its delay where that is less; one that has run a while is there already and begins at once. A piece's
    length is its segment's less `availabilityTimeOffset`. With a `liveEdge` whose `catchUp` is 1 it waits for the delay: nothing would bring
    it there later.
  - Both wait 5 s after the picture at the latest; the patience counts anew after that.
  - At a start, then, `behind` is the most that is waited for, not where it begins: the rest comes by playing slower.
  - A `pause` ends the wait, pressed in it or before the way knows that it has to wait: where there is a picture the way is there, paused,
    and `play` begins at once. A `seek` does not end it.
  - The element is told `play()` and paused again as the wait begins, and at a `play` in it, without sound or a report: a browser that gives
    sound to a press alone, element by element (WebKit), then starts it with sound where it would have without a wait.
- **What the link carries (`linkTo`).** One `LinkMeasure` per origin, kept in memory across all ways the player opens and kept as ways
  close; null off the web and until known, and `file` and `stream` add nothing to it. In a browser it reads finished
  media pieces from hls.js and
  dash.js, the parts of an HLS list in parts among them (hls.js asks only for parts the list names, not for the one it says is
  coming): no DASH segment asked for before its end or within the second after it (a low-latency manifest), and no lists, manifests, init segments or subtitles.
  Speed counts a piece from its first byte, as `PlayerState.bitsPerSecond` and the choice of size do, so that a server's time
  to make a piece is not taken for the link's; one that answers at once and then sends as it makes is. The lag keeps that
  time: nothing in a browser tells it apart. Pieces from the browser's cache are left out by
  `LinkMeasure`'s bound of 20 ms. Each piece is recorded under the origin it really came from (after any redirect): where a list or
  manifest on one server leads to pieces on another, `linkTo` answers for the pieces' origin and not for the list's own unless pieces
  came from it too.
  - **Before the first piece** it is what the browser timed (Resource Timing) of the page itself and of what the page loaded from that
    origin, by `linkFromLoads` of `caney_core`: an app served by the server it plays from knows its link at the first item. Null after a
    visit whose files came from the cache or a service worker, where a browser hides the sizes, and for another origin without
    `Timing-Allow-Origin`. A browser keeps some 250 entries, the first ones, which are the page's own. What an audio or
    video element fetched is left out. A measured piece always takes its place.
- **A DASH server** that answers at the first fragment of a channel just tuned, for this player to show it still, writes its
  manifest as [`DASH_SERVER.md`](DASH_SERVER.md) says.
- **A DASH init segment** is asked for once for each period and representation, and kept while the way is open, at most 50 of
  them. A server whose representation comes to have another one gives it in a period with a new `id`, as DASH has it.
- **The time of a live manifest** is what the manifest names, else the `Date` of the answer it came with, else the computer's own clock.
- **Cookies** of a browser's page go with what hls.js and dash.js ask of the page's own server, as with any request of the page.
- **A stream that fails** is asked about with `HEAD`, never opened a second time.
- **A live item** has `isLive`, a `position` on the item's own clock and `seekable` where the server keeps some of it. After a pause longer than the
  server keeps, `play` goes on at the oldest there is.
- **Subtitles.** Text is given in `subtitles`, on every engine, and never drawn into the picture, so that it is as large and as placed as the app wants
  it: plain text, a line an entry, without the marks, places and colours of WebVTT and ASS. Subtitles that are pictures are drawn by the engine,
  where it can; the list stays empty. Lines that do not come end no way; a file that did not is asked for again when it is
  chosen again.
- **The item alone.** What an HLS list says to insert into the item (its interstitials) is not played.
- **Tracks.** `choose` and `TrackChoice` do not change the way. A choice made in `open` holds for every way tried in it.
- **No cast button of the browser's.** The element is marked `disableremoteplayback`, so a browser lays none of its own over the picture.
- **The shape.** The picture has the size it is to be shown at: pixels that are not square, a turned film and a cropped one are reckoned in.
- **Headers** go to the origin of the way's address alone. The browser's engines ask for each piece themselves and hold to it; an element sends none, so a
  `file` or `stream` with headers is `unsupported` on the web. The other engines send them with whatever the way leads to: there a way with
  headers is `unsupported`, whatever its packaging, unless `allAtOrigin`. A subtitle file the player asks for itself, on every engine: with the way's
  headers at the way's origin, and without them anywhere else, whatever `allAtOrigin` says.
- **https is checked,** on every engine: a certificate nobody the system trusts has signed is `unreachable`, never a picture.
- **libmpv** reads http and https alone, with no configuration file, script or youtube-dl.
- **No address and no header** is in a `toString`, a failure's words or a log line: an address may carry a ticket.
- **Off its own platform nothing is loaded:** a desktop build has no `package:web` in it and a web build runs none of `media_kit`.

## What it leaves to the app

Pages, buttons and words; the order of the ways, and the size to ask a server for; signing in; trying an item again; the app's life in the
background (pause it there, but not while `PlayElsewhere.moving`: the pause goes to the device); now playing, media keys, keeping the screen on, which are caney's playback part, fed from `state`; and the button for full screen.
