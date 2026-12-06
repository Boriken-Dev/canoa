# `canoa-powershell` — API header

Header-file-style reference for `canoa-powershell`: PowerShell 7 for Canoa in one crate, so it can be used without reading its source. It ships inside the package and is self-contained. Development documentation lives with the source at <https://github.com/Boriken-Dev/canoa>.

MSRV Rust 1.89. Version `0.0.0-alpha.0`, not published (`publish = false`). No Cargo features. `#![forbid(unsafe_code)]`. Depends on `canoa` (feature `store`), `coqui-acp-api`, `serde_json`.

## Exports

```rust
pub const LIBRARY: &str = "canoa-powershell";   // the name the library is registered under
pub const RELEASES_API: &str = "https://api.github.com/repos/PowerShell/PowerShell/releases";   // the releases the newest is read from
pub const DOWNLOADS: &str = "https://github.com/PowerShell/PowerShell/releases/download/";   // where a release's files are served

#[derive(Debug, Default, Clone, Copy)]
pub struct PowerShellRecipe;
impl canoa::store::recipe::Recipe for PowerShellRecipe { /* every required method */ }

pub fn library(...);   // the Guatiao library that offers `PowerShellStore`, the provider `powershell_store` over `PowerShellRecipe`
```

- `PowerShellRecipe`: PowerShell 7 as a Store program, `powershell_store` (Windows and Linux), kept as `powershell` with `pwsh` on the `PATH`. The releases are the catalog of its scope (`powershell`): `PowerShellReleases` (a `catalog_generator`, id `powershell_releases`, default label `github`, `source = "github-release://PowerShell/PowerShell"`) reads the repository's release listing and lists each stable release's zip or `tar.gz` with the SHA-256 GitHub lists for it.
- `PowerShellStore` is made by `canoa::store_provider!` and offered by this crate's library under the name `powershell_store`; `canoa-host` names the library in one line of `bundled.rs` and derives its runtime, `PATH`, command and secret-program lists from what the registered stores describe.
- The digest is the one GitHub lists: the publisher's signature is not checked.

## Spanish

`pub const SPANISH: &[(&str, &str)]` holds the `(English, Spanish)` pairs of the texts a person reads in what this crate describes (titles, help, field titles and descriptions, enum labels). `canoa-host` merges it with the other crates' tables (`canoa::texts`) and answers in Spanish where the application asks for it; a text with no word stays English, and a test of `canoa-host` fails for one a description says that no table has. Its table also holds the words of the pages its Store type draws (the program's summary); a text with a value in it names the value in braces (`Remove {model}`), and a test of `canoa-host` fails for a text of a page this crate's rows show that has no word.
