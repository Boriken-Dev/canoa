# `canoa-antigravity` — API header

Header-file-style reference for `canoa-antigravity`: everything Canoa offers for Antigravity in one crate, so it can be used without reading its source. It ships inside the package and is self-contained. Development documentation lives with the source at <https://github.com/Boriken-Dev/canoa>.

MSRV Rust 1.89. Version `0.0.0-alpha.0`, not published (`publish = false`). No Cargo features. `#![forbid(unsafe_code)]`. Depends on `canoa` (features `store`, `vendor`, `usage`), `coqui-acp-api`, `coqui-acp-harness` (feature `antigravity`), `guatiao`, `guatiao-intake`, `serde_json`.

## Exports

```rust
pub const PRESET: SourcePreset;
pub const ACCESS: Target;   // coqui_acp_harness::Target
// = SourcePreset::new("Antigravity", "agy").agent("antigravity").harness("antigravity").args(&["acp"]).search(&["%LOCALAPPDATA%/agy/bin"]).usage("antigravity")

#[derive(Debug, Default, Clone, Copy)]
pub struct AgyRecipe;
impl canoa::store::recipe::Recipe for AgyRecipe { /* every required method */ }
```

- `PRESET`: how the host runs Antigravity when `canoa.cfg` does not name it: through the `antigravity` harness provider (`agy acp`), searched for in `%LOCALAPPDATA%/agy/bin`, with the `antigravity` usage reader.
- `ACCESS`: how an access setting (sandbox, network, approvals) is said in Antigravity's own words, under the AOS harness id `antigravity`; `canoa-host` finds it by that id (`bundled.rs`) to say what became of each setting.
- `AgyRecipe`: Antigravity's Store recipe: the build the publisher's manifest names, SHA-512 from it; only the newest build (a pinned version is unsupported).

Each item is public at this one path. `AgyRecipe` is made a Store provider by `canoa::store_provider!`: `AgyStore` is the guatiao provider `agy_store` over it, offered by this crate's library.

## Description and library

```rust
pub const MARK: &str;                 // the contents of mark.svg: the vendor's mark as SVG paths
pub struct AgyUsage;                   // a `usage_reader` provider (id `antigravity_usage`, reader id `antigravity`, config `AgySettings`, `stored`): reads the account and quota from agy's stored login and Google's service, as `agy`'s `/usage` lists it (groups of models, each with a weekly and a five-hour window, one of which may not apply); in a session with no stored login, from the loopback port agy's own language server opens; bucket ids `agy:...`; settle 10 s, retries after 2, 4, 8 and 16 s, cached 15 s, a private agent 40 s
pub use coqui_acp_harness::vendors::antigravity::{AgySettings, AntigravityAccounts, SIGN_IN};
pub const NOT_SIGNED_IN: &str;         // a stored-login reading's failure when no login is stored
pub struct AgyVendor;                  // an `agent_vendor` provider (id `antigravity_vendor`): title, program, vendor, registry id, model variable, credential standards, reported names, modes, mark; `limit_notice`: the whole of `agy`'s "Individual quota reached." reply (its upgrade sentence and "Resets in 3h38m15s." when it has them) is a usage limit, a reply that only quotes it is not; `model_effort`: an id ending `-low`, `-medium`, `-high` or `-xhigh` is that model at that effort
pub fn library(host: Host) -> Option<LibraryParts>;   // what the crate offers, for `Registry::register_local`: AntigravityProvider (`acp_harness`, id `antigravity`), AntigravityAccounts (`account_provider`, id `antigravity_accounts`), AgyVendor, GeminiVendor, AgyStore, AgyUsage, and AgyReleases
```

The host lists the crate in `bundled.rs` and nowhere else names the agent: its name, mark and standards reach the host and the application through `providers/list`, as an outside library's would. `PRESET` names the agent it starts (`.agent("antigravity")`).

## Gotchas

- `AgyUsage` answers `describe` only; each `open` makes a reading that remembers the port that answered and the models the agent listed in `session/new` (`UsageReading::opened` takes that answer's JSON text). The host owns when to read, and hands the reading the processes of the agent's tree as a `process_members` object (`canoa::usage_reader`); a reading that finds no port says it is worth asking again (`Retry::NotYet`), one whose port did not answer says `Retry::NoAnswer`, any other failure is final. A successful reading also says who is signed in (`Reading::account`: the email, else the name, and the plan). With `root` 0 the reading starts nothing: it reads agy's stored login (the keyring entry `gemini`/`antigravity`, else the `.gemini` files) and asks Google's service, through `coqui_acp_harness::antigravity::AgyLogin`, one reader kept per set of settings in the process, so a token it refreshed in memory and the OAuth client that refreshed it serve the next reading; no login is `NOT_SIGNED_IN` (`Retry::Never`), a login or answer that cannot be read says which step failed (the account is still said when it is known). A bucket names its `group`, the `model_names` of the group and its window (`Weekly Limit Remaining`), and a window that does not apply is `Disabled` with no figure. In a session (`root` the agent's process) the stored login is read the same way, since the language server's own answer holds each model's fraction and no groups; the language server's port is read through `AgyQuota` when no login is stored or it could not be read. The `user_agent` default is `antigravity/cli/<version>` (`coqui_acp_harness::antigravity::USER_AGENT`): the service gives any other client only one of the three groups. With no session's models (nothing started), the reading takes the models Google's service lists (`fetchAvailableModels`, kept ten minutes) to say which models each group covers; a session's own list, once `opened` has it, wins. Both providers use the entry's `account_settings`. The account provider's `sign_in`, `signed_in`, models cache and `AgySettings` fields are documented in the `coqui-acp-harness` API header.

- The recipe only describes: where the publisher serves the program, how a download is checked and how its version is read. It never runs a publisher's installer and changes nothing outside the version's folder; the host's engine downloads, checks, places and reads the version back.
- A recipe fetches only through the `InstallTools` it is handed, so a download is bounded and checked by the host, and starts no process of its own (a test in `canoa-host` scans this crate for `std::process::Command`).
- The preset's name is what a client lists; a name `canoa.cfg` already uses is left to the config. Its program is `AgyRecipe`'s first name, which a test keeps true.
- The host starts the program with the profile's access: `--sandbox` for a workspace or read-only sandbox and `--dangerously-skip-permissions` for `approvals = "never"`, appended after the preset's arguments by `canoa launch`.

## Where its releases are listed

`AgyRecipe` holds no URL, version or digest. The releases are the catalog of its scope (`agy`): `AgyReleases` (a `catalog_generator`, id `agy_releases`, default label `google`) reads the publisher's updater manifest for each platform (`<origin>/<os>_<arch>.json`: version, address, SHA-512) and lists a release for each version they name, newest first. Only the newest build is served, so a version that is not listed cannot be named; a Linux archive is unpacked as `bin`, and its program is `bin/agy` (the archive's `antigravity`, renamed by the unpack step). `catalog_of(manifests)` is what the source does, for a test.

## Spanish

`pub const SPANISH: &[(&str, &str)]` holds the `(English, Spanish)` pairs of the texts a person reads in what this crate describes (titles, help, field titles and descriptions, enum labels). `canoa-host` merges it with the other crates' tables (`canoa::texts`) and answers in Spanish where the application asks for it; a text with no word stays English, and a test of `canoa-host` fails for one a description says that no table has.
