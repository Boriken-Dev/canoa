# caney

[![Version](https://img.shields.io/badge/version-0.0.0--alpha.0-blue.svg)](https://github.com/Boriken-Dev/caney/blob/main/CHANGELOG.md#unreleased)
[![Flutter](https://img.shields.io/badge/flutter-main%203.51.0--1.0.pre--291-blue.svg)](https://github.com/Boriken-Dev/caney/blob/main/tool/flutter.lock)
[![License: MPL-2.0](https://img.shields.io/badge/license-MPL--2.0-blue.svg)](https://github.com/Boriken-Dev/caney/blob/main/LICENSE)
[![Docs](https://img.shields.io/badge/docs-latest-blue.svg)](https://boriken-dev.github.io/caney/)
[![CI](https://img.shields.io/github/actions/workflow/status/Boriken-Dev/caney/test.yml)](https://github.com/Boriken-Dev/caney/actions/workflows/test.yml)

caney is the shared Flutter app framework of Boriken Dev. **One call opens a window of your app: a native window on the desktop, and
on the web a browser window that is another view of the same running app, with the same state and connections and no second
copy.** A browser that cannot do that gets a second copy of the app at a URL instead, behind one setting.

## Features

- **Windows on the desktop** — `AppWindows.open` over Flutter's multi-window API on Windows, Linux and macOS, with the main window
  either the stock runner's view or one the app makes.
- **Windows on the web** — `window.open` and `app.addView`, so typing, IME composition, Enter, Tab, shortcuts and focus work in the
  new window as they do in the page, in Chrome, Edge and Chromium; a blocked pop-up opens nothing and the caller shows the content inline.
- **A fallback** — a second copy of the app told what to show by its address (`WindowLaunch`) and reached over a `WindowLink`, or a
  window a host owns, such as a browser extension's, over a `WindowBackend`.
- **One file at risk** — Flutter's windowing API is experimental and marked `@internal`: a single file of this package imports it,
  and a test fails when another one does.

## Installation

caney needs Flutter `main` at or after the commit `tool/flutter.lock` names, with windowing on (`flutter config --enable-windowing`
or `FLUTTER_WINDOWING=true`): the windowing API is not in stable Flutter. It is not published; depend on a commit:

```yaml
dependencies:
  caney:
    git:
      url: https://github.com/Boriken-Dev/caney.git
      ref: <commit>
```

A web build starts the engine in multi-view mode with the bootstrap in `tool/web/flutter_bootstrap.js`: copy it to the app's
`web/` folder.

## Quick start

```dart
import 'package:caney/caney.dart';
import 'package:flutter/widgets.dart';

void main() => WindowsHost.run(const MyApp());

// In a click handler: nothing may be awaited before open, or a browser blocks the pop-up.
void openRun(BuildContext context, String id) {
  final handle = AppWindows.of(context).open(
    WindowRequest(
      kind: 'run',
      title: 'Run $id',
      size: const Size(960, 720),
      location: Uri(path: '/runs/$id'), // only a second copy of the app uses this
      builder: (_) => RunView(id: id),
    ),
  );
  if (handle == null) {
    // Show the run in the page itself: AppWindows.of(context).lastRefusal says why.
  }
}
```

## API overview

| Name | Purpose |
| --- | --- |
| `AppWindows` | Opens windows (`open`), lists them, and says why one did not open (`lastRefusal`) |
| `WindowRequest`, `WindowPlacement` | What a window shows and where: `auto`, `window`, `tab` or `inline` |
| `AppWindowHandle` | A window that opened: title, size, `activate`, `close`, `closed` |
| `WindowsHost` | `wrap` an app with its windows, or `run` it, in a browser too |
| `WebWindowMode` | `views` (one app, several views), `copies` (the fallback) or `auto` |
| `WebWindowingOwner` | The windowing owner a browser installs; Flutter has none for the web |
| `WindowLaunch`, `WindowLink`, `WindowCopy` | What a second copy of the app is told, the channel to its opener, and the copy's side |
| `WindowBackend`, `BackendWindows` | Windows a host owns, such as a browser extension's worker |

`AGENTS.md` has the signatures, defaults and the gotchas.

## Development

The Flutter SDK is the commit in `tool/flutter.lock` (Boriken-Dev/flutter mirrors Flutter main):

```bash
flutter pub get
dart format --output=none --set-exit-if-changed .
flutter analyze --fatal-infos
flutter test
```

The browser test builds `tool/browser_test/app` for the web and drives Chromium headless over the DevTools protocol, typing,
composing and pressing keys in a window that is another view of the app:

```bash
cd tool/browser_test/app && flutter build web --release --no-web-resources-cdn
cd .. && CANEY_BROWSER=path/to/chromium CANEY_PAGE=app/build/web node popup_view.mjs
```

`docs/upstream/` holds the engine change that would make the shims in `lib/src/windows/web_views.dart` unnecessary, ready to send.

### Releasing

This project follows [Semantic Versioning](https://semver.org/) and keeps a
[`CHANGELOG.md`](CHANGELOG.md). Pushing a tag matching `v*` triggers the release workflow: test gate → build (checking the tag
names the version built) → a strict docs build as a gate → GitHub release → publish. The release workflow never deploys the docs
site itself: for a final release its last job dispatches the docs workflow at the tag, which owns every Pages deploy.

## License

MPL-2.0 — see [LICENSE](LICENSE).
