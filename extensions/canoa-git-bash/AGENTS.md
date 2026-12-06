# `canoa-git-bash` — API header

Header-file-style reference for `canoa-git-bash`: Git Bash for Canoa in one crate, so it can be used without reading its source. It ships inside the package and is self-contained. Development documentation lives with the source at <https://github.com/Boriken-Dev/canoa>.

MSRV Rust 1.89. Version `0.0.0-alpha.0`, not published (`publish = false`). No Cargo features. `#![forbid(unsafe_code)]`. Depends on `canoa` (feature `store`), `coqui-acp-api`, `serde_json`.

## Exports

```rust
pub const LIBRARY: &str = "canoa-git-bash";   // the name the library is registered under
pub const RELEASES_API: &str = "https://api.github.com/repos/git-for-windows/git/releases";   // the releases the newest is read from
pub const DOWNLOADS: &str = "https://github.com/git-for-windows/git/releases/download/";   // where a release's files are served

#[derive(Debug, Default, Clone, Copy)]
pub struct GitBashRecipe;
impl canoa::store::recipe::Recipe for GitBashRecipe { /* every required method */ }

pub fn library(...);   // the Guatiao library that offers `GitBashStore`, the provider `git_bash_store` over `GitBashRecipe`
```

- `GitBashRecipe`: Git for Windows' portable release as a Store program, `git_bash_store` (Windows only): `bin/bash.exe`, `sh.exe` and `git.exe` kept as `git-bash`. The releases are the catalog of its scope (`git-bash`): `GitBashReleases` (a `catalog_generator`, id `git_bash_releases`, default label `github`, `source = "github-release://git-for-windows/git"`) reads the repository's release listing and lists each stable release's `PortableGit-<version>-<64-bit|arm64>.7z.exe` with the SHA-256 GitHub lists for it.
- `GitBashStore` is made by `canoa::store_provider!` and offered by this crate's library under the name `git_bash_store`; `canoa-host` names the library in one line of `bundled.rs` and derives its runtime, `PATH`, command and secret-program lists from what the registered stores describe.
- The digest is the one GitHub lists: the publisher's signature is not checked.

## Spanish

`pub const SPANISH: &[(&str, &str)]` holds the `(English, Spanish)` pairs of the texts a person reads in what this crate describes (titles, help, field titles and descriptions, enum labels). `canoa-host` merges it with the other crates' tables (`canoa::texts`) and answers in Spanish where the application asks for it; a text with no word stays English, and a test of `canoa-host` fails for one a description says that no table has. Its table also holds the words of the pages its Store type draws (the program's summary); a text with a value in it names the value in braces (`Remove {model}`), and a test of `canoa-host` fails for a text of a page this crate's rows show that has no word.
