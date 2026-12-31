# `dart run caney:fonts`: the web engine's fallback fonts

Runs in an app that has caney, in the app's folder, and is plain Dart. An unknown argument prints the usage.

A web build asks Google's font host for a script the app's fonts lack, unless the fonts are in the build; caney's bootstrap
asks the build for them ([AGENTS.md](AGENTS.md), "Fallback fonts"). This command fetches them into the app's `web/`, which
`flutter build web` copies.

```
dart run caney:fonts                     # says how many files and bytes are missing, and from where
dart run caney:fonts --yes               # fetches them into web/assets/fonts/fallback/
dart run caney:fonts --only ja,emoji --yes
```

| Option | |
| --- | --- |
| `--to FOLDER` | The web folder, default `web`. `build/web` puts them into a build already made |
| `--only NAMES` | Scripts as the list names them (`arabic`, `jp`, `old-turkic`, `emoji`) or languages it prefers a font for (`ja`, `ko`, `zh`, `zh-HK`). Roboto goes with any of them: the engine asks for it wherever the app has none of its own. A name it does not know prints those it does |
| `--from ADDRESS` | Another host with the same paths. Default `https://fonts.gstatic.com/s/` |
| `--flutter ROOT` | Default: the Flutter the app's `package:flutter` is from |
| `--yes` | Fetch. Without it the host is asked only the size of each missing file, and nothing is written |

- The list is that of the engine of the app's own Flutter (728 files, some 36 MB, for the pinned one), so run it again after a
  Flutter update. It needs the web SDK (`flutter precache --web`).
- A file that is there is left as it is. One is kept only when it is whole: the length the host gave, and for a `.woff2` the
  length it says itself. There is no hash of these files to check against.
- Their licence is written beside them as `Noto fonts.txt` and `Roboto font.txt` (both SIL OFL 1.1). Give that folder to
  `caney:notices` with `--texts` ([NOTICES.md](NOTICES.md)).
- Exit codes: 0 all there, 1 something to fetch or not fetched, 2 a wrong argument or a Flutter without its web engine. Without
  `--yes` it so serves as a check.
