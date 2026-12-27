# `canoa-pi` — API header

Header-file-style reference for `canoa-pi`: everything Canoa offers for Pi in one crate, so it can be used without reading its source. It ships inside the package and is self-contained. Development documentation lives with the source at <https://github.com/Boriken-Dev/canoa>.

MSRV Rust 1.89. Version `0.0.0-alpha.0`, not published (`publish = false`). No Cargo features. `#![forbid(unsafe_code)]`. Depends on `canoa` (feature `store`), `coqui-acp-api`, `guatiao`, `guatiao-intake`, `coqui-acp-pi`, `coqui-acp-env`, `canoa-node`.

## Exports

```rust
pub const PRESET: SourcePreset;
pub const ACCESS: Target;   // coqui_acp_harness::Target
// = SourcePreset::new("Pi", "pi").harness("pi").search(&["~/.pi/agent/bin", "~/.local/bin"]).managed("pi")

#[derive(Debug, Default, Clone, Copy)]
pub struct PiRecipe;
impl canoa::store::recipe::Recipe for PiRecipe { /* every required method, and `launch`, `version_command` and `finish` (the Node and the npm step) */ }

pub const NODE_VERSION: &str;   // "24.22.2", the Node Pi is installed with

pub fn environment_hooks() -> Arc<dyn coqui_acp_env::hook::HookVendor>;   // `PiHooks`: how the host takes Pi's own tools over to an environment
pub struct PiHooks;                     // the `HookVendor`: `bash` (`command`) is rewritten, `read`, `write`, `edit`, `grep`, `find` and `ls` are refused, every other tool is refused; no permission mode is read
pub const FILE_TOOLS: [&str; 6];        // the refused file tools
pub const EXTENSION: &str;              // the extension's source (hook/extension.ts) with `__TOOL__`, `__START__` and `__SECONDS__` for the forwarder's two command lines and time limit

pub use coqui_acp_pi as acp;   // the provider crate, whole: `acp::PiProvider` is the `acp_harness` provider and `acp::PiAccounts` the `account_provider`, never redefined here
```

- `PRESET`: how the host starts Pi when `canoa.cfg` does not name it: run in process as the `pi` harness, searched for in `~/.pi/agent/bin` and `~/.local/bin`, and from the Store's managed copy when there is one.
- `ACCESS`: how an access setting (sandbox, network, approvals) is said in Pi's own words, under the AOS harness id `pi`; `canoa-host` finds it by that id (`bundled.rs`) to say what became of each setting.
- `PiRecipe`: Pi's Store recipe: the publisher's standalone Node (checked against its `SHASUMS256.txt`), then Pi installed into it by that Node's own npm with install scripts off; npm fetches Pi's packages itself, from the registry, and checks each against the registry's integrity, so the host does not see those bytes.
- `acp`: the `coqui-acp-pi` crate re-exported whole, so a host reaches the provider and its history helpers through this crate and needs no direct dependency. It is the only path to them.

- `environment_hooks`: with the session's tools served from an environment, the host's request for Pi carries `_meta.pi.folder`, a folder holding `extension.ts` (`PiHooks::delivery`), which `coqui-acp-pi` loads with `-e` after the permission gate when its `allow_client_plugins` setting is on. The extension asks the forwarder about each call after the gate allowed it and fails closed: a rewrite replaces the keys of `event.input` in place (`bash`), a refusal blocks with the host's reason, and any failure, silence or unknown answer blocks. It never runs a file tool, and `PI_CODING_AGENT_DIR` is untouched. `tests/extension.rs` runs it with Node (`CANOA_TEST_NODE`, ignored without) against a stand-in forwarder.

Each item is public at this one path. `PiRecipe` is made a Store provider by `canoa::store_provider!`: `PiStore` is the guatiao provider `pi_store` over it, offered by this crate's library.

## Description and library

```rust
pub const MARK: &str;                 // the contents of mark.svg: the vendor's mark as SVG paths
pub struct PiVendor;                  // an `agent_vendor` provider (id `pi_vendor`): title, program, vendor, registry id, model variable, credential standards, reported names, modes, mark
pub fn library(host: Host) -> Option<LibraryParts>;   // what the crate offers, for `Registry::register_local`: `acp::PiProvider`, `acp::PiAccounts` and the vendor description
```

The host lists the crate in `bundled.rs` and nowhere else names the agent: its name, mark and standards reach the host and the application through `providers/list`, as an outside library's would. `PRESET` names the agent it starts (`.agent("pi")`).

## Gotchas

- Pi takes no MCP server from a client: the adapter refuses a session request that carries one, and `PiVendor::mcp_not_taken` says so, so the host gives a Pi session none of its own (nor a skill about their tools, nor an environment as tools).
- `PiVendor::without_own_mcp` answers `isolated = true`: a website's session starts with neither the person's MCP servers nor their extensions.
- The recipe only describes: where the publisher serves the program, how a download is checked and how its version is read. It never runs a publisher's installer and changes nothing outside the version's folder; the host's engine downloads, checks, places and reads the version back.
- A recipe fetches only through the `InstallTools` it is handed, so a download is bounded and checked by the host, and starts no process of its own (a test in `canoa-host` scans this crate for `std::process::Command`).
- The preset's name is what a client lists; a name `canoa.cfg` already uses is left to the config. Its program is `PiRecipe`'s first name, which a test keeps true.

## Where its releases are listed

`PiRecipe` holds no version or digest. The releases are the catalog of its scope (`pi`): `PiReleases` (a `catalog_generator`, id `pi_releases`, default label `npm`) resolves the version from `npm://@earendil-works/pi-coding-agent`, and Node's long-term-support archive through `canoa_node::content_catalog` (signature verified) for the files the host downloads: the release is Pi's version, its files are Node's. npm installs the package itself with install scripts off and checks it by the integrity the registry lists, which the plan's notice repeats; the host does not see those bytes. `PiSettings { node }` names a mirror of Node's distribution and the catalog's `endpoints` must include it.

## Spanish

`pub const SPANISH: &[(&str, &str)]` holds the `(English, Spanish)` pairs of the texts a person reads in what this crate describes (titles, help, field titles and descriptions, enum labels). `canoa-host` merges it with the other crates' tables (`canoa::texts`) and answers in Spanish where the application asks for it; a text with no word stays English, and a test of `canoa-host` fails for one a description says that no table has.
