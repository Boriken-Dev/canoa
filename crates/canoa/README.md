# canoa

[![Version](https://img.shields.io/crates/v/canoa.svg)](https://crates.io/crates/canoa)
[![Rust version](https://img.shields.io/crates/msrv/canoa.svg)](https://crates.io/crates/canoa)
[![License: MPL-2.0](https://img.shields.io/badge/license-MPL--2.0-blue.svg)](https://github.com/Boriken-Dev/canoa/blob/main/LICENSE)
[![Docs](https://img.shields.io/docsrs/canoa)](https://docs.rs/canoa)
[![CI](https://img.shields.io/github/actions/workflow/status/Boriken-Dev/canoa/test.yml)](https://github.com/Boriken-Dev/canoa/actions/workflows/test.yml)

**A deny-by-default registry of services and client grants.** A service resolves for a client only when it is verified and
that client holds an explicit grant for that capability. `canoa-host` keeps its
entries and their grants in one: not a security boundary by itself. See the [documentation](https://boriken-dev.github.io/canoa/).

## Features

- A `Registry` of `Service`s, unverified until a trusted host integration says otherwise.
- Grants scoped to client, service and capability; revoking takes effect at once.
- In memory. No transport, service discovery or authentication.

## Installation

Not published (`publish = false`). A default build has no dependencies. Cargo features:

| Feature | Enables | Purpose |
| --- | --- | --- |
| `store` | `canoa::store`, `canoa::store_provider!` | the `program_store` and `model_store` kinds and the recipe contract (`coqui-acp-api`, `serde_json`, `guatiao`, `guatiao-intake`, `sha2`) |
| `vendor` | `canoa::vendor` | the `agent_vendor` kind: who an agent's vendor is and how it is shown (`coqui-acp-api`) |
| `usage` | `canoa::usage_reader` | the `usage_reader` kind: how an agent's quota is read (`coqui-acp-api`) |
| `profile-item` | `canoa::profile_item` | the `profile_item` kind: a setting a profile carries and applies (`coqui-acp-api`, `guatiao`, `guatiao-intake`, `regex`) |
| `secret` | `canoa::secret_provider` | the `secret_provider` kind: secret vaults and prompts (`guatiao`, `coqui-acp-api`) |
| `config-store` | `canoa::config_store` | the `config_store` kind: where the host's configuration lives (`guatiao`, `coqui-acp-api`, `guatiao-serde`, `serde_json`) |
| `content` | `canoa::content` | the `content_source` and `catalog_generator` kinds: a file or a tree by URI, and what turns it into a catalog (`guatiao`, `coqui-acp-api`, `guatiao-intake`, `serde_json`) |
| `instance-controller` | `canoa::instance_controller` | the `instance_controller` kind: how the portal runs one person's host (`guatiao`, `coqui-acp-api`, `serde_json`) |
| `settings-section` | `canoa::settings_section` | the `settings_section` kind: Settings pages and groups (`coqui-acp-api`, `guatiao`, `guatiao-intake`) |
| `notifier` | `canoa::notifier` | the `notifier` kind: somewhere a notice about what happened on the host is sent (`coqui-acp-api`, `guatiao`, `guatiao-intake`) |
| `approver` | `canoa::approver` | the `approver` kind: somewhere a permission request can be answered from, besides the window (`coqui-acp-api`, `guatiao`) |
| `panel-tab` | `canoa::panel_tab` | the `panel_tab` kind: bottom-panel tabs (`coqui-acp-api`, `guatiao`) |
| `file-viewer` | `canoa::file_viewer` | the `file_viewer` kind: a way to show a file of some type in the Files surface, as an A2UI surface or a sealed page (`coqui-acp-api`, `guatiao`) |
| `kb-provider` | `canoa::kb_provider` | the `kb_provider` kind: knowledge an agent can search beside the overlays' own, served by an extension (a wiki, a ticket system) (`coqui-acp-api`, `guatiao`) |
| `telemetry` | `canoa::telemetry` | the `telemetry_exporter` kind: somewhere the host's traces, metrics and events go (`coqui-acp-api`, `guatiao`, `serde_json`) |
| `history-store` | `canoa::history_store` | the `history_store` kind: where recorded conversations and every turn's properties are kept, as typed tables with structured queries (`coqui-acp-api`, `guatiao`, `guatiao-intake`, `serde_json`, `data-encoding`, `coqui-acp-history`, `time`) |
| `connection-layer` | `canoa::connection_layer` | the `connection_layer` kind: something a library puts between a client and the agent of a connection (the secrets an agent may ask for) and what it reaches of its host (`coqui-acp`, `coqui-acp-api`, `guatiao`, `serde_json`, `zeroize`) |
| `session-service` | `canoa::session_service` | the `session_service` kind: something a library runs for a host's sessions (an MCP server of tools, its control methods) and what it reaches of its host (`coqui-acp-api`, `guatiao`, `serde_json`) |
| `speech` | `canoa::speech` | the `speech_provider`, `account_speech`, and `speech_output` kinds (`guatiao`, `coqui-acp-api`) |
| `sdk` | `canoa::sdk` | the `sdk_provider` kind: a vendor's client for an account type over HTTP the host lends (implies `coqui-acp-api`, `guatiao`, `guatiao-intake`, `serde_json`) |
| `speech-builtin` | `canoa::speech::builtin` | built-in speech-to-text and speech-output providers (implies `speech`, `network`, `guatiao-intake`, `serde_json`) |
| `local-authority` | `canoa::local_authority` | a name-constrained certificate authority for TLS this computer ends itself, its key random or derived from a secret, and the certificates it signs for hosts (`rcgen`, `rustls`, `time`, `sha2`, `p256`, `rustls-native-certs`, `data-encoding`) |
| `loopback` | `canoa::loopback` | loopback HTTP server for host tools and local model gateways (`httparse`, `serde_json`, `sha2`, `rustix`) |
| `environment` | `canoa::environment` | the `environment` kind: a place an agent works, which hands out the spawner programs start through and serves files (`coqui-acp-api`) |
| `gateway` | `canoa::gateway` | the `model_gateway` kind for local model APIs (`coqui-acp-api`) |
| `network` | `canoa::network`, `canoa::address` | system proxy, proxy auth, certificates, and URL/address checks (`coqui-syshttp`, `ureq`, `rustls`, `tracing`, `url`) |
| `test-guard` | `canoa::network::guard` | a test process: every connection of a network leaves through a refusing proxy on loopback, whichever of the network and the test's setup comes first, decided at each connection: on until `Network::run_as_program()` (the `canoa` command's first line, the C ABI's entry) says a person runs the process, and then only while `CANOA_TEST_PROCESS` is set, which a test's isolation sets for its process and the programs it starts; a `no_proxy` entry that is not loopback is not honoured (`network`) |
| `policy` | `canoa::policy` | the policy: coqui-builder rules over the facts about the settings Canoa compares, the shipped `default` as data (implies `network`, `coqui-builder`, `toml`, `serde`) |
| `network-route` | `canoa::network_route` | the `network_route` kind: how traffic leaves this computer (implies `network`, `coqui-acp-api`, `guatiao`) |
| `contribution` | `canoa::contribution` | the `extension_contribution` kind: environment variables, default and enforced settings, shared values and host services an extension gives the host (implies `config-store`) |
| `reach` | `canoa::reach` | the `host_reach` kind: places (this computer, an environment) for programs, terminals and files, and HTTP through the call's route, lent to a provider for one call (implies `environment`, `network`) |
| `acp` | `canoa::acp` | the `canoa_account_provider` kind: coqui-acp's `account_provider` with the call's `host_reach` lent to each slot that works, and `adapt`, which offers a coqui-acp provider as it (implies `reach`, `coqui-acp-api`, `guatiao`) |
| `typed` | `canoa::typed` | JSON text to and from the derived structs of a kind's slots: `settings::read`, `ControlCall::params`, `ControlReply::ok_with`, `ToolInfo::taking`, `ToolCall::arguments`, `GenerateRequest::fields`, `ConfigHeld::value` (implied by every feature that has such a slot; `guatiao`, `guatiao-serde`, `serde_json`) |

## Quick start

```rust
use canoa::{Capability, ClientId, Registry, Service, ServiceId};

let mut registry = Registry::new();
let id = ServiceId::new("agent-1");
let (client, prompt) = (ClientId::new("app.example"), Capability::new("session.prompt"));
registry.register(Service::new(id.clone(), "Example", "acp", "wss://agent.example/acp").verified());
assert!(registry.resolve(&client, &id, &prompt).is_none());

registry.grant(client.clone(), id.clone(), prompt.clone());
assert!(registry.resolve(&client, &id, &prompt).is_some());
```

## API overview

| Item | Purpose |
| --- | --- |
| `Registry` | services and grants; `resolve` is the only way to a usable service |
| `Service`, `ServiceId` | a service and its identifier |
| `ClientId`, `Capability` | who asks, and for what |

## Development

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
```

### Releasing

Not released; see the repository's [CHANGELOG](https://github.com/Boriken-Dev/canoa/blob/main/CHANGELOG.md).

## License

MPL-2.0; see [LICENSE](https://github.com/Boriken-Dev/canoa/blob/main/LICENSE).
