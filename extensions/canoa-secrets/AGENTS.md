# `canoa-secrets`

The secrets an agent may ask the person for, and the person's own list of them, as a Canoa connection layer: the `secrets` provider of the `connection_layer` kind (`canoa::connection_layer`). On a connection whose person's app offered the secret prompts it gives the agent's sessions the `canoa-secrets` MCP server (`secret_request`, `secret_use`, `secret_show` of `coqui-acp-secrets`), follows each session's permission mode, asks the person's app through the `_coqui_acp/secret_*` extension sealed to the key the connection proved, and answers the control methods below. Neither the model, its transcript, the host's history nor its log ever holds a value: the agent holds a handle.

`canoa-host` carries it as a bundled library (`bundled::INCLUDED`); a host built without that line has no secret tools, answers none of the `secrets/*` methods and lists no vaults to a page. Its accounts, mail passwords and Store tokens still rest in the vault, which is the host's.

```rust
pub const LIBRARY: &str = "canoa-secrets";
pub const ID: &str = "secrets";                 // the layer's id and the namespace of its control methods
pub const GRANT: &str = "secrets";              // the control grant a key needs to call them
pub fn library(host: Host) -> Option<LibraryParts>;   // offers SecretsLayer
pub const SPANISH: &[(&str, &str)];             // the Spanish words of what `secrets/*` refuses with, keyed by the English text
pub struct SecretsLayer;                        // #[provider(ConnectionLayer, id = "secrets")]
```

## What it does on a connection

- **Offered by the app.** `initialize`'s `_meta` (`clientCapabilities._meta["dev.boriken.coqui.acp/secrets"]`, `capabilities._meta` in ACP v2) lists the bindings the app takes; the layer reads it with `client_raw`, before the scope removes it, and gives tools only when the host's binding for the connection is among them and the agent takes MCP servers over HTTP or stdio (`canoa::connection_layer::McpTaken`). The host's binding comes from `LayerHost::sealing`: `link-hmac-sha256` for the application in the host's own process, the paired key's own method for any other, none for a task's connection.
- **The tools.** `client_said` adds an MCP entry named `canoa-secrets` (any entry of the client's of that name is replaced) to `session/new`, `session/load` and `session/resume`: HTTP at `http://127.0.0.1:PORT/mcp` behind a bearer of 32 random bytes minted per session and kept as a digest, or through the host's stdio bridge for an agent that takes no HTTP server (`LayerHost::mcp_entry`). The server is this library's own (`canoa::loopback`, started at the first session): it refuses no or another bearer, a browser's headers, another `Host`, another user's connection on Linux, any path but `/mcp`, more than 4 calls of one bearer at once and a body over 256 KiB. A bearer is valid once the agent has named the session and ends with `session/close` or the connection; an agent that goes on calling after the person's app is gone is told no one is there.
- **The mode decides a use.** A use is a permission: `Bypass` modes (`canoa::connection_layer::is_bypass`) approve it, any other asks the person. The person's choice decides, never the agent's word: only the client's own `session/set_mode` or `session/set_config_option` answered OK, for a mode the session listed, raises a session to Bypass; the agent's own reports can only lower it.
- **Asked of the app.** `outbox` carries `_coqui_acp/secret_request`, `secret_show_open`, `secret_show_deliver`, `secret_withdraw` and a use's `session/request_permission`, ids `canoa-secret-N-HEX`; the host sends them on the client's own stream, drops any message that is not a request with that prefix or a `_` notification, and keeps the answers from every other layer and from the agent.
- **A command that holds a secret.** `secret_use` starts commands through `LayerHost::start_process` (the host's own starter, in a group of its own) when the host says it starts them.

## Control methods (`secrets/*`, grant `secrets`)

A call that names `language` is answered in it by the host, which says the result and the refusal through its words tables (`canoa-host` merges `SPANISH` with the rest; a text with a value in it names the value in braces, `{provider} holds no secret called {name}`); the layer receives `language` among the parameters and words the forms `set` and `unlock` put to the person with its own table (`SPANISH`), before the host seals them: the title, each field's title and each way to keep a value, in the person's language and as the host wrote them in English when the language is none or unknown. A form cannot be said after it is asked, since the digest the app seals its answer to covers its text. The vault's refusals are the host's words.

A connection's own prompts follow the language the app names in `initialize`: `clientCapabilities._meta["dev.boriken.canoa/language"]` (a tag such as `es` or `pt-BR`, beside the secret prompts' offer; absent for English). The layer words the ways to keep a value an agent's question offers (`Frontend::keeps`) and the permission card of a use (its title, its lines and its three buttons) in it. An agent's own question, its `message` and its schema, is the agent's words and reaches the app unchanged, and the "Keep it" title the `coqui-acp-secrets` tools add to it is that library's English.

`providers` (the providers this host offers and the entries its settings hold, never a value), `list` (each secret's provider, name, keep and time left, and the keeps a typed value may be given), `reveal {provider, name}` (the value, only when asked), `forget {provider, name}`, `configure {name, provider?, settings?, from?, unlock_with?, keep?, remove?}` (a setting that is a secret is refused and given as `from: {setting: {entry, name}}`) and, as long requests that put a form to the person, `set {provider, name}` and `unlock {provider}`. A typed value goes through a form sealed to the key that asked and never crosses the link in the clear. Each method reads its parameters into a struct (`ControlCall::params::<P>()`, a member of the wrong type is refused as `BadParams` naming it; `remove` is true or false) and answers a struct; `providers` and `list` pass the vault's own rows on as they are. The layer decides the parameters, the form and what to answer; the vault does the keeping (`canoa::connection_layer::Vault`).

## What the host keeps

Its identity and the trust store (`LayerHost::sealing`), the vault and its providers (system store, sealed files, Bitwarden and the rest) with accounts' credentials, the asking of a form of the host's own (account sign-in, Store install) and the permission mode's own rule for the Store tools.
