# `canoa-python` — API header

Header-file-style reference for `canoa-python`: Python for Canoa in one crate, so it can be used without reading its source. It ships inside the package and is self-contained. Development documentation lives with the source at <https://github.com/Boriken-Dev/canoa>.

MSRV Rust 1.89. Version `0.0.0-alpha.0`, not published (`publish = false`). Feature `testing`: `testing::RELEASE`, the GitHub release document this crate's tests read, for a host's tests. `#![forbid(unsafe_code)]`. Depends on `canoa` (feature `store`), `coqui-acp-api`, `guatiao`, `guatiao-intake`, `serde_json`.

## Exports

```rust
pub const LIBRARY: &str = "canoa-python";   // the name the library is registered under
pub const PYTHON_RELEASES: &str = "https://github.com/astral-sh/python-build-standalone/releases/";   // where the builds are listed and served

#[derive(Debug, Default, Clone, Copy)]
pub struct PythonRecipe;
impl canoa::store::recipe::Recipe for PythonRecipe { /* every required method */ }

pub fn library(...);   // the Guatiao library that offers `PythonStore`, the provider `python_store` over `PythonRecipe`
```

- `PythonRecipe`: CPython as a Store program: `python_store`, the standalone builds of the python-build-standalone releases (channels `3.13`, `3.14`, `3.12`, `3.11`) unpacked as `python`. `PythonReleases` (a `catalog_generator`, id `python_releases`, default label `astral`) reads `github-release://astral-sh/python-build-standalone/latest` and lists final builds with a published SHA-256. The newest build of each minor series is its channel. Builds are the `install_only` archives for Windows, Linux and macOS, each on x86_64 and aarch64. The generator takes the asset digest first, then tries a listed `<archive>.sha256` file and finally a listed `SHA256SUMS` file.
- `catalog_from_release` builds a catalog from the SHA-256 digests in a GitHub release document. `catalog_of` builds one from a `SHA256SUMS` document. Both take the HTTPS release page as their origin.
- `PythonStore` is made by `canoa::store_provider!` and offered by this crate's library under the name `python_store`; `canoa-host` names the library in one line of `bundled.rs` and derives its runtime, `PATH`, command and secret-program lists from what the registered stores describe.
- The digest is the release's own: no publisher signature exists for the builds.

## Spanish

`pub const SPANISH: &[(&str, &str)]` holds the `(English, Spanish)` pairs of the texts a person reads in what this crate describes (titles, help, field titles and descriptions, enum labels). `canoa-host` merges it with the other crates' tables (`canoa::texts`) and answers in Spanish where the application asks for it; a text with no word stays English, and a test of `canoa-host` fails for one a description says that no table has. Its table also holds the words of the pages its Store type draws (the program's summary); a text with a value in it names the value in braces (`Remove {model}`), and a test of `canoa-host` fails for a text of a page this crate's rows show that has no word.
