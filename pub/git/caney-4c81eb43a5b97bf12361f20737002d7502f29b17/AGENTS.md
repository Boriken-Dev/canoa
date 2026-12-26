# caney: API header

The shared Flutter app framework of Boriken Dev: windows, a sign-in screen, the pieces of a shell, files and links from any window, a player's
picture in any window, notices, plots and a link between two running instances, in one package. Flutter `main` with windowing on; not on pub.dev, depend on
a git commit. `tool/flutter.lock` names the Flutter commit it is built and tested against.

This file is the index. Each part has a file of its own with every signature, default and rule: **read the one of the part you use before you use it.**

## A new app

`dart run "caney@{git: https://github.com/Boriken-Dev/caney.git}" create my_app`: a small whole app to change and delete from. `tool/new_app/AGENTS.md`.

## The parts

`package:caney/caney.dart` has everything but `testing.dart`; each library alone keeps the rest out of an app.

| Import `package:caney/` | What it gives | Read |
| --- | --- | --- |
| `windows.dart` | `WindowsHost`, `AppWindows`, `WindowRequest`, `AppWindowHandle`, `MainWindow`, `WindowPlaces`, `WindowFullscreen`, `CloseGuard`, `pageRouteInformationProvider` | `lib/src/windows/AGENTS.md` |
| `web.dart` | `servedBase`, `viewDocument`, `pageLink`, `browserLayoutStore`; how a browser page starts with windows (`caneyStart`) | `lib/src/windows/AGENTS.md`, "The web" |
| (files copied to the app's `web/`) | the first paint, the splash, the engine's files, the content security policy: `dart run caney:web` | `tool/web/AGENTS.md` |
| `sign_in.dart` | `SignInScreen` (data and callbacks), `SignInFlow` (over a `SignInBackend`), passkeys, backgrounds | `lib/src/sign_in/AGENTS.md` |
| `look.dart` | `LookTokens`: the colours, corners and density all of caney draws with | `lib/src/shell/AGENTS.md` |
| `shell.dart` | `ShellFrame`, `AppSection`, `SectionRail`, `ShellPanel`, `ShellLayout`, `fileLayoutStore`, `ShellRoutes`, `ShellBreakpoints`, `ShellLook`, `ShellWords`, `KeptAlive` | `lib/src/shell/AGENTS.md` |
| `shell.dart` | `TabStrip`, `ToolButton`, `ToolMenu`, `MenuArea`, `SplitPane`, `SidePane`, `ListDetail`, `showShellDialog`, `SegmentedChoice`, `ItemTable`, `SettingsGroup`, `EmptyState`, `CommandPalette`, `ShortcutTable`, `ShortcutSettings`, `EdgeBar`, `ShellNotices` | `lib/src/shell/PIECES.md` |
| `shell.dart` | `ItemTree`, `TreeRow`, `TreeController` | `lib/src/shell/TREE.md` |
| `links.dart`, `command_line.dart`, `qr.dart` | `AppLink`; `CommandLine`; `QrPicture` | `lib/src/shell/PIECES.md` |
| `plots.dart` | `IntensityGrid`, `SeriesPlot` | `lib/src/plots/AGENTS.md` |
| `window_files.dart` | `FileDropArea`, `FilePasteArea`, `clipboardFiles`, `clipboardText`, `copyText`, `pickFiles`, `openLink`, `openLinkWhen`, `saveFile` | `lib/src/files/AGENTS.md` |
| `window_files.dart` | `clipboardWatch`, `readClipboard`, `writeClipboard`: every kind at once, changes, contents fetched at the paste, private marks | `lib/src/files/CLIPBOARD.md` |
| `notify.dart` | `AppNotifier`, `NotifyWhenAway`, `AppNotice` | `lib/src/notify/AGENTS.md` |
| `input.dart` | `SystemKeysArea`, `systemKeys`, `PointerPicture`, `PointerPictureArea`, `PointerLock`, `PointerLockArea`: for a view of another computer | `lib/src/input/AGENTS.md` |
| `playback.dart` | `PictureHost`, `PictureSurface` | `lib/src/playback/AGENTS.md` |
| `instance_link.dart` | `InstanceLink`, `pageChannel`, `streamChannel`, `CallStream`, `StatePublisher`, `StateStream`, hand-overs | `lib/src/link/AGENTS.md` |
| `testing.dart` | for an app's own tests: `TestDesktopFiles`, `addressRouteInformationProvider`, `checkContrast` | with the part each is for |

Every widget with the code that makes it, and pictures of them: `tool/gallery/AGENTS.md`.

What was tried on which browser and system, and what was not: `tool/browser_test/MEASURED.md` and `tool/desktop_test/MEASURED.md`.

## Start

```dart
void main() => WindowsHost.run(const MyApp());                 // the stock runner's window, or the page
void main() => WindowsHost.run(const MyApp(), mainWindow: const MainWindow(size: Size(1280, 800), title: 'My app'));   // a window made in Dart

final layout = ShellLayout(store: myStore);                    // where the person left everything
ShellFrame(
  layout: layout,
  sections: [AppSection(id: 'runs', label: 'Runs', icon: Icons.play_arrow, main: (context) => const Runs())],
  right: ShellPanel(title: 'Details', body: (context) => const Details()),
)
```

- An app turns windowing on in its `pubspec.yaml` (`flutter: config: enable-windowing: true`), or it is on for the whole computer (`flutter config --enable-windowing`) or a shell (`FLUTTER_WINDOWING=true`); a browser page needs `caney_bootstrap.js` and `caneyStart()`.
- Draw with `package:material_ui`, never `package:flutter/material.dart`: a theme extension of one is not found in the other.
- An app gives its colours through `LookTokens` and `ShellLook` in its theme, and its words through a `ShellWords` of its own in a `ShellWordsScope`; caney's pieces read both.

## Rules that hold for every part

- What needs the person's click (a window, a link, a file chooser, the clipboard) is called from the click's handler with nothing awaited before it.
- A call that a system may refuse says so in its answer (`null`, `false`, a `...Refused`), and throws only for what the caller did wrong.
- Every piece works from the keyboard and to a screen reader, right to left, and by touch.
- Nothing here logs what a person typed, a password, a code or a token.

## Gotchas

- An `AGENTS.md` here is under 40 KB: a part that grows past it gets another file and a line in the table above. What was measured goes to `MEASURED.md` beside the script.
- Flutter's windowing API is `@internal` and changes between commits. One file, `lib/src/windows/seam.dart`, imports it;
  `test/window_seam_test.dart` fails when another does. After a Flutter bump run `flutter test` and `tool/browser_test`.
- `flutter test` runs with windowing on only when `FLUTTER_WINDOWING=true` (or `flutter config --enable-windowing`) is set.
- Tests that need a browser are the `test/*_web_test.dart`: `flutter test --platform chrome test/*_web_test.dart`; plain `flutter test` skips them.
  On Windows (Flutter 3.51.0-1.0.pre-291) one in a folder under `test/` never starts, whatever it imports, and ends after 3 minutes with "Iframe JS
  Execution Stalled": Flutter's test page names the file with a backslash, the compiled tests with a slash.
- A call that needs the person's click (`window.open`, a link with `target="_blank"`, a file chooser) from a view in a browser window is made
  on that view's own window and document (`viewDocument(context)`, its `defaultView`), not on the page's own (`window`, `document`).
- What a window's document gives is of that window's own classes: cast it plainly (`as web.Node`), never `isA<web.Node>()`, which is false for it.
- A paste or a drag target is dispatched on a node of the document it is made in; the opener's `document.activeElement` follows the window focused last (a shim), so a test that dispatches on it may reach a pop-up.
- A window's `builder` runs in the window's own view, below the app's `ViewAnchor`: it sees what is above the app (`AppWindows`),
  not the app's own `MaterialApp` or `WidgetsApp`.
- A message for the person in a window (a snack bar) is shown by a messenger inside that window's builder: the page's `ScaffoldMessenger` shows it
  on the page only.
