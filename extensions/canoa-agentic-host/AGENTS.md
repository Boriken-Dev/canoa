# `canoa-agentic-host` — API header

Header-file-style reference for `canoa-agentic-host`: Bohío's environments as providers of Canoa's `environment` kind, so it can be used without reading its source. It ships inside the package and is self-contained. Development documentation lives with the source at <https://github.com/Boriken-Dev/canoa>.

MSRV Rust 1.89. Version `0.0.0-alpha.0`, not published (`publish = false`). `#![forbid(unsafe_code)]`. Depends on `agentic-host` and `agentic-host-bohio` (git revisions of `Boriken-Dev/agentic-host`), `canoa` (feature `environment`) and `coqui-acp-api`.

| Feature | Module, library | Provider id | Brings |
| --- | --- | --- | --- |
| `node` (default) | `node`, `canoa-agentic-host-bohio` | `bohio` | a Bohío node over its authenticated link (`bohio-client`) |
| `ssh` | `ssh`, `canoa-agentic-host-ssh` | `ssh` | a machine over the secure shell: programs, SFTP files, terminals (`russh`) |
| `native` | `native`, `canoa-agentic-host-native` | `native` | this machine through Bohío's own sources: programs, files, a pseudo-terminal (Bohío's host library) |

## Exports

```rust
pub struct Shared;   // Clone, Debug; Canoa's `environment` kind over any agentic-host environment
impl Shared {
    pub fn new<E: agentic_host::Environment + 'static>(environment: E) -> Self;
    pub fn over(environment: Arc<dyn agentic_host::Environment>) -> Self;
    // describe, spawner, read_file, write_file, list_dir, call: the slots of `canoa::environment::Environment`
}

pub mod node   { pub const LIBRARY: &str; pub struct BohioNode; pub fn library(..); }       // feature `node`
pub mod ssh    { pub const LIBRARY: &str; pub struct SshEnvironment; pub fn library(..); }  // feature `ssh`
pub mod native { pub const LIBRARY: &str; pub struct NativeEnvironment; pub fn library(..); } // feature `native`
```

Each `library` is handed to `Registry::register_local`; `canoa-host` names the first two in `bundled.rs`, so `[host.environments.NAME]` takes `kind = "bohio"` or `"ssh"` (and `"native"` where a host links it) and the provider's own settings as its other keys: `agentic_host_bohio::NodeSettings` (`endpoint`, `server`, `identity`, `state_dir`, ...), `SshSettings` (`host`, `port`, `user`, `identity`, `host_key`, `client`, ...) and `NativeSettings` (every key optional). Their keys, defaults and checks are `agentic-host-bohio`'s own header.

## What the adapter does

- **Two kinds of one name.** `canoa::environment` and `agentic_host::environment` have different slots and hashes, so `Shared` answers Canoa's from the other: a provider here holds one agentic-host provider and its settings. Nothing in Canoa names a kind of environment.
- **`describe`.** Title, system, `local` and `state` (`Ready`, `Waiting`, `Down`, with `detail`) as the environment states them. Capabilities: `exec` when it hands out a spawner and its exec part is available (facts `paths`, `shells`, `home`, `cwd` when known), `terminal` when the spawner opens one, `fs.read` and `fs.list` when its files offer `read`, `fs.write` when they offer `write`, and every capability the environment declares of its own (a node's `stats` and `which`) by the same name, facts and help.
- **`spawner`.** The environment's `ProcessSpawner` as `coqui_acp_api::ProcessSpawner`: each slot forwarded, each model converted through its guatiao value (the two spawner kinds have equal table hashes).
- **Files.** `read_file`, `write_file` and `list_dir` take an absolute path in the environment's syntax (a drive or a backslash makes it a Windows path), open the directory handle of its parent (the root for a write, so the folders on the way are made) and read and write through it. A file longer than `max_bytes` is `BAD_VALUE`; a path that is not absolute is `BAD_VALUE`; the source's own failure words pass through. A write is written beside the file and renamed over it when the source offers `atomic_replace`, in place when it does not (SFTP).
- **`call`.** Forwarded with its capability name and JSON arguments.
- **A source's environment** (`ssh`, `native`). A provider that is only exec, files and terminal sources is made an environment: its spawner is an `ExecSpawner` over its programs with its terminals, and a machine reached over the secure shell is asked which system it runs once it answers (`uname -sm`, else `cmd` for Windows). It has no `state_dir`, so its spawner keeps no private files.

## Gotchas

- `ssh` refuses a `host` or `user` that starts with `-`, holds whitespace or a control character, when the environment is made (`SshSettings` as `agentic-host-bohio` pins Bohío): with `client = "openssh"` such a host would reach `ssh` as an option.
- `native` builds Bohío's host library, whose `guatiao-source-remote` defines the C symbols (`guatiao_source`, `guatiao_declares`) that `guatiao-source-js` defines: a binary that links both fails to link (LNK2005), so `canoa-host` enables `node` and `ssh` only and `here` stays the host's own machine. The feature serves this crate's own tests of the adapter.
- Tests: `cargo test -p canoa-agentic-host --features native` runs on every platform; `--features ssh -- --ignored` needs `sshd`, its SFTP server and `ssh-keygen`; `--features node -- --ignored` needs `CANOA_TEST_BOHIO`, a `bohio` program built from the pinned revision.
