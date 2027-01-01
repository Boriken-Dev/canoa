# `canoa` — API header

Header-file-style reference for the `canoa` crate: every public item with its signature, contract and gotchas, so the crate can be used without reading its source. It ships inside the package and is self-contained. Development documentation lives with the source at <https://github.com/Boriken-Dev/canoa>.

A default build has no dependencies. MSRV Rust 1.89. Not published (`publish = false`). The Cargo features:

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
| `panel-tab` | `canoa::panel_tab` | the `panel_tab` kind: bottom-panel tabs and provider-drawn views in the side panel (`coqui-acp-api`, `guatiao`) |
| `file-viewer` | `canoa::file_viewer` | the `file_viewer` kind: a way to show a file of some type in the Files surface, as an A2UI surface or a sealed page (`coqui-acp-api`, `guatiao`) |
| `kb-provider` | `canoa::kb_provider` | the `kb_provider` kind: knowledge an agent can search beside the overlays' own, served by an extension (a wiki, a ticket system) (`coqui-acp-api`, `guatiao`) |
| `telemetry` | `canoa::telemetry` | the `telemetry_exporter` kind: somewhere the host's traces, metrics and events go, and OTLP's JSON for a batch (`coqui-acp-api`, `guatiao`, `serde_json`) |
| `history-store` | `canoa::history_store` | the `history_store` kind: where recorded conversations and every turn's properties are kept, as typed tables with structured queries (`coqui-acp-api`, `guatiao`, `guatiao-intake`, `serde_json`, `data-encoding`, `coqui-acp-history`, `time`, `sha2`) |
| `connection-layer` | `canoa::connection_layer` | the `connection_layer` kind: something a library puts between a client and the agent of a connection (the secret tools are one), and what it reaches of its host (`coqui-acp`, `coqui-acp-api`, `coqui-aos`, `guatiao`, `serde_json`, `zeroize`, and the `sdk` feature) |
| `connection-layer` | `canoa::connection_layer` | the `connection_layer` kind: something a library puts between a client and the agent of a connection (the secrets an agent may ask for, the knowledge tools) and what it reaches of its host, the knowledge seam included (`kb-provider`, `coqui-acp`, `coqui-acp-api`, `coqui-aos`, `guatiao`, `serde_json`, `zeroize`, and the `sdk` feature) |
| `session-service` | `canoa::session_service` | the `session_service` kind: something a library runs for a host's sessions (an MCP server of tools, its control methods) and what it reaches of its host (`coqui-acp-api`, `guatiao`, `serde_json`) |
| `speech` | `canoa::speech` | the `speech_provider`, `account_speech`, and `speech_output` kinds (`guatiao`, `coqui-acp-api`) |
| `sdk` | `canoa::sdk` | the `sdk_provider` kind: a vendor's client for an account type over HTTP the host lends (implies `coqui-acp-api`, `guatiao`, `guatiao-intake`, `serde_json`) |
| `speech-builtin` | `canoa::speech::builtin` | built-in speech-to-text and speech-output providers (implies `speech`, `network`, `guatiao-intake`, `serde_json`) |
| `loopback` | `canoa::loopback` | loopback HTTP server for host tools and local model gateways, and the JSON-RPC envelope of an MCP server of tools (`rpc`, `initialize_with`, `error`, and `VERSIONS`, the protocol versions it speaks, newest first) (`httparse`, `coqui-acp-api`, `serde`, `serde_json`, `sha2`, `rustix`) |
| `environment` | `canoa::environment` | the `environment` kind (`agentic-host`'s, re-exported): a place an agent works, which hands out the spawner programs start through, starts programs, opens folders and terminals |
| `gateway` | `canoa::gateway` | the `model_gateway` kind for local model APIs (`coqui-acp-api`) |
| `local-authority` | `canoa::local_authority` | a name-constrained certificate authority for TLS this computer ends itself, its key random or derived from a secret, and the certificates it signs for hosts (`rcgen`, `rustls`, `time`, `sha2`, `p256`, `rustls-native-certs`, `data-encoding`) |
| `network` | `canoa::network`, `canoa::address` | system proxy, proxy auth, certificates, and URL/address checks (`coqui-syshttp`, `ureq`, `rustls`, `tracing`, `url`) |
| `test-guard` | `canoa::network::guard` | a test process: every connection of a network leaves through a refusing proxy on loopback, whichever of the network and the test's setup comes first, decided at each connection: on until `Network::run_as_program()` (the `canoa` command's first line, the C ABI's entry) says a person runs the process, and then only while `CANOA_TEST_PROCESS` is set, which a test's isolation sets for its process and the programs it starts; a `no_proxy` entry that is not loopback is not honoured. A dial ends the process, unless tests hold a `guard::watch() -> Watch`: then it is answered `403` and the test that made it fails when its watch is dropped (`Watch::variables()` for a program the test starts, `Watch::take() -> Vec<Dial>` for a test that means to dial) (`network`) |
| `policy` | `canoa::policy` | the policy: coqui-builder rules over the facts about settings Canoa compares, shipped as data (implies `network`; `coqui-builder`, `guatiao`, `guatiao-builder`, `guatiao-serde` with its TOML codec) |
| `network-route` | `canoa::network_route` | the `network_route` kind: how traffic leaves this computer (implies `network`, `coqui-acp-api`, `guatiao`) |
| `contribution` | `canoa::contribution`, `canoa::host_daemon`, `canoa::setup` | the `extension_contribution` kind (environment variables, default and enforced settings, shared values, host services and daemons an extension gives the host) and the `host_daemon` kind (a process the host keeps), with `Need` (implies `config-store`) |
| `reach` | `canoa::reach` | the `host_reach` kind: places (this computer, an environment) for programs, terminals and files, and HTTP through the call's route, lent to a provider for one call (implies `environment`, `network`) |
| `acp` | `canoa::acp` | the `canoa_account_provider` kind: coqui-acp's `account_provider` with the call's `host_reach` lent to each slot that works, and `adapt`, which offers a coqui-acp provider as it (implies `reach`, `coqui-acp-api`, `guatiao`) |
| `typed` | `canoa::typed` | JSON text to and from the derived structs of a kind's slots: `settings::read`, `ControlCall::params`, `ControlReply::ok_with`, `ToolInfo::taking`, `ToolCall::arguments`, `GenerateRequest::fields`, `ConfigHeld::value` (implied by every feature that has such a slot; `guatiao`, `guatiao-serde`, `serde_json`) |

The registry types are imported from the crate root, `SourcePreset` from `canoa::preset`, and the `program_store` kind and its recipe contract from `canoa::store` and `canoa::store::recipe` (feature `store`); the `speech_provider` kind from `canoa::speech` (feature `speech`), the `account_speech` kind from `canoa::speech::account`, and its built-in providers from `canoa::speech::builtin` (feature `speech-builtin`). `canoa::search` (always on) holds `InstallDirs { windows, linux, macos }` (each a `&'static [&'static str]` of folders written as `~/…` or `%NAME%/…`, only in the list of the platform that has them; `NONE`, `same(dirs)`, `for_os(os)` with `std::env::consts::OS`'s spelling, `here()`: one value an extension shares between `SourcePreset::search` and its recipe's `dirs()`, which returns `INSTALL.here()`), `SETTING` (`"search_path"`, an optional string setting a provider or usage reader declares to be given the host's search path: the person's `PATH`, then the folders of the programs the Store installed, then the install folders the built-in sources look their program up in, such as `%LOCALAPPDATA%/agy/bin`, where they exist) and `find_in(search_path: &OsStr, pathext: &str, name: &str) -> Option<PathBuf>`, the first runnable file of that name in an absolute folder of the path.

No `unsafe` code (`#![forbid(unsafe_code)]`).

## `canoa::destination`

Mark settings that decide where a saved secret goes with `#[schema(destination)]`, or `#[schema(format = "uri", destination = "origin")]` for a URL whose path may change (without `format = "uri"` any change counts). Use `#[schema(secret_name)]` for a setting that names a secret held elsewhere. A list of records with saved secrets gives each record an `#[schema(identity)]` field so the same entry is paired when the order changes. Canoa still compares unmarked provider forms, mail domains when there is no server, provider changes, embedded secret references, expanded routes and the receipt saved with a credential. Lists without marked identity keep the same-position check.

What a save of settings may keep of a saved secret. `Keep::{Destination, Settings}` is the caller's rule: the person, an own device or a holder of `secrets`, or a key that may only change settings. `check_kept(rule, schema, stored, submitted) -> Result<(), Refused>` is asked before placeholders are resolved: it refuses a placeholder whose address or provider changed (`Settings`: any setting but shown names), and one above a sensitive member that lost what it held. Every text equal to `settings_section::SECRET_PLACEHOLDER` is a secret left as it was. `check_named(before, after) -> Result<(), Refused>` is the check of a `Settings` caller for entries that name a secret (a member ending in `_secret`, `{secret:ID}`, the `account` of a provider's table). `destination(provider, schema, values) -> Destination` is the provider and the addresses (scheme, host, port) a secret is given for, and `changed(before, after)` the first member that differs. `Refused { secret, setting, why: Why::{Changed, Named} }` displays as a sentence; `wire()` and `from_wire(text)` carry it where only text passes, and it is never shown in that form.

## `canoa::owned_files`

Folders and files only their owner reads and writes, for what the host and its extensions keep under a person's home. The modes are Unix's; on Windows these only make what is missing. Each returns `io::Result<()>`: `private_dir(dir)` makes a folder and its parents `0700` and leaves one that is there; `owned_dir(dir)` also narrows one that is there; `owned_file(path)` makes an empty `0600` file or narrows the one there, its contents kept; `owned_database(path)` narrows a SQLite database that is there and the `-wal`, `-shm` and `-journal` files SQLite has beside it, makes nothing (coqui-db makes a missing database `0600`), and is called before the database is opened (SQLite gives the files it makes later the database's permissions); `restrict(path, mode)` sets the permissions of whatever is there.

## `canoa::brand`

The companion executable names are `TERMINAL_EXECUTABLE` (`<PROGRAM>-tui`) and `DESKTOP_COMMAND` (`<PROGRAM>-ui`).

The names a build carries, from the brand file `BRAND_FILE` names when the crate is built (the copy of `app/brand.json` in `brand/` without one; `tests/brand_names.rs` and `app/tool/test_brand.py` hold its rules): `NAME`, `SHORT_NAME`, `EXECUTABLE`, `ID`, `PROGRAM` (the command line's name), `CONFIG_FILE`, `FOLDER` (the one folder under each operating system's configuration, system and data roots), `HOME_DIR` (the home under the person's own folder, dot first), `USER_CONFIG` (`FOLDER/CONFIG_FILE`), `INDEX_PATH` (`/CONFIG_FILE`, where a host serves the list of its entries to its web app, in the configuration file's format) and `OFFICE_INDEX_PATH` (`/office/app/CONFIG_FILE`, the same beside the Office add-in's app page), `JSON` (the brand file) and `ICON_SVG`. The names of the environment variables the host reads, with the build's prefix: `ENV_PREFIX` (`CANOA` unless the brand file says another, upper-case letters and digits) and the constants `CONFIG`, `INSTALLED_DIR`, `LOG`, `HOST_LOG`, `DELEGATE_URL`, `DELEGATE_TOKEN`, `TASK_URL`, `TASK_TOKEN` (the task tools of a run's agent that takes no MCP server), `RUN_DEPTH` (how deep in runs an agent is), `AGENT_STARTED` (set in what a host or a runner starts for agents on its own computer; `canoa link` refuses a program that has it) and the speech providers' `SAY_VOICE`, `SAY_MODEL`, `SAY_STYLE`, `SAY_SPEED`, `SAY_LANGUAGE` and `SAY_RATE`, each `<ENV_PREFIX>_<NAME>`. The names that start with the program's: `CHILD_FLAG` (`--<PROGRAM>-child`, the first argument that makes an application run as the host's own command), `BRANCH_PREFIX` (`<PROGRAM>/`, the start of every branch the host makes for a session), `SERVER_PREFIX` (`<PROGRAM>-`) and the tool servers `KB_SERVER`, `STORE_SERVER`, `DELEGATE_SERVER`, `SECRETS_SERVER`, `ENVIRONMENTS_SERVER`, `TOOLS_SERVER` and `TASK_SERVER` (`<PROGRAM>-kb`, ...), which name the servers an agent sees and the skills of the first two. `canoa-launch` and `canoa-office` cannot depend on this crate: their build scripts read the same brand file through `build/emit.rs`. A program that starts another passes these names, never literals. `tests/brand_literals.rs` fails on a string in a program's source that spells the default file (`canoa.cfg`): name it with `CONFIG_FILE`. The brand file also takes `accent_on_dark`, `repo` (`{"url", "name"}`, the repository the documentation links to) and `base_href` (the path the web app is served under, slashes at both ends): the build script checks their shape and no constant carries them, since the documentation hook and `app/tool/build.py` read them.

## `canoa::vendor` (feature `vendor`)

The `agent_vendor` kind: who an agent is, how Canoa shows it and what Canoa does for it beyond that. A harness provider and an account provider say what they do; a provider of this kind says what the person calls the agent, its vendor, mark, credential standards and names, so the host and the application hold no list of agents, and answers the few things Canoa does per agent that are neither ACP nor an account's (below), so the host holds no string of an agent either.

```rust
pub const KIND: &str = "agent_vendor";
pub const MAX_DOCUMENT_TEXT: usize = 65536;                                    // the most characters a mark or a look may take
#[non_exhaustive] pub struct VendorInfo { pub agent: String, pub title: String, pub program: Option<String>, pub vendor: Option<String>,
    pub aos: Option<String>, pub model_variable: Option<String>, pub tool_name: Option<String>, pub skills_folder: Option<String>, pub context_files: Vec<String>, pub home_variable: Option<String>, pub home_folder: Option<String>, pub home_context_files: Vec<String>, pub standards: Vec<StandardTitle>, pub names: Vec<String>,
    pub markers: Vec<String>, pub modes: Vec<ModeTitle>, pub endpoints: Vec<String>, pub mark: Option<String>, pub look: Option<String> }   // ToValue, FromValue, Schema, Clone, Debug, Eq
VendorInfo::new(agent, title); .problem() -> Option<String>                      // why the description cannot be used
#[non_exhaustive] pub struct StandardTitle { pub id: String, pub title: String }  // StandardTitle::new(id, title)
#[non_exhaustive] pub struct ModeTitle { pub id: String, pub title: String }      // ModeTitle::new(id, title)
#[non_exhaustive] pub struct ModelEffort { pub model: String, pub effort: String }  // ModelEffort::new(model, effort)
#[guatiao::kind(name = "agent_vendor")] pub trait AgentVendor: Send + Sync {
    fn describe(&self) -> Result<VendorInfo, ProviderError>;   // required: the same answer every call, nothing run
    // each of these has a default that says the agent has nothing to add
    fn account_variables(&self, grant: AccountGrant) -> Result<Vec<Variable>, ProviderError>;   // the credential-free variables an account sets (its directory, its endpoint); default none
    fn login_file(&self, kind: String) -> Result<Option<LoginFile>, ProviderError>;              // where a kind's login lives in the account's directory, for a provider that renews it by looking there; default none
    fn shell_advice(&self, shell: ShellRequest) -> Result<ShellAdvice, ProviderError>;           // how the agent is told to use a shell: variables, or why it cannot be; default `NO_SHELL_SETTING`
    fn context_not_taken(&self) -> Result<Option<String>, ProviderError>;                        // why it takes no starting instructions, when it does not
    fn skills_not_taken(&self) -> Result<Option<String>, ProviderError>;                         // why it takes no profile skills, when it does not
    fn mcp_not_taken(&self) -> Result<Option<String>, ProviderError>;                            // why it starts none of the MCP servers it is given, when it starts none
    fn mcp_note(&self) -> Result<Option<String>, ProviderError>;                                 // what the report adds to a server it is given (`{name}`), when it does something with it
    fn skills_delivery(&self, request: SkillsRequest) -> Result<Option<SkillsDelivery>, ProviderError>;   // how it is given a profile's skills (a folder, files beside them, a plugin loaded through the request's `_meta`, an additional directory); default: it cannot be
    fn hooks_delivery(&self, request: HooksRequest) -> Result<Option<HooksDelivery>, ProviderError>;      // the files of a plugin whose hooks run the host's forwarder for the moments ACP does not show; default: its own hooks cannot be given
    fn hook_support(&self, request: HookSupportRequest) -> Result<Option<HookSupport>, ProviderError>;    // what its own hooks do for `cd`, `pre-compact` and a `session-start` after a `compact` or `clear`; default: nothing said
    fn person_rules(&self, request: RulesRequest) -> Result<Vec<PersonRule>, ProviderError>;   // the deny and ask rules its person gave it, read from its own settings (every layer), in the host's terms; default none
    fn limit_notice(&self, said: String) -> Result<Option<LimitHit>, ProviderError>;             // the limit `said`, the whole last message of a turn ended as a normal one, is the program's own notice of; the host stamps `observed_at`; default none
    fn model_effort(&self, id: String) -> Result<Option<ModelEffort>, ProviderError>;            // the model and effort a listed id writes as one, where its session takes them apart; default none
    fn gateway_route(&self) -> Result<Option<GatewayRoute>, ProviderError>;                      // how it is given a gateway the host runs for a session (its own account kind, credential, address setting, suffix, fixed settings); default none
    fn gateway_files(&self, address: String) -> Result<Vec<DeliveredFile>, ProviderError>;       // the files it reads from its own folder to use a gateway at `address`; default none
    fn entry_settings(&self, request: EntrySettingsRequest) -> Result<Option<Value>, ProviderError>;   // the settings object of its harness provider the host's source for it is started with (a managed copy's launch, the person's protected places); default none
    fn without_own_mcp(&self, request: OwnMcpRequest) -> Result<Option<WithoutOwnMcp>, ProviderError>;   // how it starts without the MCP servers its person gave it, for a website's session: settings of its harness provider, variables, and `some_start` when some start all the same (`but_some_start()`); not asked where the provider holds `no_project_mcp`; an error refuses that session; default: no way
    fn access_target(&self) -> Result<Option<AccessTarget>, ProviderError>;                      // the table of words (by registry id) for the access, and whether a program the host starts is given it at launch; default none
    fn sessions(&self, request: SessionsRequest) -> Result<Option<SessionListing>, ProviderError>;   // the sessions its program kept on this computer (None: cannot be brought in)
    fn session_history(&self, request: HistoryRequest) -> Result<HistoryAnswer, ProviderError>;     // one session file's text as a standard session history; default refuses UNSUPPORTED
}
// Plain data, `non_exhaustive` with `new`: Variable { name, value }, LoginFile { key, file }, ShellFamily::{Bash, Zsh, Powershell, Cmd, Other}, ShellRequest { path, name, family: ShellFamily, wsl, windows },
// ShellAdvice { env, notice } (`cannot(why)`, `sets(name, value)`), SessionsRequest { home?, limit, peek }, SessionFile { id, path, bytes, updated_ms, title?, cwd? },
// SessionListing { home?, max_bytes, files (newest first; the newest `peek` carry title and cwd) }, HistoryRequest { text, session }, HistoryAnswer { history, title? }.
// SkillsRequest { additional_directories }, SkillsDelivery { folder, files, plugin?, directory, how (`{name}`) }, PluginDelivery { folder, meta (value merged into the request's `_meta`; a string `PLUGIN_PATH` is the folder's path) },
// DeliveredFile { path, text }, HookKind::{Start, PreCompact, Batch}, HooksRequest { commands: [HookCommand { kind: HookKind, command }], timeout_seconds }, HooksDelivery { files, plugin },
// RulesRequest { folder?, cwd }, PersonRule { decision: RuleDecision::{Deny, Ask}, access: RuleAccess::{Read, Write, Run}, pattern? }
// HookSupportRequest { event, reason? }, HookSupport { fires, text } (`fires`, `cannot`), AccessTarget { harness, at_launch },
// GatewayRoute { kind, credential, address?, suffix, fixed: [Variable] } (`GatewayRoute::new(kind, credential)`),
// EntrySettingsRequest { managed: [Variable] (the launch settings of the Store's copy, as text), protected? } (`EntrySettingsRequest::new()`),
// OwnMcpRequest { folder? (the agent's own folder; absent on another computer), settings? (the entry's own for the harness provider, as an object) } (`with_settings(Map)`), WithoutOwnMcp { settings? (object settings merge with the entry's own), replace_tables (replace those tables in full), variables } (`by_settings(&impl ToValue)`, `by_variables`).
// `canoa::vendor::sessions` holds what a crate listing session files needs: `tidy`, `folders`, `files`, `found`, `window_lines`, `json_lines`, `listing`.
```

- `agent`: 1 to 64 lower-case letters, digits, `-` and `_`: the id of the agent's `acp_harness` provider when it has one (`claude`), else its source's name in lower case. Every other provider and source of the agent names it this way.
- `title` is the name for people (`Claude`), `program` the program's (`Claude Code`; absent: the title). `vendor` stamps a session (`AGENTS_VENDOR`, `anthropic`); `aos` is the id in the standard registry of harnesses (`claude-code`); `model_variable` is where the running model is read from (`ANTHROPIC_MODEL`); `tool_name` is where the agent puts a tool's own name in a tool call's `_meta`, a JSON pointer below it (`/claudeCode/toolName`); `skills_folder` is the folder below a project where the agent reads skills from (`.claude/skills`), which a scan of a skill source looks in beside `skills/` and `.agents/skills`. Each may be absent. `context_files` (default none) are the files of a project's context the agent loads for itself, as paths below a directory written with `/` (`AGENTS.md`): the host does not feed the agent those again, and `fs/instructions` lists them. `home_variable` is the variable that names the folder the agent keeps its own files in (`CLAUDE_CONFIG_DIR`), `home_folder` that folder below the person's home when the variable is not set (`.claude`), and `home_context_files` the files in it the agent loads as the person's own instructions (`CLAUDE.md`); each may be absent.
- `standards` are the credential standards that are the vendor's own, each with its name. `names` are the `agentInfo.name` values the agent reports; `markers` are the `initialize` `_meta` keys that are `true` for an agent that reports no name. `modes` are the modes it is known to offer before it has run. `endpoints` are the `https` addresses its program reaches while it runs (its API and login hosts), which the host asks the system's proxy about for the program.
- `mark` is SVG text: a square `viewBox` and `path` elements with a `d` and an optional `#RRGGBB` `fill` (on the path or the root); a path with none, or `currentColor`, takes the text's colour. `look` is a JSON document with an `id`, a `label`, the agent's `vendor` (its `agent` id) and, for `light` and `dark`, colour tokens, as `looks/list` serves it. Both are at most `MAX_DOCUMENT_TEXT` characters.
- `person_rules`: the rules the person gave the agent that refuse (`deny`) or ask about (`ask`) a `Read`, `Write` or `Run` of a
  `pattern` (a line of the protected places' syntax for files, whole commands with `*` for commands, none for every one). The host
  applies them to the calls to its environment servers' tools, which the agent's own rules cannot see into, in every mode (a policy of `coqui-acp-env`: a deny refuses, an ask has the agent ask). How an agent's own tools are taken over to act in an environment is `coqui-acp-env`'s `HookVendor`, which the agent's provider crate gives (`coqui-acp-claude`'s `ClaudeHooks`), not a method of this kind.

## The form a provider asks for

A provider that asks the person for something (a profile item, a catalog generator) describes it the way every Guatiao provider does: a **guatiao schema** of an object (`schema: Option<Value>`) whose members are what it asks for, and beside it an optional **guatiao-intake form** document (`form: Option<Value>`: sections, a member's widget, placeholder, unit and `visibleWhen`). A type that derives `Schema` and `Form` gives both: `ItemInfo::taking::<S>()` and `GeneratorInfo::asking::<S>()` fill them from it. `problem` refuses a schema that is not an object's, a form with no schema, and a form that names a member the schema lacks (`guatiao_intake::check`). A member is a secret when the schema marks it sensitive (`Secret<T>`, `#[schema(sensitive)]`): the application draws it masked. The values travel as a JSON object keyed by member name, a member left empty absent, and the host checks them against the schema before a provider sees them. The application draws every such form, speech providers' settings included, with one renderer.

A provider reads what it was handed into the struct that describes it, never by key (feature `typed`, `canoa::typed`, which turns JSON text into a `FromValue` struct and back and names the member that does not fit: `topic: no value`, `timeout_seconds is a string where an integer was needed`). `settings::read::<S>(text)` reads a provider's settings (blank text is no settings; a member left out takes its `#[map(default)]`, an unknown one is ignored unless `#[map(deny_unknown_fields)]` says otherwise), `GenerateRequest::fields::<F>()` reads a catalog form's values, `ControlCall::params::<P>()` a control method's parameters (an `Err` is the `BadParams` reply to answer with, naming the member), `ToolCall::arguments::<A>()` a tool's arguments, `ConfigHeld::value::<C>()` and `<dyn HostReach>::config_as::<C>(path)` a configuration value, `<dyn ServiceHost>::config_as::<C>(service)` a service's table; going out, `ControlReply::ok_with(&R)` writes a result and `ToolInfo::taking::<A>(name, description)` writes a tool's input schema from the struct `ToolCall::arguments` reads. The slots still carry the same JSON text. `canoa::typed::{from_json, from_object, to_json}` are the functions underneath. The JSON-RPC 2.0 envelope (`Request<P>`, `Notification<P>`, `Response<R, D>`, `RpcError<D>`, `RpcId`, `code::*`) and an MCP tool's types (`ToolList`, `ToolResult`, `ToolContent`) are `coqui_acp_api::jsonrpc` and `coqui_acp_api::mcp` (feature `rpc`), which Canoa no longer carries a copy of; `Outcome::answered(&ToolResult)` writes a tool result as the JSON text an `Outcome` holds. `session_service::ToolInfo` and `ToolCall` stay Canoa's own, because they are Guatiao kind rows whose slots hold the input schema and the arguments as JSON text (`name`/`tool`, `input_schema`/`arguments` as strings), where `coqui_acp_api::mcp`'s carry the value itself; `ToolInfo::taking::<A>()` writes its text from `coqui_acp_api::mcp::ToolInfo::taking`. `canoa::connection_layer::{VALUE_FIELD, PASSWORD_FIELD, KEEP_FIELD}` name the fields of the forms that ask the person for a secret, which the layer reads the answer by and the host's vault writes the form with.

## `canoa::usage_reader` (feature `usage`)

The `usage_reader` kind: how an agent's own quota is read when the agent reports none over ACP. A provider knows where the figures are (Antigravity's language server on a loopback port) and reads them; the host decides when and runs it on a thread of its own. Offered by a bundled agent's crate or by a library in Python or JavaScript, named by the `usage` key of an agent entry and by `SourcePreset::usage`. `include/canoa.usage.kinds.json` and `canoa.usage.schemas.json` describe it (with `usage_reading` and `process_members`) for the script SDKs, checked by `tests/script_kinds.rs` with the other kinds'; a library in a script subclasses the SDK's `UsageReader` and `UsageReading` (`bindings/{python,js}/canoa-sdk`; `examples/providers/*/usage` is one): `reader` and `bucket_prefix` (and the timings) make `describe`, `open(members)` answers the reading, whose `read(root, tree)` answers `reading([bucket(...)])` or `failed(why, retry)`, `opened(result)` hears the agent's `session/new` answer and `processes(root)` asks the host's process table. A script has no sockets or files: it reads what the agent said or what the processes tell it.

```rust
pub const KIND: &str = "usage_reader";
#[non_exhaustive] pub struct ReaderInfo { pub id: String, pub bucket_prefix: String, pub settle_ms: u64, pub retries_ms: Vec<u64>, pub cache_ms: u64, pub private_limit_ms: u64, pub private_retries_ms: Vec<u64>, pub stored: bool }
impl ReaderInfo { pub fn new(id, bucket_prefix) -> Self; pub fn is_id(text: &str) -> bool; pub fn problem(&self) -> Option<String> }   // new: settle 10 s, no retries, cache 15 s, 40 s for a private agent, not stored
#[non_exhaustive] pub enum Retry { Never, NotYet, NoAnswer }
#[non_exhaustive] pub struct Failure { pub why: String, pub retry: Retry }
#[non_exhaustive] pub struct AccountDetails { pub label: Option<String>, pub plan: Option<String> }   // who the account is: an email or a name, and its plan; new(label, plan), is_empty()
#[non_exhaustive] pub struct Reading { pub buckets: Vec<Bucket>, pub failure: Option<Failure>, pub account: Option<AccountDetails> }     // Reading::read(buckets), Reading::failed(failure), .with_account(details) (kept only when it says something)
#[guatiao::kind(object, name = "process_members")] pub trait ProcessMembers: Send + Sync { fn members(&self, root: u32) -> Result<Vec<u32>, ProviderError>; }
#[guatiao::kind(name = "usage_reader")] pub trait UsageReader: Send + Sync {
    fn describe(&self) -> Result<ReaderInfo, ProviderError>;
    fn open(&self, members: Object<dyn ProcessMembers>, reach: &dyn HostReach) -> Result<Object<dyn UsageReading>, ProviderError>;
}
#[guatiao::kind(object, name = "usage_reading")] pub trait UsageReading: Send + Sync {
    fn opened(&self, result: &str) -> Result<(), ProviderError>;                  // the agent's `session/new` or `session/load` result, as JSON text
    fn read(&self, root: u32, tree: bool) -> Result<Reading, ProviderError>;      // tree: look through the process tree from the first try; root 0: no process
}
```

- `ReaderInfo`: `id` is what an entry's `usage` names; `bucket_prefix` starts every bucket id, so the host replaces this reader's buckets and no other's. The times are milliseconds: `settle_ms` a session is open with no turn running before its first reading (the agent's own start and first turn go first), `retries_ms` each further try after that while the agent shows nothing to read, `cache_ms` a reading counts as current, `private_limit_ms` an agent the host starts only to read may take, `private_retries_ms` each wait between its tries. `stored` says the reader reads the account from what the agent stores (its login) with no process of the agent running: with no session open the host opens a reading configured with the entry's `account_settings` (the reader's provider config) and asks `read(0, false)`, and starts no agent to read; a failure is then the answer.
- `ProcessMembers` is the host's: `root` and the processes below it, plus on Unix those in its process group, from the operating system's process table (always holds `root`). The agent may sit below a launcher, so its port is not always its own process's. A reading that cannot ask treats the agent as `root` alone.
- `Reading::account` is what the agent says of who is signed in; the host shows it beside the account's figures when it reads them for an account no session has run on (`usage/read`'s `details`). A reader that cannot say leaves it `None`.
- A reading's methods are called one at a time from different threads. `Reading` with no `failure` is the complete set of buckets, which replaces the reader's earlier ones; `Retry::NotYet` says the agent shows nothing to read yet and `Retry::NoAnswer` that something showed and did not answer, both worth asking again; the connection's reading asks again after both, the host's private agent only after `NotYet`.

## `canoa::profile_item` (feature `profile-item`)

The `profile_item` kind: one thing a profile may set, and what it does to a session. Which items there are is not Canoa's to say: each is a provider, the ones Canoa carries and the ones an extension adds alike. The application's own pages (General to About) are providers of the host with no schema: the application draws such a section itself and chooses its widget by the id.

```rust
pub const KIND: &str = "profile_item";
#[non_exhaustive] pub enum Error { EmptyPattern, PatternTooLong, BadPattern { pattern, reason }, BadThumbprint(String) }
#[non_exhaustive] pub struct ItemInfo { pub id: String, pub title: String, pub help: Option<String>, pub harnesses: Vec<String>,
    pub schema: Option<Value>, pub form: Option<Value> }
#[non_exhaustive] pub struct ApplyRequest { pub harness: String, pub values: Value }   // values: an object keyed by the schema's members
#[non_exhaustive] pub struct Variable { pub name: String, pub value: String }
#[non_exhaustive] pub struct Setting { pub key: String, pub value: String }
#[non_exhaustive] pub struct RouteRule { pub route: String, pub hosts: Vec<String> }   // a route of the host and the destinations it is for (none: every one no other rule names)
#[non_exhaustive] pub struct RouteEffect { pub routes: Vec<RouteRule>, pub bypass: Vec<String>, pub intercept: Vec<ClientCertificateHost> }
#[non_exhaustive] pub struct ItemEffect { pub env: Vec<Variable>, pub args: Vec<String>, pub settings: Vec<Setting>, pub network: Option<RouteEffect>, pub notes: Vec<String> }
#[guatiao::kind(name = "profile_item")] pub trait ProfileItem: Send + Sync {
    fn describe(&self) -> Result<ItemInfo, ProviderError>;                 // the same on every call, with nothing run
    fn apply(&self, request: ApplyRequest, reach: &dyn HostReach) -> Result<ItemEffect, ProviderError>;
}
impl HostPattern { pub fn parse(text: &str) -> Result<Self, Error>; /* ... */ }
impl ClientCertificateHost { pub fn thumbprint(&self) -> Result<Option<String>, Error>; pub fn compile(&self) -> Result<HostPattern, Error>; }
```

- `id` is the key the profile keeps the item's values under; `harnesses` are AOS harness ids (`claude-code`, the value of `AGENTS_HARNESS`), none meaning every harness. A session on another harness (or on one with no id) does not apply the item and says so.
- `apply` runs when a session starts, with the values already checked against `schema`; it answers what the session gets: `env` (variables its programs are given; one the profile's own environment sets keeps that value), `args` (added to the command line of a program the host starts), `settings` (`model`, `effort`, `mode`, `context`, `access.sandbox`, `access.network`, `access.approvals`: the session's own, a key it does not have is refused), `network` and `notes` (lines for the report, which carry no value).
- `RouteEffect` says how the session's programs reach the network, by routes the host has (`network_route`, below): `routes` in order, the first with `hosts` that matches a destination deciding, then the route of the session's account for the addresses that account sets, then the rule with no `hosts`, then the host's route. A route the host lacks, or that does not open, refuses the session's start. One route for every destination that is a proxy is given to the programs as it is (`HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY`, `NO_PROXY`), a direct one is `NO_PROXY=*`, and anything else (the system's or a PAC choice, several routes, `intercept`) is a proxy on the host's loopback address, shared by every session whose item makes the same settings, with a secret as its password. `bypass` is hosts that go direct in the `NO_PROXY` form. `intercept` is a list of `ClientCertificateHost { pattern, identity }` whose first entry matching a destination says which client certificate the host's proxy presents to it, ending the program's TLS for that destination alone (every other stays a tunnel): `pattern` is a host name, `*.name` (the name and what is under it), an address, or any other regular expression matched against the whole host without regard to case (`HostPattern::parse`, `matches(host)`, `is_plain()`; `.*` is every host); `identity` is `system` (the default, `SYSTEM_IDENTITY`: the keystores' or the route's `client_certificate` own choice) or the SHA-256 thumbprint in hex of one certificate (`thumbprint()` normalizes colons and case). An unreadable pattern or identity, a route with no name or two rules with no `hosts` is a `problem()`.
- `ItemInfo::problem` and `ItemEffect::problem` say why a description or an answer cannot be used (a bad id, a form that does not fit its schema, a variable name that is no name, a value over `MAX_TEXT`, a network with a nameless route).

## `canoa::secret_provider` (feature `secret`)

The `secret_provider` kind: somewhere a secret comes from and, for some, goes to. The person's form, the operating system's credential store and a password manager are providers of this kind, the ones Canoa carries and the ones an extension adds alike, so Canoa names none of them. Needs `guatiao`; the models are plain data, so a provider can be a script (`include/canoa.secret.kinds.json` is its description, `include/canoa.secret.schemas.json` its models' schemas).

```rust
pub const KIND: &str = "secret_provider";
#[non_exhaustive] pub struct ProviderInfo { pub title: String, pub description: Option<String>, pub can_store: bool, pub can_list: bool, pub needs_person: bool, pub can_lock: bool }   // ToValue, FromValue, Schema, Clone, Debug, Eq; unknown keys refused
ProviderInfo::new(title); .problem() -> Option<String>
#[non_exhaustive] pub struct Named { pub name: String }                              // Named::new(name)
#[non_exhaustive] pub struct Keeping { pub name: String, pub value: Secret<String> } // Keeping::new(name, value)
#[non_exhaustive] pub struct Held { pub value: Option<Secret<String>>, pub expires_in: Option<u64> }   // Held::none(), Held::of(value), .expiring(seconds)
#[non_exhaustive] pub struct Names { pub names: Vec<String>, pub others: Vec<Other>, pub vaults: Vec<VaultMark> }   // Names::new(names), .with_others(others), .of_vaults(vaults); both default to none
#[non_exhaustive] pub struct VaultMark { pub prefix: String, pub id: String, pub revision: String }   // the vault the names that begin with `prefix` are of: a host lists a vault two entries reach once, and marks two with one `id` and different `revision`s as copies
#[non_exhaustive] pub struct Other { pub name: String, pub summary: Option<String> }  // Other::new(name, summary): an entry of a shared store (the operating system's) that the provider did not make; the person sees and reads it by its name
#[guatiao::kind(name = "secret_provider")] pub trait SecretProvider: Send + Sync {
    fn describe(&self) -> Result<ProviderInfo, ProviderError>;
    fn names(&self, spawner: Object<dyn ProcessSpawner>, reach: &dyn HostReach) -> Result<Names, ProviderError>;          // the names it holds, never values; UNSUPPORTED unless can_list
    fn get(&self, request: Named, spawner: Object<dyn ProcessSpawner>, reach: &dyn HostReach) -> Result<Held, ProviderError>;     // Held::none() when it holds nothing under the name
    fn put(&self, request: Keeping, spawner: Object<dyn ProcessSpawner>, reach: &dyn HostReach) -> Result<(), ProviderError>;     // UNSUPPORTED unless can_store
    fn forget(&self, request: Named, spawner: Object<dyn ProcessSpawner>, reach: &dyn HostReach) -> Result<(), ProviderError>;    // UNSUPPORTED unless can_store; not having it is no error
}
pub fn name_problem(name: &str) -> Option<String>;   // text of any length that is not empty, with no control character
```

Two more slots are optional (`"required": false` in the description; a provider that cannot be locked writes neither):

```rust
#[non_exhaustive] pub enum LockState { Unlocked, Locked, Unavailable }     // "unlocked" | "locked" | "unavailable"
#[non_exhaustive] pub struct Lock { pub state: LockState, pub why: Option<String>, pub takes_secret: bool, pub makes_store: bool }   // Lock::unlocked(), Lock::locked(why, takes_secret), Lock::not_made(why), Lock::unavailable(why); `takes_secret` and `makes_store` default to false
#[non_exhaustive] pub struct Unlocking { pub secret: Option<Secret<String>> }   // Unlocking::with(secret), Unlocking::without()
    fn lock(&self, spawner: Object<dyn ProcessSpawner>, reach: &dyn HostReach) -> Result<Lock, ProviderError>;                      // default: Lock::unlocked(); asked without changing anything
    fn discover(&self, spawner: Object<dyn ProcessSpawner>, reach: &dyn HostReach) -> Result<FoundProviders, ProviderError>;  // default: none; instances found on this computer, `FoundProvider { id, title?, capabilities, settings? }`: listed beside `[secrets]`'s entries (an entry of the same id wins) and made by id when a reference names one; never a value
    fn unlock(&self, request: Unlocking, spawner: Object<dyn ProcessSpawner>, reach: &dyn HostReach) -> Result<(), ProviderError>;  // default: UNSUPPORTED; a secret that does not open it is BAD_VALUE and it stays locked
```

- **One configuration, one instance.** A provider declares its settings as a guatiao schema (`config = ..., form = ...` on the provider, a secret setting a `Secret<String>`), and the host makes an instance for each entry of `[secrets.providers]`. Every setting has a default, so the host can make an instance with none to describe the provider.
- **A program runs through the `spawner`.** Every call but `describe` is handed the host's `ProcessSpawner` (`coqui-acp-api`), which owns the provider's processes from `spawn` on; the provider destroys it, even when it refuses. A script has no other way to start a program (QuickJS gives it none). The feature needs `coqui-acp-api`.
- **A setting may be another secret.** A field the schema marks `x-from-secret: true` (beside `writeOnly` and `x-sensitive`; guatiao carries the annotation and never reads it, and a form draws it as a choice of the secret's source) is not typed into the entry: the host reads the secret another provider holds and gives its text as the setting.
- **No call lists values.** `names` answers names only, so a host never asks for a whole store; it answers every name the provider holds, with no count or length cut (a name or a value of any length is the provider's to keep or refuse). A value is text.
- **`needs_person`** says answering needs someone at the screen (a form to fill, a vault to unlock): the host asks such a provider of no session whose person is not there. `can_store` and `can_list` say what `put`, `forget` and `names` do.
- **A value may carry its own end.** `Held::expires_in` is seconds from now; the host keeps the value no longer than that, whatever the person chose, and asks again after.
- **A provider can be locked.** `lock` says `unlocked` (it answers), `locked` (it will answer once unlocked) or `unavailable` (no store or program here, and unlocking would not change that), with a `why` that holds no value. `takes_secret` says whether the host can hand `unlock` the password (`Unlocking::with`); a locked provider that takes none opens its own prompt to the person, and the host calls `unlock` with `Unlocking::without()` and waits. `makes_store` (beside `locked` and `takes_secret`) says there is no store yet and the password given makes it: the host asks the person for it twice, and gives one it holds only when the person asks for the unlock. The host never logs or lists the secret it passes.
- **`GONE` is "cannot answer now"** (locked, signed out, not installed). The reason holds no value; the host then asks the person for the secret itself.
- **Written in a script.** A library in Python or JavaScript subclasses the Canoa SDK's `SecretProvider` (`bindings/python/canoa-sdk`, `bindings/js/canoa-sdk`): `get` is the one slot it must write; `title`, `can_list`, `can_store` and `needs_person` make `describe`; `names`, `put` and `forget` refuse with `UNSUPPORTED` until it overrides them, and `lock` answers unlocked and `unlock` refuses until it overrides them (`Lock`, `secret_of`); a slot receives the spawner as its last argument and the provider destroys it. `FormSecretProvider` is the person's form and `SystemStoreSecretProvider` a provider over a store of keys and texts the subclass supplies (`read`, `write`, `remove`), with the index of names such a store needs. A request and an answer cross as plain data: `{name}`, `{name, value}`, `{value, expires_in}` (`{}` for nothing held), `{names}`. The kind reaches a source of JavaScript in the host's one document of descriptions (`descriptions.rs`).

Each kind's description is `include/canoa.<kind>.kinds.json` and every model's schema `include/canoa.<kind>.schemas.json`, checked current by `tests/script_kinds.rs` for `agent_vendor` (`vendor`), `store_extension`, `model_store` (`store`), `secret_provider` (`secret`), `profile_item` (`profile-item`), `settings_section` (`settings-section`) `panel_tab` (`panel-tab`) `notifier` (`notifier`) and `approver` (`approver`), `host_reach` (`reach`) and `canoa_account_provider` (`acp`), `extension_contribution` and `host_daemon` (`contribution`), `file_viewer` and `kb_provider`; regenerate with `CANOA_WRITE_KINDS=1 cargo test -p canoa --features store,vendor,secret,profile-item,settings-section,panel-tab,file-viewer,kb-provider,usage,gateway,environment,config-store,notifier,network-route,approver,telemetry,instance-controller,reach,contribution,acp --test script_kinds`. A library written in Python or JavaScript is built against them with the Canoa SDK (`bindings/python/canoa-sdk`, `bindings/js/canoa-sdk`), one base class per kind.

## `canoa::settings_section` (feature `settings-section`)

The `settings_section` kind: a page, or a group on a page, of the application's Settings. Which sections Settings has beyond the ones the application draws itself is not Canoa's to say: each is a provider, the ones Canoa carries and the ones an extension adds alike.

```rust
pub const KIND: &str = "settings_section";   pub const DEFAULT_GROUP: &str = "Extensions";   pub const MAX_VALUES: usize = 64 * 1024;   pub const SECRET_PLACEHOLDER: &str = "[redacted]";
pub enum Stored { Config, Provider }    // where the values live: `[settings.ID]` of the host's canoa.cfg, or with the provider
#[non_exhaustive] pub struct SectionInfo { pub id: String, pub title: String, pub help: Option<String>, pub icon: Option<String>,
    pub group: Option<String>, pub under: Option<String>, pub keywords: Option<String>, pub stored: Stored,
    pub schema: Option<Value>, pub form: Option<Value>, pub collection: Option<Collection>, pub texts: Option<Texts> }
#[non_exhaustive] pub struct Collection { pub list: String, pub add: String, pub remove: String, pub test: Option<String>,
    pub edit: Option<String>, pub input: Option<String>, pub items: String, pub kinds: String, pub kind_member: String, pub add_label: Option<String>, pub empty: Option<String>,
    pub empty_help: Option<String>, pub kind_label: Option<String>, pub test_label: Option<String>, pub remove_note: Option<String> }
#[guatiao::kind(name = "settings_section")] pub trait SettingsSection: Send + Sync {
    fn describe(&self) -> Result<SectionInfo, ProviderError>;    // the same on every call, with nothing run
    fn read(&self, reach: &dyn HostReach) -> Result<Value, ProviderError>;              // `Stored::Provider`: an object of the values, a sensitive member left out
    fn write(&self, values: Value, reach: &dyn HostReach) -> Result<(), ProviderError>; // `Stored::Provider`: the values, already checked against `schema`
}
#[non_exhaustive] pub struct KindInput { pub id: String, pub title: String, pub detail: Option<String>, pub control: InputControl /* File | Secret */, pub required: bool }   // KindInput::new(id, title, control), problem()
impl SectionInfo { pub fn new(id, title) -> Self; pub fn taking<S: Schema + Screen>(self) -> Result<Self, ProviderError>; pub fn problem(&self) -> Option<String> }
```

- `id` is a word of lower-case letters, digits and `_` (1 to 32). With no `under` the section is a page of its own in Settings' list under the heading `group` (`DEFAULT_GROUP` when none); with `under` naming one of the application's sections (or another provider's), it is a titled group inside that page. An `under` that names no section the application has makes it a page of its own.
- `schema` is a guatiao schema of an object and `form` the guatiao-intake form that shows it, built from a type with `taking::<S>()` (`Schema` and `Form` derives); the application draws them with the renderer every such form is drawn with. A secret the schema marks (`x-sensitive` or `writeOnly`, at any depth) is never answered in clear: a set one is answered as `SECRET_PLACEHOLDER` (`"[redacted]"`), and a form that sends the placeholder back for it keeps the stored secret, text replaces it, and leaving it out (or null, or empty) forgets it. The placeholder with nothing stored is refused.
- `Stored::Config` values are written by the host into `[settings.ID]` after it checked them, except a member the schema marks sensitive, which the host keeps as the named secret `settings/ID/MEMBER` of the secret providers (the system store by default) and never writes to the file; `read` and `write` are then not asked and answer nothing. `Stored::Provider` values are the provider's: the host calls `read` to show them and `write` with the checked values to keep them.
- `collection` is a list of rows the section manages through the control methods of a session service (`SERVICE/METHOD`, answered under `services.setup`): `list` answers an object whose member `items` names holds the rows (`name`, `state`, optional `details`, and the member `kind_member` naming the row's kind, with an optional `<kind_member>_title`) and whose member `kinds` names holds the kinds a row may be of (`id`, `title`, optional `description`, `schema`, `form`); `add` takes `name`, the kind under `kind_member` and the values of the kind's form; `edit` (optional) is asked as `add` is, for a row that exists, and changes it in place: its `name`, which other settings may refer to, stays, and a secret left out of the values stays as it was; `test` (optional) and `remove` take the row's `name`, and `test` answers `ok` with a `message`, or a `problem`. The application draws the rows and the add form, and knows nothing of what the rows are; the words (`add_label`, `empty`, `empty_help`, `kind_label`, `test_label`, `remove_note`) are the provider's, and the application's own where none is given. The values the section's own schema holds are drawn below it.
- `Collection::input` (optional, `SERVICE/METHOD`) takes the inputs of a row that its form cannot hold: a kind lists `inputs` in its entry of `kinds` (`KindInput`: `id`, `title`, `detail`, `control` `file` or `secret`, `required`), the application draws them in place in the row's form and submits each apart from the form's values, so none is in a write of the row's settings, through the host's `settings/section_input`. A `file` is a file of the person's own device (the application runs there, not the host) and its value is its bytes in base64; a `secret` is typed with no echo and forgotten by the application once the host has it. `input` is asked with `name`, the row's kind under `kind`, the input's `id` under `input`, `value` and `request` (`peer`: the verified key, or `owner` for the application's own link; `link`: the connection), which the host fills and the caller cannot; it answers when done, or refuses in words that hold no value, and the application keeps what the person chose so they try again. A kind of row whose settings need a credential from the person is written this way: the row first, then its inputs.
- `SectionInfo::problem` says why a description cannot be used (a bad id, no title, a section under itself, an empty group, a form its schema does not fit).
- `texts` holds the section's words in other languages (`canoa::texts`, below): the host answers `settings/sections` in the language the person reads (the request's `language`) with each text the table has a word for replaced, and any other stays English. The `group` heading is the application's to word and is not translated.

## `canoa::texts` (feature `settings-section`)

A provider's description is English; a provider that also speaks another language ships a table beside it, keyed by the English text, so there is no key to invent and no new field type: a form is still a guatiao schema and a guatiao-intake form.

```rust
pub type Texts = BTreeMap<String, BTreeMap<String, String>>;   // language -> English text -> the same in that language
pub fn language(pairs: &[(&str, &str)]) -> BTreeMap<String, String>;               // one language's table from (English, translated) pairs
pub fn table<'a>(texts: &'a Texts, wanted: &str) -> Option<&'a BTreeMap<String, String>>;   // `es-PR`, `es_PR`, then `es`; None for English and an unknown language
pub fn say(texts: Option<&Texts>, wanted: &str, english: &str) -> String;                   // `english` in `wanted`, or itself
pub fn translate(description: &mut serde_json::Value, table: &BTreeMap<String, String>);    // a description as JSON, its shown texts replaced
pub fn for_each_shown(description: &mut serde_json::Value, each: &mut dyn FnMut(&mut String));   // every shown text `translate` would reach, handed over to be kept or changed
pub fn said(table: &BTreeMap<String, String>, text: &str) -> Option<String>;                // `text` in the table's words: its own word, a key that names its values, or each sentence's; None when some part has none
pub fn in_language(tag: &str, pairs: &[(&str, &str)]) -> Texts;                              // a `Texts` of one language
pub fn merge<I: IntoIterator<Item = Texts>>(tables: I) -> Texts;                              // several providers' tables as one; a text two say differently keeps the first word
pub fn shown(description: &serde_json::Value) -> BTreeSet<String>;                           // the texts `translate` would replace: what a provider's test holds has a word
pub fn of_description(title: &str, help: Option<&str>, schema: Option<&Value>, form: Option<&Value>) -> BTreeSet<String>;   // the same for a provider's title, help, schema and form
pub fn of_settings<S: Schema + Screen>() -> BTreeSet<String>;                                // the same for the settings `S` describes
pub fn is_literal(text: &str) -> bool;                                                       // `{call}`, an address, or one lower-case token: the same in every language
```

- `translate` replaces only the texts a person reads: a schema's `title` and `description`, a form's `placeholder` and `unit`, a `help`, `summary`, `location` or `words` line, a form section's `title` and `description`, and every text under `x-enum-labels` and a kind's `notices`. An id, a member name, a default or an enum value is never replaced, whatever the table holds. A shown text is replaced by the table's word for it, or by the word of the key that names its values (`Remove {model}`: the braces name a value of lower-case letters, digits and `_`, and the key with the most words of its own wins), or, when it is several sentences, by the word each sentence has; one sentence with no word leaves the whole text English. `said(table, text)` is that lookup, `None` when some part has no word.
- A control method answers in a language when its call names one: the host's `settings/sections` takes `language?`, and the application adds `language` (its own, as `es`) to the parameters of the control methods a section's `collection` names. A method reads it as any parameter (`mail/accounts {language}`), says its words with `texts::say` and leaves English for a language it has no table for. `BackendInfo::texts` (`canoa-mail`) is the same table for a `mail_backend`'s title, state words, schema and form, applied by the service that lists the backends.
- The SDKs' `SettingsSection` has a `texts` class member (`texts` in JavaScript) of the same shape.
- The other descriptions the host answers (the account kinds' and providers' forms, the Store types' sources, the notifiers', the history stores', the routes', the speech providers', the profile items', the telemetry signals, the agent entries' forms) are worded by the host's tables, not by a field of each description: each crate ships its table (`canoa::words::texts()` for this crate's built-ins; `SPANISH`, a list of `(English, Spanish)` pairs, or `texts()`/`words()` in an extension) and the host merges them (`canoa-host`'s `words`). The methods of `words::DESCRIBED` (`providers/list`, `profile_items/list`, `content/schemes`, `store/catalogs`, `store/list`, `store/overview`, `store/extensions`, `store/models`, `telemetry/catalog`, `history/stores`, `accounts/providers`, `accounts/catalog`, `routes/list`, `routes/offers`, `speech/offers`, `speech/providers`, `notify/notifiers`, `notify/events` and `speech/voices`) take the person's `language?` (`words_language?` for `speech/voices`, whose `language` picks the voices that speak it), and the host replaces the shown texts of the answer with `translate`.

## `canoa::approver` (feature `approver`)

The `approver` kind: somewhere an agent's permission request can be answered from, besides the window that runs the session. A rule the person wrote and a phone the person answers on are both providers, the ones the host carries (`policy`) and the ones an extension adds alike. The host puts each request to the approvers of `[permissions.approvers.NAME]` and answers the agent with the first answer; an approver says `Allow` or `Reject` once, never names an option and never answers "always".

```rust
pub const KIND: &str = "approver";   pub const MAX_TEXT: usize = 300;   pub const MAX_PATHS: usize = 32;   pub const MAX_WAIT_MS: u64 = 5000;
pub enum Authority { Person, Policy }   pub enum Choice { Allow, Reject }   pub enum Step { Answered, Waiting, Abstain }
#[non_exhaustive] pub struct ApproverInfo { pub title: String, pub help: Option<String>, pub answers_as: Authority, pub instant: bool, pub wants_detail: bool }
#[non_exhaustive] pub struct Request { pub id: String, pub session: SessionRef, pub tool: Tool, pub options: Vec<OptionRef>, pub deadline: Option<i64>, pub protected: bool }
#[non_exhaustive] pub struct Answer { pub step: Step, pub choice: Option<Choice>, pub ticket: Option<String>, pub note: Option<String> }
#[non_exhaustive] pub struct Ticket { pub ticket: String, pub wait_ms: u64 }
#[guatiao::kind(name = "approver")] pub trait Approver: Send + Sync {
    fn describe(&self) -> Result<ApproverInfo, ProviderError>;
    fn ask(&self, request: Request, reach: &dyn HostReach) -> Result<Answer, ProviderError>;       // returns at once: an answer, a ticket to wait on, or an abstain
    fn wait(&self, wait: Ticket, reach: &dyn HostReach) -> Result<Answer, ProviderError>;          // looks at a ticket for up to `wait_ms`; an abstain means it is gone
    fn withdraw(&self, ticket: Ticket, reach: &dyn HostReach) -> Result<(), ProviderError>;        // the request was answered elsewhere, or ended
}
impl Request { pub fn new(id, session, tool) -> Self; pub fn clean(self) -> Self }   // control, direction and zero-width characters out, text cut
impl Answer { pub fn allow() / reject() / waiting(ticket) / abstain(why) -> Self; pub fn noted(self, note) -> Self; pub fn problem(&self) -> Option<String> }
```

- An `instant` approver answers from `ask`, is asked first and in the file's order, and has no `wait`. One that waits for someone answers `Answer::waiting(ticket)`; the host polls `wait` with `wait_ms` at most `MAX_WAIT_MS` until an answer, the entry's timeout, a `withdraw` or the end of the session. An error from `ask` or `wait` is an abstain and is logged; it never answers.
- `Authority::Policy` says the allow is a rule's and not the person's: the host never applies it to a place `[permissions] protected` names, a request to widen the sandbox or a call it cannot read, which go on to the window. `Authority::Person` allows those too, since the person answers. A reject always applies. An allow is applied only when the agent offers an unambiguous option that allows once.
- `Request::tool.command` and `paths` are filled only for an approver whose entry says `detail = "command"`; `ApproverInfo::wants_detail` only says a provider could use them and widens nothing, so a `policy` entry whose rules read the command or files needs `detail = "command"`; the title and the command are cut at `MAX_TEXT` characters.
- Optional slots are not offered: every provider answers all four methods. SDK base classes for Python and JavaScript are not written yet.

## `canoa::panel_tab` (feature `panel-tab`)

The `panel_tab` kind describes a view the application can open in a panel. Built-in terminals and logs and extension tabs are providers of this kind.

```rust
pub const KIND: &str = "panel_tab";   pub const MAX_TAIL_LINES: u32 = 5000;   pub const MAX_SURFACE_BYTES: usize = 4 * 1024 * 1024;
pub enum Shows { Terminal, Log, Page, Surface }
pub enum Place { Bottom /* default */, SidePanel }
#[non_exhaustive] pub struct TabInfo { pub id: String, pub title: String, pub help: Option<String>, pub icon: Option<String>,
    pub shows: Shows, pub shell: Option<String>, pub url: Option<String>, pub place: Place, pub refresh_seconds: Option<u32> }
#[non_exhaustive] pub struct TailRequest { pub lines: u32 }
#[non_exhaustive] pub struct RenderRequest { pub tab: String, pub folder: Option<String>, pub place: Place, pub state: Value }
#[non_exhaustive] pub struct SurfaceAction { pub name: String, pub surface_id: String, pub context: Value }
#[guatiao::kind(name = "panel_tab")] pub trait PanelTab: Send + Sync {
    fn describe(&self) -> Result<TabInfo, ProviderError>;                    // the same on every call, with nothing run
    fn tail(&self, request: TailRequest, reach: &dyn HostReach) -> Result<String, ProviderError>;   // `Shows::Log`: the latest lines, oldest first; empty for a terminal
    fn render(&self, request: RenderRequest, reach: &dyn HostReach) -> Result<String, ProviderError>;
    fn act(&self, action: SurfaceAction, reach: &dyn HostReach) -> Result<String, ProviderError>;
}
impl TabInfo { pub fn new(id, title, shows) -> Self; pub fn page(id, title, url) -> Self; pub fn problem(&self) -> Option<String> }
pub fn loopback_problem(url: &str) -> Option<&'static str>;   // None for http/https on 127.0.0.1, [::1] or localhost, no user information, a numeric port if any
```

- `id` is a word of lower-case letters, digits and `_` (1 to 32). `Shows::Terminal` opens a shell on the host: `shell` is the id of one the host lists (`shell/list`), none for the host's own choice. `Shows::Log` is a text the provider keeps: the application asks for the latest lines every couple of seconds while the tab is open. `Shows::Page` is a page the extension's own server answers on this computer's loopback, at `url`: the application has no web view of its own, so the tab names the page and a button opens it in the person's browser (the same decision as the Browser surface: nothing is embedded, and the extension's own permissions stay in the browser).
- `TabInfo::problem` says why a description cannot be used (a bad id, no title, a shell named by a kind that shows no terminal, an address on a kind that shows no page, a page with none or one that is not `http`/`https` on the loopback: a tab names a server on this computer, not another site).
- `Shows::Surface` draws A2UI in `place` (`bottom` or `side_panel`). An absent or zero `refresh_seconds` disables periodic renders. `render` receives the conversation's working folder when set and the current data models by surface id as `state`. It returns a complete view as a JSON array of A2UI messages. `act` receives the button event's `name`, `surfaceId` and resolved `context`. It returns an array of updates applied before the next render. Both replies have the `MAX_SURFACE_BYTES` limit.
- Every provider implements all four slots. The required slots determine the kind's Guatiao floor hash. Regenerate `include/canoa.panel_tab.{kinds,schemas}.json` with `CANOA_WRITE_KINDS=1 cargo test -p canoa --all-features --test script_kinds the_committed_panel_tab`, then rerun the two SDK generators.

## `canoa::notifier` (feature `notifier`)

The `notifier` kind: somewhere a notice about what happened on the host is sent (the person's desktop, a phone, an inbox). The host decides which events happen and who is told; a notifier delivers one notice a `send`. Each is a provider, the one the host carries (`desktop`) and the ones an extension adds alike. A notice is built by the host from fixed words and ids, never from what an agent said: no command, no path, no tool input.

```rust
pub const KIND: &str = "notifier";   pub const KIND_VERSIONS: [&str; 1] = ["1"];
pub const AUTH_REFUSED_PREFIX: &str = "sign-in refused: ";   pub const REJECTED_PREFIX: &str = "notice refused: ";
#[non_exhaustive] pub enum NotifierError { Unavailable(String), Auth(String), Bad(String), Rejected(String) }   // From/Into ProviderError
pub enum Urgency { Low, Normal /* default */, High }
#[non_exhaustive] pub struct SessionRef { pub id: String, pub title: Option<String>, pub agent: Option<String> }
#[non_exhaustive] pub struct Action { pub id: String, pub label: String }   #[non_exhaustive] pub struct ReplyTo { pub nonce: String }
#[non_exhaustive] pub struct Notice { pub id: String, pub event: String, pub title: String, pub body: String, pub session: Option<SessionRef>,
    pub urgency: Urgency, pub at: i64 /* Unix seconds */, pub actions: Vec<Action>, pub reply: Option<ReplyTo>,
    pub open: Option<String> /* a query for the host's web page that brings the notice's subject up (`ask=a12`) */ }
#[non_exhaustive] pub struct NotifierInfo { pub id: String, pub title: String, pub help: Option<String>, pub events: Option<Vec<String>>,
    pub replies: bool, pub schema: Option<Value>, pub form: Option<Value> }
#[non_exhaustive] pub struct SendRequest { pub settings: String, pub notice: Notice, pub services: Option<String> }   // settings: the entry's JSON, a sensitive member resolved; services: the handle of the host's session services (`session_service::host(&Context::new(handle))`); ::with_services(Option<String>)
#[non_exhaustive] pub struct Delivery { pub id: String, pub replies: bool }
#[non_exhaustive] pub struct ReplyRequest { pub settings: String, pub delivery: String, pub wait_ms: u64, pub services: Option<String> }   #[non_exhaustive] pub struct Reply { pub action: String, pub nonce: String }
#[non_exhaustive] pub struct WithdrawRequest { pub settings: String, pub delivery: String, pub services: Option<String> }
#[guatiao::kind(name = "notifier")] pub trait Notifier: Send + Sync {
    fn describe(&self) -> Result<NotifierInfo, ProviderError>;                 // the same on every call, with nothing run
    fn send(&self, request: SendRequest, reach: &dyn HostReach) -> Result<Delivery, ProviderError>;   // the host calls it on a thread of its own and does not retry
    fn reply(&self, request: ReplyRequest, reach: &dyn HostReach) -> Result<Option<Reply>, ProviderError>;   // optional; default none; waits at most `wait_ms`
    fn withdraw(&self, request: WithdrawRequest, reach: &dyn HostReach) -> Result<(), ProviderError>;        // optional; default nothing: takes a notice away
}
impl NotifierInfo { pub fn new(id, title) -> Self; pub fn taking<S: Schema + Screen>(self) -> Result<Self, ProviderError>; pub fn problem(&self) -> Option<String> }
impl Notice { pub fn new(id, event, title, body, at) -> Self }
pub fn is_word(word: &str) -> bool;   // 1 to 32 lower-case letters, digits and `_`
```

- `NotifierInfo::problem` says why a description cannot be used (a bad id, no title, an event that is no word, a schema its form does not fit). `events` limits the events a notifier takes; none takes any. A sensitive member of the schema is kept by the host as the secret `notifiers/NAME/MEMBER` and filled into `settings` when a notice is sent. The host also puts `_services` into the settings of a provider it does not carry: the handle of its session services, which `canoa::session_service::host` turns into the host a provider reaches the services' configuration and secrets through (a notifier that sends through an account a service keeps reads it; the others ignore it). No timeout is fixed by the kind: each provider declares its own as settings.
- `NotifierError` is what a failure is called: `Unavailable` (no window is open, the service cannot be reached; `GUATIAO_ERR_GONE`), `Auth` and `Rejected` (`GUATIAO_ERR_INTERNAL` with a prefix), `Bad` (the settings do not fit; `GUATIAO_ERR_BAD_VALUE`). Each message is one line with no secret. The slot that takes a delivery away is `withdraw`: `close` is a name Guatiao's JavaScript binding keeps for a remote's own.
## `canoa::telemetry` (feature `telemetry`)

The `telemetry_exporter` kind: somewhere the host's traces, metrics and events go, when the person turned that on. What is recorded is the host's closed list (`canoa-host`'s `telemetry/catalog`), never a provider's to widen: an exporter only delivers the batches it is handed. The models are plain data in the shape of OpenTelemetry's.

pub const KIND: &str = "telemetry_exporter";   pub const KIND_VERSIONS: [&str; 1] = ["1"];
pub enum Signals { Spans, Metrics, Logs }   impl Signals { pub const fn word(self) -> &'static str }   // "spans", "metrics", "logs"
#[non_exhaustive] pub struct ExporterInfo { pub title: String, pub help: Option<String>, pub signals: Vec<Signals> }   // `ExporterInfo::new(title)` takes all three groups
#[non_exhaustive] pub struct Attr { pub key: String, pub text: Option<String>, pub int: Option<i64>, pub number: Option<f64>, pub flag: Option<bool> }   // exactly one value; `Attr::text|int|number|flag`
#[non_exhaustive] pub struct Span { pub trace_id: String, pub span_id: String, pub parent_id: Option<String>, pub name: String, pub start_ns: i64, pub end_ns: i64, pub attrs: Vec<Attr> }
pub enum MetricKind { Counter, Gauge, Histogram }
#[non_exhaustive] pub struct Point { pub time_ns: i64, pub value: f64, pub attrs: Vec<Attr> }
#[non_exhaustive] pub struct Metric { pub name: String, pub unit: String, pub kind: MetricKind, pub points: Vec<Point> }
#[non_exhaustive] pub struct LogRecord { pub time_ns: i64, pub name: String, pub attrs: Vec<Attr> }
#[non_exhaustive] pub struct Batch { pub resource: Vec<Attr>, pub spans: Vec<Span>, pub metrics: Vec<Metric>, pub logs: Vec<LogRecord> }   // `Batch::new(resource)`, `is_empty()`
#[guatiao::kind(name = "telemetry_exporter")] pub trait TelemetryExporter: Send + Sync {
    fn describe(&self) -> Result<ExporterInfo, ProviderError>;   // the same on every call, with nothing run
    fn export(&self, batch: Batch, reach: &dyn HostReach) -> Result<(), ProviderError>; // delivered, or fails
    fn flush(&self, reach: &dyn HostReach) -> Result<(), ProviderError>;                // once, when the host stops; answer at once when nothing is held
}
pub enum ExporterError { Unavailable(String), Auth(String), Bad(String), Rejected(String) }   impl ExporterError { pub fn into_provider(self) -> ProviderError }
pub fn is_retried(error: &ProviderError) -> bool;   // false only for `Bad` and `Rejected`
pub mod otlp { pub const DURATION_BOUNDS: [f64; 10]; pub struct Documents { pub traces: Option<Value>, pub metrics: Option<Value>, pub logs: Option<Value> }; pub fn render(batch: &Batch) -> Documents }
```

- One instance is one configuration of one provider (a folder, an address and its headers): its settings are the provider's `config`, as for the other kinds that take settings. The host calls `export` from one thread at a time, keeps a batch that failed with `Unavailable` or `Auth` (a `GONE` status) and tries it again after a pause that doubles from a second to a minute, and drops one that failed with `Bad` or `Rejected` (a `BAD_VALUE` status) and counts it. `why` is one line with no secret and never the destination's own words.
- A time is Unix nanoseconds, a trace id 32 and a span id 16 lower-case hexadecimal digits. A counter's point is what was added since the last (delta), a gauge's the value at its time, a histogram's one measurement.
- `otlp::render` writes a batch as the bodies of OTLP's JSON encoding (`/v1/traces`, `/v1/metrics`, `/v1/logs`): nanosecond times and 64-bit integers as strings, counters as delta sums, a histogram of seconds with `DURATION_BOUNDS` buckets. The `file` exporter of `canoa-host` and an HTTP exporter share it.

## `canoa::kb_provider` (feature `kb-provider`)

The `kb_provider` kind: knowledge an agent searches beside the overlays' own files, served by an extension (a wiki, a ticket system, a documentation site). `canoa-kb`'s `kb_search` asks every provider the connection may use and puts their hits beside the index's passages, naming each hit's provider. A provider never sees a path of the person's; it reaches the world through the `HostReach` each call is lent.

```rust
pub const KIND: &str = "kb_provider";   pub const MAX_LIMIT: u32 = 100;
#[non_exhaustive] pub struct KbProviderInfo { pub id: String, pub title: String, pub help: Option<String>, pub overlays: Vec<String> /* empty: global */, pub reads: bool }
#[non_exhaustive] pub struct KbSearchRequest { pub query: String, pub limit: u32, pub overlays: Vec<String> }
#[non_exhaustive] pub struct KbHit { pub title: String, pub text: String, pub reference: String, pub score: f64 /* 0 to 1 */ }
#[non_exhaustive] pub struct KbHits { pub hits: Vec<KbHit>, pub note: Option<String> }
#[non_exhaustive] pub struct KbReadRequest { pub reference: String }   #[non_exhaustive] pub struct KbDocument { pub title: String, pub text: String }
#[guatiao::kind(name = "kb_provider")] pub trait KbProvider: Send + Sync {
    fn describe(&self) -> Result<KbProviderInfo, ProviderError>;                                         // the same on every call, with nothing run
    fn search(&self, request: KbSearchRequest, reach: &dyn HostReach) -> Result<KbHits, ProviderError>;
    fn read(&self, request: KbReadRequest, reach: &dyn HostReach) -> Result<KbDocument, ProviderError>; // default: UNSUPPORTED; `reads` says whether it answers
}
impl KbProviderInfo { pub fn new(id, title) -> Self; pub fn problem(&self) -> Option<String>; pub fn serves(&self, applied: &[impl AsRef<str>]) -> bool }
impl KbHit { pub fn new(title, text, reference, score) -> Self }   pub fn is_word(word: &str) -> bool;
```

- `id` is a word of lower-case letters, digits and `_` (1 to 32) and is what a hit names it by. `overlays` are the names canoa.cfg gives overlays whose knowledge it covers: empty, it is global. `KbProviderInfo::serves(applied)` is the rule that scopes a provider: a global one serves every connection that has knowledge, a tied one a connection that applies at least one of its overlays (a search that names one `overlay` reaches the global providers and the ones that cover it). `search` is told which of the connection's overlays it covers (`KbSearchRequest::overlays`; all of the connection's for a global one) and the `limit` (1 to `MAX_LIMIT`).
- A hit's `score` is 0 to 1 and comparable with other providers' scores; `reference` is what the agent cites and what `read` takes, in the provider's own space (an address, an id). The host leaves a provider that errors, answers a hit with no reference or a score that is not a number, or takes too long out of that search with a note, and never fails the search. A search is never retried.
- The kind's description and schemas are `include/canoa.kb_provider.{kinds,schemas}.json`, checked by `tests/script_kinds.rs`; a library in Python or JavaScript subclasses the SDK's `KbProvider` (`canoa_sdk.knowledge`, `canoa-sdk/knowledge`): `find(query, limit, overlays)` answers the hits and `document(reference)` reads, and a provider that overrides it says `reads`.

## `canoa::file_viewer` (feature `file-viewer`)

The `file_viewer` kind: a way to show a file of some type in the application's Files surface. Which viewers the application has beyond the ones it draws itself (text, Markdown sections, image, a JSON/YAML/TOML tree, a diff) is not Canoa's to say: each is a provider, and an extension adds one like any other kind. An extension's code never runs in the application: the host asks the provider, which answers an A2UI surface the application draws in its own widgets and the person's theme, or one self-contained page.

```rust
pub const KIND: &str = "file_viewer";   pub const MAX_TYPES: usize = 64;   pub const MAX_RENDER_BYTES: usize = 4 MiB;
pub enum Shows { Surface, Page }
#[non_exhaustive] pub struct ViewerInfo { pub id: String, pub title: String, pub help: Option<String>, pub mime_types: Vec<String>,
    pub extensions: Vec<String>, pub priority: i32, pub shows: Shows, pub opens_sections: bool }
#[non_exhaustive] pub struct ViewRequest { pub name: String, pub mime: Option<String>, pub size: u64, pub truncated: bool,
    pub data: String /* base64 of what the host read */, pub section: Option<String> }
#[guatiao::kind(name = "file_viewer")] pub trait FileViewer: Send + Sync {
    fn describe(&self) -> Result<ViewerInfo, ProviderError>;                 // the same on every call, with nothing run
    fn render(&self, request: ViewRequest, reach: &dyn HostReach) -> Result<String, ProviderError>; // Surface: a JSON array of A2UI messages; Page: an HTML document
}
impl ViewerInfo { pub fn new(id, title, shows, mime_types) -> Self; pub fn problem(&self) -> Option<String> }
pub const PAGE_POLICY: &str;   pub fn sealed_page(html: &str) -> String;
```

- `id` is a word of lower-case letters, digits and `_` (1 to 32). `mime_types` are exact (`application/json`) or by family (`image/*`), lower case; `extensions` are lower-case letters and digits without the dot, and show a file whatever its type says. A viewer names at least one of the two, and at most `MAX_TYPES` of each. `priority` decides which of two viewers that can show a file is the person's first (the application's own are at -10 to 10; a viewer at 0 is offered in Open with and the application's own stays the default); the person's own choice for a type wins over any priority.
- `render` is handed the file the host read: its name, the type the host judged, its whole size, and as many bytes as the host reads for one viewer (8 MiB; `truncated` says the file is longer), in base64. It is never handed a path, so a viewer shows the file the person opened and reaches nothing else of the computer through it. `section` is the heading to open at, for a viewer with `opens_sections`.
- `Shows::Surface`: `render` answers a JSON array of A2UI messages that creates a surface with a component whose id is `root`; the application draws it with its own catalog, so the person's theme styles it and the viewer chooses structure only. `Shows::Page`: one HTML document with its styles, scripts and pictures inline. The host puts `PAGE_POLICY` in front of it (`sealed_page`): the page draws from itself and can make no request, submit no form, open no frame and set no base address; the application opens it in the person's browser, since it embeds no web view (the web build cannot open one: a page opened from the application's own origin would reach what the application keeps in the browser).
- An answer over `MAX_RENDER_BYTES`, or a surface that is not a JSON array, is refused by the host with the reason.
- `ViewerInfo::problem` says why a description cannot be used (a bad id, no title, no type and no extension, a type that is no MIME type, an extension with a dot or capitals, too many types). The kind's description and schemas are `include/canoa.file_viewer.{kinds,schemas}.json`, checked by `tests/script_kinds.rs`; a library in Python or JavaScript subclasses the SDK's `SurfaceViewer` or `PageViewer` (`canoa_sdk.viewer`, `canoa-sdk/viewer`).

## `canoa::environment` (feature `environment`)

The `environment` kind: a place an agent works, which is not necessarily the computer the host runs on (a machine over a link, a container, a virtual machine). Canoa names no kind of environment: each is a provider, the host's own computer (`here`, `agentic-host-bohio`'s `local`) included. The kind is `agentic-host`'s, shared with every host of the family; this module re-exports it (`agentic_host::environment::*`, the root's `EnvironmentInfo`, `ProcessSpawner`, `SpawnSpec`, the source kinds `ExecSource`, `FilesSource`, `TerminalSource` and the object kinds `Process`, `Directory`, `File`, `DirReader`, `Terminal`, and the modules `exec`, `files`, `model`, `path`, `spawner`, `terminal`, `vocab`). Its header is `agentic-host`'s own `AGENTS.md`: `describe`, and `spawner`, `start`, `open_dir`, `open_terminal` and `call`, each asked only of an environment whose `describe` declares the part.

- The kind's description and schemas (the environment kind, the source kinds an environment's parts are, and their models) are `include/canoa.environment.kinds.json` and `.schemas.json`, checked by `tests/script_kinds.rs` (`CANOA_WRITE_KINDS=1` regenerates them); the JavaScript SDK's kinds are regenerated with `tools/write_kinds.mjs`. The Python SDK does not offer the kind: Guatiao's Python binding cannot load a kind that refers to itself through its slots (`host_directory` opens `host_directory`s), so `tools/write_kinds.py` leaves this document out.

`SourcePreset::own_tools` says an agent does its own file and shell work and never asks its client for either (Claude Code, Codex and Pi, from their recorded sessions): the host turns that work to an environment its tools are served from where the agent's crate gives a way (`coqui-acp-env`'s `HookVendor`: Claude Code's), and refuses the connection where it does not.

## `host_reach` (`canoa::reach`, feature `reach`)

What the host lets a provider reach, named by where it is: a **place** for programs, terminals and files (`""` is the scope's default, `here` is this computer, any other is a `[host.environments]` name) and the **network** by the route of the call's scope (`host`, `account:NAME` or `session:ID`, the vocabulary of `network_route`). The host implements it over its environments and its network and lends it to a provider for the length of one call (`&dyn HostReach`); a process, terminal, file or exchange it handed out ends with the call, and a program still running then is killed with its tree. It is flat: a script binding cannot load a kind that hands out an object of its own kind, so every file call names its place and an absolute path in that place's syntax. The objects it hands out are the environment's (`Process`, `File`, `Terminal`) and `ReachExchange`; the models of programs, files and terminals are `canoa::environment::model`'s. The host adds no limit on what the person's account reaches in a place.

```rust
#[kind(object, name = "host_reach")]
pub trait HostReach: Send + Sync {
    fn scope(&self) -> Result<ReachScope, ProviderError>;                      // kind (host|account|session), name, default place, the route as a sentence
    fn places(&self) -> Result<Vec<PlaceInfo>, ProviderError>;                 // `here` first, then canoa.cfg's order
    fn spawn(&self, place: &str, start: ExecStart) -> Result<Object<dyn Process>, ProviderError>;
    fn open_terminal(&self, place: &str, request: TerminalOpen) -> Result<Object<dyn Terminal>, ProviderError>;
    fn stat(&self, place: &str, path: &str, follow: bool) -> Result<FileStat, ProviderError>;
    fn list(&self, place: &str, path: &str, after: &str, max: u32) -> Result<Listing, ProviderError>;   // `after` "" for the first page; `Listing::next` is the next `after`
    fn read_file(&self, place: &str, path: &str, max_bytes: u64) -> Result<Bytes, ProviderError>;        // `invalid` past max_bytes or the host's max_buffered_bytes
    fn write_file(&self, place: &str, path: &str, data: &[u8], options: WriteModel) -> Result<(), ProviderError>;   // atomic and with parents by default
    fn open_file(&self, place: &str, path: &str, options: OpenModel) -> Result<Object<dyn File>, ProviderError>;   // positioned read_at/write_at
    fn create_dir(&self, place: &str, path: &str, parents: bool, mode: Option<u32>) -> Result<(), ProviderError>;
    fn remove(&self, place: &str, path: &str, recursive: bool) -> Result<(), ProviderError>;             // a file, a link or a folder
    fn rename(&self, place: &str, from_path: &str, to_path: &str, overwrite: bool) -> Result<(), ProviderError>;   // within one place
    fn read_link(&self, place: &str, path: &str) -> Result<String, ProviderError>;
    fn symlink(&self, place: &str, target: &str, link: &str, to_directory: bool) -> Result<(), ProviderError>;
    fn set_times(&self, place: &str, path: &str, accessed: Option<TimeModel>, modified: Option<TimeModel>) -> Result<(), ProviderError>;
    fn set_mode(&self, place: &str, path: &str, mode: u32) -> Result<(), ProviderError>;
    fn fetch(&self, request: HttpRequest) -> Result<HttpReply, ProviderError>;                           // the whole reply in memory, at most `max_reply_bytes` (8 MiB)
    fn begin(&self, request: HttpRequest) -> Result<Object<dyn ReachExchange>, ProviderError>;           // the body out and the reply in as they go
    fn egress(&self, id: &str) -> Result<Object<dyn Egress>, ProviderError>;   // one route to send requests by (below); "" is the scope's own; `not_found: no egress ID` for one the host will not give this scope, as for one it lacks
    fn secret(&self, id: &str) -> Result<Secret<String>, ProviderError>;   // the value of one secret of the host's store (below), wiped when dropped and `[redacted]` in `Debug`; `not_found: no secret ID` for one the host will not give this scope, as for one the store lacks; `locked: ...` / `unavailable: ...` for a store that cannot be read
    fn services(&self) -> Result<Vec<ServiceOffer>, ProviderError>;       // the host services extensions declare (`extension_contribution`), each name once, as the host chose it
    fn service(&self, name: &str) -> Result<ServiceOffer, ProviderError>; // `not_found: no service NAME`
    fn config(&self, path: &str) -> Result<ConfigHeld, ProviderError>;    // the host's configuration at `ext.proxy.endpoint`, through the files and the extensions' layers
}
#[non_exhaustive] pub struct ServiceOffer { pub name: String, pub kind: String, pub provider: String, pub title: Option<String>, pub extension: String }   // ::new(name, kind, provider, extension)
#[non_exhaustive] pub struct ConfigHeld { pub json: Option<String> /* the value as JSON text */, pub layer: Option<String> }                              // ::new, ::none()
#[kind(object, name = "reach_exchange")]
pub trait ReachExchange: Send + Sync {
    fn write(&self, data: &[u8]) -> Result<u64, ProviderError>;                  // the request body, before `finish`; chunked unless the request has `body_length`
    fn finish(&self) -> Result<HttpHead, ProviderError>;                         // ends the body, waits for the head (at most MAX_INTERIM = 8 interim answers skipped)
    fn read(&self, dst: &mut [u8], wait_ms: u64) -> Result<i64, ProviderError>;  // count, 0 none yet, -1 ended
    fn cancel(&self) -> Result<(), ProviderError>;
}
#[non_exhaustive] pub struct HttpRequest { pub method: String, pub url: String, pub headers: Vec<Header>, pub body: Option<Bytes>, pub body_length: Option<u64>,
    pub connect_timeout_ms: Option<u64> /* CONNECT_TIMEOUT_MS 10 000 */, pub read_timeout_ms: Option<u64> /* READ_TIMEOUT_MS 60 000 */, pub deadline_ms: Option<u64>,
    pub max_redirects: u32 /* 0 */, pub max_reply_bytes: Option<u64> /* fetch only; MAX_REPLY_BYTES */, pub decode: bool /* false: gzip and deflate left as received */ }   // ::new(method, url)
#[non_exhaustive] pub struct HttpHead { pub status: u16, pub reason: String, pub headers: Vec<Header>, pub url: String }   // url: final, no user name, password or fragment
#[non_exhaustive] pub struct HttpReply { pub head: HttpHead, pub body: Bytes }
#[non_exhaustive] pub struct Header { pub name: String, pub value: Secret<String> }                                        // wiped on drop, `[redacted]` in Debug
#[non_exhaustive] pub struct ReachScope { pub kind: String, pub name: Option<String>, pub place: String, pub route: String, pub account_http_version: Option<u32> }
#[non_exhaustive] pub struct PlaceInfo { pub name: String, pub title: String, pub os: String, pub arch: String, pub paths: String /* posix | windows */, pub local: bool,
    pub state: String /* ready | waiting | down */, pub detail: Option<String>, pub exec: bool, pub files: bool, pub terminal: bool, pub home: Option<String>, pub cwd: Option<String> }
#[non_exhaustive] pub struct WriteModel { pub atomic: bool /* true */, pub parents: bool /* true */, pub mode: Option<u32> }
#[non_exhaustive] pub struct Listing { pub entries: Vec<DirEntryModel>, pub next: Option<String> }
pub fn failure(word: &str, message: &str) -> ProviderError;   // "word: message"
```

- **Places.** A place that is not configured is `not_found: this host has no environment NAME`; one that is down or waiting for its link's approval is `unavailable` with its detail (never a prompt the provider answers); a part it does not declare (`exec`, `files`, `terminal` of `PlaceInfo`) is `unsupported`.
- **Words.** A file or program failure keeps the environment's word at the start of its message (`canoa::environment::files::word`: `not_found`, `denied`, `outside_root`, `exists`, `not_a_directory`, `is_a_directory`, `not_empty`, `invalid`, `unsupported`, `io`, `crosses_devices`); HTTP adds `canoa::reach::word`: `timeout`, `connect`, `tls`, `proxy`, `route`, `too_large`. A message holds no URL, header value or credential.
- **HTTP** is one request per call and no retry. It leaves by the network of the scope's route (the proxy, its login, the certificate verifier and the client certificate that network says); a route that does not open is `route: <its words>` and the request is not sent, never a direct request. Redirects are followed only when `max_redirects` is set, only for `GET`, `HEAD` and `OPTIONS`, and `Authorization`, `Cookie` and `Proxy-Authorization` are dropped on a hop that changes scheme, host or port. A 404 is a reply.
- **The argument.** Every work slot of every kind Canoa defines takes `reach: &dyn HostReach` as its last argument, lent for the call and never to be kept. `describe`/`info` slots, the objects a provider hands back (`history_db`, `speech_session`, `speech_utterance`, `sdk`, `gateway_lease`, `usage_reading`, `mailbox`), `account_speech*`, `store_extension`, `agent_vendor` and the reach's own backends (`environment`, `network_route`) have none. The host lends the reach of the call's scope: `session:ID` for `approver` (the session a permission request is about); `account:NAME` for `model_gateway` and for an `sdk_provider` opened with an account's key; `host` for everything else, including `profile_item`, `panel_tab` and `file_viewer`, whose calls carry no session, and `session_service` and `connection_layer`, whose `Context` names the host. A service that loads providers itself (`canoa-mail`'s `mail_backend`s) lends the reach of `ServiceHost::reach()`, the host's own scope (its default reaches nothing). `NoReach` is the reach that reaches nothing (its scope is the host's and every call that would leave is `unsupported`) for a check or a test that has no host; `descriptions()` is the JSON of the kind and of the kinds it hands out, which the document of every kind with such a slot lists beside its own.
- **Helpers** (`canoa::reach`, feature `reach`): `ReachPath::new(reach, place, path)` / `here(reach, path)` / `in_scope(reach, path)` is a path in a place, bound to the call's reach (`join` (an absolute part replaces the path; `\` or a drive letter makes a Windows path), `parent`, `file_name`, `place`, `as_str`, `stat`, `lstat`, `exists`, `is_file`, `is_dir` (only `not_found` is `false`), `read`, `read_up_to(max)`, `read_string`, `write`, `write_string`, `write_with(data, WriteModel)`, `open(OpenModel)`, `read_dir` (follows every page), `children`, `create_dir`, `create_dir_all`, `remove`, `remove_all`, `rename(&to, overwrite)` (one place), `read_link`); `ReachClient::new(reach)` with `.header(name, value)`, `.timeout_ms`, `.deadline_ms`, `.redirects(hops)`, `.max_reply_bytes`, `.decode(bool)` and `.via(egress_id)?` sends `get(url)`, `post_json(url, text)`, `post_value(url, &T)`, `post_bytes(url, content_type, &[u8])` and `send(HttpRequest)` (the client's headers and limits fill what the request leaves unset); `HttpReply::{ok, header, content_type, text, json::<T>, require_ok}` (`require_ok` fails `status: CODE REASON`, no body). Both hold `&dyn HostReach` for the call and are tested over an in-memory reach (`tests/reach_helpers.rs`).
- **Egress** (`canoa::egress`, feature `reach`): an object kind `egress` (`EgressInfo { id, title, route }`; `describe`, `fetch(HttpRequest) -> HttpReply`, `begin(HttpRequest) -> Object<dyn ReachExchange>`, the reach's own request, reply and words) that sends by one route alone, its proxy and client certificate, and `route: ...` with nothing sent when that route does not open. A provider does not look it up among the loaded providers (Guatiao answers any registered provider to any script, so a registered egress could be named by anyone): it asks the call's reach, whose host end decides for the scope the call is made for. `""` and the id of the route the scope uses are always given; another route is given only when the person's `[network.routes.ID] share_with` names the scope (`host`, `account:NAME`, `session:ID`, `account:*`, `session:*`, `*`), and one that is not answers `not_found: no egress ID`, as a route the host does not have does. An egress ends with the call it was lent to. `NoReach` has none.
- **Secrets** (`HostReach::secret(id)`, `reach::secret_word::{LOCKED, UNAVAILABLE}`): a secret is a value, not a handle, so it is a slot that answers a guatiao `Secret<String>` (the type a header's value is) and not an object kind like the egress, which has behaviour and a lease. The id is the one a `{secret:ID}` and a `password_secret` name in the host's store. The host decides which ids a scope may read: an account owns the ids its own settings name (`{secret:ID}` in a text, a text under a member ending `_secret`), and the person may share any id with a scope (`[host.secrets.ID] share_with`: `host`, `account:NAME`, `session:ID`, `account:*`, `session:*`, `*`; none by default; the host and a session own none). An id the scope may not read answers `not_found: no secret ID`, the words for an id the store holds nothing under, and the store is not asked for it. A store that is locked answers `locked: ...` after the host tried to open it with what it already holds (it never asks the person from inside a call), and one that did not answer `unavailable: ...`, in the store's own words. `NoReach` holds none.
- The kind's description and schemas are `include/canoa.reach.kinds.json` and `.schemas.json`, checked by `tests/script_kinds.rs`. The document holds `host_reach` (with its `secret` slot), `reach_exchange`, `egress` and the three environment object kinds it hands out, none of which refers to itself, so the Python binding loads it where it cannot load the environment's own document.

## `canoa_account_provider` (`canoa::acp`, feature `acp`)

This kind adds the call's `host_reach` (`canoa::reach`) as the last argument of each coqui-acp account-provider work slot. The call models come from coqui-acp (`AccountOffer`, `LoginRequest`, `AccountUsage`, and others). The kind and its models are described in `include/canoa.acp.{kinds,schemas}.json` and `include/canoa.reach.{kinds,schemas}.json`.

- `reach.scope()?.account_http_version == Some(canoa::acp::ACCOUNT_HTTP_VERSION)` identifies version 1 of account HTTP. The host derives origins from the kind's endpoint slots, the account's settings and its declared per-standard addresses. The initial URL and every followed redirect must use a declared HTTP or HTTPS origin, including its port. A refusal names the account and origin. The check covers buffered and streaming requests, including those made with an egress. The default HTTP capability uses the selected route and its trust. A configured route that cannot open fails by name.
- A first sign-in uses the host's route and the endpoint inputs and defaults of the kind the method produces. A repeat sign-in uses the stored account's route and origins. The program's automatic login check has host scope.

```rust
pub const KIND: &str = "canoa_account_provider";
pub const ACCOUNT_HTTP_VERSION: u32 = 1;
#[coqui_acp_api::guatiao::kind(name = "canoa_account_provider", ...)]
pub trait CanoaAccountProvider: Send + Sync {
    fn describe(&self) -> Result<AccountProviderInfo, ProviderError>;            // no reach: cheap, the same on every call
    fn offers(&self) -> Result<AccountOffer, ProviderError>;                     // no reach
    fn provides(&self, account: AccountRef) -> Result<Vec<String>, ProviderError>; // no reach: starts nothing
    fn login(&self, request: LoginRequest, spawner: Object<dyn ProcessSpawner>, prompter: Object<dyn LoginPrompter>, reach: &dyn HostReach) -> Result<LoginOutcome, ProviderError>;
    fn renew(&self, request: RenewRequest, spawner: Object<dyn ProcessSpawner>, reach: &dyn HostReach) -> Result<RenewReport, ProviderError>;
    fn watch(&self, request: WatchRequest, spawner: Object<dyn ProcessSpawner>, keeper: Object<dyn AccountKeeper>, reach: &dyn HostReach) -> Result<Object<dyn AccountWatch>, ProviderError>;
    fn usage(&self, query: AccountUsageQuery, spawner: .., keeper: .., reach: &dyn HostReach) -> Result<AccountUsage, ProviderError>;
    fn models(&self, query: AccountModelsQuery, spawner: .., keeper: .., reach: &dyn HostReach) -> Result<ModelListing, ProviderError>;
    fn signed_in(&self, query: SignedInQuery, reach: &dyn HostReach) -> Result<SignedInCheck, ProviderError>;
}
pub fn adapt(inner: Arc<dyn AccountProvider>) -> Adapted     // a coqui-acp provider offered as the kind: every call passed on, the reach accepted and not used
```

- The reach is lent for one call and ends with it. `watch`'s is for the call that starts the watch: its work outlives the call, so what the provider handed out of the reach ends when `watch` returns, and the watch reads files through the spawner it was handed, as any account provider does.
- The host lends `account:ID` (the route `[host.accounts.NAME] route` names, else the host's) to `renew`, `watch`, `usage` and `models`, and `host` to `login` (no account exists yet, so there is no route of its own to name) and `signed_in` (its query names no account).
- A provider of coqui-acp's kind (Claude, Codex, Pi, the harness ones) is offered through `adapt` without copying its code. Its requests are made by coqui-acp's own client, which the host runs on the account's network (`Network::within`), so the reach it is passed is not used.
- The SDKs' `AccountProvider` base classes implement this kind: a script's `fetch`, `http` and `host()` work in every slot above through the ambient reach.

## `network_route` (`canoa::network_route`, feature `network-route`)

How traffic leaves this computer. A route is one configuration of one provider (`config = ..., form = ...` on the provider, as an account kind's), so its settings are the provider's schema. The host names one route as its own, an account may name another for its calls, a profile names the ones its sessions use; the host pools leases, a provider carries no pooling code. Plain data, the same in every language.

```rust
pub const KIND: &str = "network_route";
#[non_exhaustive] pub struct RouteInfo { pub title: String, pub description: Option<String>, pub sharing: Sharing /* Shared (default) | PerSession */, pub secrets: Vec<String> /* settings whose value is a host variable's name */, pub secret_refs: Vec<String> /* settings whose value is the id of a secret of the host's store; handed over in `variables` under the id */, pub unlock: Option<Unlock> /* what the route asks of the person before it opens: `Unlock { title, detail? }`, `Unlock::new(title)` */ }
#[non_exhaustive] pub struct OpenRequest { pub scope: String /* host | account:NAME | session:ID */, pub reaches: Vec<String>, pub variables: Vec<HostVariable> /* the values of the variables `secrets` name that are set */, pub private_dir: Option<String>, pub base_dir: Option<String> /* relative paths in the settings are made from it */, pub unlock: Option<Secret<String>> /* the person's answer to `RouteInfo::unlock`, for one connection's lease; `unlock_answer()` reads it; never printed */ }
#[non_exhaustive] pub struct Checked { pub problems: Vec<String> }
#[non_exhaustive] pub struct Reach { pub via: Via /* System | Direct | Proxy | Pac */, pub http_proxy: Option<String>, pub https_proxy: Option<String>, pub all_proxy: Option<String>, pub pac: Option<String>, pub user: Option<String>, pub password: Option<Secret<String>>, pub no_proxy: Option<Vec<String>>, pub negotiate: Option<bool>, pub client_certificate: Option<String> /* system | none | PEM path */, pub ca_file: Option<String>, pub git_tls: Option<String> /* system | git */ }
impl Reach { pub fn settings(&self) -> Result<NetworkSettings, NetworkError>; }   // also `Network::from_reach(&Reach)`
#[non_exhaustive] pub struct LeaseVariable { pub name: String, pub value: String, pub secret: bool }
#[non_exhaustive] pub struct Trust { pub roots_pem: String }
#[non_exhaustive] pub struct LeaseStatus { pub description: String, pub address: Option<String>, pub detail: Option<String> }

#[guatiao::kind(name = "network_route")]
pub trait NetworkRoute: Send + Sync {
    fn describe(&self) -> Result<RouteInfo, ProviderError>;                                   // cheap, the same every call
    fn check(&self, request: OpenRequest) -> Result<Checked, ProviderError>;                  // judges the settings with nothing started
    fn open(&self, request: OpenRequest) -> Result<Object<dyn RouteLease>, ProviderError>;    // a lease; a refusal names the setting and holds no password
    fn discover(&self) -> Result<FoundRoutes, ProviderError>;                                  // default: none; the routes found on this computer, `FoundRoute { id, title?, capabilities, settings? }`: listed beside `[network.routes]` (an entry of the same id wins, `system` and `direct` are never taken) and opened by id when a reference names one no table defines; the settings are for opening and never listed
}
#[guatiao::kind(object, name = "route_lease")]
pub trait RouteLease: Send + Sync {                                                           // destroying it ends it
    fn reach(&self) -> Result<Reach, ProviderError>;                  // how the host's own connections leave
    fn variables(&self, request: Urls) -> Result<Vec<LeaseVariable>, ProviderError>;   // environment for a program on the lease, beyond what `reach` implies
    fn trust(&self) -> Result<Option<Trust>, ProviderError>;          // authorities its programs must trust (a route that ends TLS)
    fn status(&self) -> Result<LeaseStatus, ProviderError>;           // for a page; no secret
}
```

A route whose `describe` sets `RouteInfo::unlock` asks the person for something (an identity's passphrase) before it opens. The host asks once for each verified peer and connection (`routes/unlock`), judges the answer with `check` (`request.unlock` set; a wrong answer is a problem in words that hold no value; `check` without an answer judges the settings alone), opens the lease with `open` (`request.unlock` set, scope `connection:PEER/LINK`) and keeps the answer and the lease for that connection only: never shared, never opened for the host's own use or an account's (they are refused before `open`), revoked by `routes/lock` or when the connection ends. A session of that connection (it names the link in `initialize`) uses the same lease, and its networks are `Network::revoke`d with it. No account is made, read or changed.

`Network::within(network, run)` makes `network` what `Network::current()` answers on this thread while `run` runs, so a library that reaches the network through `current()` (an account kind) leaves by the route of whoever asked. `ProxyChoice::Each { http, https, all }` is one proxy per scheme, as the proxy variables say it.

## `canoa::address` (feature `network`)

The http and https addresses a person types. Any is accepted; what an address is (plain `http` beyond this computer, holding a login) is a fact it states, and the application's policy (`canoa::policy`) decides what to do about it: a library does not decide what the person's own network may carry.

```rust
#[non_exhaustive] pub enum Error { ControlOrWhitespace, NotHttpOrHttps, MissingHost }
pub fn parse(address: &str) -> Result<url::Url, Error>;       // `http` or `https`, a host, no space or control character, user information kept; the reason never repeats the address
pub fn holds_login(url: &url::Url) -> bool;                     // `user:password@` in the address
pub fn is_loopback(url: &url::Url) -> bool;                     // `localhost`, 127.0.0.0/8 or ::1
pub fn plain_beyond_loopback(url: &url::Url) -> bool;           // `http` to anywhere else
pub fn plain_http_note(what: &str, address: &str) -> Option<String>;  // the sentence for such an address (`WHAT is plain http to HOST: ...`), `None` for any other, valid or not
```

## `canoa::policy` (feature `policy`, implies `network`)

What the application expects of the settings Canoa compares, as coqui-builder rules: a library states a value as a fact, the application compares it here. `Policy` holds one coqui-builder `Rule` (an `Expect` and `on_unmet`, `report` or `refuse`) per key of `Facts`; the shipped policy is `src/policy/default.toml` (`SHIPPED_TEXT`, read by guatiao-serde's TOML codec), a canoa.cfg fragment (`[policies.default."KEY"]`) a person copies.

```rust
pub const DEFAULT: &str = "default";  pub const SHIPPED_TEXT: &str;
pub struct Facts { network: { plain_http, plain_websocket }, address: { login }, kubernetes: { verify_server (true), plain_http }, store: { install_elevated, download_checked (true) } }   // Describe; bool facts, each a fact about the settings
#[non_exhaustive] pub enum Fact { PlainHttp, PlainWebsocket, AddressLogin, KubernetesVerifyServer, KubernetesPlainHttp, InstallElevated, DownloadChecked }   // ALL; key() -> "network.plain_http", ...
#[non_exhaustive] pub enum Verdict { Met, Reported(String), Refused(String) }   // is_refused(); text()
impl Policy { pub fn shipped() -> Policy;  pub fn without(self, Fact) -> Policy;  pub fn with(self, Fact, impl Into<Rule>) -> Policy;
    pub fn name(&self) -> &str;  pub fn profile(&self) -> &Profile;  pub fn ignored(&self) -> &[String];
    pub fn judge(&self, Fact, value: bool, what: &str) -> Verdict;                  // `what` says which setting holds the fact; the verdict adds "policy NAME", the rule and what it expects
    pub fn judge_address(&self, what: &str, address: &str) -> Vec<Verdict>;           // an address's login and plain http
    pub fn judge_plain_http(&self, what: &str, address: &str) -> Vec<Verdict>;        // plain http alone (an address whose login was never judged)
    pub fn has_source_rules(&self) -> bool;                                            // any rule keyed `source.SETTING`
    pub fn judge_source_setting(&self, what: &str, path: &str, setting: &SourceSetting) -> Verdict }   // the rule `source.<path>` against one setting a source file declares; Met when no rule names it
pub struct SourceSetting { pub ty: SettingType, pub list: bool, pub value: SettingValue }   // one declared setting as the host read it: its type (or its items'), whether it is a list, what it holds
#[non_exhaustive] pub enum SettingType { Text, Integer, Number, Boolean }   #[non_exhaustive] pub enum SettingValue { Unset, One(String), Items(Vec<String>) }
pub const SOURCE_PREFIX: &str;                                                     // "source": a rule key `source.SETTING` is no `Fact`, so the policy accepts it and the source file's schema says which settings exist; an expectation a type cannot hold (a bound on text) is told as a report, never a refusal
pub struct Layer<'a> { label, role: Role (Limit | Own), policy: Option<&str>, policies: Option<&guatiao::Map> }
pub fn from_layers(layers: &[Layer<'_>]) -> Result<Policy, String>;               // the person's policy over the shipped one, the limits' rules over those; Err names a policy not written, a key that is no Fact, a rule that cannot be read
pub fn install(Arc<Policy>);  pub fn current() -> Arc<Policy>;                      // the process's policy (the shipped one until installed): what a library with no policy handed to it asks (`canoa-containers`)
```

`Network::unverified(client)` (feature `network`) is a network that checks no server's certificate; whether a caller may use it is the policy's to say.

## `canoa::network` (feature `network`)

How Canoa reaches the network: the system's proxy (PAC and WPAD included), proxy login, the operating system's certificate verifier and the client certificates of its keystores, built on `coqui-syshttp` and `ureq`. The `speech-builtin` feature and `canoa-foundry`'s `daemon` feature turn it on.

```rust
pub struct NetworkSettings { pub proxy: ProxyChoice, pub proxy_user: Option<String>, pub proxy_password: Option<Secret>,
    pub no_proxy: Option<Vec<String>>, pub negotiate: Option<bool>, pub client_certificate: ClientCertificate, pub send_sole_certificate: bool,
    pub failover: Option<bool>, pub bad_proxy_ttl: Option<Duration>,
    pub ca_file: Option<PathBuf>, pub ca_pem: Option<String> /* certificates as PEM, trusted with ca_file or alone */, pub git_tls: GitTls, pub endpoints: Vec<String> }   // Default follows the system (`send_sole_certificate` false: with `client_certificate` `system` the keystores' only fitting certificate is sent to a server that asks only when true; `failover` default true, `bad_proxy_ttl` default 300 s: each agent from `Network::agent` remembers the proxies that did not connect, and `tunnel` calls do not share that memory); non_exhaustive, Clone, Debug, Eq
pub enum ProxyChoice { System, None, Proxy(String), Each { http: Option<String>, https: Option<String>, all: Option<String> }, Pac(String) }                      // default System
pub enum ClientCertificate { System, None, File(PathBuf) }                              // default System; File is a PEM chain and its unencrypted key
pub enum GitTls { System, Git }                                                         // default System
pub use coqui_syshttp::{ChildEnvironment, Connection, OriginAuth, Secret};
pub use coqui_syshttp::ureq::OriginAgent as LoginAgent;
pub struct ServerIdentity { pub name: String, pub subject: Option<String>, pub sha256: Option<String> }   // non_exhaustive, Clone, Debug, Eq: what a verified server proved to be (subject RFC 4514; sha256 of its certificate, lower-case hex)
pub struct SecureConnection;                                                                            // Read + Write over the TLS; server() -> &ServerIdentity; socket() -> &TcpStream; close_notify()
impl Network {
    pub fn new(&NetworkSettings) -> Result<Network, NetworkError>;   // a proxy that cannot be read, an unreadable or empty ca_file or client certificate
    pub fn with(Resolver, TlsBuilder) -> Network;                    // the caller's own resolver and TLS, for a test
    pub fn pinned(ca_pem: Option<&[u8]>, client: Option<(&[u8], &[u8])>) -> Result<Network, NetworkError>;   // the system's proxy, trust exactly `ca_pem` (the system's when None) and present `client` (chain PEM, key PEM): an address with a certificate authority and client certificate held as text
    pub fn system() -> Network;
    pub fn current() -> Arc<Network>;                                // the one installed, else the system's
    pub fn install(Network) -> Arc<Network>;                         // the process's
    pub fn agent(&self, ureq::config::Config) -> Result<ureq::Agent, NetworkError>;
    pub fn login_agent(&self, ureq::config::Config, OriginAuth) -> Result<LoginAgent, NetworkError>;   // `agent`, and `LoginAgent::run(http::Request<bytes>)` answers a server's 401
    pub fn revoke(&self); pub fn is_revoked(&self) -> bool;          // after `revoke`, `agent`, `login_agent`, `tunnel`, `secure_tunnel` and `secure_tunnel_as` refuse every request, through every `Arc` of the network; a connection already carrying bytes is not cut
    pub fn tunnel(&self, url: &str) -> Result<Option<Connection>, NetworkError>;   // a TCP connection to the url's host and port through the proxy chosen for it, logged in; None when it goes direct; no TLS is made to the server
    pub fn secure_tunnel(&self, url: &str) -> Result<SecureConnection, NetworkError>;   // `tunnel`'s connection, or a direct one when no proxy applies, then TLS to the url's host made here: verified by this network's trust (the system's, or exactly `ca_file`), a requested client certificate answered from its keystores (or `client_certificate`); a handshake that fails is the error
    pub fn secure_tunnel_as(&self, url: &str, thumbprint: Option<&str>) -> Result<SecureConnection, NetworkError>;   // `secure_tunnel` presenting the certificate with that thumbprint (SHA-256 hex) to a server that asks, whatever CAs it names; `None` is `secure_tunnel` that also sends the keystores' only fitting certificate (the caller named the destination); `secure_tunnel` alone sends none unasked, since the keystores' selector sends a certificate only for a rule, policy or chooser Refused before any connection when none is held, it has expired or may not authenticate a client, or `client_certificate` is `none`
    pub fn client_identities(&self) -> Vec<ClientIdentity>;   // what this network can present, for a person to choose among: `{ thumbprint, subject, issuer, not_after (Unix seconds), source }`, never a key; the keystores (Windows store, macOS Keychain, PKCS#11) when `client_certificate` is `system`, its PEM file when it names one, none for `none`; the ones expiring last first
    pub fn child_variables(&self, endpoints: &[String]) -> Vec<(String, String)>;   // cached for a minute; the person's `endpoints` are added; a proxy with no form as a variable is left out
    pub fn try_child_variables(&self, endpoints: &[String]) -> Result<Vec<(String, String)>, NetworkError>;   // the same, an error where a program given them would go direct and this network through a proxy (a SOCKS proxy for one scheme alone, a PAC answer that cannot be had); none means direct
    pub fn variables_for(&self, urls: &[String]) -> Vec<(String, String)>;
    pub fn resolver(&self) -> &Resolver;  pub fn git_tls(&self) -> GitTls;
}
```

`Network::install` stores the process's installed network in `network::CURRENT`, read by `Network::current()` (falling back to `Network::system()` until installed). `Network::install_pending` returns a `PendingInstall` handle that puts `CURRENT` in a pending state while a default route opens on another thread: `Network::try_current()` answers `None` while it is pending, for a caller that must not wait; callers of `Network::current()` wait until `PendingInstall::finish(network)` installs the opened network or `PendingInstall::fail(reason)` (or dropping the handle unfinished) installs a `Network::refused(reason)` (`Network::refusal() -> Option<&str>`), so no request falls back to `Network::system()` while the route opens or after it fails. A refused network answers `try_child_variables` with the reason, and `child_variables` and `variables_for` with a proxy nothing listens at (`http://127.0.0.1:9`), so a program given them reaches nothing rather than going direct. `agent` takes the timeouts, redirects and limits of the `Config` and none of its proxy or TLS settings: every request asks the resolver for its proxy, connects through it with its login (Negotiate or NTLM through SSPI on Windows when `negotiate` is not `Some(false)`; Basic from `proxy_user`), verifies with the system's verifier (or exactly `ca_file`) and answers a certificate request from the keystores (or `client_certificate`). `login_agent` also answers a server's own `401` for the hosts its `OriginAuth` names (`OriginAuth::builder().basic(hosts, Credentials)`, `.negotiate(hosts)` for the logon session, Windows only here, `.negotiate_as(hosts, Credentials)`): only requests sent through `LoginAgent::run` are answered, with the body held in memory and sent once per leg; the person's `negotiate` setting is about a proxy and does not gate it. Loopback is never sent through a proxy unless `no_proxy` holds `<-loopback>`. `child_variables` and `variables_for` are `HTTP_PROXY`, `HTTPS_PROXY` and `NO_PROXY` (lower case too off Windows) for a program: a proxy chosen per URL is resolved for the endpoints named, and nothing is given when everything goes direct. The credentials are in the proxy URL, so the variables belong to the child only. The `speech_endpoint` and `speech_say_endpoint` providers build their client from `Network::current()`.

## `canoa::local_authority` (feature `local-authority`)

A certificate authority for TLS this computer ends itself (the host's proxy for a client certificate, `canoa-proxy`). Its certificate carries a critical name constraint that permits exactly the hosts it was made for, so a program that trusts it cannot be shown a certificate for any other host; its key is held in memory only. ECDSA P-256 throughout (Windows' Schannel does not read Ed25519).

```rust
pub struct LocalAuthority;   // Debug shows nothing; Send + Sync
impl LocalAuthority {
    pub fn random(hosts: Option<&[String]>) -> Result<Self, String>;                // a key made now; limited to `hosts`, or to none with `None`; valid from a day ago for five years; Some(&[]) is an error
    pub fn derived(secret: &[u8], hosts: &[String]) -> Result<Self, String>;        // the key a hash of `secret` makes, limited to `hosts` (any order and case, each once), valid 2024-01-01 to 2124-01-01; empty `hosts` is an error
    pub fn certificate_pem(&self) -> &str;                                          // the certificate, as PEM; never a key
    pub fn with_system_roots(&self) -> String;                                      // that certificate, then every root the operating system trusts, as PEM
    pub fn answer(&self, host: &str) -> Result<Arc<rustls::ServerConfig>, String>;  // the TLS answer for `host`: made the first time asked, made again a day before it ends, ALPN `http/1.1`
    pub fn answer_at(&self, host: &str, at: i64) -> Result<Arc<rustls::ServerConfig>, String>;   // `answer` as at `at` (Unix seconds)
    pub fn leaf(&self, host: &str) -> Result<Leaf, String>;                         // a certificate and key made now, whatever is kept; a host the limit excludes is signed all the same and refused by whoever checks the constraint
    pub fn leaf_at(&self, host: &str, at: i64) -> Result<Leaf, String>;
    pub fn made(&self) -> usize;                                                    // how many certificates it has made
    pub fn not_after(&self) -> i64;                                                 // when its own certificate ends (Unix seconds)
}
#[non_exhaustive] pub struct Leaf { pub chain: Vec<CertificateDer<'static>>, pub key: PrivateKeyDer<'static> /* PKCS#8 */, pub expires: i64 }
pub const LEAF_VALID: Duration;     // 30 days: a certificate for a host, valid from a day before it was asked for, and never past the authority's end
pub const LEAF_REFRESH: Duration;   // 1 day: a kept certificate is made again when it has less than this left
pub fn now() -> i64;  pub fn seconds(Duration) -> i64;  pub fn pem(label: &str, der: &[u8]) -> String;   // Unix seconds now; whole seconds, saturating; a PEM block
```

- A host is a name (permitted with everything under it, since a DNS constraint cannot stop short of that), `*.name` (the same) or an address (itself alone). A kind of name none is given of is excluded outright (no address at all, or no name at all). The host given to `answer` and `leaf` is a name made of letters, digits, `-`, `.` and `_`, or an address: anything else is `… is not a name a certificate can carry`.
- `derived` is the same key for the same secret on every start (the certificate is signed afresh each start, with that key, so its bytes differ and a program that trusts one trusts the next); another secret makes another key. `random` is new at every call.
- `answer` keeps the configuration for each host (spelled in lower case, without a trailing dot) until a day before its certificate ends. A failed host keeps nothing.

## `Registry`

`Debug`, `Default`.

```rust
pub fn new() -> Self
```
Creates a new `Registry`.

```rust
pub fn register(&mut self, service: Service)
```
Registers a service in the registry.

```rust
pub fn get(&self, id: &ServiceId) -> Option<&Service>
```
Retrieves a service by its ID.

```rust
pub fn services(&self) -> impl Iterator<Item = &Service>
```
Returns an iterator over all registered services.

```rust
pub fn grant(&mut self, client: ClientId, service: ServiceId, capability: Capability)
```
Records an authorization decision made by the trusted host UI/policy layer.

```rust
pub fn revoke(&mut self, client: &ClientId, service: &ServiceId, capability: &Capability)
```
Revokes a previously granted authorization.

```rust
pub fn resolve(&self, client: &ClientId, service: &ServiceId, capability: &Capability) -> Option<&Service>
```
Returns the selected service only when it is verified and explicitly authorized.

## `Service`

`#[non_exhaustive]`, `Clone`, `Debug`, `Eq`.

```rust
pub fn new(id: ServiceId, name: impl Into<String>, protocol: impl Into<String>, endpoint: impl Into<String>) -> Self
```
Creates a new `Service` with the given parameters.

```rust
pub fn verified(mut self) -> Self
```
Marks the service as verified. A new `Service` is unverified.

```rust
pub fn id(&self) -> &ServiceId
```
Returns the service ID.

```rust
pub fn name(&self) -> &str
```
Returns the service name.

```rust
pub fn protocol(&self) -> &str
```
Returns the service protocol.

```rust
pub fn endpoint(&self) -> &str
```
Returns the service endpoint.

```rust
pub fn is_verified(&self) -> bool
```
Checks if the service is verified.

## `ServiceId`, `ClientId`, `Capability`

Three text identifiers with the same items, shown for `ServiceId`. They implement `Clone`, `Debug`, `Eq`, `Ord`,
`Display`, `Hash`, `AsRef<str>`, `Borrow<str>` and `From<&str>`; all are `Send + Sync`.

```rust
pub fn new(id: impl Into<String>) -> Self
```
Wraps the text as given. It validates nothing: what an identifier means is the host integration's.

```rust
pub fn as_str(&self) -> &str
```
Returns the text.

## Gotchas

- `resolve` returns `None` for an unverified service even with a grant, and for a verified service with no grant.
- Registering a service again under the same id replaces it, including its verified state.
- `verified()` is only for a trusted host integration after it has proven identity.
- The registry is in memory.

## `model_gateway` (`canoa::gateway`, feature `gateway`)

A model that runs on this computer, served to an agent the way a cloud endpoint is. A library offers it beside the `account_provider` that makes accounts of the kind it serves.

```rust
pub const KIND: &str = "model_gateway";
#[non_exhaustive] pub struct GatewayInfo { pub kind: String, pub vendor: String, pub table: Option<String> }   // the account kind it serves; the vendor of what runs the model (AGENTS_ACCOUNT_PROVIDER); the table of canoa.cfg handed to `open` each time
impl GatewayInfo { pub fn new(kind, vendor) -> Self; }
#[non_exhaustive] pub struct GatewayRequest { pub account: String, pub settings: Value, pub table: Value, pub home: Option<String>, pub helper: Vec<String> }   // settings and table: `guatiao::Value` objects; home: the host's home folder; helper: the program and arguments that start the host's own helper command (empty: none)
impl GatewayRequest { pub fn new(account) -> Self; }
pub trait ModelGateway {   // kind `model_gateway`
    fn describe(&self) -> Result<GatewayInfo, ProviderError>;   // the same on every call, with nothing run
    fn open(&self, request: GatewayRequest, spawner: Object<dyn ProcessSpawner>, reach: &dyn HostReach) -> Result<Object<dyn GatewayLease>, ProviderError>;   // a bearer on the gateway of request.account, started when no session holds one; the refusal says what the person can act on
}
pub trait GatewayLease {   // object kind `gateway_lease`; destroying it ends the session's access, and the last one for an account ends its gateway
    fn address(&self) -> Result<String, ProviderError>;   // http://127.0.0.1:PORT, no path
    fn bearer(&self) -> Result<String, ProviderError>;    // good for this session alone, and for a program of this user
    fn models(&self) -> Result<ModelListing, ProviderError>;   // the models the gateway could serve, as an account provider lists an account's, the one the account serves marked `is_default`; `ModelListing::unknown(reason)` when it cannot list
}
```

## `canoa::loopback` (feature `loopback`)

The loopback HTTP server behind what the host gives an agent (its tools over MCP, a model's API): one request a connection, a request served only when its connection comes from a process of this user (checked where the kernel can say: Linux), with a bearer minted for one session, a `Host` that names this socket and no `Origin`.

```rust
pub trait Service { type Caller: Caller; const NAME: &'static str; const MAX_PER_CALLER: usize; const WATCHES_CLIENT: bool = false; const EVENTS_AFTER: Duration = 10 s; const PROGRESS_EVERY: Duration = 15 s; fn caller(&self, token: &str) -> Option<Arc<Self::Caller>>; fn body_limit(&self) -> usize; fn route(&self, method: &str, path: &str) -> Route; fn respond(self: &Arc<Self>, caller: &Arc<Self::Caller>, request: &Request<'_>) -> Reply; /* answer: a JSON message, for the default respond */ }
pub trait Caller { fn calls(&self) -> &AtomicUsize; }
pub enum Route { Serve, NotFound, Method(&'static str) }
pub struct Request<'a> { pub method, pub path, pub body, pub closed: &'a Closed }   // closed.on_close(hook): runs when the client hangs up (WATCHES_CLIENT)
pub enum Reply { Answer(Answer), Whole { code, reason, headers, body }, Stream { headers, run: Streaming }, Noted { answer, written } }
pub enum Answer { Json(Value), Accepted, Unavailable }
pub struct Listener;   // Listener::start(&service) -> io::Result<Listener>; .addr(); stopped when dropped
pub fn digest(token: &str) -> [u8; 32];   // the key a table of bearers uses: a token is never kept
pub fn ours(peer: SocketAddr, local: SocketAddr) -> bool;
```

A `tools/call` of a client whose `Accept` names `text/event-stream`, still unanswered after `EVENTS_AFTER`, is answered as that stream: `notifications/progress` every `PROGRESS_EVERY` for the call's `_meta.progressToken` (a comment line with none), then the answer as the last `data:` event. A `respond` that returns `Reply::Stream` or `Reply::Whole` keeps its own shape only when it returns before that. A `Reply::Noted` whose client has hung up is told `written(false)` and nothing is written.

## `store_extension` (`canoa::store::extension`, feature `store`)

A Guatiao kind that adds types to the Store: `describe() -> ExtensionInfo { title, publisher, types: Vec<ExtensionType { id, title, icon?, stores, catalogs?: CatalogWords { noun, plural, lists, format?, defaults } }> }`. A type that gives `catalogs` words reads catalogs (the catalogs its extension registers, below under "Catalog formats", are its defaults): Store settings lists `[store.<id>.catalogs]` for it and offers the `catalog_generator` providers that serve it. `stores` names `program_store` providers the same library offers; the host lists and installs them as any store. `models` names the `model_store` provider the same library offers that lists the models the type's programs run (below); the Store then lists them on its Models page (the programs of every type are on its Programs page). `ExtensionType::problem` says why an id, title or icon is refused (`RESERVED_TYPES` are the Store's own, `extensions` among them). `KIND` and `KIND_VERSIONS` name the kind and the versions this host offers, which a catalog's extension names in its `needs`. `icon` is the name of one of the application's icons (an unknown name draws the default), or a picture the extension ships as a `data:image/png;base64,...` or `data:image/webp;base64,...` address of at most `MAX_ICON_TEXT` (64 KiB) characters; the application checks its size and dimensions again before it draws it.

## `model_store` (`canoa::store::models`, feature `store`)

A Guatiao kind for the models a Store type lists, moved and set up by the library that knows them. The host and the application name no model: a type's `ExtensionType::models` names the provider, and a build without the library lists none. Every method is required, synchronous and handed the host's `spawner` (the person's own reach: `spawn` starts a program as the person, `read_file` reads any absolute path, nothing is written), which the provider destroys.

```rust
#[guatiao::kind(name = "model_store")]
pub trait ModelStore: Send + Sync {
    fn describe(&self) -> Result<ModelStoreInfo, ProviderError>;
    fn list(&self, query: ModelQuery, spawner: Object<dyn ProcessSpawner>, reach: &dyn HostReach) -> Result<ModelList, ProviderError>;
    fn act(&self, request: ModelAct, spawner: Object<dyn ProcessSpawner>, reach: &dyn HostReach) -> Result<ModelActed, ProviderError>;
    fn keep(&self, request: ModelKeep, spawner: Object<dyn ProcessSpawner>, reach: &dyn HostReach) -> Result<ModelKept, ProviderError>;
    fn service(&self, query: ServiceQuery, spawner: Object<dyn ProcessSpawner>, reach: &dyn HostReach) -> Result<ServiceReport, ProviderError>;
}
pub const KIND: &str = "model_store";   pub const RESERVED_TABLES: [&str; 29] = [...];   pub const MOST_OUTPUT: usize = 8 MiB;
// Every model is #[non_exhaustive] with `new` (or Default) and public fields; `include/canoa.model_store.{kinds,schemas}.json` describe them.
pub struct ModelStoreInfo { pub title, pub catalog, pub publisher, pub missing: String, pub settings: Option<ModelSettings>, pub speech: Option<SpeechService>, pub voice: Option<String>, pub endpoints: Vec<String> }   // new(title, catalog, publisher, missing); problem()
pub struct ModelSettings { pub table: String, pub help: Option<String>, pub schema: Value, pub form: Option<Value> }   // asking::<S: Schema + Screen>(table)
pub struct SpeechService { pub title, pub summary: String, pub license: Option<String>, pub location, pub route: String, pub local_file: bool, pub command: bool, pub provider: Option<String> }   // new(title, summary, location, route) for a server; program(title, summary, location) for a program run for each recording; in_process(title, summary, location, provider) for a `speech_provider` of the library that transcribes inside the host (ready when `ServiceReport::settings` is set; the host writes that provider with those settings)
pub struct ModelQuery { pub program: Option<String>, pub home: Option<String>, pub folder: Option<String> }   // `folder`: where the host keeps the models installed on their own
pub struct ModelFile { pub uri: String, pub file: String, pub bytes: Option<u64>, pub sha256: String }   // new(uri, file, bytes, sha256); `file` is a plain relative path in that folder
pub const STEP_FETCH_FILES: &str = "fetch_files";   pub const STEP_DELETE_FILES: &str = "delete_files";   // the two steps of a RowAction the host does itself
pub struct ModelList { pub models: Vec<ModelRow>, pub unavailable: Option<String> }
pub struct ModelRow { pub id: String, pub by: Option<String>, pub summary: String, pub tags: Vec<String>, pub on: bool, pub state: Option<String>,
    pub facts: Vec<Fact>, pub actions: Vec<RowAction>, pub sections: Vec<Section>, pub speech: Option<SpeechUse>, pub engines: Vec<RowEngine>, pub files: Vec<ModelFile>,
    pub builds: Vec<ModelBuild> }   // new(id, summary)
pub struct ModelBuild { pub id: String, pub label: String, pub summary: String, pub installed: bool, pub state: Option<String>, pub facts: Vec<Fact>,
    pub actions: Vec<RowAction>, pub sections: Vec<Section>, pub speech: Option<SpeechUse> }   // new(id, label, summary): one build of a model for some hardware
pub struct RowEngine { pub id, pub label, pub state: String, pub variants: Vec<RowVariant> }   // a pill on the tile: `state` is `installed` or `available`; new(id, label, installed)
pub struct RowVariant { pub id, pub label: String, pub detail: Option<String> }   // a form the install writes an engine's file in, picked in the install dialog
pub struct RowAction { pub title, pub confirm, pub label: String, pub steps: Vec<String>, pub removes: bool }   // new(title, confirm, label, steps); .removing()
pub struct Section { pub title: String, pub facts: Vec<Fact>, pub paragraphs: Vec<String>, pub settings: bool }
pub struct Fact { pub label, pub value: String }   pub struct SpeechUse { pub text: String, pub caution: Option<String> }
pub struct ModelAct { pub program: Option<String>, pub home: Option<String>, pub model: String, pub action: String, pub folder: Option<String>, pub options: BTreeMap<String, String> }   // `folder`: the models folder the row's files are in; `options`: each engine's id to the variant the person picked, empty when the row offered no choice   pub struct ModelActed { pub note: Option<String> }
pub struct ModelKeep { pub home: Option<String>, pub model: String, pub values: Map }   pub struct ModelKept { pub values: Map, pub note: Option<String> }   // `ModelKeep::settings::<S>()` reads the values as the settings struct the type's `ModelSettings` was made from; `ModelKept::of(&settings, note)` writes one; `members_of(&S) -> Map` and `read_members::<S>(&Map)` are the two halves
pub struct ServiceQuery { pub home: Option<String>, pub program: Option<String>, pub folder: Option<String>, pub model: Option<String>, pub models: bool }   pub struct ServiceReport { pub address: Option<String>, pub models: Vec<ServedModel>, pub unavailable: Option<String>, pub command: Option<SpeechRun>, pub voice: Option<Map>, pub settings: Option<Map>, pub provider: Option<String> }   // `with_voice(&S)` and `with_settings(&S)` write the other provider's settings struct as the members its schema accepts; `provider`: the `speech_provider` the settings are for, when it is not `SpeechService::provider` (a service several engines run a model on)
pub struct SpeechRun { pub program: String, pub args: Vec<String>, pub input: String, pub model: String }   // new(program, args, input, model)
pub struct Finished { pub code: Option<i64>, pub out: String, pub err: String }
pub fn run(spawner: &Object<dyn ProcessSpawner>, program: &str, args: &[String], limit: Duration) -> Result<Finished, ProviderError>;   // to its end, or killed with its tree at `limit` (GONE, the message ends with the program's last words); `last_words(text, most) -> String` is the end of text without terminal escapes or blank lines, cut to `most` characters with a leading `…`
```

- `describe`: the same on every call, with nothing run. `title` names the page in the plural, `catalog` is what its filter calls the rows' source and `publisher` who they are by when a row names no one; `missing` is the page's words when the program is not found. `settings` is what a row keeps: a guatiao schema of an object and an optional guatiao-intake form (see "The form a provider asks for"), drawn by the application's one renderer, and `table`, the table of canoa.cfg that is the library's own (1 to 32 of `a-z`, `0-9`, `_`, none of `RESERVED_TABLES`); the host writes a row's values to `[<table>.models."<id>"]`, which the library may read back (a gateway's `GatewayInfo::table`). `speech` says the type's service can be the person's speech-to-text, in one of two ways. A server: `route` is the path below its address that takes a recording and `local_file` that the recording is written to a file on this computer and its name posted. A program (`command`, made with `SpeechService::program`; `route` empty): run once for each recording, installed through the type's first `program_store` with the model chosen as that store's channel. `ModelStoreInfo::problem` says why a store is refused.
- `list`: the rows now, never changing anything. `query.program` is the program the type's `program_store`s found (the host's own verified copy first, then the first copy found on the computer), none when there is none, which the provider answers as `unavailable`; `query.home` is the person's home. A row's `actions` are what it can do, `+` doing the first that is not a removal: its confirmation (`title`, `confirm`, the button's `label`) and the `steps` the host's `store/model` is asked for in order. Two steps are the host's own and never reach `act`: `fetch_files` (`STEP_FETCH_FILES`) fetches the row's `files` into `query.folder`, each from an endpoint of the type's first `program_store` and checked against its SHA-256, so that all are kept or none, and is refused, naming the program to install, while the type's program is not on the host; `delete_files` (`STEP_DELETE_FILES`) takes those files out again. A row installed in the folder lists itself `on` and offers `delete_files`; a model that came with the program (in the copy's own folder) is `on` and offers neither. A `Section` with `settings` draws the form of the type's settings after its paragraphs. An action with `removes` set takes the model away: the application offers it as Remove beside an installed model, never as `+`. A row with `builds` is one model whose builds (a CPU, a GPU or an NPU build) are inside it: each has its own name (the host's `store/model` and `store/model_setting` take it as `model`), state, actions, sections and speech, and the host adds the `values` canoa.cfg keeps under its name; the row's own `actions` act on the model as a whole and its program picks the build. A row with no `files` is fetched and kept by its program, and the host shows it as not verified. A row with `speech` may be made the person's speech-to-text. A refusal is in the program's own words.
- `act`: one action of a row to its end, through `spawner` (`run` does it, with a limit): `BAD_VALUE` for a name or an action that is none, the program's refusal as it said it.
- `keep`: settles a row's values (`values` are the members of the schema, already checked against it, a member left empty absent) and answers what the host writes, no member at all taking the row's settings away; a library holds a number to what its model allows and says so in `note`.
- `service`: where the service that runs the models is now: `address` when it is up, and with `query.models` the models that can transcribe; `unavailable` says in the offer's words why a recording cannot be taken. For a program, `query.program` is the launch path of the host's own copy (none when the host has none) and the answer's `command` says how to run that copy (`SpeechRun`: the program, its arguments with `{language_code|auto}` and `{vocabulary}` for the speech command provider to fill, how the audio reaches it, and the model the copy runs); the host writes it as the person's `speech_command` provider. A store whose program reads text aloud names, in `describe().voice`, the id of the `speech_output` provider of its library that speaks with it, and `service` answers that provider's settings in `voice` (none, with `unavailable`, when there is no copy); the host offers the type's voices under the type's id, built from them, and never writes them to canoa.cfg.

## Catalog formats and what generators share (`canoa::store::catalog`, `canoa::store::feed`, feature `store`)

The formats a catalog generator (or a document source) answers with for a type that lists models or programs (`canoa::store::catalog`): `MODELS_FORMAT` (`canoa.models/1`: `items[{ id, label, by?, tags, license?, facts[{ label, value }], files[{ uri, file?, bytes?, check?, derived? }], engines?[{ id, label?, files[], make?, variants?[{ id, label?, detail? }] }] }]`) and `RELEASES_FORMAT` (`canoa.releases/1`: `channels`, `releases[{ version, channels, notices, platforms{ "<os>-<arch>": { launch?, parts[{ uri, path, executable?, check? }] } } }]`, `signed?`). The documents are read and written through derived structs (`FromValue`, `ToValue`), the same ones for both directions; `ItemEngine` and `EngineVariant` are themselves the wire form of an engine. A `check` is one of `{sha256}`, `{sha512}`, `{md5}`, `{git_blob}` (accepted only at a URI that names a full 40-digit commit) or `{unverified: why}`: the digest the publisher states, named by its algorithm, with no algorithm ranked or refused. A file's `uri` is any URI whose scheme a content source serves (`https://...` for a publisher's own address, `hf://...` for an extension's scheme): the host downloads it through that scheme, and the item's place must be at one of the type's `endpoints` (a prefix of any scheme). `parse_models` and `parse_releases` read them, `MODELS_SCHEMA` and `RELEASES_SCHEMA` are their JSON Schemas (`include/canoa.models.schema.json`, `include/canoa.releases.schema.json`), and `CatalogFile::verified_with()`, `ModelItem::verified_with()` and `verified_with(files)` name the algorithm a file's digest is made with (`"SHA-256"`, `"SHA-512"`, `"MD5"`, `"git blob id"`; several joined by `, `), or none when a file has none, which is offered all the same, as not verified. An item's `engines` are the ways it runs, each a pill on its tile (`ItemEngine`, `EngineVariant`): `files` are what the engine reads in the item's folder (installed once all are there, available until then), and a file no download of the item supplies is one the action `make` writes: the install asks the type's `model_store` for it after the download (`ModelAct::folder`, and `options` with the variant picked), and removing the row takes it away.

A generator that reads a publisher's releases is written with what `canoa::store::feed` holds (feature `store`): `text_or(value, default)` (an address with no trailing `/`, or the default when empty), `content_json(host, uri)` (a JSON document read through the `content_host`, feature `content`), `platform_key(os, arch)` (`<os>-<arch>`, the key a catalog's platforms use), `MEASURED` (windows and linux on x86_64 and aarch64), `compare_versions`; `GithubFeed { repo, listed, releases, platforms, file }` with `GithubSettings { repo }` turns a repository's release listing into a catalog, newest first, the newest the `stable` channel, each file checked by the SHA-256 GitHub lists for it, a release none of whose files has a digest left out and said in a notice on the one offered instead (`catalog_of(&listing)` for a listing already read, `published_by_tag` for the usual tag rule); `FixedReleases(text).object()` is an `InstallTools` whose only answer is a releases document, for the test of a recipe. `ModelsCatalog::to_json` and `ReleasesCatalog::to_json` write a parsed catalog back as a document (`ModelItem::new`, `CatalogFile::new(..).sized(..).checked(..)`, `Release::new`, ...), and `wildcard(pattern, name)` is the `*` matcher sources share. A release catalog's `signed` names who signed what it was made from.

`canoa::store::openpgp` (feature `store`) checks a publisher's signature with a key the extension ships: `verify_detached(keys: &[&str], data, armored_signature) -> Result<Signer, String>`, `verify_cleartext(keys, message) -> Result<(Signer, String), String>` (the text the signature covers, as `\n` lines) and `fingerprints(keys)`, where `keys` are armored public key blocks, a block holding several keys counting as each. `Signer { fingerprint, key_id }` is upper-case hexadecimal. It reads version 4 RSA and Ed25519 keys and signatures by SHA-256, SHA-384 and SHA-512 of a document or of text; a key's expiry and revocation are not weighed, since the extension ships the list of keys it trusts. A generator whose answer is signed refuses the whole catalog when the signature fails or is by a key the entry's `keys` do not name.

A type or a program store registers its catalogs in `CatalogWords { noun, plural, lists, format?, defaults }`, on `ExtensionType.catalogs` or `StoreInfo.catalogs`. `DefaultCatalog::new(label, source)` is the document at a URI; `DefaultCatalog::generated(label, generator, source)` is a URI and its generator. `with_fields` sets the generator's settings as a JSON object. A person can replace or disable a default by its label in canoa.cfg. A default may carry a pin and the catalog's text as of that pin (`pinned`).

## `program_store` (`canoa::store`, feature `store`)

A Guatiao kind, not ACP: a provider that knows one program (where its copies are, what is newest, how it installs). Needs
`coqui-acp-api`'s `ProcessSpawner`, `Environment`, `Secret`, `LoginForm` and `LoginAnswer`. The files an outside library is built
against: `include/canoa.store.kinds.json` (the three kinds and the two spawner kinds they name) and `include/canoa.store.schemas.json`
(every model), both checked current by `tests/store_kinds.rs`, and the SDKs' typed classes (`bindings/python/canoa-sdk`, `bindings/js/canoa-sdk`), written from every `include/canoa.*.kinds.json`.

```rust
#[guatiao::kind(name = "program_store")]
pub trait ProgramStore: Send + Sync {
    fn describe(&self) -> Result<StoreInfo, ProviderError>;
    fn program(&self, query: ProgramQuery, spawner: Object<dyn ProcessSpawner>, tools: Object<dyn InstallTools>, reach: &dyn HostReach) -> Result<ProgramReport, ProviderError>;
    fn latest(&self, query: LatestQuery, tools: Object<dyn InstallTools>, reach: &dyn HostReach) -> Result<LatestReport, ProviderError>;
    fn plan(&self, request: PlanRequest, tools: Object<dyn InstallTools>, reach: &dyn HostReach) -> Result<InstallPlan, ProviderError>;
    fn apply(&self, request: ApplyRequest, spawner: Object<dyn ProcessSpawner>, tools: Object<dyn InstallTools>, prompter: Object<dyn InstallPrompter>, reach: &dyn HostReach) -> Result<ApplyOutcome, ProviderError>;
}
```

Every method is required and synchronous. Every object a method is handed is the store's, and it destroys each, even when it refuses.
`UNSUPPORTED` always carries its reason.

- `describe`: cheap, the same on every call. `StoreInfo.program` is the folder name (`[a-z0-9-]{1,64}`, `is_program_name`); `endpoints`
  are the `https` origins the host lets a download or a redirect reach; `services` are the `https` places the program itself reaches
  while it runs (a package registry), which the host asks the system's proxy about for the programs it starts and no download may
  reach; `sources: Vec<Source { uri, platform: Option<Platform> }>` (`Source::new(uri)`, none by default) are addresses, each within
  `endpoints`, that the host asks for their first byte to say whether an install's download answers (`store/source_check`): a store
  that declares none has the host ask for the files of the plan an install would be; `serves` names the `acp_harness` provider ids and the
  settings (`when`) that select the program. `summary` is a sentence for the page that opens it; `icon` names one of the glyphs the
  application draws, `STORE_GLYPHS` (`nodes`, `indent`, `crucible`, `brackets`, `chip`, `branch`, `prompt`, `speaker`: plain pictures that suggest what a runtime is
  for, none a project's logo), and an unknown name or none draws the generic icon; `commands` are the names the host's copy puts on the
  `PATH` of what the host starts, which is how the application finds the agents and MCP servers that use it (none for a program that is
  on no `PATH`).
- `program`: every copy it can find, the host's own (`query.managed`) first. With `probe` false it spawns nothing and opens no
  connection; with it true it may run each absolute copy's version flag through `spawner`, within `PROBE_TIMEOUT_MS`. Never a
  network call.
- `latest`: from the program's catalogs, through `tools.releases` (or `tools.fetch_text` for a store that reads its own publisher). A failure is `known: false` with `unknown_because`, never "current". A caveat the person should read beside a known version (a newer release the store cannot install) is `note`.
- `plan`: what `apply` would do, before anything is written: every `Download` with its `Check`, every program it runs (`steps`), every
  change outside the host's folder (`changes`, kinds `USER_PATH`, `PROFILE_FILE`, `REGISTRY`, `PATH`, `STATE_DIR`, ...), and an
  opaque `token`. An update to the version already current is a plan with `version == from_version` and nothing in it, never a
  refusal. Install and update carry a version.
- `apply`: carries the plan out in `request.staging` (empty, the host's, and `spawner`'s private directory) and nowhere else. It reads the
  version back by running the staged program, never from an installer's exit status. `BAD_VALUE "plan changed"` when a fact the plan
  rests on has moved. On cancel (`prompter.cancelled()` or a call answering `GONE`) or at `timeout_ms` it kills its whole process
  tree and answers `GONE` within two seconds. It never switches versions: the host does.
- Never: a `.cmd`, `.bat` or `.ps1` started directly; a relative program; a working directory outside `staging`; a credential variable
  passed on; a second fetch of a URL as `Unverified` after a mismatch; a write outside `staging`.

`InstallTools` (the host implements it): `find` (names on the absolute `PATH` entries and `dirs`; never `.`), `releases` (the text of one
`canoa.releases/1` document: the catalogs `StoreInfo::catalogs` registers for the program's scope, read through their sources and merged,
the first catalog that names a channel or lists a version winning; `UNSUPPORTED` for a store with no catalogs, the reason when none could
be read), `fetch_text(uri, max_bytes)`, `fetch` (`FetchRequest { uri, path, check, max_bytes, executable }`; the URI is obtained through the host's content registry, so an extension's scheme serves a download as it serves a catalog, and a file whose item states no digest is held to one that the provider of an unchanging URI states; checked as written by `Check::{Sha256, Sha512, Md5, GitBlob}`, a git blob id being the SHA-1 of `blob <size>`, a NUL and
the file, believed only at an address that names the commit; a mismatch deletes the file and answers `BAD_VALUE checksum mismatch`; executable only after the check),
`unpack` (`zip`, `tar`, `tar.gz`; refuses absolute paths, `..`, drive and device names, links unless `skip_links`, and over `max_files`
or `max_bytes`). `InstallPrompter`: `say`, `progress`, `ask`, `cancelled`.

What a host sends refuses a key it does not declare; an answer is read leniently. `StoreSettings { channel, version }` is the
instance's configuration. Constructors: every `#[non_exhaustive]` model has `new`, and fields are set after.

### `canoa::store::recipe` (feature `store`)

What a crate that packages one agent implements and uses; the host's engine runs it. Each item is public at this path only. The kind's
own models (`StoreInfo`, `Download`, `Launch`, ...) stay in `canoa::store`.

```rust
pub trait Recipe: Send + Sync + 'static {
    // required
    fn info(&self) -> StoreInfo;                       // who the program is
    fn names(&self) -> &'static [&'static str];        // file names to look for; `.exe` is tried too on Windows
    fn dirs(&self) -> &'static [&'static str];         // places beside PATH where a publisher's installer puts it
    fn version_args(&self) -> &'static [&'static str]; // arguments that make it print its version
    fn parse_version(&self, line: &str) -> Option<String>;
    fn classify(&self, path: &str) -> (&'static str, Updatable);   // a MANAGER_* and who can update the copy
    fn launch_environment(&self) -> BTreeMap<String, String>;      // variables that turn its own updater off; never a credential
    // provided
    fn latest(&self, channel: Option<&str>, tools: &Object<dyn InstallTools>) -> LatestReport;     // the channel's version in `tools.releases()` (`catalog_latest`); the store's first channel when none is named
    fn release(&self, version: Option<&str>, channel: Option<&str>, platform: &Platform,
               tools: &Object<dyn InstallTools>) -> Result<Release, ProviderError>;  // `catalog_release`, then `adjust`; a version must be one a catalog lists, and the newest release that has no file for the platform is skipped for the next that has one, with a notice
    fn adjust(&self, release: Release, platform: &Platform) -> Result<Release, ProviderError> { Ok(release) }  // what a catalog cannot say: each part's unpack step and path, where the program starts, notices and steps
    fn self_updates(&self) -> bool { false }
    fn launch(&self, path: &str, staging: &str, release: &Release) -> Launch;  // default: `Launch::new(path)`, `executable_settings(path)`, `launch_environment()`
    fn version_command(&self, path: &str, staging: &str, release: &Release) -> (String, Vec<String>);  // default: `(path, version_args)`
    fn channel_held(&self, dir: &str) -> Option<String> { None }  // the channel the copy installed in `dir` was installed on, from what it holds, so an update that names no channel keeps it
    fn channel_of(&self, plan: &InstallPlan) -> Option<String> { None }  // the channel a confirmed plan was made for, when it changes the files but not the version (a model); the engine plans again with it at apply
    fn finish(&self, finish: &Finish<'_>) -> Result<(), ProviderError> { Ok(()) } // the step after the files are placed
}
pub struct Release { pub version: String, pub parts: Vec<Part>, pub launch: String, pub steps: Vec<String>,
                     pub notices: Vec<String>, pub facts: BTreeMap<String, String>, pub changes: Vec<Change> }  // #[non_exhaustive]
impl Release { pub fn new(version: impl Into<String>, launch: impl Into<String>, parts: Vec<Part>) -> Self }
pub struct Part { pub download: Download, pub path: String, pub unpack: Option<UnpackStep>, pub executable: bool }  // #[non_exhaustive]
impl Part { pub fn new(download: Download, path: impl Into<String>) -> Self; pub const fn executable(self) -> Self; pub fn unpacked(self, step: UnpackStep) -> Self }
pub struct UnpackStep { pub format: &'static str, pub into: String, pub strip: u32, pub skip_links: bool, pub rename: Option<String> }  // #[non_exhaustive]; format is `zip`, `tar` or `tar.gz`
impl UnpackStep { pub fn new(format: &'static str, into: impl Into<String>, strip: u32, skip_links: bool) -> Self }
pub struct Finish<'a> { pub staging: &'a str, pub release: &'a Release, pub run: &'a dyn StepRunner, pub tools: &'a Object<dyn InstallTools> }  // #[non_exhaustive]
pub trait StepRunner { fn exec(&self, program: &str, args: &[&str], extra: &[(&str, &str)]) -> Result<Output, ProviderError>; }
pub struct Output { pub code: Option<i64>, pub text: String }  // #[non_exhaustive]; Output::new(code, text)
```

`Release.facts` is what the recipe needs again at `finish` or `version_command`; `changes` is everything the install changes outside the
version's folder (none, for a store that downloads and places). `StepRunner::exec` is the host's runner: it keeps the person's cancel and
the apply's deadline, strips credential variables and ones that steer an install (npm's configuration, Node's options, the ssh agent), and
answers `GONE` (`install cancelled` or `install timed out`) after killing the program's whole tree.

Helpers, free functions of the same module:

```rust
pub fn measured_platforms() -> Vec<Platform>;                     // windows and linux, x86_64 and aarch64: what the stores are measured on, not a gate (`ProgramInfo::platforms` is informational; the recipe's `release` refuses a platform its publisher has no build for)
pub fn serves_when(provider: &str, key: &str, value: &str) -> Serves;   // takes the program when the provider's settings say key = value
pub fn executable_settings(path: &str) -> Value;                  // {"executable": path}, which hands a copy to a harness provider
pub fn get_json(tools: &Object<dyn InstallTools>, url: &str) -> Result<serde_json::Value, ProviderError>;  // fetch_text capped at 4 MiB; INTERNAL when not JSON
pub fn valid_version(version: &str) -> bool;                      // 1 to 64 bytes of ASCII letters, digits and . - _ +
pub fn pinned(version: &str) -> Result<String, ProviderError>;    // the version when valid, else BAD_VALUE
pub fn dotted(line: &str) -> Option<String>;                      // the first word shaped digits.digits.digits... (a valid version), punctuation trimmed
pub fn path_has(path: &str, needle: &str) -> bool;                // contains, ignoring case and the direction of slashes
pub fn spell(value: &str, table: &[(&str, &str)]) -> Option<String>;   // the publisher's spelling from (ours, theirs) pairs
pub const fn exe_suffix(os: &str) -> &'static str;                // ".exe" for exactly "windows", else ""
pub const HOMEBREW_MARKERS: [&str; 3];                            // ["homebrew", "/cellar/", "linuxbrew"]
pub fn classify_by(path: &str, rules: &[(&[&str], &'static str, &str)]) -> (&'static str, Updatable);
pub fn platform_names(program: &str, platform: &Platform, os_table: &[(&str, &str)], arch_table: &[(&str, &str)]) -> Result<(String, String), ProviderError>;
pub fn hex_digest(text: &str, hex_len: usize) -> Option<String>;
pub fn sha256_from_sums(sums: &str, filename: &str) -> Option<String>;
pub fn latest_report(result: Result<String, ProviderError>, channel: Option<&str>) -> LatestReport;
```

## `canoa::content` (feature `content`)

The `content_source` and `catalog_generator` kinds. A **content source** serves URI schemes (`file`, `https`, `data`, `git+https`, and the ones an extension adds) and answers four questions about a URI: `stat`, `list`, `open` and, for a scheme with revisions, `resolve`. It only reads. A catalog is a URI plus an optional **generator** that makes the catalog from what the URI holds; a generator reads through a `content_host` the host lends it, limited to the entry's `source` and the places the generator declares. Models are plain data (`include/canoa.content_source.kinds.json`, `include/canoa.catalog_generator.kinds.json`, `include/canoa.content.schemas.json`, checked current by `tests/content_kinds.rs`).

```rust
pub const SOURCE_KIND: &str = "content_source";
pub const GENERATOR_KIND: &str = "catalog_generator";
pub const HOST_KEYS: [&str; 6];   // source generator pin ttl keys endpoints: no generator's form may use one
#[guatiao::kind(name = "content_source")] pub trait ContentSourceProvider: Send + Sync {
    fn describe(&self) -> Result<ContentInfo, ProviderError>;     // id, title, schemes: [SchemeInfo{name, title, grammar, lists, resolves, ranges}], endpoints
    fn stat(&self, target: Target, reach: &dyn HostReach) -> Result<StatAnswer, ProviderError>;     // Target{uri, person, timeout_ms}
    fn list(&self, request: ListRequest, reach: &dyn HostReach) -> Result<ListAnswer, ProviderError>;   // one page: cursor, max_entries, recursive
    fn open(&self, request: OpenRequest, reach: &dyn HostReach) -> Result<OpenAnswer, ProviderError>;   // Opened{stat, delivery: inline | locator | not_modified, or none for a file longer than `max_inline` whose stat says `ranges`: the host asks again with `range` a part at a time}; a download asks with `max_inline` 1 MiB, and the host fetches a `locator` (`Delivery::at(url)`) itself, so the route, certificate and redirect rules are one for every scheme
    fn resolve(&self, target: Target, reach: &dyn HostReach) -> Result<ResolveAnswer, ProviderError>;   // a branch or tag made a commit: Resolved{uri, revision, immutable}
}
#[guatiao::kind(object, name = "content_host")] pub trait ContentHost: Send + Sync {
    fn stat(&self, uri: &str) -> Result<Stat, ProviderError>;
    fn list(&self, uri: &str, max_entries: u32) -> Result<Listing, ProviderError>;
    fn open_text(&self, uri: &str, max_bytes: u64) -> Result<String, ProviderError>;
    fn open_json(&self, uri: &str, max_bytes: u64) -> Result<String, ProviderError>;
    fn open_bytes(&self, uri: &str, max_bytes: u64) -> Result<Bytes, ProviderError>;
    fn resolve(&self, uri: &str) -> Result<Resolved, ProviderError>;
    fn child(&self, base: &str, name: &str) -> Result<String, ProviderError>;   // appends one path segment and keeps the query
    fn post_json(&self, uri: &str, body: &str, max_bytes: u64) -> Result<String, ProviderError>; // a bounded JSON query with redirects refused
}
#[guatiao::kind(name = "catalog_generator")] pub trait CatalogGeneratorProvider: Send + Sync {
    fn describe(&self) -> Result<GeneratorInfo, ProviderError>;   // id, title, types, source: Required | Optional | Absent, grammar, schema, form, endpoints, keys
    fn generate(&self, request: GenerateRequest, spawner: Object<dyn ProcessSpawner>, host: Object<dyn ContentHost>, reach: &dyn HostReach) -> Result<String, ProviderError>;
}
pub fn scheme_of(uri: &str) -> Option<String>;       // 2 to 32 characters: `C:/x` is a path and a string with no scheme is a path
pub fn holds_password(uri: &str) -> bool;            // user:secret@host: a secret goes in a credential, not in an address
pub fn child(base: &str, name: &str) -> Result<String, String>;   // percent-coded into a URI, before its query; as it is into a plain path
```

`catalog_generator!(Name, id, title, kind, grammar, settings = [Settings], endpoints = [...], keys = [...], generate)` registers a generator with a required source. The function receives `(&str, &GenerateRequest, &Object<dyn ContentHost>)` and returns `Result<String, ProviderError>`. Use `settings = []` when the generator needs no additional values.

- **An expected failure of a remote place is data.** Each answer holds the value or a `Refusal { kind: not_found | denied | rate_limited | bad_reply | too_large | unreachable | timeout | refused_place | changed, why, retry_after_seconds? }`; a protocol failure (`UNSUPPORTED` for a question the scheme cannot answer, `BAD_VALUE`, `INTERNAL`) is the `ProviderError`. `why` names the scheme and the place and holds no credential or query token.
- **`person`** is true for a URI written in canoa.cfg or the app and false for one a catalog document named: `file` refuses the second, and git runs isolated (none of the person's credentials or configuration) for it.
- **A digest in `Stat` is only what the provider knows without reading the file**, as the publisher states it (`provenance` `published`) or as it derived it from the content (`derived`): never another algorithm, never a hash-shaped value.
- **Two providers never serve one scheme.** The host loads the first and lists the second as refused; there is no replace.

With both `content` and `network` enabled, `content::http::Read::new(network, target)` gives native content providers a bounded HTTP metadata client. `get` takes an explicit byte limit and `json` uses `DOCUMENT_BYTES` (8 MiB). Both return a `Refusal` for status, network or body errors and leave redirects to the caller. `next_query` extracts a continuation value from a same-origin, same-path Link header.

## `canoa::config_store` (feature `config-store`)

The `config_store` kind: where the host's configuration lives. canoa.cfg's layers are the host's provider; a service, a database or a policy store is another, and an extension adds one like any other kind. The host and the application never open the file: they read what the store holds and ask it to change a path. Models are plain data (`include/canoa.config_store.kinds.json`, `include/canoa.config_store.schemas.json`).

```rust
pub const KIND: &str = "config_store";
#[guatiao::kind(name = "config_store")] pub trait ConfigStore: Send + Sync {
    fn describe(&self) -> Result<StoreInfo, ProviderError>;         // title, base_dir, name, layers (lowest first); exactly one LayerInfo is `writable`
    fn read(&self, reach: &dyn HostReach) -> Result<Snapshot, ProviderError>;              // revision and each layer's document (a map of tables)
    fn get(&self, key: Key, reach: &dyn HostReach) -> Result<Held, ProviderError>;         // the highest layer's value at a path and that layer's id
    fn change(&self, changes: Changes, reach: &dyn HostReach) -> Result<Changed, ProviderError>; // Op{path, value|None} in the writable layer, all or none
    fn revision(&self, reach: &dyn HostReach) -> Result<String, ProviderError>;            // moves whenever anything in the store does: the change notification
}
```

- **A removal reaches the writable layer only.** A path only a lower layer names is refused (`BAD_VALUE`, naming that layer's label): what a lower layer holds is shown, never silently hidden.
- **`Changes.expect_revision`** makes a write from a stale read fail with `BUSY` (`status::changed`); **`check_only`** answers `Changed.document` (what the writable layer would hold) and writes nothing, which is how a host checks a change before it lets it stand.
- **`MemoryStore`** is a store held in memory (`with_lower` adds a read-only layer); **`contract::check(&store)`** is the behaviour every store meets, which a provider's own tests run.
- **`LayerInfo.role`** (`LayerRole`: `File` by default, `Defaults`, `Enforced`; `as_str()` is `file`, `defaults`, `enforced`) and **`LayerInfo.extension`** say what a layer is to the person's own: an extension's defaults sit below the files and its enforced values above them, both read-only (`LayerInfo::of_extension(id, label, role, extension)`). A host that layers extensions over canoa.cfg refuses a change that touches an enforced path (see `canoa::contribution`).

## `extension_contribution` (`canoa::contribution`, feature `contribution`)

What an extension gives the host besides its providers, as plain data every language can serve: environment variables, settings below and above the person's canoa.cfg, values other providers read, and host services. Implies `config-store` (and so `reach`).

```rust
pub const KIND: &str = "extension_contribution";
#[guatiao::kind(name = "extension_contribution")] pub trait ExtensionContribution: Send + Sync {
    fn describe(&self) -> Result<ContributionInfo, ProviderError>;   // id (the key of `[ext.ID]`, 1-32 of a-z 0-9 _), title; `problem()`
    fn contribute(&self, request: ContributeRequest, reach: &dyn HostReach) -> Result<Contribution, ProviderError>;   // a data call: starts no process that outlives it
}
#[non_exhaustive] pub struct ContributeRequest { pub os: String, pub arch: String, pub settings: Value /* the person's [ext.ID], from the files alone */ }
#[non_exhaustive] pub struct Contribution { pub env: Vec<EnvOp>, pub defaults: Value, pub enforced: Value, pub shared: Value, pub services: Vec<ServiceDecl>, pub daemons: Vec<DaemonDecl>, pub needs: Vec<Need> }   // ::new() holds nothing
#[non_exhaustive] pub struct EnvOp { pub name: String, pub action: EnvAction, pub value: Option<String>, pub secret: Option<String>, pub template: Option<String>, pub scope: Vec<String>, pub places: Vec<String> }       // exactly one of value, secret (a secret id of the host's store) and template (`{secret:ID}`, `{port}`) unless `Remove`; ::new(name, action, value), ::from_secret, ::from_template, `scoped(&[..])`, `problem()`, `applies(surface)`; `Debug` leaves the value out
pub enum EnvAction { Set, SetDefault, Prepend, Append, Remove }
#[non_exhaustive] pub struct ServiceDecl { pub name: String, pub kind: String, pub provider: String, pub title: Option<String> }   // name 1-64 of a-z 0-9 _ . -; ::new(name, kind, provider), `problem()`
#[non_exhaustive] pub struct DaemonDecl { pub name: String, pub provider: String /* a `host_daemon` of this library */, pub title: Option<String>, pub needs: Vec<Need>, pub required: bool }   // ::new(name, provider), `.needing(need)`, `.required()`, `problem()`
```

- **`scope`** of an operation is a list of `all`, `agents`, `harness:ID` (the AOS harness id) and `reach` (processes a script starts through `host_reach`); none given is `all`. **`places`** is `here`, an environment's name or `*`; none given is `here`, so a Windows path never lands on a remote Linux environment. `Surface` (`Program`, `Agent { harness }`, `Reach { place }`, `Environment { place }`: a program the host starts for itself in an environment, which only scope `all` covers) is where an environment is made.
- **`apply_env(groups, surface, windows, base)`** is the rule every host applies: `Set` replaces, `SetDefault` sets only where `base` (the process's own environment) and the operations before it set nothing, `Prepend` and `Append` read the value as a path list (`;` where `windows`, else `:`) and add an entry once, `Remove` unsets, and names compare without regard to case on Windows. Each extension's `Applied` holds the whole variable after the operations up to its own, so a later extension's `prepend` goes in front of an earlier one's.
- **`shared`** is kept under `[ext.ID]` in the extension's defaults layer. `defaults` and `enforced` are maps of tables merged like a canoa.cfg layer. **`strip_protected(&mut doc)`** takes out provider selection (`host.extensions`, `host.providers`, `host.disabled`), overlay extension allowances and sources (`host.allow_extensions`, `host.overlay_python`), and an entry's code origin keys (`library`, `source`, `source_settings`, `import_search`). It returns the paths it took out. **`enforced_paths(doc)`** lists the paths a layer fixes (every value that is not a table) and **`conflicts(path, fixed)`** the one a change at `path` is on, under or above.
- **Templates**: `render(text, port, &mut secret_lookup)` fills `{port}` (left as written when no port is known) and each `{secret:ID}` (`Err(id)` names the first one the lookup lacks) and leaves other braces; `secret_ids(text)` lists the ids a template names; `fill_port(&mut json, port)` fills `{port}` in every text of a document. A secret is read by the host when a process starts, never held in a layer, a document, a log or a report.
- A description is `include/canoa.contribution.kinds.json` and `.schemas.json`, checked by `tests/script_kinds.rs`.

## `host_daemon` (`canoa::host_daemon`, feature `contribution`) and `Need` (`canoa::setup`)

A process an extension has the host run for as long as it runs. The host runs and supervises it (started after the libraries load and its needs are met, its own process group or job object, restarted by backoff, ended with the host); what the plan `publishes` is a dynamic layer in force while the process is ready. A program that wants to end with the host reads its standard input, which the host never writes and closes when it stops or dies.

```rust
pub const KIND: &str = "host_daemon";
#[guatiao::kind(name = "host_daemon")] pub trait HostDaemon: Send + Sync {
    fn plan(&self, request: DaemonRequest, reach: &dyn HostReach) -> Result<DaemonPlan, ProviderError>;   // asked at every start; a data call
}
#[non_exhaustive] pub struct DaemonRequest { pub name: String, pub os: String, pub arch: String, pub settings: Value /* the person's [ext.ID], from the files */ }
#[non_exhaustive] pub struct DaemonPlan { pub program: String, pub args: Vec<String>, pub env: Vec<EnvOp>, pub secret_files: Vec<SecretFile> /* secrets handed over as private files, the variable holding the path */, pub working_dir: Option<String>, pub ready: Ready, pub restart: Restart, pub stop_seconds: u64 /* 0: 5 */, pub generate: Vec<String> /* secret ids the host makes at random once */, pub publishes: Contribution }   // ::new(program), `problem()`
#[non_exhaustive] pub struct Ready { pub probe: Probe /* Immediately | Tcp | Line | Http */, pub port: Option<u16>, pub line: Option<String> /* `listening on 127.0.0.1:{port}` */, pub path: Option<String>, pub timeout_seconds: u64 /* 0: 10 */ }   // ::immediately(), ::tcp(port), ::line(text), ::http(port, path)
#[non_exhaustive] pub struct SecretFile { pub variable: String, pub secret: String }   // ::new(variable, secret), `problem()`: before it starts the process the host writes the secret's content to a file only the person can read, sets `variable` to its path, and removes the file when the process has ended; for what a variable cannot hold (a variable is limited to 128 KiB on Linux and 32 KiB on Windows)
#[non_exhaustive] pub struct Restart { pub on_failure: bool, pub backoff_ms: Vec<u64> /* none: 1000, 2000, 5000, 10000, 30000, 60000; the last repeats */, pub max: Option<u32> }   // ::standard(), `.by(&[ms], max)`, `wait_ms(failures)`
pub fn port_in(pattern: &str, line: &str) -> Option<u16>;   // the port a line announces, as `Ready::line` says it
#[non_exhaustive] pub struct Need { pub id: String, pub title: String, pub detail: Option<String>, pub kind: NeedKind /* Setting | Secret | Unlock | SignIn | Route */, pub target: String /* a canoa.cfg key, a secret id, the name of a locked secret store, or an account id, or a network route's name */, pub blocks: Vec<String> /* what stays stopped: `daemon:EXT/NAME`, `service:mail` */, pub required: bool, pub schema: Option<Value>, pub form: Option<Value> /* what the value asks for, a guatiao schema and a guatiao-intake form */ }   // ToValue, FromValue, Schema, PartialEq; ::secret(id, title, secret), ::setting(id, title, path), ::unlock(id, title, store), ::sign_in(id, title, account), ::route(id, title, route), `.detailed(text)`, `.blocking(what)`, `.required()`, `.asking(schema, form)`, `problem()`
```

- **Needs.** `Contribution::needs` (`Vec<Need>`) is what the extension as a whole needs; a daemon's own are on its `DaemonDecl`. Both are asked every time the contribution is read (so a need follows the settings in the request), and the host decides whether each is met: a `Setting` when canoa.cfg holds a value at `target`, a `Secret` when the host's store holds it, an `Unlock` when the secret store `target` is open, a `SignIn` when the account `target` is signed in, a `Route` when the network route `target` (a table of `[network.routes]`, `system`, `direct` or one a provider finds) is judged by its provider with nothing wrong. The route is judged with `NetworkRoute::check` and never opened, no account is involved, and the action the person is given opens that route's own settings. A need's `schema` and `form` are what the first-start screen, the Setup needed page and `canoa setup` draw, so an extension draws nothing; `Need::asking_file()` (`canoa::setup::FILE_FORMAT`, `"binary"`) gives a secret the schema `{"type": "string", "format": "binary"}`, and the application then offers to pick a file of the person's own device beside the text field, answering with `file` (the bytes in base64) in place of `value`, which the host keeps as the file's text when it is text and as base64 of its bytes when it is not (a script writes the same schema through `schema` of the SDKs' `Need`); `required` says what it blocks cannot run without it (it cannot be left), and `blocks` names what stays stopped. The host composes the need's id with its extension's (`proxy.upstream_password`).
- **`publishes`** is a `Contribution`: `{port}` in any text is the port the process announced, a variable's `template` may hold `{secret:ID}`; its `daemons` and `services` are ignored. A credential the process and the programs share is named in **`generate`**, and reaches the process as a variable whose value is `secret`.
- A description is `include/canoa.host_daemon.kinds.json` and `.schemas.json`, checked by `tests/script_kinds.rs`.

## `canoa::instance_controller` (feature `instance-controller`)

The `instance_controller` kind: how the portal runs one person's host. The machine's service manager is the host's `system` provider; a container engine, a cluster or an extension's own is another, and the portal names none. Models are plain data (`include/canoa.instance_controller.kinds.json`, `include/canoa.instance_controller.schemas.json`).

```rust
pub const KIND: &str = "instance_controller"; pub const KIND_VERSIONS: [&str; 1] = ["1"];
#[guatiao::kind(name = "instance_controller")] pub trait InstanceController: Send + Sync {   // every method is required; a provider with nothing to answer says UNSUPPORTED
    fn describe(&self) -> Result<ControllerInfo, ProviderError>;                  // title, storage modes, what it maps, links; the same every call, nothing run
    fn start(&self, request: Start, reach: &dyn HostReach) -> Result<Started, ProviderError>;            // creates or starts the person's instance; ends well when it runs; Started.link says where
    fn stop(&self, request: Stop, reach: &dyn HostReach) -> Result<(), ProviderError>;                   // ends it; ends well when absent; never removes storage
    fn status(&self, request: StatusOf, reach: &dyn HostReach) -> Result<Status, ProviderError>;         // state, link, the host's activity when readable, storage
    fn list(&self, reach: &dyn HostReach) -> Result<Vec<Listed>, ProviderError>;                         // every instance the controller made, running or not
    fn remove_storage(&self, request: RemoveStorage, reach: &dyn HostReach) -> Result<(), ProviderError>;  // the person's volume; refused while an instance runs; NOT_FOUND when there is none
}
```

- **`Person { key, name, slot, rights }`** names whose instance: `key` is `uid:N` (the sign-in's account id) or `name:NAME`, `slot` is the portal's number for the person and names the instance and its storage, `Person::uid()` reads a `uid:` key. `Storage` is `Persistent` (outlives the instance) or `Instance`; `Link` is `Socket { dir, maker_uid }` (the portal dials sockets in `dir` and turns away any not made by `maker_uid`) or `Tcp { address, port }`.
- **`Status::activity`** is the host's own report (`Activity { busy, idle_ms, reasons }`): whether anything holds the host (a turn, a terminal, a program, a session or service left going, a connection, the keep-awake setting) and for how long nothing has. A provider that cannot read it leaves it `None`, and the portal asks the host. `Activity::to_json` is the object `canoa portal instances` prints; the host answers the portal with the `Activity` guatiao value itself (`canoa_host::portal_link::introduction`).
- **A secret** (`LinkSecret`) is never in `Debug`.
- **Errors**: `unsupported`, `unavailable` (`GONE`), `not_found`, `bad_value`, `internal`, in `canoa::instance_controller`.
- **`MemoryController`** keeps instances in memory (`report` sets the activity a status carries); **`contract::check(&controller, slot, uid)`** is the behaviour every controller meets, which a provider's own tests run against a slot no person has.

## `canoa::status` (any `coqui-acp-api` kind feature)

```rust
pub fn unsupported(why: impl AsRef<str>) -> ProviderError;  // status GUATIAO_ERR_UNSUPPORTED
pub fn unavailable(why: impl AsRef<str>) -> ProviderError;  // status GUATIAO_ERR_GONE
pub fn bad_value(why: impl AsRef<str>) -> ProviderError;    // status GUATIAO_ERR_BAD_VALUE
pub fn internal(why: impl AsRef<str>) -> ProviderError;     // status GUATIAO_ERR_INTERNAL
pub fn changed(why: impl AsRef<str>) -> ProviderError;      // status GUATIAO_ERR_BUSY: what the caller read has changed
```

`canoa::store::engine::Engine<R: Recipe>` is the store that runs a recipe (`describe`, `program`, `latest`, `plan`, `apply`, with the `Run` of `canoa::store::exec` that
starts a program for it, keeps the person's cancel and the deadline, and refuses a credential variable), and `canoa::store_provider!(Name, RecipeType, "id")` makes the
`program_store` provider `Name` of a recipe with `Default`, which a crate offers from its library beside its agent's other providers (the crate names `canoa` and
`coqui-acp-api` as dependencies). `canoa::store::protect` holds the gitignore-syntax lists of places and variables a store's install may not touch (`Protected::protects` for a path of this system, `protects_parts` for one of another given as its names, `anchored` for whether a line is anchored at a root or a home), and `canoa::store::text::hides_text`
says which characters can hide text.

A recipe fetches only through the `InstallTools` it is handed and starts no process of its own: a test in `canoa-host` scans every crate that holds a recipe for `std::process::Command`.

## `canoa::preset::SourcePreset`

`#[non_exhaustive]`, `Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`. How the host starts one coding agent it knows about when canoa.cfg does not name it. Not behind a feature.

```rust
pub struct SourcePreset { pub name: &'static str, pub agent: &'static str, pub harness: Option<&'static str>, pub program: &'static str,
    pub args: &'static [&'static str], pub requires: &'static [&'static str], pub search: InstallDirs,
    pub usage: Option<&'static str>, pub managed: Option<&'static str>, pub context: ContextDelivery, pub own_tools: bool }
impl SourcePreset {
    pub const fn new(name: &'static str, program: &'static str) -> Self;   // no harness, no arguments, nothing else
    pub const fn harness(self, harness: &'static str) -> Self;             // the id of an `acp_harness` provider the host runs in process
    pub const fn agent(self, agent: &'static str) -> Self;                // the agent it starts goes by this id (its `agent_vendor` description's `agent`); the name in lower case when unset
    pub fn agent_id(&self) -> String;                                      // `agent`, else the name in lower case
    pub const fn args(self, args: &'static [&'static str]) -> Self;
    pub const fn requires(self, requires: &'static [&'static str]) -> Self; // other programs it needs, offered only when found
    pub const fn search(self, search: InstallDirs) -> Self;               // the install folders per platform; the host looks in `search.here()` when `PATH` has none
    pub const fn usage(self, usage: &'static str) -> Self;
    pub const fn managed(self, store: &'static str) -> Self;               // the program store whose managed copy runs in place of one found
    pub const fn context(self, context: ContextDelivery) -> Self;          // how the agent receives composed overlay context
    pub const fn own_tools(self) -> Self;                                  // the agent does its own file and shell work, and never asks its client for either
}

#[non_exhaustive] pub struct ContextDelivery { pub system_prompt: bool, pub instruction_file: Option<&'static str>, pub prompt_briefing: bool,
    pub system_prompt_capability: Option<&'static [&'static str]> }   // Debug, Clone, Copy, PartialEq, Eq
impl ContextDelivery {
    pub const STANDARD: Self;                                                             // ACP's `systemPrompt` only
    pub const fn with_instruction_file(self, path: &'static str) -> Self;                 // else a file at this path under a directory the session is given (`additionalDirectories`)
    pub const fn with_prompt_briefing(self) -> Self;                                      // else the context prepended to the session's first prompt
    pub const fn with_system_prompt_capability(self, path: &'static [&'static str]) -> Self;   // where its `initialize` capabilities say it takes a system prompt, when not the standard's place
}
```

The host tries the ways in that order and reports what became of the context: applied by the way used, refused when the instruction file cannot be written, not supported when none applies. The default is `ContextDelivery::STANDARD`.

## `speech_provider` (`canoa::speech`, feature `speech`)

A Guatiao kind, not ACP: a provider that turns a stream of audio into text. The app captures audio wherever it runs, the host passes
it on in chunks, and the provider owns what is specific to it (a program, an endpoint, a model). Needs `guatiao` and `coqui-acp-api`'s `ProcessSpawner`. The files an outside
library is built against: `include/canoa.speech.kinds.json` (the two kinds and the two spawner kinds they name) and `include/canoa.speech.schemas.json` (every model, and
the built-in provider's settings), both checked current by `tests/speech_kinds.rs`.

```rust
#[guatiao::kind(name = "speech_provider")]
pub trait SpeechProvider: Send + Sync {
    fn describe(&self) -> Result<SpeechInfo, ProviderError>;
    fn open(&self, request: OpenRequest, spawner: Object<dyn ProcessSpawner>, reach: &dyn HostReach) -> Result<Object<dyn SpeechSession>, ProviderError>;
}

#[guatiao::kind(object, name = "speech_session")]
pub trait SpeechSession: Send + Sync {
    fn push(&self, audio: &[u8]) -> Result<Heard, ProviderError>;
    fn finish(&self) -> Result<Transcript, ProviderError>;
    fn cancel(&self) -> Result<(), ProviderError>;
}
```

Every method is required and synchronous. A recording is `open`, any number of `push`es in order, then `finish` (the final text) or
`cancel`; dropping a session is a cancel.

- `describe`: cheap, the same on every call. `SpeechInfo { title, description, encodings, partials, max_seconds, hints, version, built_for }` (`version`: the engine's release, `built_for`: what it was built for, both optional and shown on About): the encodings
  it reads, whether it answers partial text, its own limit on a recording, and which `Hints` fields it uses (`language`, `vocabulary`,
  `profile`), so a form offers only what has an effect.
- `open`: nothing is started for a recording it refuses: `UNSUPPORTED` naming the encodings it reads (`unsupported_format`), `BAD_VALUE`
  for a setting it cannot use. It may start a process or a connection, which the session ends. `spawner` is the host's: every program a provider runs starts through it, never by the standard library's `Command`, and the provider destroys it even when it refuses (one that starts no program drops it).
- `push`: the chunk is borrowed for the call, so a provider that keeps it copies it once. It returns when the provider has taken the chunk:
  a provider that cannot keep up slows the caller down, and no queue grows. `Heard.partial` is the whole text so far, replacing the last
  partial, and is absent when nothing changed.
- `finish`: ends the audio and answers `Transcript { text, front_matter }`. A failure is an error with its reason, never an empty text.
- `cancel`: whatever the provider started is ended; nothing is answered.

Models, all `#[non_exhaustive]` with `new` (set fields after). What a host sends (`AudioFormat`, `VoiceProfile`, `Hints`, `OpenRequest`)
refuses a key it does not declare, and an answer is read leniently:

```rust
pub const PCM_S16LE: &str = "pcm_s16le";   // raw 16-bit little-endian samples, interleaved by channel
pub const OPUS: &str = "opus";             // Opus packets, one per chunk
pub struct AudioFormat { pub encoding: String, pub rate: u32, pub channels: u8 }       // AudioFormat::new(encoding, rate), ::pcm(rate); channels default 1
pub struct VoiceProfile { pub accent: Option<String>, pub voice: Option<String>, pub traits: BTreeMap<String, String> }  // the person's own, never inferred
pub struct Hints { pub language: Option<String>, pub vocabulary: Vec<String>, pub profile: Option<VoiceProfile> }  // language is a BCP 47 tag
pub struct OpenRequest { pub format: AudioFormat, pub hints: Hints }                   // OpenRequest::new(format)
pub struct SpeechInfo { pub title: String, pub description: Option<String>, pub encodings: Vec<String>, pub partials: bool,
                        pub max_seconds: Option<u32>, pub hints: Vec<String>, pub version: Option<String>, pub built_for: Option<String> }         // SpeechInfo::new(title, encodings)
pub struct Heard { pub partial: Option<String> }                                       // Heard::nothing(), ::partial(text)
pub struct Transcript { pub text: String, pub front_matter: Value }                    // Transcript::new(text), .with(key, value)
```

`front_matter` is a map. A provider uses these keys when it knows them, so a reader finds the same thing under one name: `language` (what
was detected, BCP 47), `confidence` (0 to 1), `duration_ms`, `speaker` (what it heard of the voice, in words) and `notes` (anything it
wants the next model to know). Any other key is the provider's own. A new encoding word or a new `Hints` field is how the kind grows.

A provider's own settings are its Guatiao configuration, with a form that shows them: `#[provider(SpeechProvider, id = "...", config =
Settings, form = Settings)]` with `Settings` deriving `Schema` and `guatiao_intake::Form`. Sections, titles, `advanced`, widgets and
units ride the schema and the form, so any program that draws a provider's settings draws these.

Helpers: `unsupported_format(format, takes)` (and `canoa::status::{bad_value, internal}` for `BAD_VALUE` and `INTERNAL`).

### `canoa::speech::builtin` (feature `speech-builtin`)

Needs `guatiao-intake`, `serde_json` and `network` (the endpoint's call is made through `Network::current()`). One provider, id `speech_endpoint`, reading `pcm_s16le` and
not limiting which address the person names (it runs as the person). Nothing is downloaded by Canoa. The provider that runs a program (`speech_command`) is not here: it is
a script of the Canoa SDK that `canoa-host` carries, `bindings/js/canoa-sdk`'s `CommandSpeech`.

```rust
pub struct EndpointSettings { pub url: String, pub model: Option<String>, pub api_key: Option<Secret<String>>, pub request: EndpointRequest, pub max_seconds: u32, pub timeout_seconds: u32 }
pub enum EndpointRequest { Multipart /* default */, LocalFile }
pub struct EndpointSpeech;     // From<EndpointSettings>; the `speech_endpoint` provider
pub fn wav_header(format: &AudioFormat, data_len: Option<u32>) -> [u8; 44];   // None: both sizes 0xFFFF_FFFF, a stream of unknown length
pub const WAV_HEADER_LEN: usize = 44;
```

`EndpointSettings::new(url)` sets the defaults: 300 s of audio, 120 s to answer.

- Endpoint: audio is kept as it arrives, once, up to `max_seconds` (a longer recording is `BAD_VALUE` at the push that passes it), and
  `finish` makes one `POST` of `multipart/form-data` with `model`, `response_format=json`, `language` (the tag's primary subtag), `prompt`
  (the vocabulary, comma-separated) and `file` (a WAV, `audio.wav`), with the key as `Authorization: Bearer`. The body is read where the audio
  is, with a `Content-Length`. The answer's `text` is the transcript and each other member that is a string, number or boolean (`language`,
  `duration`) is front matter; arrays and objects are not. A plain-text answer is the text. A status outside 2xx is an error with the first
  300 bytes of its body. It answers no partial text and uses no voice profile.
  With `request = LocalFile` (`"local_file"` in a table; for a server on the same computer that opens the recording itself, such as a local model server's
  `/v1/audio/transcriptions`) `finish` instead writes the recording as a WAV to a new file in the temporary folder (mode 0600 on Unix), `POST`s
  `application/json` `{"model", "filename"}` with the file's absolute path (the key as `Authorization: Bearer` when set; no language or prompt, which
  that route was not measured to take) and removes the file when the call ends, whatever the answer. The answer is read as above, without its `id`.

## `speech_output` (`canoa::speech::output`, feature `speech`)

The other direction of `speech_provider`: a Guatiao kind, not ACP, that turns text into audio. A client sends text, the provider answers audio in order
a chunk at a time so playing can start before it has finished, and the provider says what the person may choose (voices, models, styles, speeds) and where
the text goes. Needs `guatiao` and `coqui-acp-api`'s `ProcessSpawner`. The files an outside library is built against: `include/canoa.speech_output.kinds.json`
and `include/canoa.speech_output.schemas.json`, checked current by `tests/speech_output.rs` (regenerate with `CANOA_SPEECH_WRITE_KINDS=1`).

```rust
#[guatiao::kind(name = "speech_output")]
pub trait SpeechOutput: Send + Sync {
    fn describe(&self) -> Result<OutputInfo, ProviderError>;
    fn voices(&self, query: VoiceQuery, spawner: Object<dyn ProcessSpawner>, content: Object<dyn ContentHost>, reach: &dyn HostReach) -> Result<VoiceList, ProviderError>;
    fn say(&self, request: SayRequest, spawner: Object<dyn ProcessSpawner>, reach: &dyn HostReach) -> Result<Object<dyn SpeechUtterance>, ProviderError>;
}

#[guatiao::kind(object, name = "speech_utterance")]
pub trait SpeechUtterance: Send + Sync {
    fn format(&self) -> Result<AudioFormat, ProviderError>;                              // the same on every call
    fn read(&self, dst: &mut [u8], timeout_ms: u64) -> Result<i64, ProviderError>;        // bytes; 0 at the end; READ_TIMED_OUT (-1) after timeout_ms
    fn stop(&self) -> Result<(), ProviderError>;
}
```

Every method is required and synchronous; the provider destroys the spawner and the content host it is handed, even when it refuses. `describe` is cheap and the same on every call.
`voices` may run a program or ask a server, so it may take time and fail with the reason. `content` is the generators' `content_host` (the host's registry, client and proxy, read-only
documents), held to the places `OutputInfo::endpoints` declares; the host keeps what a provider that declares any answers for `[host.content] ttl`, and one that declares none is asked again
after 30 seconds. A provider whose `voices` fails leaves the list empty with the reason (`voices_problem`), and what a person types by name is still sent. The feature `speech` needs `store` and `content` for `ContentHost` (`NoContent` is one that reads nothing, for a provider that declares no endpoint and for tests). `say` starts nothing for a request it refuses: `UNSUPPORTED`
(naming what it has) for a voice, model or style it does not list, `BAD_VALUE` for no text, too much text or a setting it cannot use. `read` answers the audio
before an error that ended the utterance, so a client plays what there is and then hears why it stopped; after `stop`, or the end, it answers `0`. Dropping an
utterance is a `stop`. Audio is `pcm_s16le` at the rate and channels `format` says.

Models, all `#[non_exhaustive]` with a constructor (set fields after). `SayRequest` and `VoiceQuery` refuse a key they do not declare; answers are read leniently:

```rust
pub struct Choice { pub id: String, pub label: String, pub description: Option<String> }                    // Choice::new(id, label)
pub struct Voice { pub id: String, pub name: String, pub language: Option<String> /* BCP 47 */, pub gender: Option<String>,
                   pub description: Option<String>, pub models: Vec<String> /* empty: every model */ }      // Voice::new(id, name)
pub enum Leaves { No /* default */, Maybe, Yes }                                                            // does the text leave the computer
pub struct SpeedRange { pub min: f64, pub max: f64 }                                                        // multiples of normal; ::new, .clamp(speed)
pub struct OutputInfo { pub title: String, pub description: Option<String>, pub encodings: Vec<String>, pub models: Vec<Choice>,
                        pub default_model: Option<String>, pub styles: Vec<Choice>, pub speed: Option<SpeedRange>, pub uses: Vec<String>,
                        pub leaves: Leaves, pub endpoint: Option<String>, pub words: Option<String>, pub max_chars: Option<u32>,
                        pub endpoints: Vec<String> /* the https places voices' fetch may reach */ }  // OutputInfo::new(title, encodings)
pub struct VoiceQuery { pub language: Option<String> }                                                      // ::in_language(tag)
pub struct VoiceList { pub voices: Vec<Voice>, pub models: Vec<Choice> /* as the provider knows them now; empty keeps OutputInfo's */ }  // ::new(voices), .with_models(models), .speaking(language)
pub struct SayRequest { pub text: String, pub voice: Option<String>, pub model: Option<String>, pub style: Option<String>,
                        pub speed: Option<f64>, pub language: Option<String> }                              // SayRequest::new(text)
```

`uses` names the `SayRequest` fields the provider acts on (`voice`, `model`, `style`, `speed`, `language`), so a form offers only what has an effect. `words` is a
sentence on where the text goes; `endpoint` is the address when it goes to one. `VoiceList::speaking(language)` keeps the voices that speak the tag's primary
subtag, and keeps a voice that names no language. Helpers: `sentences(text)` (the lines a program that speaks one line at a time is handed: a sentence each,
a sentence over 400 characters cut at a comma or a space, nothing for text with nothing to say), `checked_text(request, max)`, `unknown_choice(what, wanted, has)` (and `canoa::status::unsupported`).

### `canoa::speech::builtin` speech-output providers (feature `speech-builtin`)

Four providers, each `pcm_s16le`, none limiting which program or address the person names. Those that run a program share `builtin::spoken::Spoken`: the text goes
to its standard input a line a sentence from a thread of its own, its standard output is buffered up to `spoken::BUFFER` (96 KiB) so a client that plays slowly stops the
program from running ahead, and its standard error is kept (the last 2 KiB) for the message of a failure. A program that makes no sound for `timeout_seconds` is
ended and the read says so; a non-zero exit is an error carrying the end of its standard error, after the audio it made.

- `speech_say_command` (`CommandSaySettings`, `CommandSay`): a program the person names. `args` may name `{voice}`, `{model}`, `{style}`, `{speed}`, `{language}` and `{text}`; the same
  choices are `CANOA_SAY_VOICE`, `_MODEL`, `_STYLE`, `_SPEED` and `_LANGUAGE`. `input` is `stdin` (default, a line a sentence) or `argument` (`{text}`, the whole text); `output` is raw
  samples at `rate` (default 22050) or a WAV stream read from its `data` chunk on. `voices`, `models` and `styles` are lists the settings give (the program is not asked), and a
  request outside a non-empty list is refused; `speed` says the program takes one (0.5 to 2). The text goes where the program sends it: `leaves` is `Maybe`.
- `speech_say_system` (`SystemSettings`, `SystemSpeech`): the operating system's own synthesizer, through the program the spawner's system gives: Windows PowerShell with `System.Speech` (its
  desktop voices, a sentence at a time), `say` on macOS, `espeak-ng` elsewhere. `voices` runs the listing program (`say -v ?`, `espeak-ng --voices`). Speed 0.5 to 2. The text stays on the computer.
- `speech_say_endpoint` (`EndpointSaySettings`, `EndpointSay`): `POST` of JSON in the shape of OpenAI's `audio/speech` (`model`, `input`, `voice`, `response_format: "pcm"`, `speed` held to 0.25 to 4, and the chosen
  style's text as `instructions`), the key as `Authorization: Bearer`, the answer read as it arrives as raw samples at `rate` (default 24000). A status outside 2xx is an error with the first 300 bytes of its body.
  The lists are the settings' `models`, `voices` and `styles` (`name=instruction`) as written and none of any service's own: a library that knows a service's lists builds this provider over them
  (`canoa-openai`'s `speech_say_openai`; Piper's `speech_say_piper` is `canoa-piper`'s). `leaves` is `Yes` and `words` names the host and
  whether a key goes with it. The text is at most `max_chars` (default 4096).

## `account_speech` (`canoa::speech::account`, feature `speech`)

The speech-to-text services the accounts of some kinds can call, described by a library, so a host holds no service's address, models or credential: it offers each of the person's accounts whose kind a service names, lends the key when a recording opens (a description whose `url` is not the `address` or under it is refused, so a key goes only to its own address) and never writes it down. A Guatiao kind, not ACP: `describe` has the same answer on every call and runs nothing; `models` is the one slot that works. The files an outside library is built against: `include/canoa.account_speech.kinds.json` and `include/canoa.account_speech.schemas.json`, checked current by `tests/account_speech.rs` (regenerate with `CANOA_SPEECH_WRITE_KINDS=1`).

```rust
#[guatiao::kind(name = "account_speech")]
pub trait AccountSpeech: Send + Sync {
    fn describe(&self) -> Result<AccountSpeechInfo, ProviderError>;
    // optional, `UNSUPPORTED` by default: the models an account's key can use, from every id it lists
    fn models(&self, service: String, listed: Vec<String>, content: Object<dyn ContentHost>, reach: &dyn HostReach) -> Result<Vec<AccountSpeechModel>, ProviderError>;
}
pub const KIND: &str = "account_speech";
pub struct AccountSpeechInfo { pub services: Vec<AccountSpeechService> }   // new(services); problem(): a service that cannot be offered, or an id used twice
pub struct AccountSpeechService { pub id, pub title, pub summary, pub location, pub standard, pub address, pub url, pub credential: String, pub models: Vec<AccountSpeechModel>, pub endpoints: Vec<String> }
    // new(id, title, standard, address, url, credential); problem()
pub struct AccountSpeechModel { pub id: String, pub label: String }   // new(id, label)
```

- A service's `id` is 1 to 32 lower-case letters and digits; the offer made of an account is `ID:ACCOUNT`. `standard` is the credential standard an account's kind provides (such as `openai-api`) and `address` the address that kind's model API is called at when nothing moves it: an account is offered when its provider has a kind that provides the standard from that address, and is listed as not offered, with the reason, when its own kind is not one or its settings move the address elsewhere. `url` is where a recording is posted (an http or https address, the key sent as `Authorization: Bearer`), `credential` the field of the account's stored credentials that holds the key, `summary` and `location` the words of the offer (what it is, and where the audio goes) and `models` the ones that transcribe, the recommended first, when the library knows them without asking anyone.
- A service that leaves `models` empty has them asked: the host reads what the account's key lists (`GET` of its model API, by the account's own route, through the `sdk_provider` that serves the service's id), hands every id as `listed` and a `content` host that reaches `endpoints` and nothing else, and offers what `models` answers (its labels, the recommended first), kept five minutes. `UNSUPPORTED` leaves the description's list; any other error is the reason the account is offered as not available, never a list of the host's.
- Every model is `#[non_exhaustive]` with `new` and public fields.

## `history_store` (`canoa::history_store`, feature `history-store`)

Where recorded conversations, the list of them each client shows and the properties of every turn are kept. A relational interface, not a storage format: named tables of typed columns, structured queries and atomic batches. SQLite, the in-memory store and an extension's store are providers alike, so the host names none. Models are plain data; a filter is an OR of ANDs (`Vec<Vec<Cond>>`), so nothing nests in itself.

```rust
pub const KIND: &str = "history_store";   pub const KIND_VERSIONS: [&str; 1] = ["1"];
#[guatiao::kind(name = "history_store")]
pub trait HistoryStore: Send + Sync {
    fn describe(&self) -> Result<StoreInfo, ProviderError>;
    fn open(&self, request: OpenRequest, reach: &dyn HostReach) -> Result<Object<dyn HistoryDb>, ProviderError>;
}
#[guatiao::kind(object, name = "history_db")]
pub trait HistoryDb: Send + Sync {
    fn schema(&self) -> Result<SchemaState, ProviderError>;      fn migrate(&self, m: Migration) -> Result<(), ProviderError>;
    fn select(&self, s: Select) -> Result<Rows, ProviderError>;  fn count(&self, s: Select) -> Result<u64, ProviderError>;
    fn aggregate(&self, a: Aggregate) -> Result<Rows, ProviderError>;
    fn write(&self, w: Write) -> Result<Written, ProviderError>;   // every change or none
    fn sql(&self, q: Sql) -> Result<Rows, ProviderError>;           // capability `sql`: one read-only statement
    fn revision(&self) -> Result<String, ProviderError>;  fn stats(&self) -> Result<Stats, ProviderError>;
    fn compact(&self) -> Result<Compacted, ProviderError>;          // capability `compact`
    fn release(&self) -> Result<(), ProviderError>;
}
```

- `Cell` is `null | bool | int | real | text | bytes | json` (json as text); times are `int` milliseconds since the Unix epoch. `ColumnType`: `text int real bool blob json`. Nulls sort lowest.
- `Select { table, columns, filter, order, limit (required), after }`: the table's key is appended to `order`, so `Rows.next` (a keyset cursor, valid for the same select) never moves when rows are added. `Cond { column, op, values }` with `Op` `eq ne lt le gt ge in is_null not_null prefix contains suffix` (text tests are literal and case-sensitive). A table's `requires` columns must be tested for equality by every alternative.
- `Write { ops: [Change::Insert | Upsert | Update{set, add} | Delete] }`; `add` increments in place so a counter moves with the rows that made it. `Aggregate { table, filter, group_by, figures[count|sum|min|max] }`.
- `StoreError` (`Bad`, `Conflict`, `Unsupported`, `ReadOnly`, `Busy{retry_ms}`, `Gone`, `Corrupt`, `Full`, `Internal`) maps to `ProviderError` by status and text prefix; no message holds row content.
- `StoreInfo` (`id`, `title`, `summary`, `location`, `access`, `foreign`, `default`, `capabilities` `sql|search|blobs|compact`, `dialect`, `limits`, settings schema and form, `tables` for a foreign store) and `OpenRequest { settings (JSON text), home, secret, create, reply_bytes }`.
- `history_store::schema::v1()` is the `Migration` that creates version 1: `meta`, `sessions`, `turns`, `events`, `attachments`, `event_attachments`, `listings`, `source_memory`, `favourites`. A turn carries `harness agent account model effort role pool member profile why moved_from usage_known tokens_input tokens_output tokens_cached cost_micros cost_currency duration_ms limited moved_on` (null when not reported, never zero) and `tags`, a JSON map keyed `namespace:name`.
- `history_store::memory::{MemoryDb, MemoryStore}` is the in-memory store. `history_store::contract::run(&dyn HistoryDb)` is the test every provider passes (given a store with no schema); `plan_select`, `check_filter`, `normalize_row`, `row_matches` and `cmp_cells` are what a provider that is not a database reuses.
- `history_store::files::{FilesStore, ID, FOLDER, LIBRARY}` is `history_files`: a folder of standard `.jsonl` session files presented as the canonical tables (`foreign`, read-write); `files::library` is its `local_providers!` library (`canoa-history-files`), which `canoa-host` carries so a copy to a folder of files is a backup anyone can read.
- `jsonl::{JsonlStore, JsonlDb, ID, FOLDER, LINE, SNIFF_LINES}` is the `jsonl` store (`foreign`, read-write, in the library `canoa-history-files` beside `history_files`): a folder of `NAME.jsonl` files, each a table, each line a row, each top-level key a column (the keys and types of the first `sniff_lines` lines, or the `columns` setting; lines that disagree, objects and arrays are `json`). Every table also has `_line`, the row's place in the file, which is its key. An `insert` appends a line; an `upsert`, `update` and `delete` rewrite the file whole through a temporary file and a rename, and are refused (`Bad`) for a file with a line that is not an object or a key its table has no column for. It takes no migration. `contract::run_table(db, table)` is the contract of a store that presents tables of its own.
- `rows`: `to_rows_with(&Document, &Source, attachment_bytes)` moves the bytes an image, audio or resource block embeds, when more than `attachment_bytes`, to an `attachments` row (`sha256:` digest, size, media type, data) and leaves the format's `dev.boriken.history/attachment` reference with the bytes left out in the line; `read_document_with(db, id, Attachments::Embed | Digest)` puts them back (the reference goes with them, so the text is as recorded) or leaves the references; `embed`, `held_bytes` and `digest` are its parts. `to_rows(&Document, &Source)` makes the `sessions`, `turns`, `events` and `attachments` rows of a history and `DocumentRows::inserts()` the writes that store them; `read_document(db, id)` reads one back, byte for byte (the header's digest is not kept: the body grows; an export seals it again). `Op::Matches` is the full-text condition (capability `search`; `search_words` says what a word is). `files::{FilesDb, FilesStore}` is the `history_files` store (a folder of `.jsonl` files as the canonical tables, a write rewrites the files of the sessions it touches); `schema::fit(version)` says whether a store is empty, current, older or newer (a newer one is opened read-only). `contract::{run, run_documents, run_search}` are the three halves of the contract. The kind and its models are described for the script SDKs in `include/canoa.history_store.kinds.json` and `.schemas.json`, checked by `tests/history_store_kinds.rs` (`CANOA_HISTORY_WRITE_KINDS=1` rewrites them; the SDKs' `tools/write_kinds.{py,mjs} --check` follow).

## `session_service` (`canoa::session_service`, feature `session-service`)

The Guatiao extension kind for what a library runs for the sessions of a host and hands to them, so a knowledge index, the secrets an agent may use or a person's mail are libraries outside `canoa-host`: the host owns the way a service is offered, never a service.

```rust
pub const KIND: &str = "session_service";
#[guatiao::kind(name = "session_service")]
pub trait SessionService: Send + Sync {
    fn describe(&self) -> Result<ServiceInfo, ProviderError>;
    fn offered(&self, context: Context, reach: &dyn HostReach, assistant: bool) -> Result<bool, ProviderError>;     // anything to give a session now? `assistant`: the host's assistant's connection
    fn call(&self, context: Context, call: ToolCall, reach: &dyn HostReach) -> Result<Outcome, ProviderError>;      // a tool of its MCP server
    fn resume(&self, context: Context, resume: Resume, reach: &dyn HostReach) -> Result<Outcome, ProviderError>;    // after the person answered a question
    fn control(&self, context: Context, call: ControlCall, reach: &dyn HostReach) -> Result<ControlReply, ProviderError>;  // `ID/METHOD` on the control channel
    fn serving(&self, context: Context, reach: &dyn HostReach) -> Result<(), ProviderError>;   // default nothing: the host that keeps its home's state serves
}
pub struct ServiceInfo { pub id: String, pub title: String, pub server: Option<String>, pub tools: Vec<ToolInfo>, pub skill: Option<String>, pub skill_files: Vec<SkillFile>, pub grant: Option<String>, pub in_runs: bool }
pub struct ToolInfo { pub name: String, pub description: String, pub input_schema: String, pub untrusted: bool }   // JSON text of an object; `untrusted`: its answers hold text that others wrote, so a session that has had one is exposed
pub struct ToolCall { pub tool: String, pub arguments: String, pub session: Option<String>, pub exposed: Vec<String>, pub folder: Option<String>, pub agent: Option<String> }   // `::in_session(session, exposed)`, `::in_folder(folder)`: the `cwd` the session was opened with, as the client wrote it
pub struct Outcome { pub result: Option<String>, pub note: Option<String>, pub ask: Option<Question>, pub exposes: Vec<String>, pub receipt: Option<String> }   // `Outcome::done(json)`, `::asking(question)`, `.noting(text)`
pub struct Question { pub title: String, pub text: String, pub digest: String, pub state: String }
pub enum Answer { Allowed, Silent, Declined }
pub enum Refusal { BadParams, NotFound, Refused }
pub struct ControlReply { pub result: Option<String>, pub refusal: Option<Refusal>, pub message: Option<String> }
pub fn is_id(text: &str) -> bool;   // 1 to 32 lower-case letters, digits and `_`
```

**Turns of the host's.** `ServiceHost::session_status(agent, session) -> SessionStatus {seat: Seat (open | closed | unkept), turn_running, queued, permissions}` (`free()`); `start_turn(agent, session, &Turn {text, service, refs}) -> TurnOutcome {result: TurnResult (accepted | busy | refused | unknown), why, retry_at_ms}` hands an open shared session a turn as if its person had written it (every client shows it, it is recorded and counted like any turn), waits until the agent took or turned it down or the link broke, and never sends twice; `open_session(agent, session, folder)` opens a closed one. The defaults say this host does none of it. `ToolCall::agent` (`in_agent`) is the host's name for the agent of the session that calls.

**Acting on its own.** A service that does something with no call to answer (a worker on a timer) starts it in `serving`: the host that keeps its home's state says it once it can hand turns and tell the person, and again when a library that offers the service comes in. A run's serving and a one-command host never say it.

**Written results.** A call whose answer matters once it has arrived names it: `Outcome::with_receipt(..)`, and the host calls `SessionService::written(context, receipt, written, reach)` after writing the result to the agent, or failing to (the default does nothing). `canoa::loopback::Reply::Noted {answer, written}` is how a loopback server says so.

`ServiceHost::publish(method, params)` tells the clients of the host that may read what services give (the windows whose key holds `services.setup`, and for `asks/*` links subscribed through `asks/watch`) that `method` happened, `params` being the text of a JSON object: a push says what moved, never the data. The default answers that this host has no window to tell. `canoa-asks` uses it for `asks/changed`.

`ServiceHost::waiting(&Waiting { event, session, agent, item, open, quiet_ms })` (`Waiting::new(event, session, item)`, `#[non_exhaustive]`) reports something that now waits for the person, and `waiting_over(event, item)` takes it back. What one session reports during one turn is one notice of `event`, sent when the turn ends or `quiet_ms` after the latest report, saying who and how many and never what; none for a session the person is looking at. Both default to doing nothing. `canoa-asks` uses them for the `ask` event.

`ServiceInfo::problem()` says why a provider cannot be offered (an id that is no word, tools with no server, a repeated tool, an input schema that is no JSON object, a skill with no `SKILL.md` or a path that leaves its folder, or an empty/invalid `grant`). `id` is the key of the service's table of canoa.cfg (`[host.services.ID]`) and the namespace of its control methods (`ID/accounts`, answered to a key holding `services.setup`, or the service's own `grant` when set); `server` is the MCP server a session is given when a connection's key holds `services` and `offered` is true (and for `canoa run` sessions when `in_runs` is true); `skill` and its files are delivered with it.

A tool that must not go on without the person answers `Outcome::asking(Question)` (the title and text the person reads, a digest, and the provider's own `state`); the host puts it to the person on the client the session belongs to, one question per session at a time, and calls `resume` with the same `state` and the person's answer (`Silent` when the session is in a mode that asks for nothing; the outcome's `note` is then said in the session). Everything on the wire is plain data and JSON text.

`ServiceHost` is what a provider in the host's own process reaches of its host through the `Context` it was handed: `config(service)` and `set_config(service, path, table)` (the service's table of canoa.cfg as JSON text in the file's order, and a sub-table replaced or removed in place, the file checked to be read again), `ext_config(extension)` and `set_ext_config(extension, table)` (the person's own `[ext.EXTENSION]` table as JSON text, replaced or taken out in place, the file checked to be read again and an enforced table refused naming its extension), `secret`, `put_secret`, `forget_secrets` and `secrets_note` (the secrets the host keeps by id), `ext_secret`, `put_ext_secret` and `forget_ext_secret` (the secrets an extension's settings name, the ones `{secret:ID}`, a daemon's variables and `Need::secret` read, written so what waits for them reads them again; a host that keeps none answers an error),  `registries()` (the providers the host loaded, which a service opens the providers of the kinds it defines through) and `new_id()`. The host `register`s its `ServiceHost` and puts the handle in each `Context`, so one process can run several hosts; `host(&context)` finds it, and it is gone with the `Registration` it returned. `when_gone(&context, then)` has `then` run on the thread that drops that `Registration`, for a provider to end what it keeps running for the host (a thread, its database) before the host's end is over. `then` is an `FnOnce(Option<Instant>)`: it is given when that end is to be over, when the host said so with `Registration::end_by(by)`, and must not wait past it, nor long with none; `false` says the host is gone already.

## `connection_layer` (`canoa::connection_layer`, feature `connection-layer`)

The Guatiao extension kind for something a library puts between a client and the agent of each connection a host serves (the secrets an agent may ask the person for are the first): the host owns the way a layer stands on a connection, never a layer. What only a library in the host's own process may reach is behind `LayerHost`, which a call's `Context` names, as `ServiceHost` is for a `session_service`.

```rust
pub const KIND: &str = "connection_layer";
#[guatiao::kind(name = "connection_layer")]
pub trait ConnectionLayer: Send + Sync {
    fn describe(&self) -> Result<LayerInfo, ProviderError>;
    fn open(&self, context: Context, connection: Connection, reach: &dyn HostReach) -> Result<bool, ProviderError>;          // stand on this connection?
    fn client_raw(&self, context: Context, frame: Frame, reach: &dyn HostReach) -> Result<bool, ProviderError>;          // off the wire, `_meta` still there; true: an answer to my own request, goes no further
    fn client_said(&self, context: Context, frame: Frame, reach: &dyn HostReach) -> Result<String, ProviderError>;            // after the scope; the message to forward (add an MCP server to a `session/new`)
    fn agent_said(&self, context: Context, frame: Frame, reach: &dyn HostReach) -> Result<(), ProviderError>;                 // read-only
    fn outbox(&self, context: Context, connection: String, reach: &dyn HostReach) -> Result<Vec<String>, ProviderError>;      // messages of my own for the client
    fn close(&self, context: Context, connection: String, reach: &dyn HostReach) -> Result<(), ProviderError>;
    fn control(&self, context: Context, call: ControlCall, reach: &dyn HostReach) -> Result<ControlReply, ProviderError>;     // `ID/METHOD`
}
pub struct LayerInfo { pub id: String, pub title: String, pub order: i32, pub request_prefix: String, pub grant: Option<String>, pub asking: Vec<String> }
pub struct Connection { pub id: String, pub peer: String, pub in_process: bool, pub task: bool }
pub struct Frame { pub connection: String, pub message: String }          // one JSON-RPC message as text
pub struct ControlCall { pub method: String, pub params: String, pub person: Option<String> }
pub struct Sealing { pub prover: Prover, pub verifier: Verifier, pub owner: IdentityId, pub binding: &'static str }
pub trait LayerHost: Send + Sync { fn sealing(&self, connection: &str) -> Option<Sealing>; fn mcp_entry(&self, name: &str, url: &str, token: &str, http: bool, acp_version: u64) -> Value;
    fn vault(&self) -> Option<Arc<dyn Vault>>; fn person(&self, token: &str) -> Option<Arc<dyn Person>>; fn starts_processes(&self) -> bool; fn start_process(&self, launch: &Launch) -> io::Result<Started>;
    fn knowledge(&self) -> Option<Arc<dyn KnowledgeHost>>; /* none by default */ }
pub struct NearbyVault { pub provider: String, pub name: String, pub settings: BTreeMap<String, String> }   // a machine that says it shares vaults
pub trait Vault { /* keeps, recall, remember, end_session, list, providers, configure, nearby, look_nearby, reveal, forget, set_form, set, unlock, unlock_typed */ }
pub trait Person { fn ask(&self, title: &str, schema: &str, wait: Duration) -> Result<Answer, String>; fn wait(&self) -> Duration; }
pub fn register(host: Arc<dyn LayerHost>) -> Registration;   pub fn host(context: &Context) -> Option<Arc<dyn LayerHost>>;
pub fn when_gone(context: &Context, then: impl FnOnce() + Send + 'static) -> bool;   // runs when the host's Registration drops, to let go of what a layer keeps for it (the host, a server); false, unrun, when gone already
pub fn is_bypass(id: &str) -> bool;                            // the mode ids that ask for nothing
#[non_exhaustive] pub struct McpTaken { pub version: u64, pub http: bool, pub stdio: bool }   // Copy, Default
impl McpTaken { pub fn of(result: &Value) -> Self; pub const fn any(self) -> bool; pub const fn stdio_version(self) -> u64 }
// What an `initialize` answer says: version 1 takes stdio unless `mcpCapabilities.stdio` is false, version 2 says
// `capabilities.session.mcp.stdio`. A layer adds no server over a transport the answer does not take.
pub fn modes_of(result: &Value) -> Modes;                      // the modes a `session/new` answer lists
```

`LayerInfo::problem()` says why a layer cannot be offered (an id that is no word, no title, a request prefix shorter than 4). Layers are ordered by `order` (lower is nearer the client) and then id: a client's message passes them in that order, an agent's in reverse. A layer is handed only the messages of the connection it opened, by the id the host minted for it, and a call that fails takes it off that connection with the message unchanged.

What a layer may say to the client is its outbox, and only a request whose id starts with `request_prefix` or a notification whose method starts with `_`; the host drops the rest and never forwards an answer to a request with that prefix to the agent. It never writes to the agent and cannot change or drop what the agent says; the one change it makes to the client's words is what `client_said` returns (an `mcpServers` entry added to a session request). `LayerInfo::grant` names the control grant a key needs for `ID/METHOD` (`services.setup` when none); a method in `asking` gets a `Person` through `ControlCall::person`, a form put to the person sealed to the key that made the call.

### The knowledge seam (`canoa::connection_layer::knowledge`)

What a layer that serves the knowledge of a connection's overlays reaches of its host, through `LayerHost::knowledge()`. `canoa-kb` is the one that does; the host (`crates/canoa-host/src/layers/knowledge.rs`) implements it over its `assist` service and each connection's profile.

```rust
pub trait KnowledgeHost: Send + Sync {
    fn config(&self) -> KbConfig;                                   // the `[host.kb]` table, typed
    fn state_dir(&self) -> Option<PathBuf>;                         // where indexes are kept; none: the tools are off
    fn models(&self) -> Arc<dyn KnowledgeModels>;                   // embed, rerank, complete
    fn providers(&self) -> Arc<dyn KnowledgeProviders>;             // the `kb_provider`s the host loaded
    fn connection(&self, connection: &str) -> Option<Arc<Knowledge>>;   // what the connection's profile applied, once it is; the id its layers were opened with
    fn mcp_entry(&self, name: &str, url: &str, token: &str, http: bool, acp_version: u64) -> Value;
}
pub trait KnowledgeModels: Send + Sync {
    fn can(&self, operation: ModelOperation, choice: &str) -> bool;  fn backend(&self, operation: ModelOperation, choice: &str) -> Option<String>;
    fn complete(&self, network: &Arc<Network>, choice: &str, request: ChatRequest, timeout: Duration) -> Result<Served<ChatReply>, String>;
    fn embed(&self, network: &Arc<Network>, choice: &str, request: EmbedRequest, timeout: Duration) -> Result<Served<EmbedReply>, String>;
    fn rerank(&self, network: &Arc<Network>, choice: &str, request: RerankRequest, timeout: Duration) -> Result<Served<RerankReply>, String>;
}
pub trait KnowledgeProviders: Send + Sync {                          // blocks until the provider answers; the layer decides how long it waits
    fn list(&self) -> Vec<LoadedProvider>;                           // each once; one whose id an earlier took, or that cannot be described, is not listed
    fn search(&self, provider: &str, request: KbSearchRequest) -> Result<KbHits, String>;
    fn read(&self, provider: &str, request: KbReadRequest) -> Result<KbDocument, String>;
}
#[non_exhaustive] pub struct LoadedProvider { pub info: KbProviderInfo, pub origin: String }   // the entry or extension of canoa.cfg that loads it
#[non_exhaustive] pub struct Knowledge { pub sources: Vec<KnowledgeSource>, pub caller: KnowledgeCaller, pub network: Option<Arc<Network>> }
#[non_exhaustive] pub struct KnowledgeSource { pub identity: String, pub digest: String, pub tree: OverlayTree, pub served: bool, pub options: Document }   // ::new(identity, digest, tree).served(bool).options(doc)
#[non_exhaustive] pub struct KnowledgeCaller { pub role: Option<String>, pub profile: Option<String>, pub env: Vec<(String, String)> }
#[non_exhaustive] pub enum ModelOperation { Complete, Embed, Rerank }   #[non_exhaustive] pub struct Served<T> { pub value: T, pub backend: String }
// `[host.kb]`, as the host reads it and hands it on (`canoa-host`'s config re-exports them): KbConfig { tools, chunk_bytes, overlap_bytes, retry_seconds, query_cache, provider_seconds, embedder: Option<KbEmbedder>, ranker: Option<KbRanker>, search: Option<KbSearch> }; KbEmbedder::new(choice, model), KbRanker::new(choice, model), KbSearch::new(choice)
```

The facts of a connection come after its layers have opened (the profile is applied from the client's first message), so a layer reads `connection(id)` when the client's `initialize` reaches the agent, not in `open`; the host's own launch line comes first and means nothing to a layer. A `choice` is a backend id or `default` (what `[assist.OPERATION]` says). The models are asked through the network the connection's profile chose.

`Vault` is the host's vault as a layer reaches it, never more: what accounts keep their credentials in stays the host's. A host with no layer library carries no secret tools, answers none of the `secrets/*` methods and lists no vaults to a page; its accounts work as before.

## `account_speech_output` (`canoa::speech::output::account`, feature `speech`)

Mirroring `account_speech` for text-to-speech: describes the voice services accounts of some kinds can call (`provider`, `standard`, `address`, `url`, `credential`, `endpoint` for a provider that takes `url`, `models`, `voices` and `styles` as settings, and those lists; `url` lies under `address`, so a key goes only to its own address). Checked by `tests/account_speech_output.rs` against `include/canoa.account_speech_output.{kinds,schemas}.json`.

```rust
#[guatiao::kind(name = "account_speech_output")]
pub trait AccountSpeechOutput: Send + Sync {
    fn describe(&self) -> Result<AccountSpeechOutputInfo, ProviderError>;
}
pub const KIND: &str = "account_speech_output";   pub const KIND_VERSIONS: [&str; 1] = ["1"];
pub struct AccountSpeechOutputInfo { pub services: Vec<AccountSpeechOutputService> }
pub struct AccountSpeechOutputService { pub id, pub title, pub summary, pub location, pub standard, pub address, pub url, pub credential, pub provider: String, pub endpoint: bool, pub models, pub voices, pub styles: Vec<String> }
```

## `sdk_provider` (`canoa::sdk`, feature `sdk`)

A vendor's client for an account type, which the host's `assist` service asks for chat, embeddings, rerank, transcription and speech. A provider never sees the key and never opens a socket: it is lent HTTP bound to one address, and every request goes through it. Plain data, the same in every language; the kinds are in `include/canoa.sdk_provider.kinds.json` (`sdk_provider`, `sdk`, `lent_http`) and every model's schema in `include/canoa.sdk_provider.schemas.json`, both checked by `tests/sdk.rs` (`CANOA_SDK_WRITE_KINDS=1` rewrites them).

```rust
pub const KIND: &str = "sdk_provider";
pub const SERVER_ID: &str = "server";                // the built-in provider's id, which `[sdk.NAME] provider` names
pub const SIGNED_OUT_PREFIX: &str = "sign-in refused: ";   // an error message that starts with it says the key was refused
pub mod capability { pub const CHAT, EMBED, RERANK, SPEECH_TO_TEXT, TEXT_TO_SPEECH: &str; }   // an open set: the host passes any other id through

#[non_exhaustive] pub struct SdkInfo { pub id: String /* 1..32 lower-case letters and digits */, pub title: String, pub summary: String, pub location: String /* where the text goes */,
    pub standards: Vec<String> /* the credential standards it serves; empty: no account (a server by address) */, pub address: Option<String> /* pinned; else the account's model API */,
    pub credential: String, pub auth: Auth, pub capabilities: Vec<Capability>, pub schema: Option<Value>, pub form: Option<Value> }
SdkInfo::new(id, title);  .taking::<S>()  /* the settings S's schema and form */;  .can(capability);  .problem() -> Option<String>
#[non_exhaustive] pub struct Capability { pub id: String, pub stream: bool, pub max_batch: Option<u32>, pub max_batch_bytes: Option<u64> }
#[non_exhaustive] pub struct Auth { pub header: String, pub scheme: Option<String> }   // Auth::bearer() ("Authorization: Bearer KEY"), Auth::header("x-api-key"); the HOST writes it; `header` left out in a description reads as `authorization`
#[non_exhaustive] pub struct OpenRequest { pub address: String, pub settings: String /* JSON */ }
#[non_exhaustive] pub struct HttpRequest { pub method: String /* GET or POST */, pub path: String /* below the address, never a URL */, pub headers: Vec<Header>, pub body: Option<Bytes> /* bytes, so a recording or a multipart form goes as it is */, pub max_bytes: Option<u64>, pub timeout_secs: Option<u32> }
#[non_exhaustive] pub struct HttpReply { pub status: u16, pub body: Bytes, pub content_type: Option<String> }   // a status is an answer; a transport failure is an error; the body is what the service sent, whatever it is (HttpReply::new(status, text_or_bytes), .with_content_type(..), .text() lossy UTF-8)
// HttpRequest::get(path), post_json(path, text), post_bytes(path, content_type, bytes), post_multipart(path, Multipart); Multipart::new(boundary).text(name, value).file(name, file_name, content_type, bytes) builds a multipart/form-data body (.content_type(), .finish())
#[non_exhaustive] pub struct ChatRequest { pub model, system: Option<String>, messages: Vec<ChatMessage>, max_tokens: Option<u32>, temperature: Option<f32>, json: bool }   // ChatRequest::ask(model, text)
#[non_exhaustive] pub struct ChatReply { pub text: String, pub input_tokens: Option<u64>, pub output_tokens: Option<u64> }
#[non_exhaustive] pub struct EmbedRequest { pub model, inputs: Vec<String>, dimensions: Option<u32> }   // EmbedReply { vectors: Vec<Vec<f32>>, input_tokens }
#[non_exhaustive] pub struct RerankRequest { pub model, query, passages: Vec<String>, top: Option<u32> }   // RerankReply { results: Vec<Ranked { index: u32, score: f64 }> }, best first

#[kind(object)] pub trait LentHttp { fn request(&self, HttpRequest) -> Result<HttpReply, ProviderError>; fn stream(&self, HttpRequest) -> Result<Object<dyn LentBody>, ProviderError>; }   // the host's: the credential applied, the person's network, redirects refused, nothing outside the address; `stream` answers once the head has come, `max_bytes` counts across the chunks, `timeout_secs` runs to the last byte
#[kind(object)] pub trait LentBody { fn head(&self) -> Result<BodyHead>; fn next(&self) -> Result<BodyChunk>; fn stop(&self) -> Result<()>; }   // a body being received: `BodyHead { status, content_type, headers }`, `BodyChunk { data: Option<Bytes> }` (`BodyChunk::of(bytes)`, `::end()`; no data is the end, an error says why it could not finish); `testing::Recorded::pieces(n)` hands a canned body out `n` bytes at a time
#[kind(object)] pub trait Sdk { fn models(&self) -> Result<ModelListing>; fn chat(&self, ChatRequest) -> Result<ChatReply>; fn embed(&self, EmbedRequest) -> Result<EmbedReply>; fn rerank(&self, RerankRequest) -> Result<RerankReply>; fn transcribe(&self, TranscribeRequest) -> Result<TranscribeReply>; fn speak(&self, SpeakRequest) -> Result<SpeakReply>; fn speak_stream(&self, SpeakRequest) -> Result<Object<dyn AudioStream>>; }   // the host calls only what `describe` declared; `speak_stream` only when `text_to_speech` says `stream` (`Capability::new(..).streaming()`), and `OpenAiShaped` streams `/audio/speech` through `LentHttp::stream` (whole 16-bit samples in each `SpeakChunk`; `OpenAiSdk` and `Server` say `stream`)
#[kind(object)] pub trait AudioStream { fn next(&self) -> Result<SpeakChunk>; fn stop(&self) -> Result<()>; }   // sound as it is made: `next` waits for a chunk, a `SpeakChunk` with no `audio` is the end; `contract::run` reads one to its end
#[kind] pub trait SdkProvider { fn describe(&self) -> Result<SdkInfo>; fn open(&self, OpenRequest, Object<dyn LentHttp>) -> Result<Object<dyn Sdk>>; }
pub fn undeclared(operation) -> ProviderError          // UNSUPPORTED
pub fn models_for(models: &[ModelInfo], capability: &str) -> Filtered { offered, unreported }   // a model that reports capabilities and lacks this one is left out; one that reports none is kept apart
```

`ModelListing` and `ModelInfo` are `coqui-acp-api`'s: a model carries `capabilities` (empty means not reported, never none), `capabilities_from` and `limits`.

`transcribe` (capability `speech_to_text`) and `speak` (`text_to_speech`) carry audio as bytes, not as a list: `Audio { encoding, rate, channels, data: Bytes }` (`Audio::pcm(rate, bytes)`). A whole recording goes in and the whole sound comes back; the live recording with partial text (`speech_provider`) and the voice that plays as it is made (`speech_output`) stay their own kinds.

```rust
#[non_exhaustive] pub struct TranscribeRequest { pub model: Option<String>, pub audio: Audio, pub language: Option<String> /* BCP 47 */, pub vocabulary: Vec<String> }   // TranscribeRequest::new(audio)
#[non_exhaustive] pub struct SpeakChunk { pub audio: Option<Audio> }   // SpeakChunk::of(audio), SpeakChunk::end()
#[non_exhaustive] pub struct TranscribeReply { pub text: String, pub language: Option<String>, pub duration_ms: Option<u64> }   // TranscribeReply::new(text)
#[non_exhaustive] pub struct SpeakRequest { pub model: Option<String>, pub text: String, pub voice: Option<String>, pub style: Option<String>, pub speed: Option<f64>, pub language: Option<String> }   // SpeakRequest::new(text)
#[non_exhaustive] pub struct SpeakReply { pub audio: Audio }
```

`Sdk::transcribe` and `Sdk::speak` are called only when `describe` declared the capability; `OpenAiShaped` implements both for OpenAI's shape (`POST /audio/transcriptions`: a multipart form with `model`, `response_format=json`, the primary subtag of `language`, `prompt` from the vocabulary and the recording as `file`, raw `pcm_s16le` wrapped as WAV and `wav`, `mp3`, `flac`, `opus`, `webm`, `m4a` sent as they are; `POST /audio/speech`: JSON with `model`, `input`, `voice`, `speed` (0.25 to 4), `instructions` from the style and `response_format=pcm`, answered as `pcm_s16le` at 24000 Hz mono; both name their model), and a vendor declares them by listing the capabilities (`OpenAiShaped::styles` gives the table of `name=instruction` a style is looked up in; with none the style is sent as the instruction). The `server` provider does not offer them yet. The contract runs each one a provider describes (a transcribe of 0.1 s of silence, which may answer empty text; a speak that must answer audio).

`canoa::sdk::OpenAiShaped` is the client of an OpenAI-shaped service (`/models`, `/chat/completions`, `/embeddings`, `/rerank`; paths start with `/v1` unless the address ends with it): a vendor builds it with its own `Dialect` (the token cap's key, which models take no temperature) and a model `rule`; the built-in `Server` (`canoa::sdk::Server`, id `server`) builds it for any address, stamping the capabilities the person declared in `capabilities` on its models; it describes `chat`, `embed`, `rerank`, `speech_to_text` and `text_to_speech`, and the host offers the two audio ones for a `[sdk.NAME]` only when its `capabilities` name them. `canoa::sdk::testing::Recorded` is a `LentHttp` that answers recorded routes and records what it was asked; `canoa::sdk::contract::run(provider, &Fixtures)` holds a provider to the contract (describes itself offerably, does every operation it describes, asks only for paths, carries no credential header).
