# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Fixed

- In a browser, a DASH way closed or loaded again while it waited for data no longer throws "Cannot set properties of null (setting 'playbackRate')" when the element next has enough.

### Added

- `AppPlayer`: the ways to get an item, tried in order, with what failed and why; position, buffered and seekable stretches, how long a picture has stood still (also one whose place moves on with nothing to show), subtitle lines as plain text, tracks, sizes and the details of what plays.
- The browser's engines: its own element for a `file` or a `stream`, hls.js 1.7.5 for HLS and dash.js 5.3.0 for DASH, both carried in the package and fetched from the app's own files when first needed. A live list in parts that stands is read in whole pieces from then on, and the next one opened at its origin on the same player begins so, until ten minutes after one last stood. dash.js asks for each init segment once.
- A live item in a browser begins once it has something in hand, its first picture showing meanwhile and its state `opening`: a `stream` about two seconds, an HLS list of one piece a later one, a DASH channel just tuned its delay. A browser that gives sound to a press alone keeps it through that wait.
- `AppPlayer.pictureThere`: whether a way's picture is there though it may not have begun, for an app that covers it while opening; `StandInPlayer.pictured` sets it.
- `AppPlayer.prepare`: fetches ahead the library that lists or manifests are played with, so that the first one does not wait for it.
- `package:caney_player/testing.dart`: `StandInPlayer`, and `standIn`, which returns the function that takes it away.
- The licences of hls.js and dash.js are on an app's licence page.
- Off the web every way is `unsupported`: there is no engine there yet.
- `PlayerWay.liveEdge`: how far behind the newest a live list or manifest is played in a browser, and how fast it catches up.
- `AppPlayer.linkTo(Uri address)` (re-exporting `PlayerLink` from `package:caney_core/links.dart`): measured speed and lag per origin
  across all ways opened on the player, kept as ways close, fed from finished media pieces in hls.js (parts of a list in parts among them) and dash.js (null off the
  web, for `file` and `stream`, and until known). `StandInPlayer.linkOf` sets what `linkTo` answers in tests.
