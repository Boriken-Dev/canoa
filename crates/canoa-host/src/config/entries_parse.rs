//! Entry, provider, harness, extension, tool, and transport table parsers.

use alloc::string::String;
use alloc::vec::Vec;
use core::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use coqui_acp_api::guatiao::{Map, MapError, TryAsRef, Value};
use coqui_peer_webcrypto::PeerId;

use super::profiles::absolute_paths;
use super::raw::{Named, RawAppAgent, RawAsks, RawCommon, RawTool};
use super::sections::{check_title, invalid, plain_absolute};
use super::{
    ConfigError, DEFAULT_MAX_PEERS, Entry, EntryKind, ExtensionCheck, HarnessOptions, ImportSearch,
    Listen, MAX_NAME, Origin, RemoteAgent, SETTING_SOURCES, Settings, TransportListen,
};
use crate::tool::ToolSpec;

/// The harnesses the host carries: providers of `acp_harness` its bundled agents register in this process.
pub fn built_in_harnesses() -> impl Iterator<Item = &'static str> {
    crate::bundled::harnesses()
}

/// Whether the host itself carries the harness provider `id`.
#[must_use]
pub fn is_built_in_harness(id: &str) -> bool {
    crate::bundled::is_harness(id)
}

/// The keys that say where an outside provider's code is.
pub(super) struct OriginKeys<'a> {
    pub(super) library: Option<&'a str>,
    pub(super) source: Option<&'a str>,
    pub(super) source_settings: Option<Map>,
    pub(super) import_search: Option<&'a str>,
}

/// `pin` with `root`, or `sha256` alone: what the Store recorded of an extension it installed.
pub(super) fn extension_check(
    name: &str,
    base: &Path,
    origin: &Origin,
    pin: Option<String>,
    sha256: Option<String>,
    root: Option<String>,
) -> Result<Option<ExtensionCheck>, ConfigError> {
    let hex = |text: &str| text.len() == 64 && text.bytes().all(|byte| byte.is_ascii_hexdigit());
    match (pin, sha256, root) {
        (None, None, None) => Ok(None),
        (Some(pin), None, Some(root)) => {
            if !pin.strip_prefix("sha256:").is_some_and(hex) {
                return Err(invalid(name, "pin is sha256: and 64 hexadecimal digits"));
            }
            if root.is_empty() {
                return Err(invalid(name, "root must not be empty"));
            }
            let root = base.join(root);
            Ok(Some(ExtensionCheck::Tree {
                root: std::path::absolute(&root).unwrap_or(root),
                pin,
            }))
        }
        (None, Some(sha256), None) => {
            if !hex(&sha256) {
                return Err(invalid(name, "sha256 is 64 hexadecimal digits"));
            }
            if !matches!(origin, Origin::Library(_)) {
                return Err(invalid(name, "sha256 goes with library, not source"));
            }
            Ok(Some(ExtensionCheck::File { sha256 }))
        }
        _ => Err(invalid(
            name,
            "pin goes with root, and sha256 stands alone: an extension has one or the other",
        )),
    }
}

/// Where an entry's provider is loaded from, `None` when the entry names no library or source. Relative paths are taken
/// from `base`, canoa.cfg's directory.
pub(super) fn origin_of(
    name: &str,
    base: &Path,
    directory: &Path,
    keys: OriginKeys<'_>,
) -> Result<Option<Origin>, ConfigError> {
    let file = |path: &str| {
        if path.is_empty() {
            return Err(invalid(name, "library or source must not be empty"));
        }
        let path = base.join(path);
        Ok(std::path::absolute(&path).unwrap_or(path))
    };
    match (keys.library, keys.source, keys.source_settings) {
        (Some(_), Some(_), _) => Err(invalid(name, "library and source exclude each other")),
        (None, None, None) if keys.import_search.is_none() => Ok(None),
        (None, None, _) => Err(invalid(
            name,
            "source_settings and import_search go with source",
        )),
        (Some(_), None, Some(_)) => {
            Err(invalid(name, "source_settings go with source, not library"))
        }
        (Some(_), None, None) if keys.import_search.is_some() => {
            Err(invalid(name, "import_search goes with source, not library"))
        }
        (Some(library), None, None) => Ok(Some(Origin::Library(file(library)?))),
        (None, Some(source), settings) => {
            let mut settings = Settings::new(settings.unwrap_or_default());
            absolute_paths(name, directory, &mut settings)?;
            // QuickJS is built into the host: a source named so is no file.
            let bundled = source == crate::provider::BUNDLED_JS;
            let import_search = match keys.import_search {
                None => ImportSearch::default_for(&settings),
                Some(text) => ImportSearch::named(text)
                    .ok_or_else(|| invalid(name, "import_search is library or path"))?,
            };
            Ok(Some(Origin::Source {
                file: if bundled {
                    PathBuf::from(source)
                } else {
                    file(source)?
                },
                settings,
                import_search,
                import_search_named: keys.import_search.is_some(),
            }))
        }
    }
}

/// The `settings` of a built-in entry: a key the profile's access replaces is refused, since access is the same for every
/// harness, and a relative `executable` is made absolute against canoa.cfg's directory, as the entry's own key is, since the
/// command line runs in a session's directory, which a client chooses.
pub(super) fn built_in_settings(
    name: &str,
    settings: Option<Settings>,
    executable_key: bool,
    directory: &Path,
) -> Result<Option<Settings>, ConfigError> {
    let Some(settings) = settings else {
        return Ok(None);
    };
    let mut map = settings.as_map().clone();
    if executable_key && map.contains_key("executable") {
        return Err(invalid(
            name,
            "executable is set twice: as a key and in settings",
        ));
    }
    for key in [
        "permission_mode",
        "approval_policy",
        "sandbox",
        "access",
        "allow_client_access",
    ] {
        if map.contains_key(key) {
            return Err(invalid(
                name,
                &format!(
                    "settings.{key} is not taken: the access is the profile's (access = {{ sandbox, network, approvals }}), the same for every harness"
                ),
            ));
        }
    }
    match map.get("executable").map(TryAsRef::<str>::try_as_ref) {
        None => {}
        Some(Some("")) => return Err(invalid(name, "settings.executable is empty")),
        Some(Some(path)) => {
            if path.contains(['/', '\\']) && !Path::new(path).is_absolute() {
                let absolute = directory.join(path).to_string_lossy().into_owned();
                map.set("executable", absolute);
            }
        }
        Some(None) => return Err(invalid(name, "settings.executable must be text")),
    }
    Ok(Some(Settings::new(map)))
}

/// An entry's own keys, checked against what the provider of `origin` (`None` for bundled) takes, and refused for the others.
/// A key that `settings` also holds is refused: the entry would say it twice.
pub(super) fn harness_options(
    name: &str,
    harness: &str,
    origin: Option<&crate::generation::Checked>,
    agent: &RawAsks,
    settings: Option<&Settings>,
) -> Result<HarnessOptions, ConfigError> {
    if agent.setting_sources.is_some()
        && !crate::vendors::declares(origin, harness, "setting_sources")
            .map_err(|why| invalid(name, &why.to_string()))?
    {
        return Err(invalid(
            name,
            &format!("setting_sources is not a setting of harness {harness}"),
        ));
    }
    if agent.setting_sources.is_some()
        && settings.is_some_and(|settings| settings.as_map().contains_key("setting_sources"))
    {
        return Err(invalid(
            name,
            "setting_sources is set twice: as a key and in settings",
        ));
    }
    if let Some(sources) = &agent.setting_sources
        && sources
            .iter()
            .any(|source| !SETTING_SOURCES.contains(&source.as_str()))
    {
        return Err(invalid(
            name,
            &format!("setting_sources holds only {}", SETTING_SOURCES.join(", ")),
        ));
    }
    Ok(HarnessOptions {
        setting_sources: agent.setting_sources.clone(),
        cache_lifetime: None,
        login_dir: None,
        usual_login: false,
    })
}

/// A tool entry: the keys every entry has, then the rest as the tool's own rules. Errors name a setting, never a value.
pub(super) fn tool_of(
    name: &str,
    base: &Path,
    directory: &Path,
    raw: RawTool,
) -> Result<(RawCommon, ToolSpec), ConfigError> {
    let transport = transport_of(
        name,
        base,
        directory,
        TransportKeys {
            id: raw.transport,
            library: raw.transport_library,
            source: raw.transport_source,
            source_settings: raw.transport_source_settings,
            import_search: raw.transport_import_search,
            settings: raw.transport_settings,
        },
    )?;
    let max_peers = raw.max_peers;
    let spec: ToolSpec = guatiao_serde::adapt::from_value(&Value::from(raw.settings))
        .map_err(|error| invalid(name, &tool_refusal(&error)))?;
    spec.check().map_err(|what| invalid(name, &what))?;
    let common = RawCommon {
        listen: raw.listen,
        transport,
        working_roots: raw.working_roots,
        worktrees: raw.worktrees,
        peers: raw.peers,
        max_peers,
    };
    Ok((common, spec))
}

/// What a tool's own rules that the host cannot read are told as: the setting's name for a missing one, never a value.
fn tool_refusal(error: &MapError) -> String {
    match error {
        MapError::MissingKey { key } => format!("missing field `{key}`"),
        MapError::BadValue { expected, .. } if expected == "a key the type declares" => {
            "a setting this host does not know".to_owned()
        }
        _ => "a setting has the wrong type".to_owned(),
    }
}

/// `[agents.NAME]` tables that name a `program`, as entries reached over [`crate::Local`] only. A table with no `program`
/// (the app keeps an agent's profile there) names no command and is let go by.
pub(super) fn local_agents_of(agents: &Named<RawAppAgent>) -> Result<Vec<Entry>, ConfigError> {
    let mut out = Vec::new();
    for (name, agent) in agents.iter() {
        let Some(program) = &agent.program else {
            continue;
        };
        // A name the app shows, so any text a person can read: it is never part of an address.
        if name.is_empty() || name.chars().count() > MAX_NAME || name.chars().any(char::is_control)
        {
            return Err(ConfigError::Invalid {
                entry: None,
                what: format!(
                    "an agent's name has 1 to {MAX_NAME} characters, none of them control characters"
                ),
            });
        }
        let bad = |what: &str| ConfigError::Invalid {
            entry: Some(name.clone()),
            what: format!("agents.{name}: {what}"),
        };
        if name == crate::control::NAME {
            return Err(bad("that name is the host's control channel"));
        }
        if program.is_empty() {
            return Err(bad("program is not text"));
        }
        let args = agent.args.clone().unwrap_or_default();
        let usage = usage_of_command(program, &args);
        let mut entry = entry(
            name.clone(),
            EntryKind::Agent {
                program: OsString::from(program),
                args: args.into_iter().map(OsString::from).collect(),
                profiles: Vec::new(),
                usage,
                usage_settings: None,
            },
            RawCommon {
                listen: None,
                transport: None,
                working_roots: Vec::new(),
                worktrees: None,
                peers: None,
                max_peers: None,
            },
        )?;
        entry.local = true;
        out.push(entry);
    }
    Ok(out)
}

/// `[agents.NAME]` tables that carry an `a2a` table: agents on another machine. A name a program has is not reused, and one
/// table is not both.
pub(super) fn remote_agents_of(
    agents: &Named<RawAppAgent>,
    local: &[Entry],
) -> Result<Vec<RemoteAgent>, ConfigError> {
    let mut out = Vec::new();
    for (name, agent) in agents.iter() {
        let Some(remote) = &agent.a2a else {
            continue;
        };
        let bad = |what: &str| ConfigError::Invalid {
            entry: Some(name.clone()),
            what: format!("agents.{name}.a2a: {what}"),
        };
        if name.is_empty() || name.chars().count() > MAX_NAME || name.chars().any(char::is_control)
        {
            return Err(bad(
                "the name is empty, too long or holds a control character",
            ));
        }
        if agent.program.is_some() || local.iter().any(|entry| &entry.name == name) {
            return Err(bad("an agent is a program or another machine's, not both"));
        }
        let text = |value: &Option<String>, key: &str| -> Result<Option<String>, ConfigError> {
            match value {
                None => Ok(None),
                Some(text) if !text.is_empty() => Ok(Some(text.clone())),
                Some(_) => Err(bad(&format!("{key} is not text"))),
            }
        };
        let url = text(&remote.url, "url")?.ok_or_else(|| bad("url is needed"))?;
        if !url.starts_with("ws://") {
            return Err(bad("url is a ws:// address"));
        }
        let peer = text(&remote.peer, "peer")?
            .ok_or_else(|| bad("peer is needed: the key the other host proves"))?
            .parse::<PeerId>()
            .map_err(|_| bad("peer is not a peer id"))?;
        let title = text(&remote.title, "title")?;
        if let Some(title) = &title {
            check_title(name, title)?;
        }
        out.push(RemoteAgent {
            name: name.clone(),
            title,
            url,
            peer,
            source: text(&remote.source, "source")?,
        });
    }
    Ok(out)
}

/// The usage reader of the bundled agent whose own command `program` with `args` is, whatever the program's directory or
/// extension: its quota is read beside its turns.
pub(super) fn usage_of_command(program: &str, args: &[String]) -> Option<String> {
    let name = program.rsplit(['/', '\\']).next().unwrap_or(program);
    let stem = name.rsplit_once('.').map_or(name, |(stem, extension)| {
        if matches!(
            extension.to_ascii_lowercase().as_str(),
            "exe" | "cmd" | "bat"
        ) {
            stem
        } else {
            name
        }
    });
    crate::bundled::ALL.iter().find_map(|bundle| {
        let preset = &bundle.preset;
        let same = preset.program.eq_ignore_ascii_case(stem)
            && preset.args.len() == args.len()
            && preset
                .args
                .iter()
                .zip(args)
                .all(|(own, given)| own == given);
        preset.usage.filter(|_| same).map(str::to_owned)
    })
}

/// The keys of an entry that name a `transport` provider and where it loads from.
pub(super) struct TransportKeys {
    pub(super) id: Option<String>,
    pub(super) library: Option<String>,
    pub(super) source: Option<String>,
    pub(super) source_settings: Option<Map>,
    pub(super) import_search: Option<String>,
    pub(super) settings: Option<Map>,
}

/// An entry's `transport` provider, before its endpoint is joined to it.
pub(super) struct TransportSpec {
    id: String,
    origin: Option<Origin>,
    settings: Option<Settings>,
}

/// The transport an entry names, `None` when it names none. Relative paths are taken from `base`, as a harness's are; the id is
/// `pipe` or `websocket` (built in) or an outside provider's, which `transport_library` or `transport_source` loads.
pub(super) fn transport_of(
    name: &str,
    base: &Path,
    directory: &Path,
    keys: TransportKeys,
) -> Result<Option<TransportSpec>, ConfigError> {
    let Some(id) = keys.id else {
        let stray = [
            (keys.library.is_some(), "transport_library"),
            (keys.source.is_some(), "transport_source"),
            (keys.source_settings.is_some(), "transport_source_settings"),
            (keys.import_search.is_some(), "transport_import_search"),
            (keys.settings.is_some(), "transport_settings"),
        ];
        return match stray.iter().find(|(set, _)| *set) {
            Some((_, key)) => Err(invalid(name, &format!("{key} goes with transport"))),
            None => Ok(None),
        };
    };
    if id.is_empty() {
        return Err(invalid(name, "transport must not be empty"));
    }
    let origin = origin_of(
        name,
        base,
        directory,
        OriginKeys {
            library: keys.library.as_deref(),
            source: keys.source.as_deref(),
            source_settings: keys.source_settings,
            import_search: keys.import_search.as_deref(),
        },
    )
    .map_err(|error| match error {
        ConfigError::Invalid { entry, what } => ConfigError::Invalid {
            entry,
            what: format!("transport: {what}"),
        },
        other => other,
    })?;
    let built_in = crate::transport::BUILT_IN_TRANSPORTS.contains(&id.as_str());
    if built_in && origin.is_some() {
        return Err(invalid(
            name,
            "pipe and websocket are built in: transport_library and transport_source load an outside provider under its own id",
        ));
    }
    if origin.is_none() && !built_in {
        return Err(invalid(
            name,
            "transport is pipe, websocket, or the id of an outside provider that transport_library or transport_source loads",
        ));
    }
    let settings = keys.settings.map(Settings::new);
    Ok(Some(TransportSpec {
        id,
        origin,
        settings,
    }))
}

pub(super) fn entry(
    name: String,
    kind: EntryKind,
    common: RawCommon,
) -> Result<Entry, ConfigError> {
    let listen = match (common.transport, common.listen) {
        (None, None) => Listen::Address(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)),
        (None, Some(text)) => Listen::parse(&text).map_err(|what| invalid(&name, &what))?,
        (Some(_), None) => {
            return Err(invalid(
                &name,
                "listen is the endpoint the transport listens on, and is required with transport",
            ));
        }
        (Some(spec), Some(endpoint)) => {
            if endpoint.is_empty() {
                return Err(invalid(&name, "listen is empty"));
            }
            Listen::Transport(alloc::boxed::Box::new(TransportListen {
                id: spec.id,
                origin: spec.origin,
                settings: spec.settings,
                endpoint,
            }))
        }
    };
    let mut working_roots = Vec::new();
    for root in common.working_roots {
        let root = PathBuf::from(root);
        if !plain_absolute(&root) {
            return Err(invalid(
                &name,
                "a working root must be an absolute path with no . or .. in it",
            ));
        }
        working_roots.push(root);
    }
    let peers = common
        .peers
        .map(|peers| {
            peers
                .iter()
                .map(|peer| peer.parse::<PeerId>())
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| invalid(&name, "a peer is not a peer id"))
        })
        .transpose()?;
    let max_peers = common.max_peers.unwrap_or(DEFAULT_MAX_PEERS);
    if max_peers == 0 {
        return Err(invalid(&name, "max_peers must be at least 1"));
    }
    Ok(Entry {
        name,
        kind,
        listen,
        working_roots,
        worktrees: common.worktrees.unwrap_or(true),
        peers,
        max_peers,
        title: None,
        local: false,
        shared: false,
        environment: None,
        shared_idle: None,
        shared_permission_window: None,
        shared_keep_log: true,
        shared_log_entries: None,
        shared_log_bytes: None,
        shell: None,
    })
}

pub(super) fn check_unique(entries: &[Entry]) -> Result<(), ConfigError> {
    for (index, entry) in entries.iter().enumerate() {
        for earlier in &entries[..index] {
            if earlier.name == entry.name {
                return Err(invalid(&entry.name, "two entries share this name"));
            }
            if entry.listen.is_fixed() && earlier.listen.same_place(&entry.listen) {
                return Err(invalid(
                    &entry.name,
                    "another entry listens on the same address",
                ));
            }
        }
    }
    Ok(())
}
