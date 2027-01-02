# caney: API header

The shared Flutter app framework of Boriken Dev: windows, a sign-in screen, the pieces of a shell, files and links from any window, a player's
picture in any window, notices, plots and a link between two running instances, in one package. Flutter `main` with windowing on; not on pub.dev, depend on
a git commit. `tool/flutter.lock` names the Flutter commit it is built and tested against.

This file is the index. Each part has a file of its own with every signature, default and rule: **read the one of the part you use before you use it.** The words, the brand and link measurement are also in `packages/caney_core`, plain Dart
for a program without Flutter.

## A new app

`dart run "caney@{git: https://github.com/Boriken-Dev/caney.git}" create my_app`: a small whole app to change and delete from. `tool/new_app/AGENTS.md`.

## The parts

`package:caney/caney.dart` has everything but `terminal.dart`, `markdown.dart`, `code.dart`, `diff.dart`, `viewers.dart` and `testing.dart`; each library alone keeps the rest out of an app.

| Import `package:caney/` | What it gives | Read |
| --- | --- | --- |
| `windows.dart` | `WindowsHost`, `AppWindows`, `WindowRequest`, `AppWindowHandle`, `WindowPlace`, `MainWindow`, `WindowPlaces`, `LastWindow`, `WindowFullscreen`, `CloseGuard`, `pageRouteInformationProvider` | `lib/src/windows/AGENTS.md` |
| `windows.dart` | `MainWindowHandle`, `MainClosing`, `quitApp`: an app that lives on with no window | `lib/src/windows/LIFE.md` |
| `tray.dart` | `AppTray`, `TrayLook`, `TrayItem`: an icon in the tray with its menu | `lib/src/tray/AGENTS.md` |
| `one_app.dart` | `OneApp`, `SecondStart`: one running app, and a second start's words handed over to it | `lib/src/one_app/AGENTS.md` |
| `web.dart` | `servedBase`, `viewDocument`, `pageLink`, `browserLayoutStore`; how a browser page starts with windows (`caneyStart`) | `lib/src/windows/AGENTS.md`, "The web" |
| (files copied to the app's `web/`) | the first paint, the splash, the engine's files, the content security policy: `dart run caney:web` | `tool/web/AGENTS.md` |
| `licenses.dart` | `addLicenses`: the licences of an app's Rust crates and other native parts on Flutter's licence page, from the file `dart run caney:notices` writes | `tool/web/NOTICES.md` |
| (command) | `dart run caney:fonts`: the web engine's fallback fonts put into the app's `web/`, fetched or copied from a folder and held to a list of digests, so a page asks Google for none; and a `monospace` face for a page that starts with `caneyStart({ monospace: true })` | `tool/web/FONTS.md` |
| `sign_in.dart` | `SignInScreen` (data and callbacks), `SignInFlow` (over a `SignInBackend`), `SignOutFlow` (a sign-out that has to go through), passkeys, backgrounds | `lib/src/sign_in/AGENTS.md` |
| `look.dart` | `LookTokens`: the colours, corners and density all of caney draws with | `lib/src/shell/AGENTS.md` |
| `appearance.dart` | `AppLook` (a theme with a light and a dark side), `BasicLooks`, `AppBrand`, `WordPack` and `AppWords`, the person's choice of look, mode and language, `AppearanceBuilder`, `AppearanceSettings`, `AppSymbol`, `LookScene`, `LookSideOf` | `lib/src/appearance/AGENTS.md` |
| `package:caney_core/language_names.dart`, plain Dart (also in `appearance.dart`) | `languageName`: the name of a language by its code | `packages/caney_core/AGENTS.md` |
| `text.dart` | `showHidden`, `oneLine`: somebody else's text with what hides in it shown, or made one line for a name | `packages/caney_core/AGENTS.md` |
| `package:caney_core/chords.dart`, plain Dart | `Chord`, `chordLabel`: a key chord as text, the same rules as `ShortcutTable` | `packages/caney_core/AGENTS.md` |
| `measures.dart` | `clockText`, `ago`, `span`, `dayTime`, `byteSize`, `bitRate`, `compactCount` on `AppWords`; `AgeText`, `ElapsedText`, `CountingText`: texts that count on | `lib/src/measures/AGENTS.md` |
| `timers.dart` | `ClockTimer`, `LongTimer`: waits of any length, past a browser's 24.8 days, by the time of day or by elapsed time | `lib/src/timers/AGENTS.md` |
| `package:caney_core/search.dart`, plain Dart | `SearchWords`, `inGroups`, `foldForSearch`: what the palette and the filters search by, and the order of the answers | `packages/caney_core/AGENTS.md` |
| `package:caney_core/diff.dart`, plain Dart | `compareTexts`, `readDiff`, `foldDiff`, `changedParts`, `TextDiff`, `DiffLine`, `DiffLimits`: two texts compared, or a unified diff read | `packages/caney_core/AGENTS.md` |
| `package:caney_core/links.dart`, plain Dart | `LinkMeasure`, `PlayerLink`, `PieceLength`, `pieceLength`: what a link carries, and how long a piece should be | `packages/caney_core/AGENTS.md` |
| `shell.dart` | `ShellFrame`, `AppSection`, `SectionRail`, `ShellPanel`, `ShellLayout`, `fileLayoutStore`, `ShellRoutes`, `ShellBreakpoints`, `ShellReach`, `ShellLook`, `ShellWords`, `KeptAlive` | `lib/src/shell/AGENTS.md` |
| `shell.dart` | with `Steering.arrows`, a remote: arrows and OK, the known limits, and a television example with `ShortcutTable.handler` and `NoticeView.plain` | `lib/src/shell/ARROWS.md` |
| `shell.dart` | `FirstFocus`, `FirstFocus.here`: the control a remote begins at, on what appears and on what takes another's place; in `ShellDialog` and `EmptyState` already | `lib/src/shell/ARROWS.md`, "The first focus" |
| `shell.dart` | `TabStrip`, `ToolButton`, `ToolMenu`, `MenuArea`, `SplitPane`, `SidePane`, `ListDetail`, `showShellDialog`, `SegmentedChoice`, `ItemTable`, `SettingsGroup`, `EmptyState`, `DeferredPart`, `DeferredView`, `EscapeLeaves`, `CommandPalette`, `EdgeBar`, `ShellNotices`, `NoticeView` | `lib/src/shell/PIECES.md` |
| `shell.dart` | `ChoiceStrip`: a line of choices that scrolls sideways | `lib/src/shell/CHOICES.md` |
| `shell.dart` | `TableFilters`, `TableFilterBar`, `TableSelection`, `tableFilterEmpty`: search, facets and selected rows over a table, and the filters in a page's address | `lib/src/shell/FILTERS.md` |
| `shell.dart` | `ItemBrief`, `BriefCard`, `PageAction`, `HintButton`, `BadgeRow`: brief rows of an `ItemTable` and brief cards, a page's one action at the thumb, a name's "i", badges that fit, and what else makes a list page fit a phone | `lib/src/shell/PHONE_LISTS.md` |
| `shell.dart` | `SearchField`, `confirmRemoval`, `confirmAction`, `openAddress`, `openAddressText`, `showAddressText`, `CopyButton`, `CopyableText`, `copyAndSay`, `HeldBack`: a search field; ask before removing or another step; show another's address before opening it; copy and say so, and keep the text selected where refused | `lib/src/shell/ACTIONS.md` |
| `shell.dart` | `pickExistingOrNewFile`: a path the app will open or make; the person says first whether the file is there | `lib/src/shell/ACTIONS.md` |
| `shell.dart` | `ShortcutTable`, `ShortcutSpec`, `ShortcutSettings`, `BoundShortcuts`, `chord`: the app's keys in one table | `lib/src/shell/SHORTCUTS.md` |
| `shell.dart` | `ScreenAddress`, `AddressStep`, `PageStack`, `StackPage`: the address following the screen, pages with an address each; `BackHandler`: where the app's own Back goes | `lib/src/shell/ADDRESS.md` |
| `shell.dart` | `ItemTree`, `TreeRow`, `TreeController` | `lib/src/shell/TREE.md` |
| `shell.dart` | `PictureFrame`, `PictureLayers`, `PictureList`: a picture that fills the window, controls that go by themselves (also with focus by `hideWhileFocused`), lists over it, one Back | `lib/src/shell/PICTURE.md` |
| `shell.dart` | text is selected and copied wherever caney shows it: `SelectableTextArea` for the rest, `selectableText: false` for where not; `CopiedList`, `CopiedBlock`: a chat or another long list copied whole, its parts set apart | `lib/src/shell/TEXT.md` |
| `anywhere_keys.dart` | `AnywhereKeys`: shortcuts that work while the person is in another program | `lib/src/anywhere_keys/AGENTS.md` |
| `quick_window.dart` | `QuickWindow`: a small window over the others for a moment, with the keyboard | `lib/src/quick_window/AGENTS.md` |
| `login_start.dart` | `LoginStart`: the app started as the person signs in | `lib/src/login_start/AGENTS.md` |
| `links.dart`, `command_line.dart`, `qr.dart` | `AppLink`; `CommandLine`; `QrPicture` | `lib/src/shell/PIECES.md` |
| `plots.dart` | `IntensityGrid`, `SeriesPlot`, `BarPlot` | `lib/src/plots/AGENTS.md` |
| `pictures.dart` | `AppPicture`, `PictureLimits`: a picture from an address, bytes or a provider, refused when too large to decode and decoded no larger than drawn; `picturesAmong`, `fitPicture`, `PictureRow`: a person's pictures before they are sent | `lib/src/pictures/AGENTS.md` |
| `window_files.dart` | `FileDropArea`, `FilePasteArea`, `clipboardFiles`, `clipboardText`, `copyText`, `pickFiles`, `pickFolder`, `pickNewFile`, `pickersGivePaths`, `openLink`, `openLinkWhen`, `saveFile` | `lib/src/files/AGENTS.md` |
| `window_files.dart` | `pickFiles`, `pickFolder`, `pickNewFile`, `saveFile` on Windows: one dialog a window, what cancels it, a dialog that answers nothing | `lib/src/files/DIALOGS.md` |
| `window_files.dart` | `clipboardWatch`, `readClipboard`, `writeClipboard`: every kind at once, changes, contents fetched at the paste, private marks | `lib/src/files/CLIPBOARD.md` |
| `secret.dart` | `SecretText`, `copySecret`, `clearSecretCopy`: a secret revealed for a while, and copied for a while; `SecretField`: what is copied from a password's field is one | `lib/src/files/SECRETS.md` |
| `notify.dart` | `AppNotifier`, `NotifyWhenAway`, `AppNotice` | `lib/src/notify/AGENTS.md` |
| `person_here.dart` | `personHere`, `WhenAway`: whether the person is at the computer; the time without a touch, a lock, a sleep | `lib/src/presence/AGENTS.md` |
| `input.dart` | `SystemKeysArea`, `systemKeys`, `PointerPicture`, `PointerPictureArea`, `PointerLock`, `PointerLockArea`: for a view of another computer | `lib/src/input/AGENTS.md` |
| `playback.dart` | `PictureHost`, `PictureSurface`; `TexturePicture`, `ElementPicture`, `WidgetPicture`; `NowPlaying` (the system's media keys), `KeepAwake` | `lib/src/playback/AGENTS.md` |
| `terminal.dart`, not in `caney.dart` | `TerminalScreen`, `TerminalScreenView`, `TerminalLook`: a terminal, its keys, its clipboard and what a program may not do | `lib/src/terminal/AGENTS.md` |
| `markdown.dart`, not in `caney.dart` | `MarkdownView`, `SliverMarkdown`, `MarkdownStyle`, `MarkdownWords`, `plainMarkdown`: a Markdown text from anywhere, one that grows too | `lib/src/markdown/AGENTS.md` |
| `code.dart`, not in `caney.dart` | `codeColours`, `lexLine`, `codeLanguages`: code in colours | `lib/src/markdown/AGENTS.md`, "`code.dart`" |
| `diff.dart`, not in `caney.dart` | `DiffView`, with `compareTexts` and `readDiff`: two texts compared or a unified diff, drawn with signs, numbers, changed words, code colours and folded runs, scrolling itself or inline | `lib/src/diff/AGENTS.md` |
| `viewers.dart`, not in `caney.dart` | `FileView`, `FileKind`, `ViewedFile`: a file shown for what it is; `FindBar`, `FindSource`, `ListFind`, `FindController`, `FindMarked`: words found in it or in an app's own list | `lib/src/viewers/AGENTS.md` |
| `instance_link.dart` | `InstanceLink`, `pageChannel`, `streamChannel`, `CallStream`, `StatePublisher`, `StateStream`, hand-overs | `lib/src/link/AGENTS.md` |
| `package:caney_access/`, a package of its own | `AccessSignIn`: the sign-in flow's backend over a host built on coqui-access, with the app's requests | `packages/caney_access/AGENTS.md` |
| `package:caney_player/`, a package of its own | `AppPlayer`: one video and sound player over the ways to get an item, its picture in any window; on the web only so far; `ElsewherePlayer`: the same controls for a device that plays an item itself; `PlayMove`: there and back; `elsewhere_widgets.dart`: the button, device list and bar for it | `packages/caney_player/AGENTS.md` |
| `package:caney_libmpv/`, a package of its own | no Dart to call: libmpv for a Windows app with `media_kit`, built from pinned sources by the app's build where the computer has none | `packages/caney_libmpv/AGENTS.md` |
| `package:caney_forms/`, a package of its own | `CaneyForm` and `showCaneyFormDialog`: guatiao forms in the app's look and words | `packages/caney_forms/AGENTS.md` |
| `package:caney_tui/`, a package of its own | `TerminalProgram`, `Renderer`, `Stroke`, `KeyTable`, `Choice`, `PickList`, `InputLine`, `CompletionList`, `NumberedList`, `statusLine`, `diffLines`: a program in a terminal | `packages/caney_tui/AGENTS.md` |
| `testing.dart` | for an app's own tests: `TestDesktopFiles`, `TestTray`, `TestOneApp`, `TestKeepAwake`, `TestNowPlaying`, `TestAnywhereKeys`, `TestLoginStart`, `TestInput`, `TestPersonHere`, `TestWindowOpening` (`lib/src/windows/AGENTS.md`), `TestPageAddress` with `addressRouteInformationProvider` (`lib/src/shell/ADDRESS.md`, "In a test"), `checkContrast`, `checkLook`, `pageWithLookGrounds` (`lib/src/appearance/AGENTS.md`), `walkWithArrows` (`lib/src/shell/ARROWS.md`) | with the part each is for |

Every widget with the code that makes it, and pictures of them: `tool/gallery/AGENTS.md`.

What was tried on which browser and system, and what was not: `tool/browser_test/MEASURED.md`, `tool/desktop_test/MEASURED.md` and
`tool/android_test/MEASURED.md`.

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
- An app with looks of its own, a brand, several languages or a settings page for them uses `appearance.dart`: an `Appearance`, an `AppearanceBuilder` around its `MaterialApp`, `AppearanceSettings` in its settings.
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
- An `integration_test` starts an app with a window made in Dart by `WindowsHost.run(App(), mainWindow: ...)`. Its window has a view id the engine does not know, so `enterText`
  ends it with "view with view_id=1 cannot be found": call `tester.testTextInput.register()` first, and `unregister` in `addTearDown`. The running app has no such fault.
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
