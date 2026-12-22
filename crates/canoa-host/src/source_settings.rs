//! The settings a source file declares, compared with the policy: which of them a rule (`[policies.NAME."source.SETTING"]`) names,
//! what the entry (or the schema's default) holds there, and what the rule says of it. The schema is read without running the file
//! (`provider::source_schema`), so the same comparison serves the form that adds a source, canoa.cfg's check and the start of the
//! host.

use std::path::Path;

use canoa::policy::{Policy, SettingType, SettingValue, SourceSetting, Verdict};
use serde_json::{Map, Value};

use crate::config::{Config, Origin};

/// How deep into nested objects a schema is walked for settings a rule may name.
const DEPTH: usize = 4;

/// What the policy says of one setting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Said {
    /// The setting's path in the source's schema, `limits.memory`.
    pub path: String,
    /// What the rule says.
    pub verdict: Verdict,
}

impl Said {
    pub(crate) fn text(&self) -> &str {
        self.verdict.text().unwrap_or("")
    }
}

/// The type word of a schema member: `type`, `null` allowed beside it, or text for a closed set of names.
fn type_word(node: &Value) -> Option<&str> {
    match node.get("type") {
        Some(Value::String(word)) => Some(word),
        Some(Value::Array(words)) => words
            .iter()
            .filter_map(Value::as_str)
            .find(|word| *word != "null"),
        _ if node.get("enum").is_some() => Some("string"),
        _ => None,
    }
}

fn scalar(word: &str) -> Option<SettingType> {
    match word {
        "string" => Some(SettingType::Text),
        "integer" => Some(SettingType::Integer),
        "number" => Some(SettingType::Number),
        "boolean" => Some(SettingType::Boolean),
        _ => None,
    }
}

/// The type of a schema member a rule can compare, and whether it is a list of it.
fn kind_of(node: &Value) -> Option<(SettingType, bool)> {
    match type_word(node)? {
        "array" => scalar(type_word(node.get("items")?)?).map(|ty| (ty, true)),
        word => scalar(word).map(|ty| (ty, false)),
    }
}

fn text_of(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Bool(flag) => Some(flag.to_string()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

/// What the member holds: the entry's value, else the schema's default, else nothing.
fn held(value: Option<&Value>, node: &Value, list: bool) -> SettingValue {
    let found = value
        .filter(|value| !value.is_null())
        .or_else(|| node.get("default").filter(|value| !value.is_null()));
    match (found, list) {
        (Some(Value::Array(items)), true) => {
            SettingValue::Items(items.iter().filter_map(text_of).collect())
        }
        (Some(value), true) => {
            text_of(value).map_or(SettingValue::Unset, |text| SettingValue::Items(vec![text]))
        }
        (Some(value), false) => text_of(value).map_or(SettingValue::Unset, SettingValue::One),
        (None, _) => SettingValue::Unset,
    }
}

// typed-boundary: free-form a source file's settings schema is its own, and the values are the entry's own table
fn walk(
    schema: &Value,
    values: Option<&Value>,
    path: &mut Vec<String>,
    out: &mut Vec<(String, SourceSetting)>,
) {
    let Some(members) = schema.get("properties").and_then(Value::as_object) else {
        return;
    };
    for (name, node) in members {
        path.push(name.clone());
        let value = values.and_then(|values| values.get(name));
        if let Some((ty, list)) = kind_of(node) {
            out.push((
                path.join("."),
                SourceSetting {
                    ty,
                    list,
                    value: held(value, node, list),
                },
            ));
        } else if path.len() < DEPTH {
            walk(node, value, path, out);
        }
        path.pop();
    }
}

/// What `policy` says of each setting of the source `schema` declares that a rule names, with `settings` as the entry gives them
/// (a setting it leaves out reads as the schema's default). `owner` says whose settings in words (`host.agents.mine`). Nothing for a
/// setting that meets its rule or that no rule names.
pub(crate) fn judge(
    policy: &Policy,
    owner: &str,
    schema: &Value,
    settings: &Map<String, Value>,
) -> Vec<Said> {
    if !policy.has_source_rules() {
        return Vec::new();
    }
    let mut found = Vec::new();
    let held = Value::Object(settings.clone());
    walk(schema, Some(&held), &mut Vec::new(), &mut found);
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
        .into_iter()
        .filter_map(|(path, setting)| {
            let verdict = policy.judge_source_setting(
                &format!("{owner}: source setting {path}"),
                &path,
                &setting,
            );
            (verdict != Verdict::Met).then_some(Said { path, verdict })
        })
        .collect()
}

/// The first refusal among `said`, in the rule's words.
pub(crate) fn refusal(said: &[Said]) -> Option<&str> {
    said.iter()
        .find(|each| each.verdict.is_refused())
        .map(Said::text)
}

/// What the policy says of the source file `file` added with `settings`; nothing when the policy holds no rule for a source's
/// settings, or when the file cannot be read as a source (loading it says why).
pub(crate) fn judge_file(
    policy: &Policy,
    owner: &str,
    file: &Path,
    settings: &Map<String, Value>,
) -> Vec<Said> {
    if !policy.has_source_rules() {
        return Vec::new();
    }
    crate::provider::source_schema(file)
        .map(|schema| judge(policy, owner, &schema, settings))
        .unwrap_or_default()
}

/// The notes for every source `config` names whose settings a rule of its policy reports (or refuses, which stops the source where
/// it loads), each in words that start with what names it.
pub(crate) fn notes(config: &Config) -> Vec<String> {
    if !config.policy.has_source_rules() {
        return Vec::new();
    }
    let mut notes = Vec::new();
    // A provider entry's source is served in a process of its own and is no harness's, so it is not among `origins`.
    let providers = config.entries.iter().filter_map(|entry| match &entry.kind {
        crate::EntryKind::Provider { origin, .. } => Some((entry.name.as_str(), origin)),
        _ => None,
    });
    let others = crate::control::providers::origins(config)
        .into_iter()
        .map(|(name, origin, _)| (name, origin));
    for (name, origin) in providers.chain(others) {
        let Origin::Source { file, settings, .. } = origin else {
            continue;
        };
        notes.extend(
            judge_file(&config.policy, name, file, &settings.to_json())
                .iter()
                .map(|said| said.text().to_owned()),
        );
    }
    notes
}

#[cfg(test)]
#[path = "source_settings_tests.rs"]
mod tests;
