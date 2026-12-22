# Canoa Flutter app

The canonical Canoa chat UI lives at the repository root under `app/`. The
standalone PWA, desktop builds and Chrome extension side panel/full-page
window share this Dart/Flutter application; the extension retains privileged
browser operations and browser-owned permission policy in
`clients/browser/chromium/`.

## Development

```sh
cd app
flutter pub get
flutter run -d chrome
flutter test
flutter analyze
```

## Output choices

```sh
cd app
python tool/build_noise.py   # the Noise method as WebAssembly, into web/noise (needs cargo, the wasm32-unknown-unknown target and wasm-bindgen-cli)
flutter build web --release
flutter build web --release --wasm
```

A platform-independent packager at `tool/build.py` can build a standalone
PWA or copy a locally bundled Flutter output into the Chromium extension.
The `--wasm` output is appropriate for deployment on a server that can set
cross-origin isolation headers; its use inside a Chromium Manifest V3 extension
must also be checked against the extension's CSP and renderer requirements.

## App state

The current UI offers a responsive session list, independent transcripts and
a composer. It starts in an **explicit offline preview**. Messages typed into
a preview conversation are kept only in memory and are never sent to an agent.
The WebTransport-first/WSS-fallback transport is connected to an ACP v2 controller **through an injected verified-peer interface**. The Flutter session store and composer can process streaming text, insertion acknowledgments and state transitions from a verified client. The experimental coqui-peer WebCrypto method and explicit pinned-peer dialog are available. Production Coqui pairing/host authorization and remote MCP browsing are still missing; the normal app remains in offline preview. The list of sessions is kept across runs: see [Sessions by harness](#sessions-by-harness).

`lib/session_store.dart` is the shared view model. Transport and browser
permissions must remain independent of it. A real transport must perform the
interoperable peer-auth handshake and bind a verified peer before attaching
an ACP session.

## ACP v2 integration

The [ACP client](lib/acp/client.dart) and [connection orchestrator](lib/acp/connect.dart) intentionally cannot send ACP methods before a supplied verifier proves the expected peer identity. The `SessionStore.attachVerifiedClient` API binds that initialized client to one local/remote session and routes updates by the agent-issued Session ID. See [protocol documentation](../docs/acp-client.md).

## Shared dependencies

The web build proves an agent by the method its record names, with a key of each method's own, and pairs by PIN under Noise, in Dart (`lib/auth/web/`). WebCrypto is [coqui-peer-webcrypto](https://github.com/Boriken-Dev/coqui-peer-webcrypto)'s wire over `package:web`, its P-256 key non-extractable in IndexedDB. Noise is [coqui-peer-noise](https://github.com/Boriken-Dev/coqui-peer-noise) compiled to WebAssembly from `web_noise/` by `python tool/build_noise.py` into `web/noise/` (generated, never committed; the revision is `web_noise/Cargo.toml`'s `rev` and `Cargo.lock`); a build without it shows a Noise agent as unavailable, with the reason, and never tries the other method. Both private keys are non-extractable WebCrypto keys (database `dev.boriken.canoa.peer` for WebCrypto, `dev.boriken.canoa.peer-noise` for Noise, the records the extension keeps); the WebAssembly knows only the Noise public key, and the handshake pauses at the one Diffie-Hellman that uses the private key, which WebCrypto computes (`deriveBits` X25519) before the module goes on. A browser whose WebCrypto has no X25519 shows Noise as unavailable. The browser extension keeps its own JavaScript copies of both methods (`clients/browser/chromium/vendor`). A native build proves by neither: its connect dialog says so. Browser-side UI code never implements its own ECDSA handshake. The early-message handoff is provided by `coqui_transport_web` as a Dart package, not a Canoa authentication class.

To move the Noise method, change `rev` in `web_noise/Cargo.toml` (and `Cargo.lock`), rebuild with `tool/build_noise.py`, and run `web_noise` through the browser tests: `python tool/build_noise.py --test-peer` (into `test/noise`, never `web/`), then `flutter test --platform chrome test/noise_method_web_test.dart test/web_peer_bridge_web_test.dart test/webcrypto_method_web_test.dart` (a WSL `CHROME_EXECUTABLE=/usr/sbin/chromium-browser` on this setup). `cargo install wasm-bindgen-cli --version 0.2.128 --locked` matches the pinned `wasm-bindgen`.

## Smoke testing remote chat

Use `canoa serve` with the `stdio_agent` example (`cargo build -p canoa-host --bin canoa --examples`; see [`crates/canoa-host`](../crates/canoa-host/README.md)) to verify the WebSocket path from the connection dialog. The host proves its key to the app and the app's key must be accepted with `canoa accept`. This is diagnostic only, not a deployed agent service.

## Agents on this computer

The desktop app runs any program that speaks ACP on its standard streams, with no bridge and no pairing, since it is the person's own program. **New session** (Ctrl+N) opens an empty conversation: a folder above the message box (with none chosen, **Scratch**, a folder of the session's own under Documents that `[sessions] workspace` in canoa.cfg and Settings set, made on the first message), and under it the source, Local or Worktree, the agent's mode, model and effort, the overlays, `+` and Send. Nothing starts until the first message: then the worktree is made, the agent started in the folder with its profile, the model and effort set, and the message sent. The sources are those Settings → Sources has: Claude and Codex, served by the host this app carries over its in-process link (the translators of `canoa agent`, with no address and no pairing) with no Node, offered whenever `claude` or `codex` is on PATH and driving the tool you have already signed in to, so its subscription applies and no API key is involved; Antigravity (`agy acp`, which replaced Gemini CLI) and Grok (`grok agent stdio`), each found on PATH or else where its installer puts it (`%LOCALAPPDATA%\agy\bin` on Windows, where the Linux and macOS installers put `agy` not being confirmed; `~/.grok/bin`); Pi through `pi-acp`, fetched with `npx`, with whatever model and key Pi itself is set up with; any agent you add there by its command, which canoa.cfg keeps under `[agents.NAME]` with `program` and `args`; and the agent entries the `canoa` this app runs is serving, as it lists them (a provider added to canoa.cfg is a source as soon as the host serves it, shown by its `title` when the entry has one and else its name, with an icon chosen by its provider id: Claude, Codex, Grok, Antigravity and Pi have their own, any other id and a plain program the generic one). Before the agent has started, the mode, model and effort menus hold what the app knows its source offers: for Claude and Codex all five modes (Manual, Accept edits, Auto, Plan, Bypass), the efforts, and for Claude its model aliases; for Antigravity what `agy acp` advertises (Manual, Accept edits and Plan, five models, three thinking levels) and for Grok its models and efforts (its modes need a signed-in session, so only Canoa's own Bypass shows); what the source's agent offered last time replaces that, and a list nothing is known of (Codex's models, Gemini, Pi, a command you add) says **after start** instead of offering a lone Default. The choices go to the agent when it starts. A preset whose programs are missing says which, rather than being left out. The first run of Pi downloads its adapter. Each permission request waits in the conversation until you answer; one asked over a connection that has since ended or been replaced goes away, nothing is sent for it, and its tool line in the conversation reads **stopped**. Closing the session ends the agent and anything it started; closing one that never started leaves nothing behind.

The connect dialog (the link in the side list) is for an agent on another machine, by its endpoint and pinned id, or the browser's provider; those start at once.

`+` adds files, images or a folder reference to a message, as do Ctrl+V and dropping files on the conversation; a long paste goes as an attachment of its own. An image goes as ACP `image` content to an agent that takes images, a small text file as embedded context to one that takes it, and anything else as a `resource_link` to its path; an attachment says before Send how it will go, and one an agent cannot be given is refused before Send, never dropped. The conversation is one selection: Ctrl+A selects all of it and Ctrl+C copies it as text, and each message and code block has a copy button.

Canoa can only show what an agent asks. An adapter drives your installed tool under that tool's own settings, so what you have already allowed there, such as Claude's `permissions.allow` rules, runs without a question here. Tool calls still appear in the conversation as they happen.

An agent's Markdown is untrusted: images are not fetched, and a link is copied rather than opened.

## Sessions by harness

Every session the app opens or resumes is noted in a ledger (`lib/ledger/`): its harness, the version the agent reported, the agent entry it came from, where it runs (this computer, the app's `canoa`, a paired peer with its id, or the browser's provider), its working directory, the agent's own session id, its title, and when it was created and last used. The side list shows those not open now, grouped by harness, with a chip per harness to show only that one. **Reopen** starts the entry's agent again, or reaches the peer again, and asks it for the session by `session/resume` where its capabilities offer it, else by `session/load`; where it offers neither, or the session came through the browser's provider, the row says so instead. Removing a row removes Canoa's note only, never the agent's own session, and the confirmation says so.

The harness comes from what `initialize` reports. Claude's, Codex's and Pi's translators (`coqui-acp-claude`, `coqui-acp-codex`, `coqui-acp-pi`) and the Claude, Codex and Pi adapters report their own names and Grok reports none, so a map gives each its harness: Claude Code, Codex, Gemini, Pi, OpenCode and Grok are built in, `[harnesses]` in canoa.cfg adds or overrides names, and an agent the map does not know is labelled by its entry or preset name. The version shown is the reporter's, named after it when that is an adapter (`coqui-acp-claude 0.0.0-alpha.0`).

On a desktop the ledger is `sessions.json` beside canoa.cfg; on the web, in the PWA and in the extension it is this origin's IndexedDB (`canoa-sessions`). `[sessions] keep` bounds it (200 by default; the least recently used go first). It holds each session's note and none of what was said in it: the host records that in its history store.

`integration_test/session_ledger_test.dart` proves it across a real restart, in two runs of the app sharing a directory:

```sh
cd app
CANOA_TEST_LEDGER_DIR=<empty dir> CANOA_TEST_LEDGER_STEP=record flutter test integration_test/session_ledger_test.dart -d windows
CANOA_TEST_LEDGER_DIR=<same dir>  CANOA_TEST_LEDGER_STEP=reopen flutter test integration_test/session_ledger_test.dart -d windows
```

The scripted stand-in plays Claude's adapter, a name canoa.cfg maps to Pi, and an agent that names nothing and cannot reopen. The second run checks it is another process, finds each harness's group, filters by Pi, reopens the Claude Code session and gets an answer in it, and removes Pi's row while Pi's own session stays. `test/ledger_web_test.dart` runs the IndexedDB backend in a browser: `flutter test --platform chrome test/ledger_web_test.dart`.

## Desktop tray and canoa.cfg

The app reads its settings from canoa.cfg, one file in TOML, YAML or JSON chosen by its first line and read through anycfg, as layers (the installed copy, the system's file and yours) that it merges, and writes only yours. Closing the window keeps the app, its conversations and what it hosts running in the tray, whose menu has Open, Hosting, Settings, Hide and Exit; a double click on the icon opens the chat on Windows, and on Linux the menu's Open does. Where Linux shows no tray icons at all, closing minimizes the window instead, and Settings has **Quit Canoa**. Refer to the [configuration guide](../docs/configuration.md). Build and run it with `python app/tool/build.py desktop [--run] [--debug] [--platform windows|linux|macos]`, which generates the runner, names it, gives `CanoaUI.exe` Canoa's icon and prints the executable's path. Run the script directly, not with `python -I`: isolated mode leaves the script's folder off the import path, so its sibling modules (`shared_build`, `portable`) are not found. It builds offline from the `deps` branch and the pinned SDK, stops naming what is missing, and goes online only with `--online`, and reads the SDK and pub cache from a repo-root `.env` (see [offline dependencies](../docs/offline-deps.md#building-the-desktop-app-from-the-deps-branch)). Canoa's mark is `assets/icons/canoa.svg`; `lib/theme/canoa_mark.dart` draws the same paths, and the icons are rendered from it.

The desktop app carries its host as a library, built by its own plugin `native/`, and runs it in its own process (`lib/desktop/host_supervisor.dart`, `lib/desktop/host_tool_io.dart`), always, unless `local_host = false` under `[desktop]` or `--no-local-host` leaves it off. No `canoa` program is needed; `CANOA_HOST` names one to run as a child instead, for tests. **Hosting** adds an agent, pairs and removes keys and shows a PIN; see [the host](../docs/host.md#in-the-desktop-app).

`tool/build.py desktop` makes a desktop build from a runner `flutter create --org dev.boriken --platforms=<platform> --project-name canoa .` generates in `app/` (it is not committed, and `app/pubspec.lock` is put back if Flutter rewrites it). It runs `sh tool/name_runner.sh` there, which does by hand what follows: the generated executable is `canoa`, the command-line program's name, which Windows reads as the same file, so the script makes it `CanoaUI` (`CanoaUI.exe`), and titles the window Canoa. The build needs cargo and the whole tree, since `native/` builds the host's library with the runner, and no `canoa` goes beside it. People see **Canoa**; only the file is `CanoaUI`.

`integration_test/desktop_test.dart` runs the app on a real desktop (`flutter test integration_test/desktop_test.dart -d windows`, or `-d linux`) with `CANOA_TEST_HOST` as `test/host_test.dart` describes. `integration_test/embedded_host_test.dart` does the same from the library alone, with no `canoa` on disk; `test/host_library_test.dart` runs the library in a plain test process with `CANOA_TEST_LIBRARY`.

## A conversation in a window of its own

A conversation can be opened in a window of its own ("Open in new window" in its header and in the session list's menu, key W; "Bring back" in the header or the window docks it), any number of them at once, each with its composer and its own permission requests; asking for one that is open brings its window forward. A file's preview in the Files panel and the Terminal's actions menu offer the same, for the file (a window that opens on it, titled with its name) and for the shells (`lib/popout/item_windows.dart`: one window per item, closed with its session). The shells stay the host's and the surface's: the panel says where they went while a window draws them, closing the window leaves them running and the panel draws them again, and closing the terminal ends them and closes the window. A window of the engine is drawn beside the app and not under it, so the app gives it the main window's theme, brightness, density and language through a frame it redraws when they change. A turn that runs or a request that waits is unchanged by opening, closing or docking back, and the first answer to a request settles it for every window, each saying where it was answered. The window's composer is the main window's own (`SessionComposer` over the app's `ComposerKit`, which `PopoutHub.kit` hands it): attaching by the button, a drop and a paste, the `/` commands, `@` mentions, Stop and Steer, the model, effort and mode, all act on the same conversation and the same attachments.

A conversation whose folder is on this computer can open it in VS Code or the file manager ("Open the workspace" in its header, and the command palette). The desktop app starts the program itself, never through a shell, with the folder as one argument; it refuses a path that is not an absolute, existing local folder (a relative path, a `..` part, a network share or device name on Windows). On Windows it starts `Code.exe`, found from the App Paths registry key, the install folders or `code.cmd` on PATH, and never `code.cmd` itself; on a Mac, the app bundle with id `com.microsoft.VSCode` through `open`; on Linux, `code` on PATH. A conversation on another host shows why it cannot, and a page served by a host shows no such action, since a page cannot start programs on the server. `lib/workspace/open_in.dart`'s `workspaceOpener` lists the actions by place (`header`, `palette`, `chip`, `files`): the Files surface asks it for `reveal` on an item.

- **Windows are caney's** (`package:caney`, pinned by commit in `pubspec.yaml`): the app asks `AppWindows.of(context)` for a window with a `WindowRequest` (`lib/popout/popout_window.dart`'s `popoutRequest` builds it: the title, the size and the widget the window draws) and `main.dart` starts the app through `WindowsHost.run` (`lib/popout/platform.dart`), whose root draws the windows beside the app. caney owns the native windows (Flutter's multi-window API, which Flutter may break in any release: `test/window_seam_test.dart` fails when a file of the app imports it) and the browser's windows that are views of the running app and the shims they need; the app keeps what a window shows and where it goes. A window is always a window of the one running app: there is no second copy of the app kept in step with it.
- **Desktop**: a window of Flutter's own. It draws the conversation the main window holds, the very objects, so there is no copy, no link and no second connection: what a person does in the window goes through the store like the main window's own actions, under the window's client name (`lib/popout/popout_conversation.dart`'s `LiveConversation`). Closing the main window hides it to the tray; closing a pop-out closes only that window.
- **Web**: in Chrome, Edge, Firefox or Safari on a Mac (caney's list of engines measured for it: Chromium, Gecko and WebKit without touch), when `web/flutter_bootstrap.js` started the engine in multi-view mode through caney's `caneyStart` (`web/caney_bootstrap.js`, with the two pages of the app that open no windows given as `viewsReason`: `mode=chat` is a frame, the extension's full page is `app`), a window is a browser window opened by the click itself with a view of the running app added to it, drawn from the same objects as the main view, as a desktop's windows are, tabs included. A browser that cannot show such a view (any browser on an iPhone or iPad, which is WebKit with touch and was not measured, so the app is one view there; the chat alone in a frame; the browser extension's pages) has no windows: `AppWindows.available` is false there and `AppWindows.webFallback` says why (`engine`, `frame`, `app`, `start` or `windowing`; the bootstrap leaves `window.caneyViewsReason`, and Settings, Appearance, Open in tells the person in words), and the actions that open one (a session's "Open in new window", a file's and a shell's, a tab's "Move to a new window") are not offered; the content stays in the page, and `[appearance] open_in = "new_windows"` opens it there too, as Settings says. The browser has to allow the pop-up. A paste key in a window of the browser pastes natively: the app does not intercept it. Files and links act through the window they are asked in, by caney's `package:caney/window_files.dart`: a link of the app opens with `openLink` (or `openLinkWhen`, for a page whose address comes after the click), the attach button and a form's file field pick with `pickFiles`, a conversation is a `FileDropArea` (`lib/chat/attach_drop.dart`) and its composer a `FilePasteArea`, an export is `saveFile`, and a terminal's clipboard acts in its view's document (`viewDocument`). caney's windows host cancels a drag of files over any window of the app where nothing takes it, so the browser does not open the file there. Whether the person is at the app, which the host's notices follow, is `AppWindows.attended`: the page or any window of it with the focus.
- Closing the conversation in the main window closes its window.

`[appearance] open_in` (Settings, Appearance, Open in) decides what a plain click does, on desktop and in the browser: `this_window` (the default) shows a session, a file or a shell where it is, and `new_windows` opens it in a window of its own (a click on a session in the list, on a file in the Files panel, a new shell from the panel's + menu). "Open in new window" is in each menu whichever is chosen. `PopoutHub.openInNewWindows` and `ItemWindows.openInNewWindows` carry it from the config.

The widget tests run over a fake of the windows seam (`test/popout_live_test.dart` for conversations, `test/item_windows_test.dart` for files and terminals, `test/tabs_test.dart` for tabs; each also has a platform with no windows and checks that no action is offered), and `test/window_seam_test.dart` runs caney's windows over the test binding's windows. `clients/browser/chromium/e2e/web_windows.mjs` drives the real session list, Files panel and terminal in Edge (its command is in the repo AGENTS.md). `integration_test/popout_test.dart` opens real windows on a desktop (`flutter drive --driver=test_driver/popout_test.dart --target=integration_test/popout_test.dart -d windows`, from a generated runner): the window answers a request and writes while the main window writes, a reply reaches both, the window's own close closes only it, and the main window's close puts it in the tray; then two sessions, a file and a terminal are each in a window at once, a message is sent and a request answered in the second session's window, the file's text is drawn in its window, and a command runs in the terminal window's real shell, which goes on running when that window is closed. A test binding has no native windows, so this needs `flutter drive`, which exits 0 whatever the driver saw unless the driver sets its own exit code (this one does).

## A coding task, end to end

`integration_test/coding_task_test.dart` does what a person would, in the desktop window and through its widgets only: it makes a throwaway project with a failing test, runs an agent there, has it fix the test, add one and rename a function, allows every question but one, stops a turn and continues it, attaches a file, closes the conversation and opens it again from **Earlier conversations**. Then it checks the project on disk, and that every kind of update the agent sent has a rendering of its own. Anything reaching outside the project's temporary directory fails the test: a question about it is refused and counted, and a tool that ran there unasked is counted too.

```sh
cd app
flutter test integration_test/coding_task_test.dart -d windows                              # scripted agent, nothing spent
CANOA_TEST_TASK_AGENT=Claude flutter test integration_test/coding_task_test.dart -d windows  # Claude, on your sign-in
```

With `Claude`, the test replaces the host's own source with an entry that has `setting_sources = ["project", "local"]`: Claude Code then starts without your user-level settings, while your login still applies. The preset people use is unchanged.

The scripted agent is the `stdio_agent` example of `crates/canoa-host` (`cargo build -p canoa-host --examples`), run with `--scripted`; the scripted run needs no Node, and only the Claude run needs `node` on PATH, for the project's own tests. `CANOA_TEST_SHOTS=<dir>` keeps a screenshot of each step, and `CANOA_TEST_UPDATES=<file>` the kind and shape of each distinct update. The file dialog is the one thing the test answers for the person: it picks the attached file itself. Reopening here is done after closing a conversation; after quitting, `integration_test/session_ledger_test.dart` does it.

Outside the test, `CANOA_EVENT_LOG=<file>` makes the app append the kind, shape and rendering of each distinct ACP update it receives, as a JSON line. A shape keeps the protocol's own words, such as a tool's `kind`, and replaces every other string with `"string"`, so nothing anyone wrote is kept. `test/fixtures/coding_task_updates.jsonl` is that record from a real Claude run, with the v2 kinds that run did not send (`plan_update`, `tool_call_content_chunk`, `notice`, the two compaction updates and a replayed attachment) from a run with the scripted stand-in; `test/chat_test.dart` replays it and fails if any kind would reach the fallback, which shows nothing.
