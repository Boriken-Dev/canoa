# Working on {{ name }}

This page takes a person or a coding agent from a fresh clone to a tested change. It lists the tools the repository carries, what each one does and the order they are used in. The pages it points to hold the detail: [Getting started](getting-started.md) for the requirements, [Offline deps branch](offline-deps.md) for the mirror every build reads, [Architecture](architecture.md) for how the parts fit.

## Where things are

| Path | What is there |
| --- | --- |
| `crates/` | The core: `canoa` (registry and contracts), `canoa-host` (the program and its library), `canoa-ffi` (the C ABI), `canoa-launch` (the portable launcher) |
| `extensions/` | One crate for each optional feature (an agent, an account kind, a Store type, speech, mail, the Office add-in), each a library the host names in `crates/canoa-host/src/bundled.rs` |
| `app/` | The Flutter app: web, desktop and the extension's pages. `app/tool/` holds its build scripts, `app/test/` its tests |
| `clients/` | The Chromium extension (`clients/browser/chromium/`) and the Office add-in (`clients/office/`), both with `npm test` |
| `bindings/` | The SDKs for writing a provider in Python (`bindings/python/canoa-sdk/`) and JavaScript (`bindings/js/canoa-sdk/`) |
| `examples/providers/` | One provider per kind in each language; the host's tests load them |
| `docs/` | These pages, built by `mkdocs build --strict` |
| `tools/` | The repository's own scripts and their tests: `dev.py`, `build.py`, `test.py`, `slow_tests.txt` |

Each crate that others use has an `AGENTS.md` beside its `Cargo.toml`: its public API written as a header, so you read it instead of the source. The root `AGENTS.md` lists them all.

## 1. Set up

You need Git and Python 3.11 or newer. Everything else comes from one script:

```sh
python tools/dev.py setup [--platforms web,windows] [--agents]   # once, online
eval "$(python tools/dev.py env)"                                 # in each shell; PowerShell: python tools/dev.py env | Invoke-Expression
python tools/dev.py check                                        # exit 1 and a list when something is missing or stale
```

`setup` installs the SDK the lock file `tools/sdk.lock` names (the Rust toolchains, the wasm target and the pinned Flutter) under `~/.canoa-sdk` (or `--prefix DIR`, or `BUILD_SDK_HOME`), writes the paths to a `.env` at the repository root (`.env.example` lists the keys; a variable already in the environment wins), builds the Flutter tool and runs `flutter pub get --enforce-lockfile` in `app/`. `--agents` also writes the ignored files that give Claude Code and Codex the Dart and Flutter tools (`.mcp.json`, `.codex/config.toml`, `.claude/skills`).

A `FLUTTER_ROOT` that names a checkout other than the pinned commit (an older Flutter left in the environment fails `pub get` with a solver error) is not followed: `env` and `agents` use the pinned install under the prefix and `env` says so on standard error, and `check` exits 1 naming the checkout it found and the pin. A checkout at the pinned commit in another folder is accepted.

Toolchains: the host, the C ABI, the launcher and the Office add-in need Rust 1.100 or later; the libraries (`canoa` and most extensions) build on Rust 1.89, and `canoa-candle` and `canoa-whisper` need 1.94. A library keeps the lowest version it can; do not raise a crate's `rust-version` for convenience. Node.js 22 or later runs the JavaScript tests, and `mkdocs` builds the docs.

Two variables the Rust tests need, and why:

| Variable | Why |
| --- | --- |
| `CANOA_WEB_DIST` | `canoa`'s `web` feature (on with `--all-features`) embeds a built web app, so it must name a folder. For tests use the small site in the repository: `export CANOA_WEB_DIST="$PWD/crates/canoa-host/tests/site"` (`tools/test.py` sets it when it is unset) |
| `CANOA_DEPS` | A checkout of the `deps` branch. The host carries the Office.js files from its `cdn/office-js/`; `CANOA_OFFICE_JS=cdn` names Microsoft's address instead and needs no checkout, but a test or build that depends on the mirror should not set it |

## 2. Build

The app has one script with four targets:

```sh
python app/tool/build.py pwa          # the web app
python app/tool/build.py chromium     # the browser extension ([--debug] adds the one with CDP permission, [--install [DIR]] puts that one where a browser loads it)
python app/tool/build.py office       # the Office add-in's pages
python app/tool/build.py desktop [--portable] [--debug] [--run]   # the app with the host library; --portable makes the one file (an .exe on Windows, an AppImage on Linux)
```

The host and the libraries are plain cargo: `cargo build -p canoa-host --bin canoa --examples` builds the program and the stand-in programs its tests run (`crates/canoa-host/examples/`).

**Builds are offline.** A build reads only the deps checkout (`CANOA_DEPS`, else a worktree of the `deps` branch that `python tools/build.py deps path` adds) and the pinned SDK, and stops naming what is missing; `--online` is the exception for refreshing the mirror. `tools/build.py` is the shared build tool; its sections are:

```sh
python tools/build.py help                         # the whole command surface; `help config` and `help env` for build.cfg and .env
python tools/build.py sdk check                    # tools/sdk.lock against Cargo.lock, tools/flutter.pin and the web crates' pins
python tools/build.py sdk install --groups app     # install what the lock names, verified
python tools/build.py flutter precache-check --flutter-root "$FLUTTER_ROOT" --platform web   # the Flutter in use is the pinned one
python tools/build.py deps check                   # the deps checkout against every lock
python tools/build.py offline run -- <command>     # a command under the offline cargo home and pub cache; exit 1, nothing run, when offline is not possible
python tools/build.py scan                         # the scanner of the working tree: PASS or FAIL
```

## 3. Test

### The everyday command

```sh
python tools/test.py --list     # what a change needs, and why; runs nothing
python tools/test.py            # run it
```

`tools/test.py` (Python 3.9+, standard library only) looks at what differs from `--base` (default `origin/main`: committed, uncommitted and untracked files) and runs only what that touches:

| Group | What runs |
| --- | --- |
| `rust` | `cargo fmt --all --check`; `clippy --all-targets --all-features -- -D warnings`, `cargo test --all-features` and `cargo doc --no-deps --all-features` with `RUSTDOCFLAGS="-D warnings"` on the packages that own a changed file **and every workspace package that depends on them** (from `cargo metadata`); clippy a second time, with the toolchain each package declares as its `rust-version` (`cargo +1.89` for a library, `+1.100` for an application), skipped with a line when `rustup` does not have that toolchain; the host's examples first when `canoa-host` is among them. A change to `Cargo.toml`, `Cargo.lock` or a toolchain file selects every package; a change under `examples/providers/` or `bindings/` selects the host, whose tests load them |
| `flutter` | `flutter analyze` and the files under `app/test/` that import, directly or through other files, a changed Dart file; a changed fixture or golden selects the tests that name it; `pubspec` and the strings select all. The files of the Dart packages under `clients/dart/`, which the app depends on by path, count as changed files of the app, and a changed package also gets its own `dart analyze` and `dart test` |
| `js` | for `bindings/js/`: `npm test` and `node tools/write_kinds.mjs --check`; for `clients/browser/chromium/` and `clients/office/`: `npm test` |
| `py` | the Python SDK's `tools/write_kinds.py --check` (also when a `crates/canoa/include/canoa.*.kinds.json` changed) and the unit tests of the scripts in `tools/` and `app/tool/` that changed |
| `docs` | `mkdocs build --strict` and `tools/test_docs_brand.py`, when `docs/`, `mkdocs.yml` or the brand changed |

| Option | Meaning |
| --- | --- |
| `--base REF` | measure the change against `REF` instead of `origin/main` |
| `--all` | every package and test, whatever changed: do this once before a release or after a change to something every crate uses |
| `--slow` | include the tests of `tools/slow_tests.txt`: slow ones, and ones that wait on a clock and can fail on a loaded machine. Each line names a test and says why. Add a test there when it takes over a minute or measures time |
| `--only GROUP` | `rust`, `flutter`, `js`, `py` or `docs`; repeat it for several. A group named this way fails when its program is missing |
| `--list` | print the plan and run nothing |
| `--jobs N` | `cargo --jobs N` and `flutter test --concurrency N` |
| `--hang-minutes N` | kill a step whose output did not grow for `N` minutes (default 20, `0` turns it off) and report it as `HUNG`, a failure. A test that waits for ever then costs `N` minutes and not the session; the log keeps what it printed |

Each step's whole output is kept in `target/test-logs/<time>/` and only the failing lines are printed, then a summary of every step (ok, FAIL, HUNG or skipped, and seconds). The exit status is 1 when any step failed. Without Flutter (`FLUTTER_ROOT` or `PATH`), Node, mkdocs or cargo, those steps are skipped with a line saying why. `CARGO_TARGET_DIR`, `CANOA_DEPS` and `FLUTTER_ROOT` are honoured.

The steps have a temporary folder of the run's own. Before the summary a `left behind` section names what is left in it and the files the run added to the tree that git does not ignore; the folder is then removed, and whatever a program still holds is named. It does not change the exit status.

### The raw commands

One crate, one test, one Flutter file:

```sh
cargo test -p canoa-ntfy --all-features                          # a crate (a crate's tests need `cargo build --workspace --bin canoa --examples` first when they spawn the stand-in programs)
cargo test -p canoa-host --lib profile                           # tests whose name contains "profile"
cargo clippy -p canoa-ntfy --all-targets --all-features -- -D warnings
(cd app && flutter test test/chat_test.dart)                     # one Flutter test file
(cd bindings/js/canoa-sdk && npm test && node tools/write_kinds.mjs --check)
(cd bindings/python/canoa-sdk && python tools/write_kinds.py --check)
(cd tools && python -m unittest test_dev)                        # one tool's tests
python -m unittest tools/test_test.py                            # test.py's own planning tests
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --all-features
mkdocs build --strict
```

A Flutter test that draws a form (`testForm(...)` of `app/test/fixtures/guatiao_fixture.dart`) needs the host's library, since guatiao's widgets call C functions that `canoa-ffi` carries: `cargo build -p canoa-ffi --lib` first. The test finds `target/debug/canoa_ffi.dll` (`libcanoa_ffi.so`, `libcanoa_ffi.dylib`) by itself, then `target/release/`, or the file `CANOA_TEST_LIBRARY` names; `tools/test.py` builds it and sets the variable for a run that selects such a test, which is the one step the gate has to take (a gate that runs `flutter test` by hand builds the library first). Without the file those tests are reported as skipped, with that reason, never as passed. It costs a run one build of `canoa-ffi` (the host's own, minutes cold and nothing when the host is built already; the dev library is about 160 MB) and a library opened once per test file, which takes milliseconds.

Flutter tests that talk to a real host need `CANOA_TEST_HOST=<path to target/debug/canoa>` and the examples built (`cargo build -p canoa-host --bin canoa --examples`); `tools/test.py` sets the variable and builds the examples for the test files that need them.

### Ignored tests

A test that needs what a machine may not have is `#[ignore = "<what it needs>"]`, never a pass that did not run, and `cargo test` reports the count. Read the reason with `cargo test -- --list --ignored`, then run the ones your machine can by name, for example:

```sh
CANOA_TEST_PYTHON=python3 cargo test -p canoa-host --test python_source        # a Python with its shared library
cargo test -p canoa-host --lib -- --ignored a_skill_directory_that_is_a_link   # Windows: symbolic links (Developer Mode or elevated)
cargo test -p canoa-launch --lib -- --ignored a_base_folder_cannot_vouch       # Windows: elevated, for the restore privilege
```

The root `AGENTS.md` lists the others and what each needs.

### Nothing dials out

Canoa's network constructors in `canoa::network` attach the test guard to `batey-net` networks. A test reaches loopback only. Built for tests (`test-guard`), every network goes through a proxy on loopback that refuses, and the first request ends the process, naming it and the thread that made it. A suite that would rather have the one test fail holds `let _watch = canoa::network::guard::watch();` in each of its tests, and starts a program with `watch.variables()` set: the request is answered `403` and the test fails when its watch is dropped. The app's tests against a real host start it through `app/test/fixtures/host_sandbox.dart`, which gives it its own `PATH`, homes and Store folder and a refusing proxy, so no agent installed on the machine is started and a dial fails the file.

### Listeners

A test listens on loopback only (`127.0.0.1`, `[::1]`). Windows Firewall asks the person at the screen about each new program file that listens on any other address (`0.0.0.0`, `[::]`, the machine's own address, a TCP listener or a UDP socket that receives), and every build makes a new file. A program's own default counts: an mDNS search (`{{ program }} discover`, `discover/nearby`) binds UDP 5353 on every address, and Node's `listen(port)` with no host is on every address. Judge such a decision without the bind (the function that decides takes the address), and where the bind is what the test is about, mark it `#[cfg_attr(windows, ignore = "listens beyond loopback, which makes Windows Firewall ask on the screen")]`, so it runs on Linux. `crates/canoa-host/tests/loopback_only.rs` reads the sources and names a test that does neither.

### Memory and disk

Full debug information makes each `canoa-host` test binary very large to link, and several linking at once can exhaust memory. Keep line tables only, and limit the parallelism:

```sh
CARGO_PROFILE_DEV_DEBUG=line-tables-only CARGO_BUILD_JOBS=2 python tools/test.py
```

(`--jobs 2` is the same limit for one run.) A Rust `target/` can reach hundreds of gigabytes across the workspace: check free space before a heavy build, and delete `target/` when you are done with a worktree; it rebuilds itself.

## 4. A worked example

Change a comment-sized detail in an extension crate and check it.

```sh
git switch -c ntfy-wording                       # a branch named for the change
$EDITOR extensions/canoa-ntfy/src/lib.rs         # edit
python tools/test.py --list --only rust
```

The plan names the package and, because `canoa-host` names the extension in `bundled.rs`, its dependents:

```text
plan:
  changed files vs origin/main: 1
  rust: extensions/canoa-ntfy/src/lib.rs is in canoa-ntfy
  rust: canoa-host depends on a changed package
  rust: canoa-ffi depends on a changed package
steps:
  fmt      cargo fmt --all --check  (in .)
  clippy   cargo clippy -p canoa-ffi -p canoa-host -p canoa-ntfy --all-targets --all-features -- -D warnings  (in .)
  examples cargo build --workspace --bin canoa --examples  (in .)
  test     cargo test -p canoa-ffi -p canoa-host -p canoa-ntfy --all-features --no-fail-fast -- --skip=... 
```

Run only the crate while you iterate (`cargo test -p canoa-ntfy --all-features`), then everything the change reaches:

```sh
python tools/test.py --jobs 2
```

If `fmt` fails, `cargo fmt --all` fixes it; if `clippy` fails, the log's lines name the file and lint (`target/test-logs/<time>/02_clippy.log`). When the public API of the crate changed, update its `AGENTS.md` in the same commit, and add a line to the `[Unreleased]` section of `CHANGELOG.md` for anything a user or a provider author would notice. Then:

```sh
git add -A
git commit -m "fix: the ntfy notice says which approval it answers"
```

## 5. Conventions

- **Commits** are logical (a feature with its tests, docs and configuration apart) and their subject is `type: description` with `feat`, `fix`, `docs`, `test` or `chore` as the type. A branch is named for its change. Commit under your own name; do not add an attribution trailer for a tool.
- **Line endings** are LF in every text file, on every platform (`.gitattributes` says `* text=auto eol=lf`; files whose bytes a publisher chose are marked `-text`). Set `git config core.autocrlf false`.
- **Nothing a scanner cannot identify.** The tree holds text and images: no executables, no key or certificate files, no encrypted or malformed archives, no pack files, no opaque binaries. A fixture a test needs is generated by the test or kept as readable text. Check with `python tools/build.py scan` (PASS or FAIL).
- **Each public crate's `AGENTS.md` is its API header**, current in the same commit as the change. In `canoa-host`, a header line may not pass 1500 characters, and an `include_str!` stays inside its crate (`crates/canoa-host/tests/unsafe_modules.rs` checks both). `unsafe` is allowed only in the modules the root `AGENTS.md` lists; that test fails when one is added without being written down.
- **`CHANGELOG.md`** follows Keep a Changelog: user-visible changes go under `[Unreleased]`, in the sentence form of the entries there.
- **Comments** say what the code cannot (the constraint, the reason, the unit) in a line or three, about the code as it is.
- **Tests**: a behaviour change comes with a test that failed before it. A test that needs what a machine may lack is `#[ignore = "..."]`. Names say what the test shows (`a_cancelled_recording_ends_its_program`).
- **Docs** name the product with the placeholders (`{{{ name }}}`, `{{{ program }}}`, and the others `tools/docs_brand.py` lists); `python -m unittest tools/test_docs_brand.py` fails on a page that names it literally.
- **Offline**: add a dependency only when its source is on the deps branch (`python tools/build.py deps refresh`), and never make a build fetch from the network.
- **Licences**: after a change to `Cargo.lock` or to the fonts run `python app/tool/native_notices.py` and commit `app/assets/native_notices.txt`, which About shows; `--check` fails when it is stale.

## Before you hand a change over

```sh
python tools/test.py              # the change's own checks
python tools/test.py --slow --all # before a release, or after a change many crates share
python tools/build.py scan        # PASS
python -m unittest tools/test_docs_brand.py && mkdocs build --strict   # when docs changed
```
