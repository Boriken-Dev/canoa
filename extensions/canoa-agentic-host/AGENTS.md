# `canoa-agentic-host` — API header

Header-file-style reference for `canoa-agentic-host`: Bohío's remote environments as providers of agentic-host's `environment` kind, so it can be used without reading its source. It ships inside the package and is self-contained. Development documentation lives with the source at <https://github.com/Boriken-Dev/canoa>.

MSRV Rust 1.89. Version `0.0.0-alpha.0`, not published (`publish = false`). `#![forbid(unsafe_code)]`. Depends on `agentic-host` and `agentic-host-bohio` (of `Boriken-Dev/agentic-host`).

| Feature | Module, library | Provider id | Brings |
| --- | --- | --- | --- |
| `node` (default) | `node`, `agentic-host-bohio-node` | `bohio` | a Bohío node over its authenticated link (`bohio-client`) |
| `ssh` (default) | `ssh`, `canoa-agentic-host-ssh` | `ssh` | a machine over the secure shell: programs, SFTP files, terminals (`russh`) |

## Exports

```rust
pub mod node { pub const LIBRARY: &str; pub use agentic_host_bohio::node::library; }   // feature `node`
pub mod ssh  { pub const LIBRARY: &str; pub struct SshEnvironment; pub fn library(..); } // feature `ssh`
```

Each `library` is handed to `Registry::register_local`; `canoa-host` names both in `bundled.rs`, so `[host.environments.NAME]` takes `kind = "bohio"` or `"ssh"` and the provider's own settings as its other keys: `agentic_host_bohio::NodeSettings` (`endpoint`, `server`, `identity`, `state_dir`, ...) and `SshSettings` (`host`, `port`, `user`, `identity`, `host_key`, `client`, ...). Their keys, defaults and checks are `agentic-host-bohio`'s own header. This machine is `local`, which the host registers itself.

## What the crate does

- **`ssh`.** Bohío's ssh provider is three sources (programs, files, terminals), not an environment: `SshEnvironment` makes them one, with an `ExecSpawner` over its programs and its terminals, and asks the machine which system it runs once it answers (`uname -sm`, else `cmd` for Windows). It has no `state_dir`, so its spawner keeps no private files.

## Gotchas

- `bohio` dials `tcp://`, `pipe://`, `unix://`, `ws://`, `wss://` and `webtransport://`. A `serial://` or `stdio://` endpoint is refused when the environment is made: one opens a device of this machine, the other starts a program on it. An address whose name does not resolve makes the environment, which then reads as down.
- `ssh` refuses a `host` or `user` that starts with `-`, holds whitespace or a control character, when the environment is made (`SshSettings` as `agentic-host-bohio` pins Bohío): with `client = "openssh"` such a host would reach `ssh` as an option. The host's tests in `crates/canoa-host/src/environments.rs` pin it.
