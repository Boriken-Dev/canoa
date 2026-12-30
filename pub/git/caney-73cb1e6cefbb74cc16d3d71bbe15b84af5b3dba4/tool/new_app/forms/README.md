# New app

An app on [caney](https://github.com/Boriken-Dev/caney), which has the windows, the shell and the widgets. Its settings are drawn from a schema by
[guatiao](https://github.com/Boriken-Dev/guatiao).

```
flutter run -d windows       # or macos, linux
flutter test
flutter build windows --release
```

A run, a build and a test build guatiao's libraries from their sources, with Rust ([rustup](https://rustup.rs)): the first time takes minutes. There is
no web: a page needs a WebAssembly module of guatiao, which `bindings/dart/guatiao/README.md` there says how to build and load.

| File | What to change in it |
| --- | --- |
| `lib/main.dart` | the start; `signInFirst` for people who sign in |
| `lib/look.dart` | the app's colour |
| `lib/shell.dart` | the sections, the bar, what the shortcuts do |
| `lib/tasks.dart` | a list with its detail: replace it with the app's own |
| `lib/settings.dart` | what the person may choose, as a schema: a property more is a setting more on the page |
| `lib/sign_in.dart` | the server that says who may use the app |
| `lib/store.dart` | where it is kept from one run to the next |
| `lib/store_web.dart`, `lib/tabs_web.dart`, `lib/tabs.dart` | for a browser alone |

caney is a commit in `pubspec.yaml`, and guatiao is one, the same in its three places there. caney's `AGENTS.md` says what there is to use.
