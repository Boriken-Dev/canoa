# Contributing to Canoa

## Licence

This project is distributed under the **Mozilla Public License 2.0** (`LICENSE`). Its copyleft is
per file: changing one of this project's files means publishing that file under the MPL 2.0, and
your own files beside it stay yours, under whatever licence you choose. A combined work may be
distributed under terms of your choosing (MPL 2.0 section 3.3), and MPL 2.0 remains compatible with
the GPL.

## Contributor licence agreement

A first pull request needs a one-time signature. The bot will comment with the exact sentence to
reply with; read [`CLA.md`](CLA.md) first. It exists so the project can be relicensed later without
tracking down every past contributor. You keep the copyright in everything you write.

## Set up your clone

Start with `python tools/dev.py setup`: it installs the SDK the builds use, writes your `.env` and resolves the app's packages. In each new shell run `eval "$(python tools/dev.py env)"` (PowerShell: `python tools/dev.py env | Invoke-Expression`), and `python tools/dev.py check` says what is missing.

## Before you open a pull request

Run the checks for what you changed: `python tools/test.py` runs only what your change touches (`--list` shows the plan, `--all --slow` runs everything), and [Working on it](docs/development.md) explains the tools. The raw commands:

```bash
# Rust
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --all-features

# Flutter
(cd app && flutter analyze && flutter test)

# Chromium extension (Node 22 or later)
(cd clients/browser/chromium && npm test)

# Documentation
mkdocs build --strict
```

Files are LF, on every platform. Each crate declares its own `rust-version`: 1.89 for the libraries, 1.94 for `canoa-candle` and `canoa-whisper` (`candle-core`), 1.100 for the applications (`canoa-host`, `canoa-ffi`, `canoa-launch`, `canoa-office`, the web crates). CI checks each package on its own version beside stable.
