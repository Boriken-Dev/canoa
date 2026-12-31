# New app

An app on [caney](https://github.com/Boriken-Dev/caney), which has the windows, the shell and the widgets.

```
flutter run -d chrome        # or windows, macos, linux
flutter test
flutter build web --release
```

| File | What to change in it |
| --- | --- |
| `lib/main.dart` | the start; `signInFirst` for people who sign in |
| `lib/look.dart` | the app's name, colour, looks and words; `--dart-define-from-file=brand.json` renames a build |
| `lib/shell.dart` | the sections, the bar, what the shortcuts do |
| `lib/tasks.dart` | a list with its detail: replace it with the app's own |
| `lib/settings.dart` | what the person may choose, and the page for it |
| `lib/sign_in.dart` | the server that says who may use the app |
| `lib/store.dart`, `lib/store_web.dart` | where it is kept from one run to the next |
| `lib/tabs_web.dart`, `lib/tabs.dart` | the settings followed from one browser tab to another; without it, delete both, the two lines of `main.dart` that name them and `web` in `pubspec.yaml` |

caney is a commit in `pubspec.yaml`. After changing it, `flutter pub get` and `dart run caney:web`, which copies its files for the page to
`web/`. caney's `AGENTS.md` says what there is to use.
