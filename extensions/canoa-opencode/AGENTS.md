# `canoa-opencode` — API header

Header-file-style reference for `canoa-opencode`: everything Canoa offers for OpenCode in one crate, so it can be used without reading its source. It ships inside the package and is self-contained. Development documentation lives with the source at <https://github.com/Boriken-Dev/canoa>.

MSRV Rust 1.89. Version `0.0.0-alpha.0`, not published (`publish = false`). No Cargo features. `#![forbid(unsafe_code)]`. Depends on `canoa` (features `store`, `vendor`), `coqui-acp-api`, `coqui-acp-harness`, `guatiao`, `guatiao-intake`, `serde_json`.

## Exports

```rust
pub const PRESET: SourcePreset;
pub const ACCESS: Target;   // coqui_acp_harness::Target
// = SourcePreset::new("OpenCode", "opencode").agent("opencode").harness("opencode").search(&["~/.opencode/bin"])

#[derive(Debug, Default, Clone, Copy)]
pub struct OpenCodeRecipe;
impl canoa::store::recipe::Recipe for OpenCodeRecipe { /* every required method */ }
```

- `PRESET`: how the host starts OpenCode when `canoa.cfg` does not name it: as the built-in `opencode` harness (coqui-acp's provider runs `opencode acp` in the host's process and takes accounts), the program searched for in `~/.opencode/bin`.
- `ACCESS`: how an access setting (sandbox, network, approvals) is said in OpenCode's own words, under the AOS harness id `opencode`; `canoa-host` finds it by that id (`bundled.rs`) to say what became of each setting.
- `OpenCodeRecipe`: OpenCode's Store recipe: the release's archive for the platform (`opencode-<windows|linux>-<x64|arm64>`, a `.zip` on Windows and a `.tar.gz` on Linux, each holding the one program), unpacked as `pkg`. The releases are the catalog of its scope (`opencode`): `OpenCodeReleases` (a `catalog_generator`, id `opencode_releases`, default label `github`, `source = "github-release://anomalyco/opencode"`) reads the repository's release listing and lists each stable release with the SHA-256 GitHub lists for each file.

Each item is public at this one path. `OpenCodeRecipe` is made a Store provider by `canoa::store_provider!`: `OpenCodeStore` is the guatiao provider `opencode_store` over it, offered by this crate's library.

## Description and library

```rust
pub const MARK: &str;                 // the contents of mark.svg: Canoa's own drawing, brackets around a dot, in the text's colour
pub struct OpenCodeVendor;            // an `agent_vendor` provider (id `opencode_vendor`): title, program, registry id, credential standards, reported name, mark
pub fn library(host: Host) -> Option<LibraryParts>;   // what the crate offers, for `Registry::register_local`: coqui-acp's `vendors::opencode::{OpenCodeProvider, OpenCodeAccounts}` and the vendor description
```

The host lists the crate in `bundled.rs` and nowhere else names the agent: its name, mark and standards reach the host and the application through `providers/list`, as an outside library's would.

## Gotchas

- The recipe only describes: where the publisher serves the program, how a download is checked and how its version is read (`opencode --version` prints the bare number). It never runs a publisher's installer and changes nothing outside the version's folder; the host's engine downloads, checks, places and reads the version back.
- A recipe fetches only through the `InstallTools` it is handed, so a download is bounded and checked by the host, and starts no process of its own (a test in `canoa-host` scans this crate for `std::process::Command`).
- The Linux archives are the glibc builds; a musl system needs the program installed by other means. The newest release the catalog lists is the one offered; a version the listing no longer holds cannot be named.
- The copy is started with `OPENCODE_DISABLE_AUTOUPDATE=1`.
- The preset's name is what a client lists; a name `canoa.cfg` already uses is left to the config. Its program is `OpenCodeRecipe`'s first name, which a test keeps true.
- OpenCode has no sandbox: the host starts it with the profile's access as the one variable `OPENCODE_PERMISSION` (a JSON object of tool to `allow`, `ask` or `deny`), from the access table in `coqui-acp-harness`. The variable is read after the person's own `opencode.json` `permission`, so it wins over it for the session.
- OpenCode reads skills from the real `~/.claude/skills` and `~/.agents/skills` of the account it runs under, whatever `HOME` is; `OPENCODE_DISABLE_EXTERNAL_SKILLS=1` stops that.

## Spanish

`pub const SPANISH: &[(&str, &str)]` holds the `(English, Spanish)` pairs of the texts a person reads in what this crate describes (titles, help, field titles and descriptions, enum labels). `canoa-host` merges it with the other crates' tables (`canoa::texts`) and answers in Spanish where the application asks for it; a text with no word stays English, and a test of `canoa-host` fails for one a description says that no table has.
