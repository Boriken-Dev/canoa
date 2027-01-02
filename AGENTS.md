# Canoa — repository orientation

Canoa uses a Rust workspace with focused crates, public contracts, cross-platform tests and a `clients/` directory for the browser extension and other chat clients of the host. `crates/` holds the core (the registry, the host, the C ABI, the launcher); `extensions/` holds the crates whose job is one optional feature (an agent, an account kind, a Store type, speech, a mail backend, the Office add-in), each a library the host names in `bundled.rs`.

| Shipped header | Covers |
| --- | --- |
| [`crates/canoa/AGENTS.md`](crates/canoa/AGENTS.md) | the `canoa` crate's public API |
| [`extensions/canoa-forge/AGENTS.md`](extensions/canoa-forge/AGENTS.md) | `canoa-forge`: GitHub, GitLab and Gitea content and GitHub releases |
| [`extensions/canoa-huggingface/AGENTS.md`](extensions/canoa-huggingface/AGENTS.md) | `canoa-huggingface`: Hub model, dataset and Spaces content |
| [`extensions/canoa-foundry/AGENTS.md`](extensions/canoa-foundry/AGENTS.md) | `canoa-foundry`: the OpenAI and Anthropic APIs over a local Foundry Local model, and its account kind |
| [`coqui-acp-litellm` API header](https://github.com/Boriken-Dev/coqui-acp/blob/main/crates/coqui-acp-litellm/AGENTS.md) | `coqui-acp-litellm`: the account kind of a LiteLLM proxy, one key for the OpenAI and Anthropic APIs, signed in through the proxy's SSO or set, with the key's budget |
| [`coqui-acp-openwebui` API header](https://github.com/Boriken-Dev/coqui-acp/blob/main/crates/coqui-acp-openwebui/AGENTS.md) | `coqui-acp-openwebui`: the account kind of an Open WebUI server, one key for its OpenAI and Anthropic APIs, signed in with a key made there, a password or LDAP, with the key's models and token usage |
| [`coqui-acp-gateway` API header](https://github.com/Boriken-Dev/coqui-acp/blob/main/crates/coqui-acp-gateway/AGENTS.md) | `coqui-acp-gateway` provides generic gateway accounts with a key and per-standard endpoints |
| [`extensions/canoa-openai/AGENTS.md`](extensions/canoa-openai/AGENTS.md) | `canoa-openai`: OpenAI speech and SDK services for accounts |
| [`extensions/canoa-piper/AGENTS.md`](extensions/canoa-piper/AGENTS.md) | `canoa-piper`: Piper's program and voices as a Store type, and the speech-output provider that reads text aloud with the installed copy |
| [`extensions/canoa-whisper/AGENTS.md`](extensions/canoa-whisper/AGENTS.md) | `canoa-whisper`: OpenAI's Whisper as one Store type read from Hugging Face: one download, a pill for each engine that runs it, and whisper.cpp's file written from it at install |
| [`extensions/canoa-whispercpp/AGENTS.md`](extensions/canoa-whispercpp/AGENTS.md) | `canoa-whispercpp`: whisper.cpp's speech provider, which runs a Whisper model inside the host's process, and the converter that writes the file it reads |
| [`extensions/canoa-candle/AGENTS.md`](extensions/canoa-candle/AGENTS.md) | `canoa-candle`: Whisper in pure Rust (Candle): the engine and the speech provider that runs a Whisper model inside the host's process |
| [`extensions/canoa-secrets/AGENTS.md`](extensions/canoa-secrets/AGENTS.md) | `canoa-secrets`: the secrets an agent may ask the person for (the `canoa-secrets` MCP server, the sealed relay to the app) and the `secrets/*` control methods, a `connection_layer` |
| [`extensions/canoa-kb/AGENTS.md`](extensions/canoa-kb/AGENTS.md) | `canoa-kb`: the knowledge tools (`kb_search`, `kb_list`, `kb_read`) over the knowledge of the overlays a session has, a `connection_layer` that adds their MCP server to the session and makes the indexes behind them |
| [`extensions/canoa-mail/AGENTS.md`](extensions/canoa-mail/AGENTS.md) | `canoa-mail`: the person's mail as a session service: the `canoa-mail` MCP server, the `mail/*` control methods, the Mail page of Settings, and the accounts of `[host.services.mail]` |
| [`extensions/canoa-mail/bindings/python/canoa-mail-sdk/AGENTS.md`](extensions/canoa-mail/bindings/python/canoa-mail-sdk/AGENTS.md) | `canoa_mail_sdk`: write a `mail_backend` in Python, or call the ones the host loaded |
| [`extensions/canoa-mail/bindings/js/canoa-mail-sdk/AGENTS.md`](extensions/canoa-mail/bindings/js/canoa-mail-sdk/AGENTS.md) | `canoa-mail-sdk`: the same in JavaScript |
| [`extensions/canoa-memory/AGENTS.md`](extensions/canoa-memory/AGENTS.md) | `canoa-memory`: the person's memory as a session service: the `canoa-memory` MCP server (`memory_search`, `memory_read`, `memory_write`, `memory_forget`, `memory_versions`), the `memory/*` control methods, the files under the host's home, and the exposure mark a session's writes carry |
| [`extensions/canoa-asks/AGENTS.md`](extensions/canoa-asks/AGENTS.md) | `canoa-asks`: what an agent leaves for the person while it goes on working ("For you"): the `canoa-asks` MCP server (`ask_add`, `ask_list`, `ask_read`, `ask_update`, `ask_withdraw`; every result carries the person's answers the session has not been given), the `asks/*` control methods and the `asks/changed` push, the asks kept in SQLite under the host's home |
| [`extensions/canoa-microsoft-mail/AGENTS.md`](extensions/canoa-microsoft-mail/AGENTS.md) | `canoa-microsoft-mail`: Exchange Server, Microsoft Graph, and classic Outlook `mail_backend` providers |
| [`extensions/canoa-proxy/AGENTS.md`](extensions/canoa-proxy/AGENTS.md) | `canoa-proxy`: a `host_daemon` that runs a loopback CONNECT proxy for as long as the host runs, with its credential made by the host and kept in its secret store, and what it publishes (`HTTPS_PROXY`, `[ext.proxy]`, the route `localproxy`) in force while it is ready |
| [`extensions/canoa-ntfy/AGENTS.md`](extensions/canoa-ntfy/AGENTS.md) | `canoa-ntfy`: the phone push notifier: notices posted to a ntfy-style server, and an approval's buttons answered through a topic made for it |
| [`extensions/canoa-containers/AGENTS.md`](extensions/canoa-containers/AGENTS.md) | `canoa-containers`: the portal's `docker` and `kubernetes` controllers, which run each person's host in a container of a Docker or Podman engine or in a pod of a cluster, through their HTTP APIs |
| [`extensions/canoa-sqlite/AGENTS.md`](extensions/canoa-sqlite/AGENTS.md) | `canoa-sqlite`: the `history_store` provider that keeps recorded conversations and every turn's properties in one SQLite file |
| [`clients/dart/canoa_client/AGENTS.md`](clients/dart/canoa_client/AGENTS.md) | `canoa_client`: what the app and a program without Flutter share: the control channel, the ACP client, the agents, sources, accounts and session list, remembered permissions and the words |
| [`crates/canoa-host/AGENTS.md`](crates/canoa-host/AGENTS.md) | `canoa-host`: the `canoa` program, canoa.cfg's `[host]`, its command line and library |
| [`crates/canoa-ffi/AGENTS.md`](crates/canoa-ffi/AGENTS.md) | `canoa-ffi`: the C ABI that runs the host inside an application |
| [`crates/canoa-launch/AGENTS.md`](crates/canoa-launch/AGENTS.md) | `canoa-launch`: the portable `CanoaUI.exe` and `canoa-pack` |
| [`extensions/canoa-office/AGENTS.md`](extensions/canoa-office/AGENTS.md) | `canoa-office`: the COM add-in DLL for classic desktop Office, its per-user registration script, and the tools it offers the host's sessions over the open Outlook, Word, Excel or PowerPoint |
| [`extensions/canoa-agentic-host/AGENTS.md`](extensions/canoa-agentic-host/AGENTS.md) | `canoa-agentic-host`: Bohío's environments (a node, a machine over the secure shell) as providers of the `environment` kind, through `agentic-host-bohio` |
| [`extensions/canoa-claude/AGENTS.md`](extensions/canoa-claude/AGENTS.md) | `canoa-claude`: Claude Code's provider re-export, source preset and Store recipe |
| [`extensions/canoa-codex/AGENTS.md`](extensions/canoa-codex/AGENTS.md) | `canoa-codex`: the same for Codex |
| [`extensions/canoa-grok/AGENTS.md`](extensions/canoa-grok/AGENTS.md) | `canoa-grok`: Grok's source preset and Store recipe |
| [`extensions/canoa-guacara/AGENTS.md`](extensions/canoa-guacara/AGENTS.md) | `canoa-guacara`: every provider of Guácara's kind as a secret provider, the system's store and the sealed file among them, and the login of an account as an item of such a vault, with its holds and watches |
| [`extensions/canoa-node/AGENTS.md`](extensions/canoa-node/AGENTS.md) | `canoa-node`: Node.js as a Store program |
| [`extensions/canoa-python/AGENTS.md`](extensions/canoa-python/AGENTS.md) | `canoa-python`: CPython as a Store program |
| [`extensions/canoa-rust/AGENTS.md`](extensions/canoa-rust/AGENTS.md) | `canoa-rust`: the Rust toolchain (compiler, Cargo, standard library) as a Store program, from the Rust project's channel manifests |
| [`extensions/canoa-git-bash/AGENTS.md`](extensions/canoa-git-bash/AGENTS.md) | `canoa-git-bash`: Git for Windows' portable Bash as a Store program |
| [`extensions/canoa-powershell/AGENTS.md`](extensions/canoa-powershell/AGENTS.md) | `canoa-powershell`: PowerShell 7 as a Store program |
| [`extensions/canoa-bitwarden/AGENTS.md`](extensions/canoa-bitwarden/AGENTS.md) | `canoa-bitwarden`: Bitwarden's command line as a Store program, the `secrets` Store type and the Bitwarden secret provider (a JavaScript library) |
| [`extensions/canoa-pi/AGENTS.md`](extensions/canoa-pi/AGENTS.md) | `canoa-pi`: Pi's provider re-export, source preset and Store recipe |
| [`extensions/canoa-antigravity/AGENTS.md`](extensions/canoa-antigravity/AGENTS.md) | `canoa-antigravity`: Antigravity's source preset, Store recipe, usage reader and coqui-acp account provider re-export |
| [`extensions/canoa-opencode/AGENTS.md`](extensions/canoa-opencode/AGENTS.md) | `canoa-opencode`: OpenCode's source preset and Store recipe |

## Layout

| Path | Responsibility |
| --- | --- |
| `app/` | The Flutter chat client: web, desktop and the extension's UI |
| `clients/dart/canoa_client/` | The app's client code that needs no Flutter (the control channel, the ACP client and what goes with a message, the agents, sources and accounts, the session list, remembered permissions, drafts, worktrees, the words and the brand), which `app/` depends on by path; a test fails when its imports reach Flutter or `dart:ui` |
| `app/native/` | The app's own plugin: builds `crates/canoa-ffi` with the desktop runner and declares its C ABI |
| `crates/canoa/` | Registry, service descriptors and deny-by-default authorization, which the host uses |
| `extensions/canoa-forge/` | REST content sources for GitHub, GitLab and Gitea repositories and GitHub releases |
| `extensions/canoa-huggingface/` | REST content source for Hugging Face Hub trees and commit-specific downloads |
| `crates/canoa-host/` | The host: serves stdio ACP agents and Guatiao providers from canoa.cfg to paired keys, on loopback, and the web app; `examples/` holds the programs the tests run (`stdio_agent`, also scripted with `--scripted`; `web_peer`, the page's peer; `mcp_server`; `harness_standin`; `environment_standin`, two stand-in environments; `store_control`, the control channel over standard streams with a stand-in program as its only Store) |
| `extensions/canoa-{claude,codex,grok,pi,antigravity}/` | One agent each: its source preset, its Store recipe and, for Claude, Codex, Pi and Antigravity, the coqui-acp account provider re-exported; `canoa-host` depends on them and wraps each recipe as a Store provider |
| `extensions/canoa-foundry/` | Foundry Local: Anthropic Messages, OpenAI Responses and chat completions translated to one chat completion, the engines that run it (the person's Foundry Local service, or its Rust SDK) and the `foundry-local` account kind; the host's `gateway` serves it on loopback |
| `coqui-acp-anthropic`, `coqui-acp-openai` and `coqui-acp-gemini` (coqui-acp dependencies) | Anthropic, OpenAI and Gemini API-key accounts, registered by the host's `bundled.rs` |
| `coqui-acp-litellm` (dependency) | A LiteLLM proxy as an account: one address and one virtual key that provide `openai-api` and `anthropic-api`, made by the proxy's SSO (the browser, the key handed back to a loopback address) or by a key you set, listing the proxy's models and reporting the key's budget and limits; offered through its library like `canoa-foundry`, so `canoa-host` names it in one line of `bundled.rs` |
| `coqui-acp-openwebui` (dependency) | An Open WebUI server as an account: its address and one key that provide `openai-api` and `anthropic-api`, made by a key you set or by signing in with a password or LDAP, listing the person's models and reporting their token usage; offered through its library like `canoa-foundry`, so `canoa-host` names it in one line of `bundled.rs` |
| `extensions/canoa-agentic-host/` | Bohío's environments for `[host.environments]`: the providers `bohio` (a Bohío node) and `ssh` (programs, SFTP files and terminals over the secure shell) that `agentic-host-bohio` offers on agentic-host's kinds; offered through its libraries, so `canoa-host` names them in two lines of `bundled.rs` (this machine is `local`, which the host registers from `agentic-host-bohio`) |
| `extensions/canoa-openai/` | OpenAI's speech for accounts (and its voices as the `speech_say_openai` provider, whose models come from the account's `GET /v1/models` and whose voices and end dates come from OpenAI's API description): the speech-to-text an `account_speech` description (the `openai-api` standard at OpenAI's own address, where a recording is posted, the credential that holds the key, the models and their end dates), offered through its library like `canoa-foundry`, so `canoa-host` names it in one line of `bundled.rs` |
| `extensions/canoa-proxy/` | A local proxy and the worked example of a daemon: a `host_daemon` (`canoa::host_daemon`) the host runs for as long as it runs, which plans the person's program (`[ext.proxy]`), has the host make a credential and keep it in its secret store, and while it is ready publishes `HTTPS_PROXY` and `NO_PROXY` for every program, its address and credential reference under `[ext.proxy]` and the route `localproxy`; it stays stopped while an upstream password it is configured with is not in the store; its `server` module is a small loopback CONNECT proxy, which `examples/standin.rs` runs; offered through its library like `canoa-ntfy`, so `canoa-host` names it in one line of `bundled.rs` |
| `extensions/canoa-ntfy/` | The phone push notifier, a `notifier` provider (`ntfy`) offered through its library like `canoa-foundry`, so `canoa-host` names it in one line of `bundled.rs`: a notice is a JSON post to a ntfy-style server, and an approval carries two `http` buttons whose answer comes back on a topic only that notice holds; its `standin` feature is a ntfy server on loopback for tests |
| `extensions/canoa-containers/` | Docker, Podman and Kubernetes for the portal: the `docker` and `kubernetes` providers of the `instance_controller` kind (a container and a volume, or a pod, a secret and a claim, for each person, found again by name and label; the host reached over a TCP link with a key put in the container as a file or mounted from a secret; Podman's own create for the person's range of ids; `hostUsers: false` for a pod) over a small client of the HTTP API (Unix socket, Windows named pipe, TCP, TLS with a certificate authority and client certificate, a bearer token); offered through its library like `canoa-ntfy`, so `canoa-host` names it in one line of `bundled.rs`; its `standin` feature is an engine and a cluster's API on loopback for tests |
| `extensions/canoa-sqlite/` | SQLite as the default `history_store` provider (over coqui-db's records; `canoa-host` carries it, and coqui-db is the only crate that names `rusqlite`): the typed tables of `canoa::history_store::schema` in `history.sqlite3` under the host's home, each migration kept as a record of a catalog table, the `Simple` text index on `events.text`, a read-only `sql` capability and `compact`; a file an earlier build made is refused and left as it was |
| `extensions/canoa-piper/` | Piper: its text-to-speech program (the publishers' releases, each file checked against its SHA-256) and two voices as the Store type `piper`, the voices page of that type and the `speech_say_piper` provider that speaks with the installed copy; offered through its library like `canoa-whispercpp`, so `canoa-host` names it in one line of `bundled.rs` |
| `extensions/canoa-whisper/` | The Whisper Store type: the models are OpenAI's Whisper repositories as Hugging Face lists them (`whisper_hf`, no model named in the crate), each downloaded once as its folder (`config.json`, `tokenizer.json`, `model.safetensors`, every file checked by the hash the listing states) and run by Candle as it is or, with the `whispercpp` feature, by whisper.cpp from the GGML file the install writes (`write_ggml`, in the form the person picks, and again later from the same folder for a model installed before the engine was added); each item names its engines in `canoa.models/1` and the tile draws a pill for each; its `catalog` (Hugging Face's listing as repositories and models, also built without the `host` feature for WebAssembly) is read by the web app too; offered through its library like `canoa-foundry`, so `canoa-host` names it in one line of `bundled.rs` |
| `extensions/canoa-whispercpp/` | whisper.cpp, compiled into the host (`whisper-rs`; building it needs cmake, a C++ compiler and libclang, and `clang-cl` and Ninja on Windows on ARM, see its header): the `speech_whisper` provider that transcribes with a model's `ggml.bin` in the host's process, and `convert`, which writes that file from a Hugging Face Whisper folder; the models are the `whisper` Store type's; offered through its library like `canoa-foundry`, so `canoa-host` names it in one line of `bundled.rs` |
| `extensions/canoa-candle/` | Whisper in pure Rust over Candle (no C or C++ to build): the engine (without the `host` feature it compiles to WebAssembly) and the `speech_whisper_candle` provider that transcribes with a model's three files in the host's process; the models are the `whisper` Store type's; offered through its library like `canoa-whispercpp`, so `canoa-host` names it in one line of `bundled.rs` |
| `extensions/canoa-rust/` | The Rust toolchain as a Store program: `rust_store` (the project's `rustc`, `cargo` and `rust-std` archives, each checked by the SHA-256 of its channel manifest and merged into one folder you own, no `rustup`) and the `rust_releases` catalog generator (default label `rustlang`); offered through its library like `canoa-node`, so `canoa-host` names it in one line of `bundled.rs` |
| `extensions/canoa-{node,python,git-bash,powershell,bitwarden}/` | Store libraries for Node.js, CPython, Git Bash, PowerShell 7 and Bitwarden CLI (`bitwarden_extension` adds the `secrets` Store type); each offered through its `library` in `crates/canoa-host/src/bundled.rs`, while `canoa-host` derives runtime, PATH, command and secret-program lists from registered `StoreInfo` and `StoreExtension` descriptions |
| `extensions/canoa-secrets/` | The secret prompts, a `connection_layer` (`canoa::connection_layer`) the host carries in `bundled.rs`: the `canoa-secrets` MCP server and its loopback server, the session binding that follows each session's permission mode, the `_coqui_acp/secret_*` relay to the person's app, and `secrets/providers`, `list`, `reveal`, `forget`, `configure`, `set` and `unlock`; the host keeps the vault accounts keep their credentials in, its identity (`LayerHost::sealing`) and the seam (`crates/canoa-host/src/layers.rs`, `secrets/seam.rs`) |
| `extensions/canoa-kb/` | The knowledge tools, a `connection_layer` (`canoa::connection_layer`, id `kb`) the host carries in `bundled.rs`: the `canoa-kb` MCP server (`kb_search`, `kb_list`, `kb_read`, answered by coqui-aos's knowledge session) and its loopback server and bearers, the indexes of each overlay version (words, and vectors with an embedder), the `llm` search mode and the built-in skill; what it reaches of the host (the `[host.kb]` table, the state folder, the models that embed and order, what each connection's profile applied) is `canoa::connection_layer::knowledge::KnowledgeHost`, which the host implements in `crates/canoa-host/src/layers/knowledge.rs` over `assist` (`kb/offers` and `kb/test` stay the host's) |
| `coqui-acp-gateway` (dependency) | Generic API gateway accounts, registered by the host in `bundled.rs` |
| `extensions/canoa-mail/` | The mail service, a `session_service` library (`canoa::session_service`) the host carries in `bundled.rs`: the `canoa-mail` MCP server and its skill, the `mail/accounts`, `mail/add`, `mail/test` and `mail/remove` methods, the Mail section of Settings, and `[host.services.mail]`; its mailboxes are opened through the `mail_backend` providers the host loaded (a script writes or calls one with the SDKs under `bindings/`, written from `include/canoa-mail.kinds.json` by `bindings/*/canoa-sdk/tools/write_extension_sdk.*`), and the host keeps only the seam (`crates/canoa-host/src/services.rs`: what a service reaches of the host, the MCP server it is given, the namespace of its control methods) |
| `extensions/canoa-memory/` | The memory service, a `session_service` library (`canoa::session_service`) the host carries in `bundled.rs`: the `canoa-memory` MCP server and its skill, the `memory/list`, `read`, `versions`, `write`, `forget`, `clear` and `context` methods, `[host.services.memory]`, and the store as Markdown files under `memory/` of the host's home; the rules are the shared memory contract's, written once over `MemoryStore` and `MemoryHost`, and `tests/vectors.rs` runs its 200 conformance cases; the host keeps each session's exposure (`crates/canoa-host/src/services.rs`) and hands it to the service, which marks what the session writes |
| `extensions/canoa-asks/` | The asks service, a `session_service` library (`canoa::session_service`) the host carries in `bundled.rs`: the `canoa-asks` MCP server and its skill, the `asks/list`, `read`, `answer`, `reply`, `later`, `dismiss` and `reopen` methods and the `asks/changed` push, `[host.services.asks]`, and the asks as rows of coqui-db's records in `asks.sqlite3` under `asks/` of the host's home; a session's workspace is the folder it was opened with (`ToolCall::folder`), the person's answer is written only by the control methods and given to the session with the result of its next tool call; the host keeps the seam (`crates/canoa-host/src/services.rs`: the folder, the push to the windows whose key may read services) |
| `extensions/canoa-microsoft-mail/` | Microsoft mail backends: Exchange Server (`ews`), Microsoft Graph (`graph`), and classic Outlook (`outlook`) as `mail_backend` providers (`canoa_mail::mail_backend`, the kind `canoa-mail` defines), offered through its library like `canoa-foundry`, so `canoa-host` names it in one line of `bundled.rs` |
| `crates/canoa-ffi/` | The host as a library inside an application, behind a small C ABI; the only crate with `unsafe`, bar six modules of `canoa-host` (`usage_splice/members/win32.rs`, the Windows process table and each process's CPU time, working set and start time; `replace.rs`'s `native`, `ReplaceFileW`; `awake.rs`'s `win32`, `SetThreadExecutionState`; `free_memory.rs`'s `win32`, `GlobalMemoryStatusEx`; `run/detach.rs`'s `win32`, `SetHandleInformation`; `network/stop_listening.rs`, macOS's `disconnectx` on a listening socket; `spawn/pty.rs`, the child's setup between fork and exec; `terminal/pty_windows.rs`, the pseudo-console calls; `test_isolation.rs`, test builds only, the write to a test process's environment that keeps it out of the person's folders) one Windows test module of `canoa-microsoft-mail` (`sspi_server.rs`, test code that plays a server for Windows' security package) and one module of `canoa-whispercpp` (`native.rs`, a memory map of the weights being converted and ggml's quantizer); `crates/canoa-host/tests/unsafe_modules.rs` fails when one is added without being written down here and in that crate's header |
| `app/web_whisper/` | Whisper in the web app: `canoa-candle`'s engine as WebAssembly, built by `app/tool/build_whisper.py` into `app/web/whisper/` (generated, never committed) beside `app/web/whisper_worker.js`, the worker that reads the same publisher's listing, fetches a model from the addresses it gives, keeps it in the browser's cache and transcribes; `app/lib/voice/web_whisper.dart` is the dictation backend; its crates are the offline mirror's `crates-web_whisper` |
| `crates/canoa-launch/` | The Windows portable launcher: carries the built app folder, unpacks it once per version, verifies and starts it; `app/tool/portable.py` builds it and the Linux AppImage |
| `extensions/canoa-office/` | The COM add-in for classic desktop Office on Windows (Windows-only `cdylib`): the interfaces Office calls, a ribbon button and a task pane, loaded in the Office process, and the application's object model as the tools of the host's `@tools` (`src/tools/`, safe code over one trait with a scripted stand-in; the host takes them through the door's `@office-tools`); `tools/office_addin.ps1` registers it under HKCU. `unsafe` is confined to its COM-glue files, which a test lists |
| [`clients/terminal/`](clients/terminal/AGENTS.md) | Standalone Dart chat client for an ACP agent over standard streams, drawn inline in the terminal |
| `clients/browser/chromium/` | MV3 browser extension code and permission policy |
| `clients/office/` | The Office add-in: manifests for Outlook and for Word, Excel and PowerPoint, rendered for an origin by `render.mjs`; the task pane page that frames the chat-only app for the open item; `canoa-host` carries the pages and serves them with `[host.web] office = true` |
| `bindings/python/canoa-sdk/`, `bindings/js/canoa-sdk/` | The SDKs for writing a provider in Python or JavaScript: one base class per kind, a settings form from a dataclass or `s` schema; their kinds are written from `crates/canoa/include/canoa.*.kinds.json` (`tools/write_kinds.{py,mjs}`, `--check`); their `AGENTS.md` is the API |
| `examples/providers/` | One provider per kind in each language, written with the SDKs; `crates/canoa-host/tests/script_providers.rs` loads them through the host |
| `docs/` | Architecture and interoperability contracts; `docs/roadmap.md` is the one status table |
| `tools/` | `test.py` and `slow_tests.txt` (the changed-only test runner and the tests it skips unless `--slow`), `build.py`, `build.cfg` and `sdk.lock`: the shared build tool copied from Boriken-Dev/agent-overlays (`python tools/build.py help`), which writes and checks the deps branch (four vendor folders, pub, the CDN files, the Office.js tree), seeds the offline build, checks a Flutter checkout and its fonts, holds the SDK rows and scans; what stays Canoa's: the Flutter pin (`flutter.pin`, `flutter_pin.py get|check`), the pins of the CDN fonts (`cdn_files.json`, `fallback_fonts.py pin`) and of Office.js (`office_js.json`, `office_js.py pin`), `docs_brand.py` and the icon tools |

## Project identity

- Publisher and primary domain: **Boriken Dev** (`boriken.dev`); GitHub organization `Boriken-Dev`.
- Use `dev.boriken.*` for reverse-DNS identifiers (Android application IDs, Apple bundle IDs, native messaging hosts). Canoa uses `dev.boriken.canoa` as its base identifier.
- Keep ecosystem-native package naming: Rust crates use hyphens (`coqui-transport-web`), Dart packages underscores, and scoped npm packages must use a verified scope. Do not invent a claimed publishing scope.
- Documentation remains at GitHub Pages until DNS is configured for a custom domain. Do not claim hypothetical URLs are live.

## Rules

- Canoa is one implementation of an interoperable concept. No proprietary agent gateway is required.
- Prefer WebTransport over HTTPS, with explicit WSS fallback on connection/path timeout or failure; plain WS is fine where the link is sealed in-band (the paired Noise or WebCrypto channel), and unsealed plain WS stays a loopback-only development exception. Do not retry unacknowledged agent operations automatically.
- Browser clients must authenticate peer identity through an independently implementable versioned wire profile; a claimed peer ID or TLS hostname alone is not proof of pairing.
- The extension owns its permissions for webpages and agents independently of the native host.
- Permissions are scoped by verified peer, client origin, tab/document and capability, and default to deny. Navigation and revocation close the access.
- Agent permissions and browser permissions are distinct: neither can override the other's rejection.
- Peer identity and key continuity should reuse coqui-peer primitives but not require clients to use the Rust crate.
- ACP, MCP, and WebMCP are different protocols/APIs; never assert a webpage's WebMCP tool is an HTTP MCP server.
- Add crates only for genuine public contracts. No forwarding-only crates.

## Commands

How to set up, build, test and contribute, for a person or an agent, is in [`docs/development.md`](docs/development.md). The everyday check is `tools/test.py`, which runs only what a change touches and leaves out the tests of `tools/slow_tests.txt`; the raw commands follow it.

```sh
python tools/test.py --list            # the plan for what changed against origin/main (--base REF), and why each package or file is in it; runs nothing
python tools/test.py                   # fmt, clippy -D warnings and cargo test (--all-features) on the changed packages and their dependents, the Flutter tests importing a changed file, the SDK, docs and tools checks; logs in target/test-logs/
python tools/test.py --all --slow      # every package and test, the slow ones too; --only rust|flutter|js|py|docs (repeatable), --jobs N
(cd tools && python -m unittest test_test)   # its planning tests, like the other tools' tests
python tools/dev.py setup [--prefix DIR] [--platforms web,windows] [--agents]   # first: the pinned SDK (build.py sdk install), .env, the Flutter tool, flutter pub get --enforce-lockfile; --agents writes .mcp.json, .codex/config.toml and .claude/skills (ignored)
eval "$(python tools/dev.py env)"      # --shell pwsh|cmd: the SDK first on PATH, FLUTTER_ROOT and the two variables just below
python tools/dev.py check              # exit 1 when the SDK, the Flutter tool, .env or the agent files are missing or stale
(cd tools && python -m unittest test_dev)
export CANOA_WEB_DIST="$PWD/crates/canoa-host/tests/site"   # --all-features builds canoa's web feature, which needs a site
export CANOA_DEPS=<a checkout of the deps branch>           # the host carries Office.js from its cdn/office-js/; CANOA_OFFICE_JS=cdn instead names Microsoft's address and needs none
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --all-features
CANOA_TEST_PYTHON=python3 cargo test -p canoa-host --test python_source   # a Python with its shared library; ignored without
CANOA_TEST_PYTHON=python3 CANOA_TEST_NODE=node cargo test -p canoa-host --lib profile -- --ignored   # real pip and npm against a folder of wheels and a loopback registry; ignored, with the variable they need as the reason, without them
CANOA_TEST_STDIO_PROVIDER=<libcoqui_acp_harness-stdio-provider> CANOA_TEST_FAKE_STDIO=<fake_stdio_cli> cargo test -p canoa-host --test history_replay -- --ignored   # coqui-acp builds both with `--features kind --examples`
# A test that needs what a machine may not have is `#[ignore = "<what it needs>"]`, never a pass that did not run; `cargo test` reports the count. Run the ones this machine can:
cargo test -p canoa-host --lib -- --ignored a_skill_directory_that_is_a_link a_link_to_a_file_outside a_dot_name_is_refused_by_its_short_name   # Windows: symbolic links (Developer Mode or elevated) and 8.3 short names
CANOA_AOS_VECTORS=<agent-overlay-spec>/tests/vectors cargo test -p canoa-host --all-features --lib the_specifications_vectors -- --ignored --nocapture   # the overlay specification's cases through the host's own reading of overlays; prints passed, failed and not applicable per file, and fails while any case does
cargo test -p canoa-launch --lib -- --ignored a_base_folder_cannot_vouch   # Windows: elevated, for the restore privilege
cargo test -p canoa-host --all-features -- --ignored discover_nearby_reports a_connection_from_another_user   # Linux: passwordless sudo and setpriv
CANOA_TEST_SSH=/usr/sbin/sshd cargo test -p canoa-host --test environments_ssh -- --ignored   # Linux: a machine over the secure shell as an environment, against a private sshd on loopback the test starts (ssh-keygen on PATH); ignored without the variable
(cd app && flutter analyze && flutter test)
# Builds read only the deps checkout and the pinned SDK (`python tools/build.py flutter precache-check --flutter-root $FLUTTER_ROOT --platform web`), with the network off (`offline run`); one that lacks something stops and names it. `--online` is the refresh-the-mirror exception
python app/tool/build.py pwa   # or chromium, office, desktop [--portable]; CANOA_DEPS names the deps checkout
(cd app/tool && python -m unittest test_build test_no_network test_portable test_envfile test_brand)   # includes the tests that fail when a build falls back to the network
python app/tool/portable.py fetch   # Linux --portable: appimagetool and its runtime (digests in tools/sdk.lock), the one step of the builds that uses the network
python tools/build.py self check --from <a Boriken-Dev/agent-overlays checkout>   # tools/build.py is that repository's copy: change it there, then `self update COMMIT --from DIR`; without --from the check downloads the file at the commit its line 3 names
python tools/build.py sdk check   # tools/sdk.lock against Cargo.lock's rust-version, tools/flutter.pin and app/tool/noise_wasm.lock's wasm-bindgen
python tools/build.py flutter precache-check --flutter-root $FLUTTER_ROOT   # version, engine and Dart of the SDK against the lock
python app/tool/native_notices.py   # app/assets/native_notices.txt, the licences About lists for the host library's crates and the fonts: run after Cargo.lock or a font changed; --check exits 1 when it is stale
python tools/build.py scan   # the archive and binary scan of the working tree (PASS or FAIL); `scan --tree DIR` for the deps checkout
(cd app && flutter test integration_test/desktop_test.dart -d windows)   # or -d linux; needs CANOA_TEST_HOST
# the chat's connection code against the real host
cargo build -p canoa-host --bin canoa --examples
(cd app && CANOA_TEST_HOST=../target/debug/canoa flutter test test/host_test.dart)
# the app's reading of `settings/sections`, `accounts/catalog` and `store/models` against a real `canoa serve` whose vendor homes, data folder and PATH are the test's own (needs the examples built)
(cd app && CANOA_TEST_HOST=../target/debug/canoa flutter test test/control_wire_host_test.dart)
# the app's Store code against the real control channel and a stand-in program (needs the examples built)
(cd app && CANOA_TEST_HOST=../target/debug/canoa flutter test test/program_store_host_test.dart)
# the host as a library in a test process, and a standalone canoa on the same home
cargo build -p canoa-ffi --lib
(cd app && CANOA_TEST_LIBRARY=../target/debug/canoa_ffi.dll CANOA_TEST_HOST=../target/debug/canoa flutter test test/host_library_test.dart)   # libcanoa_ffi.so on Linux
# earlier Claude and Codex sessions brought in through the host library, from fixture folders the programs' own variables name (the person's are never read)
(cd app && CANOA_TEST_LIBRARY=../target/debug/canoa_ffi.dll CANOA_TEST_HOST=../target/debug/canoa CLAUDE_CONFIG_DIR=test/fixtures/import_homes/projects_home CODEX_HOME=test/fixtures/import_homes/sessions_home flutter test test/session_import_host_test.dart)
# the built app hosting the scripted agent from its library, with no canoa on disk; needs a runner and the examples built
(cd app && flutter test integration_test/embedded_host_test.dart -d windows)   # or -d linux
# main.dart's own main in the built app, one step a run on a new empty DIR: first (no canoa.cfg), flag, config, hosted
(cd app && CANOA_TEST_LAUNCH_STEP=first CANOA_CONFIG=DIR/canoa.cfg AGENTIC_PEER_HOME=DIR/home flutter test integration_test/launch_test.dart -d windows)
# typing into a real shell in the built app, in a conversation's panel and in the Terminal section, on a new empty DIR: keys and a click through SendInput (an unlocked desktop, the window brought in front; hands off meanwhile), or CANOA_TEST_INPUT=posted for Windows' messages posted to the engine's window, which runs locked
(cd app && CANOA_CONFIG=DIR/canoa.cfg flutter test integration_test/terminal_input_test.dart -d windows)
(cd clients/browser/chromium && npm test)
(cd clients/office && npm test)
(cd bindings/js/canoa-sdk && npm test && node tools/write_kinds.mjs --check)   # typecheck, unit tests, and whether the kinds are current
(cd bindings/python/canoa-sdk && python tools/write_kinds.py --check)
# agents driving a real browser through the extension, headless on a profile of the run's own: every tool (CANOA_E2E_BUILD=plain for the build without the debugger), the install command and the extension's own reload, and `canoa mcp-config --browser` through a host the run starts (it registers `dev.boriken.canoa.e2e.p<its process id>` for this user and removes it, and what a killed run left)
(cd clients/browser/chromium && CANOA_E2E_BROWSER=<Edge> node e2e/drive.mjs)
(cd clients/browser/chromium && CANOA_E2E_BROWSER=<Edge> CANOA_E2E_PYTHON=<python> node e2e/self_update.mjs)
(cd clients/browser/chromium && CANOA_E2E_BROWSER=<Edge> CANOA_E2E_HOST=<canoa> node e2e/browser_mcp.mjs)
# "For you" in the side panel of a browser holding only the `asks` grant, and the `?ask=` link on the host's web page
# (needs `build.py chromium`, then `build.py pwa`)
(cd clients/browser/chromium && CANOA_E2E_BROWSER=<Edge> CANOA_E2E_HOST=<canoa> CANOA_E2E_WEB=../../../app/build/web [CANOA_E2E_SHOT=<dir>] node e2e/asks_panel.mjs)
# the built web app in a real browser: no service worker, every request to its own origin, symbols, emoji and CJK drawn from the fonts `build.py` copies in
(cd clients/browser/chromium && CANOA_E2E_BROWSER=<Edge> CANOA_E2E_HOST=<canoa> CANOA_E2E_AGENT=<stdio_agent> CANOA_E2E_WEB=../../../app/build/web [CANOA_E2E_SHOT=<png>] node e2e/web_fonts.mjs)
# a real voice's audio (Piper's `--output_raw`, 22050 Hz) played by the web app's own Web Audio player in a real browser; CANOA_E2E_TELL_RATE=44100 is the control that must fail
(cd app && dart compile js -O1 -o <dir>/page.js tool/voice_page.dart)
(cd clients/browser/chromium && CANOA_E2E_BROWSER=<Edge> CANOA_E2E_PAGE=<dir> CANOA_E2E_PCM=<voice.pcm> node e2e/voice_pcm.mjs)
# copy and paste in the terminal of the web app, in a real browser: key events through the engine, the browser's paste event with no clipboard permission, Ctrl+Shift+C and Ctrl+C
(cd app && flutter build web --release --no-web-resources-cdn -t tool/terminal_page.dart -o <dir>)
(cd clients/browser/chromium && CANOA_E2E_BROWSER=<Edge> CANOA_E2E_PAGE=<dir> node e2e/terminal_clipboard.mjs)
# the web app's windows in a real browser: a session, a file and a terminal each in a browser window that is a child of the page, a message sent and a command run from them, a terminal window closed with its shell still running, and `[appearance] open_in` changing what a click on a session or a file does
(cd app && flutter build web --release --no-web-resources-cdn -t tool/windows_page.dart -o <dir>)
(cd clients/browser/chromium && CANOA_E2E_BROWSER=<Edge> CANOA_E2E_PAGE=<dir> [CANOA_E2E_SHOT=<dir for pictures>] node e2e/web_windows.mjs)
# the app's shortcut table in a release build, in a real browser: each of several chords does its own action
(cd app && flutter build web --release --no-web-resources-cdn -t tool/shortcuts_page.dart -o <dir>)
(cd clients/browser/chromium && CANOA_E2E_BROWSER=<Edge> CANOA_E2E_PAGE=<dir> node e2e/shortcuts.mjs)
# the settings forms in a real browser (the guatiao module fetched after the first frame, a form filled in through the accessibility tree, what the host wrote read back from canoa.cfg, the module blocked and then answering); CANOA_E2E_BRIGHTNESS=light draws the pictures in the light theme
(cd clients/browser/chromium && CANOA_E2E_BROWSER=<Edge> CANOA_E2E_HOST=<canoa> CANOA_E2E_WEB=../../../app/build/web [CANOA_E2E_SHOT=<dir>] node e2e/settings_forms.mjs)
# the same run in Firefox, headless and muted, over WebDriver BiDi (caney's tool/browser_test/bidi.mjs): CANOA_E2E_FIREFOX and CANOA_E2E_BIDI in place of CANOA_E2E_BROWSER
(cd clients/browser/chromium && CANOA_E2E_FIREFOX=<firefox> CANOA_E2E_BIDI=<caney>/tool/browser_test/bidi.mjs CANOA_E2E_HOST=<canoa> CANOA_E2E_WEB=../../../app/build/web node e2e/settings_forms.mjs)
# one settings form in the built desktop app (the library is canoa_ffi alone: no guatiao library is shipped or looked for); needs a runner and the examples built
(cd app && flutter test integration_test/settings_form_test.dart -d windows)   # or -d linux
# providers written with the SDKs, loaded through the host (Python needs its shared library; JavaScript needs a C compiler for QuickJS)
CANOA_TEST_PYTHON=python3 CANOA_TEST_JS=1 cargo test -p canoa-host --test script_providers   # needs `cargo build -p canoa-host --example stdio_agent`
(cd bindings/python/canoa-sdk && GUATIAO_LIBRARY=<guatiao_source_py built by the test> PYTHONPATH=<guatiao>/bindings/python/guatiao/src pytest)
mkdocs build --strict   # placeholders ({{ name }}, {{ program }}, ...) name the product in docs/*.md; BRAND_FILE=<brand.json> builds the site in another brand's names and mark, the look stays the default's
(cd app && CANOA_WRITE_LOOK=1 flutter test test/docs_look_test.dart)   # rewrites docs/assets/look.json after a change to the default look; plain, the test fails when it is stale
cargo test -p canoa-host --test typed_boundaries   # the ratchet on hand-built JSON at provider boundaries (tests/typed_boundaries.txt); CANOA_WRITE_TYPED_BASELINE=1 lowers the baseline after a conversion
python -m unittest tools/test_docs_brand.py   # the docs hook, and no page naming the product literally (needs mkdocs)
```

`flutter pub get` with an older Flutter rewrites `app/pubspec.lock`: restore it before committing.

A coding task through the desktop window, its widgets only (fix a failing test, stop and continue, attach, refuse one question,
close and reopen from Earlier conversations), then checked on disk. It needs the examples built (the real-Claude run also needs `node` on PATH) and a runner from `flutter create
--platforms=windows .` (or `linux`) renamed by `sh app/tool/name_runner.sh app`; screenshots go to `CANOA_TEST_SHOTS`, each distinct update's kind and shape to
`CANOA_TEST_UPDATES`:

```sh
(cd app && flutter test integration_test/coding_task_test.dart -d windows)   # a scripted agent, nothing spent
(cd app && CANOA_TEST_TASK_AGENT=Claude flutter test integration_test/coding_task_test.dart -d windows)   # spends the subscription, no user settings
```

`CANOA_EVENT_LOG=<file>` makes the app append the kind, shape and rendering of each distinct ACP update it receives, never its
text. `test/fixtures/coding_task_updates.jsonl` is that record from a real run, plus the v2 kinds it lacked from a scripted run;
`chat_test.dart` fails when any kind in it would reach the fallback, which shows nothing.

## CI and release

Checks run on a developer's own machines, by the commands above. `test.yml`, `flutter.yml`, `browser.yml`, `desktop.yml`,
`offline.yml` and `deps.yml` run only when started by hand. `docs.yml` publishes Pages from `main`.
`release.yml` gates a `v*` tag, running `test.yml`, and publishes no package yet. Pushing a `v*` tag needs the owner's consent for that release.
