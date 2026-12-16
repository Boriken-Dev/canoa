//! The parameters and the rows of `store/read_ahead`.

use std::collections::BTreeMap;

use coqui_acp_api::guatiao::FromValue;
use serde::Serialize;

/// What `store/read_ahead` takes.
#[derive(FromValue, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct ReadAheadParams {
    /// The system the hooks and scripts are read for; `linux` when absent.
    pub os: Option<String>,
    /// The entries of a catalog to read.
    pub entries: Vec<ReadAheadEntry>,
}

/// An entry of a catalog, as the Store lists it.
#[derive(FromValue, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct ReadAheadEntry {
    /// The entry's id; the answer is keyed by it.
    pub id: String,
    /// `overlay` or `skill`.
    pub kind: String,
    /// The overlay's or skill's name.
    pub name: String,
    /// The repository it is fetched from.
    pub repo: Option<String>,
    /// The ref of the repository.
    #[map(rename = "ref")]
    pub reference: Option<String>,
    /// The folder of the repository that holds it.
    pub path: Option<String>,
    /// The name the catalog shows for it, when it is not the overlay's own.
    pub label: Option<String>,
}

/// A skill, with its description when its SKILL.md gives one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct SkillRow {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// A file of the overlay that the knowledge it serves comes from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct KnowledgeRow {
    pub path: String,
    pub served: bool,
}

/// A view or a catalog the overlay carries, as the app reads it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct ViewRow {
    pub path: String,
    pub text: String,
}

/// What an overlay provides.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct OverlayContents {
    pub skills: Vec<SkillRow>,
    pub rules: Vec<String>,
    pub context: Vec<String>,
    pub knowledge: Vec<KnowledgeRow>,
    pub hooks: Vec<String>,
    pub env_scripts: Vec<String>,
    pub setup: Vec<String>,
    pub mcp_servers: Vec<String>,
    pub bin: Vec<String>,
    pub requirements: Vec<String>,
    pub views: Vec<ViewRow>,
    pub extensions: Vec<crate::overlay_extensions::PackageInfo>,
    /// Whether the manifest was made here because the source holds none.
    pub generated: bool,
    pub digest: String,
    pub issues: Vec<String>,
    /// The manifest made for a source that has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub manifest: Option<String>,
    /// What installing it would run.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prepares: Option<Vec<String>>,
}

/// What a skill's source provides: the skill.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct SkillContents {
    pub skills: Vec<SkillRow>,
}

/// What an entry provides.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub(crate) enum Contents {
    Overlay(Box<OverlayContents>),
    Skill(SkillContents),
}

/// What reading an entry came to: what it provides, or why it could not be read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub(crate) enum Read {
    Contents { contents: Contents },
    Problem { problem: String },
}

/// What `store/read_ahead` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct ReadAhead {
    pub entries: BTreeMap<String, Read>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn an_overlays_contents_carry_every_member_and_a_skills_only_its_skills() {
        let overlay = Contents::Overlay(Box::new(OverlayContents {
            skills: vec![SkillRow {
                name: "tidy".to_owned(),
                description: None,
            }],
            rules: Vec::new(),
            context: Vec::new(),
            knowledge: vec![KnowledgeRow {
                path: "rules/style.md".to_owned(),
                served: true,
            }],
            hooks: Vec::new(),
            env_scripts: Vec::new(),
            setup: Vec::new(),
            mcp_servers: Vec::new(),
            bin: Vec::new(),
            requirements: Vec::new(),
            views: Vec::new(),
            extensions: Vec::new(),
            generated: true,
            digest: "sha256:00".to_owned(),
            issues: Vec::new(),
            manifest: Some("name = \"ov\"".to_owned()),
            prepares: None,
        }));
        let wire = serde_json::to_value(Read::Contents { contents: overlay }).expect("written");
        let mut keys: Vec<&str> = wire["contents"]
            .as_object()
            .expect("an object")
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "bin",
                "context",
                "digest",
                "env_scripts",
                "extensions",
                "generated",
                "hooks",
                "issues",
                "knowledge",
                "manifest",
                "mcp_servers",
                "requirements",
                "rules",
                "setup",
                "skills",
                "views"
            ]
        );
        assert_eq!(wire["contents"]["skills"], json!([{"name": "tidy"}]));
        let skill = serde_json::to_value(Read::Contents {
            contents: Contents::Skill(SkillContents {
                skills: vec![SkillRow {
                    name: "sk".to_owned(),
                    description: Some("A skill".to_owned()),
                }],
            }),
        })
        .expect("written");
        assert_eq!(
            skill,
            json!({"contents": {"skills": [{"name": "sk", "description": "A skill"}]}})
        );
        let problem = serde_json::to_value(Read::Problem {
            problem: "no".to_owned(),
        })
        .expect("written");
        assert_eq!(problem, json!({"problem": "no"}));
    }
}
