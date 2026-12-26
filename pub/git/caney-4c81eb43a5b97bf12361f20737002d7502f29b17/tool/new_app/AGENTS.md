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
- It runs `flutter create --empty`, then writes what this folder holds, with the app's name in place of `new_app` and its title (`my_app`: "My
  app") in place of "New app", and runs `flutter pub get`. A wrong option is exit code 2.
- **What the app has:** a frame with a list and its detail, an empty section and the settings (theme, a switch, the shortcuts); the palette on
  Ctrl+K; the section and the item in the address; the layout and the settings kept from one run to the next; light and dark looks; a
  notice; a sign-in over a `SignInBackend` to be filled in, shown when `signInFirst` in `lib/main.dart` is true. The one it comes with takes the password
  `demo` in a debug build and refuses everybody in a release. Its `README.md` says which file is for what.
- **`--forms`**: `lib/settings.dart` is one JSON Schema (a choice, a switch, a text) drawn by `IntakeFormView` of
  [guatiao](https://github.com/Boriken-Dev/guatiao) in caney's rows, each setting kept once it passes its check; the shortcuts stay `ShortcutSettings`. guatiao's
  three packages are of one commit, `_guatiao` in `bin/create.dart`. Its libraries are built from their sources by every build, run and test of the app:
  with no cargo on the PATH or in `~/.cargo/bin` the command says so and makes nothing (exit code 1). **No web**: a page needs a WebAssembly
  module of guatiao that the app would have to build itself, so `web` is not among its platforms, and asking for it is exit code 2.
- **Two tabs of its page** have the same settings: a theme chosen in one is seen in the other at once, and neither writes over what the other kept.
  `lib/tabs_web.dart` hears the browser's `storage` event, and looks again when a tab is back from the background or from the browser's history. Where the
  browser refuses the page its storage, tabs do not follow each other. The app's `README.md` says how to take it out. What `ShellLayout` keeps (sizes, the
  section shown last) is each tab's own, and the tab that changed it last is remembered.
- **The page** has caney's bootstrap and splash (`tool/web/AGENTS.md`); its engine's files come from the build.
- **Windows of the app's own** are on by `config: enable-windowing: true` in its `pubspec.yaml`: nothing to set on the computer or in the shell.
- **The runners.** Windows and Linux keep Flutter's own, with the title in place of the package's name. The one of macOS starts the engine with no
  window (`AppDelegate.swift`; no `MainFlutterWindow`), and `main` makes the main window, since a second window needs that there. A file of
  Flutter's that is not as this caney knows it is named at the end of the run.

## Working on it

This folder is an app itself: `flutter test` and `flutter analyze` in it. What `--forms` lays over it is in `forms/`, checked only in an app made with it.
`test/create_app_test.dart` makes an app without and one with it (that one where there is Rust), analyzes and tests them; plain `flutter test` skips it:
`flutter test --run-skipped test/create_app_test.dart`. With `CANEY_NEW_APP=<folder>` the apps stay, in that folder and in `<folder>_forms`, to
be built (`flutter build web --release`) and opened by `tool/browser_test/first_paint.mjs`, and by `new_app_tabs.mjs` for two tabs, with
`CANEY_PAGE=<folder>/build/web`.
