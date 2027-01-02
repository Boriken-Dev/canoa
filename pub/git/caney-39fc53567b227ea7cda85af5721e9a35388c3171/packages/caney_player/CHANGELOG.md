# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Changed

- Playing elsewhere, for an app already over `elsewhere_widgets.dart`:
  `connect` is `(device, item)`; `DeviceLink.load` and `MoveEndpoint.elsewhere`'s `load` take `{required bool replace}`, and
  send it to the host in place of anything read from `PlayDevice.inUse`; `feedsBoth` is `bool Function(PlayDevice device,
  T item)?`, not a `bool`. A `switch` over `MoveReason` names `inUse`.
- A host that finds somebody else on the device at the load answers `ElsewhereLoad.inUse()`: the person is asked on a page of
  the app's, and the load is asked again with `replace` true, or the move is cancelled. `PlayMove.there` takes `mayReplace` for
  it, and `MoveLoad.inUse` is its side of it. An app takes out a question of its own after a refused move.
- `PlayElsewhere.isElsewhere` is true only where there is no picture of the item here, also when nothing moves.
- `ElsewherePlace` offers to cancel a move under way, in the picture's place and in the line over a picture that stays.
- `ElsewhereButton` takes `size`, `iconSize`, `color`, `focusNode` and `autofocus`, as `ToolButton` does.
- Up and Down that come to "Play here" and "Stop there" from outside come to "Play here".
- Bars, menus and media keys can take `PlayerControls`. `AppPlayer` implements it and keeps picture and engine operations.
  Implementations and test doubles add `toNewest` and `setMuted`. Use `PlayerState.can` to show available commands and
  `PlayerState.muted` for the person's mute choice. Check `PlayerFailure.way` for null before reading a way's fields.
- `hear()` is on `PlayerControls`, as `silenced` is in the state they share; `ElsewherePlayer.hear` does nothing.
  Implementations of `PlayerControls` add it.
- A script of the player's that did not load is `PlayerProblem.scriptNotLoaded`, not `unreachable`. A `switch` over the
  problems names it.
- `TrackKind.picture` is new, so a `switch` over the kinds names it; so is `PlayerState.choosing`, the kinds whose choice is
  still waiting.

### Fixed

- In a browser, an HLS list or a DASH manifest whose picture runs out while its sound goes on is now seen to stand: `phase` is
  `waiting`, `stoodStill` counts and a live item's delay grows. The sound goes on. Before, the player said `playing`.
- `PlayElsewhere.openHere` opens an item that was stopped and chosen again at once, before the player had told of the stop.
- In a browser, the time a server takes to make an HLS piece before its first byte no longer lowers the speed the link is
  taken to have (`PlayerState.bitsPerSecond`, the size chosen), as it already did not for DASH.
- After `seek()` the position is the place asked for at once, not at the next tick, so that a second quick skip goes on from it.
- While a way opens, `position` is the start asked for, and a second way of the same item keeps the length the first one said.
- In a browser, `AppPlayer.plays` asks one kept element, not a new one for each question.
- A browser lays no cast button of its own over the picture: the element is marked `disableremoteplayback`.
- In a browser, a DASH manifest that gives its video no width or height no longer throws in a debug build.
- In a browser, a DASH way closed or loaded again while it waited for data no longer throws "Cannot set properties of null (setting 'playbackRate')" when the element next has enough.

### Added

- `package:caney_player/elsewhere_widgets.dart`: what a person sees of playing on another device. `ElsewhereButton`, the
  list of devices it opens, `ElsewherePlace` where the picture was, `ElsewhereBar` for `ShellFrame.dock`, `PlayElsewhere`,
  which runs the moves and opens the player here (`openHere`), takes up after a restart what a device still has (`takeUp`) and
  lets it go at signing out (`leave`),
  and `moveMessage`. `PlayElsewhere.over` takes a player of the app's own that is no `AppPlayer`. See `ELSEWHERE_WIDGETS.md`. The package now depends on `material_ui`.
- `MoveEndpoint.player` takes `has`, whether the player has an item now: a move then closes no other.
- `PlayerControls.positionNow`: where it is this moment, for what is drawn in time with it each frame. A browser's element is asked;
  elsewhere it is counted on from the last position with the speed while it plays. Implementations of `PlayerControls` add it.
- `ElsewherePlayer`: `PlayerControls` for a device that plays an item itself, from the states the app gives and a callback that
  takes its commands. It counts the place on, shows a command at once and says what became of each. `ScriptedElsewhere` in
  `testing.dart` drives it. See `ELSEWHERE.md`.
- `PlayMove`: moves an item to a device and back. The destination loads it paused. Going there from a player that can go
  on, that one stops only once the device says it plays: both are heard for a moment, and a device that fails changes
  nothing. Otherwise the source stops first. `MoveEndpoint.player` and `MoveEndpoint.elsewhere` are its two sides, ready
  made. `canCancel` says whether `cancel` would still take.
- `AppPlayer.pictureFullscreen` and `requestPictureFullscreen`: the system's own full screen of the picture where a page has
  none of its own, as on an iPhone. Subtitles that the app draws are not seen in it. `StandInPlayer.fullscreened` sets it.
  Implementations of `AppPlayer` add both.
- `open(beginAtBitsPerSecond:)`: the size a list or a manifest begins with where nothing is known of the link. What this
  player has measured of the way's origin now goes to the library where the app gives no `linkBitsPerSecond`.
  Implementations of `AppPlayer` add the parameter.
- `PlayerState.pictureSize`: the size of the picture shown, told when it alone changes.
- `AppPlayer`: the ways to get an item, tried in order, with what failed and why; position, buffered and seekable stretches, how long a picture has stood still (also one whose place moves on with nothing to show), subtitle lines as plain text, tracks, sizes and the details of what plays.
- The browser's engines: its own element for a `file` or a `stream`, hls.js 1.7.5 for HLS and dash.js 5.3.0 for DASH, both carried in the package and fetched from the app's own files when first needed. A live list in parts that stands is read in whole pieces from then on, and the next one opened at its origin on the same player begins so, until ten minutes after one last stood. dash.js asks for each init segment once.
- A live item in a browser begins once it has something in hand, its first picture showing meanwhile and its state `opening`: a `stream` about two seconds, an HLS list of one piece a later one, a DASH channel just tuned its delay, or, sent in pieces, enough to outlast the next one. A browser that gives sound to a press alone keeps it through that wait.
- `AppPlayer.pictureThere`: whether a way's picture is there though it may not have begun, for an app that covers it while opening; `StandInPlayer.pictured` sets it.
- `AppPlayer.prepare`: fetches ahead the library that lists or manifests are played with, so that the first one does not wait for it.
- `package:caney_player/testing.dart`: `StandInPlayer`, and `standIn`, which returns the function that takes it away.
- The licences of hls.js and dash.js are on an app's licence page.
- Off the web every way is `unsupported`: there is no engine there yet.
- `PlayerWay.liveEdge`: how far behind the newest a live list or manifest is played in a browser, and how fast it catches up.
- `AppPlayer.linkTo(Uri address)` (re-exporting `PlayerLink` from `package:caney_core/links.dart`): measured speed and lag per origin
  across all ways opened on the player, kept as ways close, fed from finished media pieces in hls.js (parts of a list in parts among them) and dash.js (null off the
  web and until known). In a browser it is known before the first piece where the page's own files came from that server and say
  enough. `StandInPlayer.linkOf` sets what `linkTo` answers in tests.
