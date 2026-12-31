# caney_player

One video and sound player over several engines, whose picture shows in any window of a [caney](https://github.com/Boriken-Dev/caney) app.
The app gives the ways to get an item, in the order it wants them tried; the player takes the first this device plays, says which, and goes
on to the next when one fails. The player itself has no page, no button and no text for a person.

Use `PlayerControls` for bars, menus and media keys. Read `PlayerState.can` to see which commands are available. `AppPlayer`
adds the picture and opens ways on this device. `ElsewherePlayer` takes states and commands for a device the app manages,
and `PlayMove` moves an item there and back. See [ELSEWHERE.md](ELSEWHERE.md) and the rest of the interface in `AGENTS.md`.
The button, the list of devices, what stands in the picture's place and a bar are in
`package:caney_player/elsewhere_widgets.dart`: [ELSEWHERE_WIDGETS.md](ELSEWHERE_WIDGETS.md).

**What plays today:** a web build. A `file` or a `stream` by the browser's own element, HLS by hls.js, DASH by dash.js. Everywhere else
every way is `unsupported`; the other engines are not written yet.

## Use

Name `caney` and `caney_player` by the same git url and `ref`:

```yaml
dependencies:
  caney:
    git:
      url: https://github.com/Boriken-Dev/caney.git
      ref: <commit>
  caney_player:
    git:
      url: https://github.com/Boriken-Dev/caney.git
      ref: <commit>
      path: packages/caney_player
```

```dart
final player = AppPlayer();
await player.open([
  PlayerWay(name: 'direct', address: film, packaging: Packaging.file, codecs: 'video/mp4; codecs="avc1.640028,mp4a.40.2"'),
  PlayerWay(name: 'converted', address: list, packaging: Packaging.hls, headers: {'Authorization': 'Bearer $ticket'}),
]);
PictureSurface(host: player.host);        // from package:caney/playback.dart, in any window
```

A live item may show its picture a moment before it begins. An app that covers the picture while a way opens uncovers it on
`pictureThere`, which every engine says at the latest as the way begins; for sound alone it stays false.

```dart
Stack(children: [
  PictureSurface(host: player.host),
  ValueListenableBuilder(
    valueListenable: player.pictureThere,
    builder: (context, there, _) => there ? const SizedBox.shrink() : const MyCover(),
  ),
]);
```

In a browser the first list or manifest waits for its library to be fetched. An app that knows one is coming has it fetched before:
`AppPlayer.prepare([Packaging.hls])`. Elsewhere that does nothing.

In an app's own tests, `package:caney_player/testing.dart` has `StandInPlayer` and `standIn`: under `flutter test` `AppPlayer()` throws
unless `standIn` answers for it. It returns the function that takes it away: `addTearDown(standIn(player: StandInPlayer.new));`.

## The web

- **The media's server** answers with CORS headers: the scripts fetch every list and piece, and ask first (`OPTIONS`) where a way has headers.
- **Headers.** An element sends none, so a `file` or `stream` with headers is `unsupported`. A browser follows a redirect by itself and
  strips `Authorization` alone, so a list or manifest with any other header is `unsupported` unless its way says `allAtOrigin`.
- **Subtitle files** the player asks for itself, with the way's headers at the way's origin and without them anywhere else. Where those
  include one other than `Authorization`, a file that answers with any redirect is not read.
- **A file from another origin** plays, and the page cannot read its samples (no analyser, no capture): that is the browser's rule.
- **Sound before a press.** A browser that refuses it gets the item muted: `PlayerState.silenced`, and `hear()` inside the press.
- **Not offered:** captions inside the picture (CEA-608/708), and TTML subtitles that are pictures.

### Content security policy

Merge these sources into the page's policy. Replace `MEDIA_ORIGINS` with the origins that serve the item and its lists, manifests,
segments, keys, and subtitle files, including any redirect destinations. Include any clock server named by a DASH manifest in `connect-src`.

```csp
script-src 'self';
connect-src 'self' MEDIA_ORIGINS;
media-src 'self' blob: data: MEDIA_ORIGINS;
worker-src 'self' blob:;
style-src-elem 'self' 'unsafe-inline';
```

The app serves both scripts from its own origin. Both libraries feed the video through `blob:` URLs, which `PictureHost` also uses
for its silent capability check. hls.js uses `data:` for subtitle tracks and `blob:` for its worker. dash.js inserts a `<style>` element.
If the page sets `script-src-elem`, allow `'self'` there for the player scripts. With caney's policy, add `media-src` and the media origins
to `connect-src`. A page also needs the sources required by its own code and Flutter renderer.

## The two scripts

In a web build they are the app's own files, fetched when a player first needs one, never from another host. No other platform's build
has them. Each script is the published file, unchanged; its source map is not carried.

Their licences are on an app's licence page, under `hls.js` and `dash.js`, with no code in the app and on every platform. For that each
licence file has one line with that name and a blank one above the published text. Below it, added here: in `hls/LICENSE` the Apache
License 2.0 in full, in `dash/dash.mediaplayer.min.js.LICENSE.txt` the full text of each licence it names, and in both every library
inside the script, with its version and its licence.

| File under `assets/` | From | Version | SHA-256 | Licence |
| --- | --- | --- | --- | --- |
| `hls/hls.min.js` | [hls.js](https://github.com/video-dev/hls.js), npm `hls.js`, `dist/hls.min.js` (the full build) | 1.7.5 | `99a4302fc2142d36c221ab34a88a0804efe1f4670b4420da8e2a712f4f77d85a` | Apache-2.0, `hls/LICENSE` |
| `dash/dash.mediaplayer.min.js` | [dash.js](https://github.com/Dash-Industry-Forum/dash.js), npm `dashjs`, `dist/modern/umd/` | 5.3.0 | `24808a7292b58874e96abbc5f900430d350aea0d1177c2c235ee595ee3751964` | BSD-3-Clause, `dash/LICENSE.md` |

A new version replaces the file and its licence (with the name's line above it, and the full texts and the libraries below it again),
the version and hash here, and passes the browser tests.

**The libraries inside a script** are listed from its published npm package and the `package-lock.json` at the project's tag of that
version:

1. Read the source map beside the script (`dist/hls.min.js.map`, `dist/modern/umd/dash.mediaplayer.min.js.map`). Each `node_modules/`
   path in its `sources` is a package, at the version the lock has for that path. dash.js's sources under `../src` are of `@svta`
   packages: match each to a package's files by its `sourcesContent`. A locked package with no code there is not listed.
2. The map does not name all of it. Add a package that a source, or a bundled package's own file, imports and no source is named after
   (`@svta/cml-utils` in hls.js), and the code a build tool writes into the script under no source (Babel's helpers in hls.js, webpack's
   loader in dash.js).
3. Fetch each package at that version, check it against the lock's `integrity`, and copy its licence and notice files as they are; a
   text that several share is written once. A package with no such file may have the text in its README.
4. Search the projects' own sources in the map for other people's notices ("Copyright", "adapted from", "ported from", "from http")
   and give those too.
5. Every licence here asks for its notice and no more (MIT, ISC, BSD, Apache-2.0, W3C, CC0, and notes that only give the code away).
   One that asks for more, a copyleft one, is not added before somebody has decided about it.

## Tests

```sh
flutter test                                        # the player's logic and the stand-in, no browser
dart tool/browser_tests.dart -- flutter test --platform chrome test/*_web_test.dart
```

The second makes its media with ffmpeg (`CANEY_PLAYER_FFMPEG`, else the one on the path; with none the tests skip and say so), serves it on
127.0.0.1 and lets the test's Chrome sound without a press, with nothing through the speakers.
`CHROME_EXECUTABLE` names another Chromium browser to run them in, such as Edge's `msedge.exe`.

The media-engine tests have run headless on Windows 11 (Arm64) in:

- Chrome 159.0.8154.113
- Edge 159.0.4402.78

Firefox 162.0 ran the media-engine tests three times. `flutter test` does not drive it, so the file was built as a page
(`flutter build web --debug`) and driven over WebDriver BiDi, with autoplay allowed. No script for that is in the package.

**Not run in:** Safari, any browser on Linux, macOS, Android, iOS or a television, and any browser with a window on a screen.
