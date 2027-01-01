# `canoa-kb`

The knowledge tools an agent searches the knowledge of its overlays with, as a Canoa connection layer: the `kb` provider of the `connection_layer` kind (`canoa::connection_layer`). On a connection whose client asked for them it gives the agent's sessions the `canoa-kb` MCP server (`kb_search`, `kb_list`, `kb_read`), and answers coqui-aos's tools over the indexes it makes for each overlay version. The tools only read.

`canoa-host` carries it as a bundled library (`bundled::INCLUDED`); a host built without that line gives no session the knowledge tools, and its overlays' knowledge files are put in the context as any other. `kb/offers` and `kb/test` (the lists and tries of Settings' backends) are not this crate's: they stay with the host, which lists and tries `assist` backends.

```rust
pub const LIBRARY: &str = "canoa-kb";
pub const ID: &str = "kb";                       // the layer's id; it answers no control method
pub const META: &str = "dev.boriken.canoa/kb";   // the `_meta` key of `initialize` that asks for the tools
pub const SERVER_NAME: &str = "canoa-kb";        // the MCP server added to a session
pub const SKILL_NAME: &str = "canoa-kb";         // the built-in skill that says when to use the tools
pub fn asked_in(message: &[u8]) -> bool;         // whether an `initialize` carries META true
pub fn skill_files() -> BTreeMap<String, Vec<u8>>;   // the skill, with the build's names put in
pub fn library(host: Host) -> Option<LibraryParts>;  // offers KbLayer
pub struct KbLayer;                              // #[provider(ConnectionLayer, id = "kb")]
pub struct Ranker;                               // Ranker::new(models, choice, model, candidates, timeout, passage_chars); order(network, query, passages) -> Result<Vec<usize>, String>
```

## What it reaches of its host

Everything through `canoa::connection_layer::knowledge::KnowledgeHost` (`LayerHost::knowledge()`), and nothing of the host's own:

- `config()`: the typed `[host.kb]` table (`KbConfig`: `tools`, `chunk_bytes`, `overlap_bytes`, `retry_seconds`, `query_cache`, `provider_seconds`, `embedder`, `ranker`, `search`). `tools = false` turns the layer off.
- `state_dir()`: where indexes are kept (`<state>/kb/<overlay>/<tree digest>/<words | m-MODEL>/`). With none the layer is off.
- `providers()`: the `kb_provider`s the host loaded (`KnowledgeProviders`: `list`, `search`, `read`), which a search fans out to.
- `models()`: the models that embed (`Embed`), order passages (`Rerank`) and answer a chat (`Complete`), asked through the connection's `batey_net::network::Network`. `[host.kb.embedder]` and `[host.kb.ranker]` name a backend and a model, and the host chooses nothing for them.
- `connection(id)`: what the host knows of a connection once its profile is applied (`Knowledge`: the overlays it applies as `KnowledgeSource`s with their tree, digest, `served` flag and option values, who its templates see as `KnowledgeCaller`, and the network its profile chose). The host puts it there before the agent starts.
- `mcp_entry(...)`: the `mcpServers` entry that gives a session the server, over HTTP or through the host's stdio bridge.

## What it does on a connection

- **Asked.** `client_raw` reads `initialize` before the scope removes its `_meta`: the tools are given only to a client that asked. It stands on a connection only when the host's `[host.kb] tools` is not false and it has a state folder to keep indexes in. The host's own launch line reaches the agent before the client's `initialize`; the layer makes no decision on it, and makes its link from what the host knows of the connection (`connection(id)`) when `initialize` arrives.
- **The server.** `client_said` adds an MCP entry named `canoa-kb` (an entry of the client's of that name is replaced) to `session/new`, `session/load` and `session/resume` once the agent has said what it takes (HTTP, or stdio in its ACP version; `canoa::connection_layer::McpTaken`, so a version 1 agent that says `stdio` false takes none it would have to start): `http://127.0.0.1:PORT/mcp` behind a bearer of 32 random bytes minted per session and kept as a digest, or the host's bridge with the bearer in its environment. The server is `canoa::loopback`'s (started at the first session): no or another bearer, a browser's headers, another `Host`, another user's connection on Linux, any path but `/mcp`, more than 4 calls of one bearer at once and a body over 16 KiB are refused. A session the agent refused gives its bearer back, and the connection ending ends every bearer.
- **No overlay, no tools.** A connection that applies no overlay with knowledge, or whose host gave it no facts (no profile), has no link and its messages pass unchanged.
- **Indexes.** One per overlay version, made in the background the first time any connection asks and shared by every connection that applies it; a new version starts from the last one's index and makes only the files that changed; the versions before it are then removed. A call waits up to 20 seconds for an index still being made. With an embedder an index also holds vectors, and a backend that fails while indexing leaves a words index with a note. The documents' vectors are asked through the process's network; a query's through the connection's.
- **Modes.** `words` always, `meaning` with `[host.kb.embedder]`, `llm` with `[host.kb.ranker]` (the search finds candidates, the model orders them as numbers only; an order is remembered for five minutes; a named mode that cannot answer is refused as `mode_unavailable`, an `auto` one is answered by the mode that found the candidates with the reason in `note`). `[host.kb.search] use = ID` limits the knowledge providers a search asks to the loaded provider with that id (the index is searched as always); an id no provider has is said in each answer's `note`.

## Knowledge providers

A `kb_provider` (`canoa::kb_provider`, written in Rust, Python or JavaScript) is somewhere else to search beside the overlays' index: a wiki, a ticket system. `kb_search` asks the ones the connection may use and keeps its answer as it was (`results`, by overlay), adding two members:

- `providers`: each one asked, as `{provider, title, found}` with an optional `note` of its own, or `{provider, title, error}` when it errored or did not answer within `[host.kb] provider_seconds` seconds (default 15). A provider that fails never fails the search.
- `hits`: the index's passages and the providers' hits in one list of at most `top`, best first, each `{provider, title, reference, score}` with `text` for a provider's hit (`provider` is `kb` for the index's own, whose `text` is in `results` and whose `reference` is `OVERLAY:PATH:FROM-TO`). Scores are put from 0 to 1 (an overlay's by its best passage; a provider's are held to 0 to 1) and ordered by score, then provider id. When the search may use the person's model (no `mode`, `auto` or `llm`, and `[host.kb.ranker]`) the model orders the pool instead and the scores are replaced by rank, with `hits_note` saying so, or why not. A text is made inert and cut at 4,000 characters.

A result with no provider to ask is unchanged. A search with a `path` limit (a file of an overlay) does not ask the providers and says so (`providers_note`). `kb_provider_read {provider, reference}` reads what a hit names; it is listed only when a provider the connection may use reads.

**Which providers a connection may use** follows its overlays: a provider with no `overlays` is global, one that names overlays is asked only by a connection whose profile applies at least one (`KbProviderInfo::serves`), and a search that names one `overlay` reaches the global providers and the ones that cover it. Each is told (`KbSearchRequest::overlays`) the connection's overlays it covers. A connection that applies no overlay has no knowledge tools, so no provider is reached.

## Tests

`cargo test -p canoa-kb` runs the layer against stand-ins of the seam (`src/testkit.rs`, with `Providers` and `Stand` for the providers): no host, account, server or network. The host keeps a test that a session of a connection standing on the bundled layer gets the entry, and the tests of its own implementation of the seam.
