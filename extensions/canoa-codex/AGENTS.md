# `canoa-codex` — API header

Header-file-style reference for `canoa-codex`: everything Canoa offers for Codex in one crate, so it can be used without reading its source. It ships inside the package and is self-contained. Development documentation lives with the source at <https://github.com/Boriken-Dev/canoa>.

MSRV Rust 1.89. Version `0.0.0-alpha.0`, not published (`publish = false`). No Cargo features. `#![forbid(unsafe_code)]`. Depends on `canoa` (feature `store`), `coqui-acp-api`, `guatiao`, `guatiao-intake`, `serde`, `serde_json`, `toml`, `coqui-acp-codex`, `coqui-acp-env`.

`environment_hooks()` gives the host `coqui-acp-codex`'s `CodexHooks` (`coqui_acp_env::hook::HookVendor`): Codex's `PreToolUse` hook, with which a session whose tools are served from an environment has `exec_command` run there and `apply_patch` refused with the way to the environment's tool. The provider takes the hook from the session request when its `allow_client_plugins` setting is on, and writes the one trust line for it into `config.toml` of the `CODEX_HOME` in effect.

`CodexVendor` also answers `AgentVendor`'s per-agent methods: `account_variables`, `login_file`, `shell_advice` and `sessions`/`session_history` (the program's own session folder, read for the host's `history/importable` and `history/import`), and `without_own_mcp`: the entry's own `config` without what names MCP servers in it (`mcp_servers` and `features.apps`, `connectors` and `plugins`, as a dotted key, inside a value that is a table, and under `profiles.NAME`), with each server that `config.toml` of the folder it is given names turned off by name (`mcp_servers`), and `features.apps` and `features.plugins` off; with no folder given, `some_start` is set, as the servers of its file start; a file that cannot be read or parsed is an error.

## Exports

```rust
pub const LOOK: &str;
// = the contents of looks/chatgpt.json: ChatGPT's look as the JSON document `looks/list` serves

pub const PRESET: SourcePreset;
pub const ACCESS: Target;   // coqui_acp_harness::Target
// = SourcePreset::new("Codex", "codex").harness("codex")

#[derive(Debug, Default, Clone, Copy)]
pub struct CodexRecipe;
impl canoa::store::recipe::Recipe for CodexRecipe { /* every required method, and `self_updates` */ }

pub use coqui_acp_codex as acp;   // the provider crate, whole: `acp::CodexProvider` is the `acp_harness` provider and `acp::CodexAccounts` the program's own `account_provider`, which offers only Codex's own logins
```

- `PRESET`: how the host starts Codex when `canoa.cfg` does not name it: run in process as the `codex` harness.
- `ACCESS`: how an access setting (sandbox, network, approvals) is said in Codex's own words, under the AOS harness id `codex`; `canoa-host` finds it by that id (`bundled.rs`) to say what became of each setting.
- `CodexRecipe`: Codex's Store recipe: the `codex-package` tar.gz, unpacked as `pkg`; no setting stops its own updater. The releases are the catalog of its scope (`codex`): `CodexReleases` (a `catalog_generator`, id `codex_releases`, default label `openai`) reads the channel document and the release's `codex-package_SHA256SUMS` and lists the newest release, each file with the SHA-256 the two agree on (a disagreement refuses the catalog).
- `acp`: the `coqui-acp-codex` crate re-exported whole, so a host reaches the provider and its history helpers through this crate and needs no direct dependency. It is the only path to them.
- The `account_provider` it offers is `codex_accounts`, `acp::CodexAccounts`, which itself offers only the program's own logins: `codex-chatgpt` and `codex-access-token` (and the automatic `local` account). It does not offer, sign in, renew, watch or read the usage of an OpenAI API key (`openai-api-key`, which `canoa-openai` makes): the harness still applies the key, so an account of that kind runs on Codex.

Each item is public at this one path. `CodexRecipe` is made a Store provider by `canoa::store_provider!`: `CodexStore` is the guatiao provider `codex_store` over it, offered by this crate's library.

## Description and library

```rust
pub const MARK: &str;                 // the contents of mark.svg: the vendor's mark as SVG paths
pub struct CodexVendor;                  // an `agent_vendor` provider (id `codex_vendor`): title, program, vendor, registry id, model variable, credential standards, reported names, modes, mark, and its look
pub fn library(host: Host) -> Option<LibraryParts>;   // what the crate offers, for `Registry::register_local`: `acp::CodexProvider`, `acp::CodexAccounts` and the vendor description
```

The host lists the crate in `bundled.rs` and nowhere else names the agent: its name, mark and standards reach the host and the application through `providers/list`, as an outside library's would. `PRESET` names the agent it starts (`.agent("codex")`).

`CodexVendor`'s description lists `AGENTS.md` and `AGENTS.override.md` as files Codex loads itself (`context_files`), so the host does not hand them over a second time and `fs/instructions` lists them; Codex keeps the person's own in `$CODEX_HOME` (`.codex` below the home when it is not set), where it loads the same two names (`home_variable`, `home_folder`, `home_context_files`).

## Gotchas

- `LOOK` is colour tokens only, an original palette in the spirit of the product: no logo, no font. The host serves it unchanged; its token names are those of `canoa-host`'s `looks/list`.
- The recipe only describes: where the publisher serves the program, how a download is checked and how its version is read. It never runs a publisher's installer and changes nothing outside the version's folder; the host's engine downloads, checks, places and reads the version back.
- A recipe fetches only through the `InstallTools` it is handed, so a download is bounded and checked by the host, and starts no process of its own (a test in `canoa-host` scans this crate for `std::process::Command`).
- The preset's name is what a client lists; a name `canoa.cfg` already uses is left to the config. Its program is `CodexRecipe`'s first name, which a test keeps true.

## Spanish

`pub const SPANISH: &[(&str, &str)]` holds the `(English, Spanish)` pairs of the texts a person reads in what this crate describes (titles, help, field titles and descriptions, enum labels). `canoa-host` merges it with the other crates' tables (`canoa::texts`) and answers in Spanish where the application asks for it; a text with no word stays English, and a test of `canoa-host` fails for one a description says that no table has.
