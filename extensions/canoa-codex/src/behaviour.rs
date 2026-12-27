//! What Canoa does for Codex beyond its description: the variables an account sets, where a login lives, the shell word and the
//! sessions its program kept in its own folder.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "folders and files are std's"
)]

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use std::path::{Path, PathBuf};

use canoa::vendor::sessions::{
    files, folders, found, json_lines, listing, name_of, tidy, window_lines,
};
use canoa::vendor::{
    HistoryAnswer, HistoryRequest, LoginFile, OwnMcpRequest, SessionListing, SessionsRequest,
    ShellAdvice, Variable, WithoutOwnMcp,
};
use coqui_acp_api::guatiao::Status;
use coqui_acp_api::guatiao::library::ProviderError;
use coqui_acp_api::guatiao::{FromValue, Map};
use coqui_acp_history::Body;
use coqui_acp_history::conversation::is_uuid;
use serde_json::Value;

use crate::acp::accounts::{AUTH_FILE, CHATGPT, FILE_KEY, variables};
use crate::acp::history::{DEFAULT_MAX_BYTES, codex_home, export};

pub(crate) fn account_variables(grant: &coqui_acp_api::AccountGrant) -> Vec<Variable> {
    variables(grant)
        .into_iter()
        .map(|(name, value)| Variable::new(name, value))
        .collect()
}

pub(crate) fn login_file(kind: &str) -> Option<LoginFile> {
    (kind == CHATGPT).then(|| LoginFile::new(FILE_KEY, AUTH_FILE))
}

/// Codex has no setting for its shell: it looks for `pwsh` and `powershell` on the `PATH` on Windows and takes the account's login
/// shell elsewhere.
pub(crate) fn shell_advice() -> ShellAdvice {
    ShellAdvice::cannot(
        "Codex has no setting that names its shell: it looks for pwsh or powershell on the PATH on Windows and uses the account's login shell elsewhere",
    )
}

/// The part of Codex's `config.toml` that names its MCP servers.
#[derive(serde::Deserialize, Default)]
struct Named {
    #[serde(default)]
    mcp_servers: BTreeMap<String, serde::de::IgnoredAny>,
}

/// A server of Codex's configuration, turned on or off.
#[derive(serde::Serialize)]
struct Switch {
    enabled: bool,
}

/// The servers `file` names: none where there is no file. A file that cannot be read or is not Codex's is an error, since the servers
/// in it are then not known.
fn named_in(file: &Path) -> Result<Named, ProviderError> {
    let unknown = |why: &str| ProviderError::new(Status::GUATIAO_ERR_BAD_VALUE, why);
    match std::fs::read_to_string(file) {
        Ok(text) => toml::from_str(&text).map_err(|_| {
            unknown("Codex's config.toml is not one its MCP servers can be read from")
        }),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Named::default()),
        Err(error) => Err(unknown(&format!(
            "Codex's config.toml cannot be read: {error}"
        ))),
    }
}

/// Follow a dotted key. A server or the feature that starts it is omitted; for a table, remember whether its children are features.
fn keep_key(key: &str, mut in_features: bool) -> Option<bool> {
    for part in key.split('.') {
        if part == "mcp_servers"
            || (in_features && matches!(part, "apps" | "connectors" | "plugins"))
        {
            return None;
        }
        in_features = part == "features";
    }
    Some(in_features)
}

/// Removes server settings from a table and reports whether its original text needs replacing.
// typed-boundary: free-form Codex accepts arbitrary JSON values for its dotted CLI overrides.
fn take_servers(value: &mut Value, in_features: bool) -> bool {
    let Value::Object(table) = value else {
        return false;
    };
    let mut taken = false;
    table.retain(|key, held| {
        if let Some(features) = keep_key(key, in_features) {
            taken |= take_servers(held, features);
            true
        } else {
            taken = true;
            false
        }
    });
    taken
}

/// The entry's own `config`, a dotted key of Codex's to its value as JSON text or as the text itself, without what brings MCP servers.
fn own_config(settings: Option<&Map>) -> Result<BTreeMap<String, String>, ProviderError> {
    let held = settings.and_then(|settings| settings.get("config"));
    let Some(held) = held else {
        return Ok(BTreeMap::new());
    };
    let own = BTreeMap::<String, String>::from_value(held)
        .map_err(|error| ProviderError::new(Status::GUATIAO_ERR_BAD_VALUE, &error.to_string()))?;
    Ok(own
        .into_iter()
        .filter_map(|(key, text)| {
            let features = keep_key(&key, false)?;
            // typed-boundary: free-form a value of Codex's own configuration
            let table = serde_json::from_str::<Value>(&text).ok();
            let text = table
                .and_then(|mut value| take_servers(&mut value, features).then(|| value.to_string()))
                .unwrap_or(text);
            Some((key, text))
        })
        .collect())
}

/// Codex adds what it is started with to its `config.toml` and removes nothing for it, so each server the file of the request's folder
/// names is turned off by its name; those of Codex's own plugins and connectors go with the feature that brings them, and those of the
/// entry's own `config` are left out of it. With no folder to read, the file's servers have no names here and start.
pub(crate) fn without_own_mcp(request: &OwnMcpRequest) -> Result<WithoutOwnMcp, ProviderError> {
    let folder = request.folder.as_deref();
    let named = match folder {
        Some(folder) => named_in(&PathBuf::from(folder).join("config.toml"))?,
        None => Named::default(),
    };
    // Each member of the provider's `config` is a dotted key of Codex's and its value as JSON text.
    let mut config = own_config(request.settings.as_ref())?;
    config.extend(
        ["features.apps", "features.plugins"].map(|key| (key.to_owned(), "false".to_owned())),
    );
    if !named.mcp_servers.is_empty() {
        let off: BTreeMap<String, Switch> = named
            .mcp_servers
            .into_keys()
            .map(|name| (name, Switch { enabled: false }))
            .collect();
        let off = serde_json::to_string(&off).map_err(|error| {
            ProviderError::new(Status::GUATIAO_ERR_BAD_VALUE, &error.to_string())
        })?;
        config.insert("mcp_servers".to_owned(), off);
    }
    let mut without = WithoutOwnMcp::by_settings(&BTreeMap::from([("config".to_owned(), config)]))?;
    without.replace_tables = true;
    Ok(match folder {
        Some(_) => without,
        None => without.but_some_start(),
    })
}

/// Where Codex looks for its sessions: `CODEX_HOME` or `.codex` in the home.
fn home_of(request: &SessionsRequest) -> Option<PathBuf> {
    request
        .home
        .as_ref()
        .map(PathBuf::from)
        .or_else(|| codex_home(&BTreeMap::new(), false))
}

/// Whether the character before `id` in `name` is the dash that joins it to the time.
fn rest_is_dash(name: &str, id: &str) -> bool {
    name.strip_suffix(".jsonl")
        .and_then(|stem| stem.strip_suffix(id))
        .is_some_and(|front| front.ends_with('-'))
}

/// The sessions under `sessions/<year>/<month>/<day>/rollout-<time>-<uuid>.jsonl`.
pub(crate) fn sessions(request: &SessionsRequest) -> SessionListing {
    let home = home_of(request);
    let limit = usize::try_from(request.limit).unwrap_or(usize::MAX);
    let mut found_files = Vec::new();
    if let Some(home) = &home {
        'walk: for year in folders(&home.join("sessions")) {
            for month in folders(&year) {
                for day in folders(&month) {
                    for file in files(&day) {
                        let name = name_of(&file);
                        // `rollout-<time>-<id>.jsonl`: the id is the last 36 characters before the extension.
                        let id = name
                            .strip_prefix("rollout-")
                            .and_then(|rest| rest.strip_suffix(".jsonl"))
                            .filter(|rest| rest.len() > 36)
                            .and_then(|rest| rest.get(rest.len() - 36..));
                        if let Some(id) = id
                            && rest_is_dash(&name, id)
                            && is_uuid(id)
                            && let Some(each) = found(&file, id)
                        {
                            found_files.push(each);
                        }
                        if found_files.len() >= limit {
                            break 'walk;
                        }
                    }
                }
            }
        }
    }
    SessionListing::new(
        home.map(|home| home.to_string_lossy().into_owned()),
        DEFAULT_MAX_BYTES,
        listing(found_files, request, |path| peek(&json_lines(path))),
    )
}

/// The first thing the person said and the folder it was said in, from the JSON lines at the start of a session file.
fn peek(lines: &[String]) -> (Option<String>, Option<String>) {
    let (mut title, mut cwd) = (None, None);
    for line in lines {
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if cwd.is_none() {
            cwd = value
                .get("payload")
                .and_then(|payload| payload.get("cwd"))
                .and_then(Value::as_str)
                .map(tidy)
                .filter(|cwd| !cwd.is_empty());
        }
        if title.is_none() {
            title = prompt_text(&value)
                .map(|said| tidy(&said))
                .filter(|said| !said.is_empty());
        }
        if title.is_some() && cwd.is_some() {
            break;
        }
    }
    (title, cwd)
}

/// The text of a line that is the person speaking, not something the program put in their place.
fn prompt_text(value: &Value) -> Option<String> {
    let payload = value.get("payload")?;
    if value.get("type")?.as_str()? != "response_item"
        || payload.get("type")?.as_str()? != "message"
        || payload.get("role")?.as_str()? != "user"
    {
        return None;
    }
    let text = payload
        .get("content")?
        .as_array()?
        .iter()
        .find_map(|block| block.get("text").and_then(Value::as_str))?
        .to_owned();
    // Commands, caveats and injected instructions are the program's own, not the person's words.
    let trimmed = text.trim_start();
    (!trimmed.is_empty() && !trimmed.starts_with('<') && !trimmed.starts_with("# AGENTS.md"))
        .then_some(text)
}

pub(crate) fn session_history(request: &HistoryRequest) -> Result<HistoryAnswer, ProviderError> {
    let document = export(&request.text, &request.session)
        .map_err(|error| ProviderError::new(Status::GUATIAO_ERR_BAD_VALUE, &error.to_string()))?;
    if !document
        .lines
        .iter()
        .any(|line| matches!(line.body, Body::Prompt { .. }))
    {
        return Err(ProviderError::new(
            Status::GUATIAO_ERR_BAD_VALUE,
            "it holds no conversation",
        ));
    }
    let bytes = document
        .to_vec()
        .map_err(|error| ProviderError::new(Status::GUATIAO_ERR_INTERNAL, &error.to_string()))?;
    let title = peek(&window_lines(&request.text)).0;
    Ok(HistoryAnswer::new(
        String::from_utf8_lossy(&bytes).into_owned(),
        title,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use coqui_acp_api::guatiao::ToValue;

    fn asked(folder: Option<&str>) -> OwnMcpRequest {
        OwnMcpRequest::new(folder.map(str::to_owned))
    }

    /// The `config` setting [`without_own_mcp`] answers with, each key with its JSON text.
    fn config_of(request: &OwnMcpRequest) -> BTreeMap<String, String> {
        let settings = without_own_mcp(request).expect("answers").settings;
        let mut settings: BTreeMap<String, BTreeMap<String, String>> =
            FromValue::from_value(&settings.expect("settings")).expect("a table of tables");
        settings.remove("config").expect("the provider's setting")
    }

    #[test]
    fn each_server_codexs_own_file_names_is_turned_off_by_name() {
        let folder = std::env::temp_dir().join(format!("canoa-codex-mcp-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a folder");
        std::fs::write(
            folder.join("config.toml"),
            "model = \"m\"\n[mcp_servers.canoa-edge]\ncommand = \"canoa\"\n[mcp_servers.\"with.dot\"]\nurl = \"http://127.0.0.1:9/mcp\"\n",
        )
        .expect("the file");
        let config = config_of(&asked(folder.to_str()));
        std::fs::remove_dir_all(&folder).expect("removed");
        let servers: Value = serde_json::from_str(&config["mcp_servers"]).expect("JSON");
        assert_eq!(
            servers,
            serde_json::json!({"canoa-edge": {"enabled": false}, "with.dot": {"enabled": false}})
        );
        assert_eq!(config["features.plugins"], "false");
        assert_eq!(config["features.apps"], "false");
    }

    #[test]
    fn a_file_whose_servers_cannot_be_read_is_an_error() {
        let folder = std::env::temp_dir().join(format!("canoa-codex-bad-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a folder");
        std::fs::write(folder.join("config.toml"), "[mcp_servers.canoa-edge\n").expect("the file");
        let answer = without_own_mcp(&asked(folder.to_str()));
        std::fs::remove_dir_all(&folder).expect("removed");
        answer.expect_err("the servers are not known");
    }

    #[test]
    fn with_no_file_to_read_no_server_is_named() {
        for folder in [None, Some("/nowhere/at/all")] {
            let config = config_of(&asked(folder));
            assert_eq!(
                config.keys().map(String::as_str).collect::<Vec<_>>(),
                ["features.apps", "features.plugins"]
            );
        }
        let some_start = |folder| without_own_mcp(&asked(folder)).expect("answers").some_start;
        assert!(some_start(None), "the file's servers are not known");
        assert!(!some_start(Some("/nowhere/at/all")), "there are none");
    }

    #[test]
    fn the_entrys_own_config_keeps_everything_but_what_brings_servers() {
        let own = [
            ("mcp_servers", r#"{"docs":{"command":"docs"}}"#),
            ("mcp_servers.docs.command", "docs"),
            ("profiles.work.mcp_servers.docs.command", "docs"),
            (
                "profiles",
                r#"{"home":{"model":"m","mcp_servers":{"docs":{}},"features":{"plugins":true,"web":true}}}"#,
            ),
            ("profiles.work", r#"{"mcp_servers.docs":{},"model":"m"}"#),
            ("profiles.work.features.apps", "true"),
            ("features", r#"{"plugins":true,"web":true}"#),
            ("features.connectors", "true"),
            ("features.apps", "true"),
            ("features.web", "true"),
            ("model", "mcp_servers"),
            ("notify", r#"["mcp_servers"]"#),
        ];
        let own: BTreeMap<String, String> = own
            .map(|(key, text)| (key.to_owned(), text.to_owned()))
            .into();
        let mut settings = Map::new();
        settings.set("config", own.to_value().expect("a config"));
        let request = asked(None).with_settings(settings);
        let mut left = config_of(&request);
        let profiles: Value =
            serde_json::from_str(&left.remove("profiles").expect("profiles")).expect("JSON");
        assert_eq!(
            profiles,
            serde_json::json!({"home":{"model":"m","features":{"web":true}}})
        );
        let left: Vec<(&str, &str)> = left
            .iter()
            .map(|(key, text)| (key.as_str(), text.as_str()))
            .collect();
        assert_eq!(
            left,
            [
                ("features", r#"{"web":true}"#),
                ("features.apps", "false"),
                ("features.plugins", "false"),
                ("features.web", "true"),
                ("model", "mcp_servers"),
                ("notify", r#"["mcp_servers"]"#),
                ("profiles.work", r#"{"model":"m"}"#),
            ]
        );
    }
}
