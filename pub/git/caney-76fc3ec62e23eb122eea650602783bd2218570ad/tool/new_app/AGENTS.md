# A new app

```
dart run "caney@{git: https://github.com/Boriken-Dev/caney.git}" create my_app     # from anywhere, with nothing but Flutter
dart run caney create ../my_app                                                    # in an app that has caney
```

The `dart` is the one of a Flutter as new as `tool/flutter.lock` says. The quotes are for the shell: the same line runs in bash, PowerShell and
cmd. `ref: <commit>` inside the braces takes another commit than the last one of `main`.

| Option | Without it |
| --- | --- |
| `--name NAME` | the folder's name in lower_case; it is the package's |
| `--org ORG` | `com.example`, in the identifiers of the platforms |
| `--platforms LIST` | `web,windows,macos,linux`; `android` and `ios` are the others |
| `--forms` | the settings are a page written by hand; with it they are drawn from a schema, and building the app needs Rust |
| `--ref COMMIT` | the app depends on the commit of caney that made it |
| `--caney FOLDER` | with it the app has caney from a folder on this computer |

- **Nothing is written over.** A folder that has a `pubspec.yaml`, `analysis_options.yaml`, `lib`, `test`, `web`, `windows`, `macos`, `linux`,
  `android` or `ios` is refused before anything is made (exit code 1). A `README.md`, a licence and a `.git` that are there stay as they are.
- **A run that is cut off,** or cannot fetch its packages, leaves the folder half made, with a file `.caney_create` in it. The next run there says so and
  makes nothing (exit code 1): delete the folder and run it again.
- It runs `flutter create --empty`, then writes what this folder holds, with the app's name in place of `new_app` and its title (`my_app`: "My
  app") in place of "New app", and runs `flutter pub get`. A wrong option is exit code 2.
- **What the app has:** a frame with a list and its detail, an empty section and the settings (the look, the mode and the language by `AppearanceSettings`, a switch, the shortcuts); a brand and a few words
  of its own in English and Spanish (`lib/look.dart`); the palette on
  Ctrl+K; the section and the item in the address; the layout and the settings kept from one run to the next; light and dark looks; a
  notice; a sign-in over a `SignInBackend` to be filled in, shown when `signInFirst` in `lib/main.dart` is true. The one it comes with takes the password
  `demo` in a debug build and refuses everybody in a release. Its `README.md` says which file is for what.
- **`--forms`**: General settings opens a `caney_forms` dialog for the JSON Schema in `lib/settings.dart`. Save keeps a valid
  draft, and closing with changes asks before discarding them. The shortcuts stay `ShortcutSettings`. The forms package comes
  from the same caney checkout. Its three guatiao packages use one commit, `_guatiao` in `bin/create.dart`.
  The libraries are built from their sources by every build, run and test of the app:
  with no cargo on the PATH or in `~/.cargo/bin` the command says so and makes nothing (exit code 1). **No web**: a page needs a WebAssembly
  module of guatiao that the app would have to build itself, so `web` is not among its platforms, and asking for it is exit code 2.
- **Two tabs of its page** have the same settings: a look, mode or language chosen in one is seen in the other at once, and neither writes over what the other kept.
  `lib/tabs_web.dart` hears the browser's `storage` event, and looks again when a tab is back from the background or from the browser's history. Where the
  browser refuses the page its storage, tabs do not follow each other. The app's `README.md` says how to take it out. What `ShellLayout` keeps (sizes, the
  section shown last) is each tab's own, and the tab that changed it last is remembered.
- **The page** has caney's bootstrap and splash (`tool/web/AGENTS.md`); its engine's files come from the build.
- **Windows of the app's own** are on by `config: enable-windowing: true` in its `pubspec.yaml`: nothing to set on the computer or in the shell.
- **The runners.** Those of Windows and macOS start the engine with no window, and `main` makes the main window: a second window needs that on macOS, and an app that lives on
  with no window needs it on Windows. Linux keeps Flutter's own, with the title in place of the package's name. Android's
  theme says that the system draws no focus of its own around the whole app (`defaultFocusHighlightEnabled`). A file of Flutter's that is not as this caney knows it is named
  at the end of the run.

### The runners alone

```
dart run caney runner [folder] [--check]       # or caney:runner; in an app that has caney; the folder is the app's, by default this one
```

For an app that `flutter create` makes, at every build even: the same change of `windows/runner` and `macos/Runner`, and nothing else of the app. No network.

- Run again it changes nothing, and what a second `flutter create` put back goes again. A name of the app put in the runners before makes no difference. **A script that names the app
  afterwards finds no window title in `main.cpp`** (`window.Create(L"..."`): the title is `MainWindow.title`, so it edits that line only where the file has a `FlutterWindow`.
- The main window's class on Windows is `FLUTTER_HOST_WINDOW` then, and `FLUTTER_RUNNER_WIN32_WINDOW` where the stock runner stays: a program that looks for the window goes by its title.
- **It fails aloud** (exit code 1, each file named) where a file is not as the `flutter create` of the Flutter that runs it writes it, or cannot be written, and then every file is as it was:
  all of them or none. So **a file with something of yours in it is never deleted**: move that elsewhere (code of your own on Windows goes into a file of its own that `main.cpp`
  calls), delete the file, and run it again. The name of the app and the size of the window are no difference, nor are the line ends.
- `--check` changes nothing: exit code 0 where there is nothing left to change, else 1. Exit code 2 is a wrong argument, or a folder with no `windows/`, `macos/` or `linux/`.
- `windows/runner/main.cpp` keeps the console, COM and the command line, and `flutter_window` and `win32_window` go. `macos/Runner` gets `AppDelegate.swift` of this folder, and
  loses `MainFlutterWindow`. The app then **must** make its main window, or nothing is on the screen: the run prints the line with the title and the size it took out of `main.cpp`,
  `WindowsHost.run(app, mainWindow: const MainWindow(title: 'My app', size: Size(1280, 720)))`.
- An `AppDelegate.swift` that an earlier caney wrote gets what is new in it. One of your own that starts the engine already is left, and what it misses is said.
- An app with `linux/` only needs no change: that is said, with exit code 0.

## Working on it

This folder is an app itself: `flutter test` and `flutter analyze` in it. What `--forms` lays over it is in `forms/`, checked only in an app made with it.
`test/create_app_test.dart` makes an app without and one with it (that one where there is Rust), analyzes and tests them; plain `flutter test` skips it:
`flutter test --run-skipped test/create_app_test.dart`. With `CANEY_NEW_APP=<folder>` the apps stay, in that folder and in `<folder>_forms`, to
be built (`flutter build web --release`) and opened by `tool/browser_test/first_paint.mjs`, and by `new_app_tabs.mjs` for two tabs, with
`CANEY_PAGE=<folder>/build/web`.
