# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- `AppPlayer`: the ways to get an item, tried in order, with what failed and why; position, buffered and seekable stretches, how long a picture has stood still (also one whose place moves on with nothing to show), subtitle lines as plain text, tracks, sizes and the details of what plays.
- The browser's engines: its own element for a `file` or a `stream`, hls.js 1.7.5 for HLS and dash.js 5.3.0 for DASH, both carried in the package and fetched from the app's own files when first needed. A live list in parts that stands is read in whole pieces from then on.
- `package:caney_player/testing.dart`: `StandInPlayer`, and `standIn`, which returns the function that takes it away.
- The licences of hls.js and dash.js are on an app's licence page.
- Off the web every way is `unsupported`: there is no engine there yet.
- `PlayerWay.liveEdge`: how far behind the newest a live list or manifest is played in a browser, and how fast it catches up.
