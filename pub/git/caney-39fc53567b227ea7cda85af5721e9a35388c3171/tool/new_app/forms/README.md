# New app

An app on [caney](https://github.com/Boriken-Dev/caney), which has the windows, the shell and the widgets. General settings opens
a `caney_forms` dialog drawn from a [guatiao](https://github.com/Boriken-Dev/guatiao) schema. Save checks and keeps the draft.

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

The caney packages use the same checkout. The guatiao overrides in `pubspec.yaml` use the forms package's guatiao commit.
See caney's `packages/caney_forms/AGENTS.md` for the form host.
