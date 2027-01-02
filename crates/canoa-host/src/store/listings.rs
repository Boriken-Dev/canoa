//! What a catalog source's text means for the Store types whose catalogs the host does not index: Skills and MCP servers.
//!
//! A source the type reads itself (`read`) is an address or a place git fetches. Any other source answers with text, in the form
//! its type documents: for Skills a listing of skills, each naming the source that holds it; for MCP servers a page of the
//! official registry's list. Both are read as data: an entry that is not what it says is left out or marked, never trusted.

use serde_json::{Map, Value, json};

use coqui_aos::valid_relative_path;

use crate::content::tree::TreeSource;
use crate::control::valid_skill_name;

/// The most skills one listing carries.
pub(crate) const MAX_SKILLS: usize = 1024;
/// The most servers one page carries.
pub(crate) const MAX_SERVERS: usize = 2000;
/// The most characters of a description a listing carries.
const MAX_DESCRIPTION: usize = 1024;

/// A place that holds skills: a git repository at a branch, a tag or a commit, and the folder to look in,
/// `git+https://host/owner/repo.git[!/folder][?ref=REV]`. With no `ref` it is the repository's default branch, so what is read is
/// what the repository serves now. `?skill=NAME` asks for the one skill of that name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SkillSpec {
    /// What was written, trimmed.
    pub(crate) spec: String,
    /// What git fetches: an address, or a folder on this computer.
    pub(crate) repo: String,
    /// The branch, tag or commit to read; none reads the repository's head.
    pub(crate) reference: Option<String>,
    /// The folder of the repository to look in; empty looks in all of it.
    pub(crate) path: String,
    /// The one skill asked for by name, or none for every skill the source holds.
    pub(crate) only: Option<String>,
}

fn word(text: &str) -> bool {
    text.chars()
        .next()
        .is_some_and(|first| first.is_ascii_alphanumeric())
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

fn good_path(path: &str) -> bool {
    !path.contains('\\')
        && path.split('/').all(|part| {
            !part.is_empty() && part != "." && part != ".." && !part.chars().any(char::is_control)
        })
}

impl SkillSpec {
    /// Reads `text`. The error says what is wrong, never quoting more than was written.
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        let spec = text.trim();
        if spec.is_empty() {
            return Err(
                "Name a source: git+https://host/owner/repo.git[!/folder][?ref=REV]".to_owned(),
            );
        }
        let only = guamo::Uri::parse(spec).ok().and_then(|uri| {
            uri.query_value("skill")
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
        });
        if only.as_deref().is_some_and(|name| !word(name)) {
            return Err(
                "A skill named by skill= is a skill name: letters, digits, - _ and .".to_owned(),
            );
        }
        let tree = TreeSource::parse(spec)?;
        if tree.repo.len() > 2048 {
            return Err("That source is too long".to_owned());
        }
        Ok(Self {
            spec: spec.to_owned(),
            repo: tree.repo,
            reference: tree.reference,
            path: tree.path,
            only,
        })
    }
}

/// One skill a listing names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ListedSkill {
    pub(crate) name: String,
    pub(crate) description: String,
    /// The source that holds it, as `read` takes one.
    pub(crate) source: String,
    pub(crate) reference: Option<String>,
    /// The skill's folder from the repository's root.
    pub(crate) path: String,
    /// Why it cannot be installed, if it cannot.
    pub(crate) problem: Option<String>,
}

impl ListedSkill {
    /// The entry as `store/catalog` answers it.
    pub(crate) fn to_value(&self) -> Value {
        let mut each = json!({
            "name": self.name,
            "description": self.description,
            "source": self.source,
            "path": self.path,
        });
        if let Some(reference) = &self.reference {
            each["ref"] = json!(reference);
        }
        if let Some(problem) = &self.problem {
            each["problem"] = json!(problem);
        }
        each
    }
}

/// A skills listing read.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct SkillListing {
    pub(crate) skills: Vec<ListedSkill>,
    /// Entries left out: no name, no source, or a name already listed.
    pub(crate) skipped: usize,
    /// Whether more were named than are listed.
    pub(crate) truncated: bool,
}

/// Reads a skills listing: a JSON object with a `skills` list, each entry `{"name", "description"?, "source", "path"?, "ref"?}`.
/// `source` is where the skill is, written as a skills source is (`git+https://host/owner/repo.git`); `path` is the skill's
/// folder from that repository's root, when the source does not already name it; `ref` pins a branch, tag or commit. An entry
/// with no name or source is left out and counted, as is a second of a name; one whose name or source is not valid is listed
/// with the reason it cannot be installed.
pub(crate) fn skills_listing(text: &str) -> Result<SkillListing, String> {
    let value: Value =
        serde_json::from_str(text).map_err(|error| format!("The listing is not JSON: {error}"))?;
    let entries = value
        .get("skills")
        .and_then(Value::as_array)
        .ok_or("The listing is not {\"skills\": [...]}")?;
    let mut listing = SkillListing::default();
    let mut seen = alloc::collections::BTreeSet::new();
    for entry in entries {
        let Some(table) = entry.as_object() else {
            listing.skipped += 1;
            continue;
        };
        let text_of = |key: &str| table.get(key).and_then(Value::as_str);
        let (Some(name), Some(source)) = (
            text_of("name").filter(|name| !name.is_empty()),
            text_of("source").filter(|source| !source.trim().is_empty()),
        ) else {
            listing.skipped += 1;
            continue;
        };
        if !seen.insert(name.to_ascii_lowercase()) {
            listing.skipped += 1;
            continue;
        }
        if listing.skills.len() >= MAX_SKILLS {
            listing.truncated = true;
            break;
        }
        listing.skills.push(listed(name, source, table));
    }
    Ok(listing)
}

fn listed(name: &str, source: &str, table: &Map<String, Value>) -> ListedSkill {
    let description: String = table
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .chars()
        .take(MAX_DESCRIPTION)
        .collect();
    let mut out = ListedSkill {
        name: name.to_owned(),
        description,
        source: source.trim().to_owned(),
        reference: None,
        path: String::new(),
        problem: None,
    };
    let problem = (|| {
        if !valid_skill_name(name) || !valid_relative_path(name) {
            return Some(format!("{name:?} is not a skill name"));
        }
        let spec = match SkillSpec::parse(source) {
            Ok(spec) => spec,
            Err(why) => return Some(why),
        };
        out.reference.clone_from(&spec.reference);
        out.path.clone_from(&spec.path);
        if let Some(path) = table.get("path") {
            match path.as_str() {
                Some(path) if path.is_empty() || (good_path(path) && valid_relative_path(path)) => {
                    path.clone_into(&mut out.path);
                }
                _ => {
                    return Some("path is a folder of the repository, with no .. in it".to_owned());
                }
            }
        }
        if let Some(reference) = table.get("ref") {
            match reference.as_str() {
                Some(text)
                    if !text.is_empty()
                        && !text.starts_with('-')
                        && !text.contains("..")
                        && !text.contains(' ')
                        && !text.chars().any(char::is_control) =>
                {
                    out.reference = Some(text.to_owned());
                }
                _ => return Some("ref is a branch, a tag or a commit".to_owned()),
            }
        }
        None
    })();
    out.problem = problem;
    out
}

/// One page of MCP servers.
#[derive(Debug, PartialEq)]
pub(crate) struct McpPage {
    /// Each item as the registry lists it: `{"server": {...}, "_meta"?: {...}}`.
    pub(crate) servers: Vec<Value>,
    /// What to ask for the next page, when the source has one.
    pub(crate) next: Option<String>,
}

impl McpPage {
    /// The page in the shape of the registry's own list answer, which a client reads as it reads a registry's.
    pub(crate) fn to_value(&self) -> Value {
        json!({
            "servers": self.servers,
            "metadata": {"nextCursor": self.next},
        })
    }
}

const OFFICIAL_META: &str = "io.modelcontextprotocol.registry/official";

/// Reads a page of the registry's list shape: `{"servers": [{"server": {...}, "_meta": {...}}], "metadata": {"nextCursor"}}`.
/// An item whose `server` names nothing, or which the registry marks as not its latest version, is left out; so is one that does
/// not hold every word of `search` in its name, title or description (a source that ignores a search is narrowed here).
pub(crate) fn mcp_page(text: &str, search: &str) -> Result<McpPage, String> {
    let value: Value =
        serde_json::from_str(text).map_err(|_| "The answer is not JSON".to_owned())?;
    let items = value
        .get("servers")
        .and_then(Value::as_array)
        .ok_or("The answer is not a list of servers")?;
    let words: Vec<String> = search.split_whitespace().map(str::to_lowercase).collect();
    let mut servers = Vec::new();
    for item in items {
        let Some(server) = item.get("server").and_then(Value::as_object) else {
            continue;
        };
        let field = |key: &str| server.get(key).and_then(Value::as_str).unwrap_or_default();
        if field("name").is_empty() {
            continue;
        }
        let latest = item
            .get("_meta")
            .and_then(|meta| meta.get(OFFICIAL_META))
            .and_then(|official| official.get("isLatest"))
            != Some(&Value::Bool(false));
        if !latest {
            continue;
        }
        let haystack = format!(
            "{}\n{}\n{}",
            field("name"),
            field("title"),
            field("description")
        )
        .to_lowercase();
        if words.iter().all(|word| haystack.contains(word.as_str())) {
            servers.push(item.clone());
        }
        if servers.len() >= MAX_SERVERS {
            break;
        }
    }
    let next = value
        .get("metadata")
        .and_then(|meta| meta.get("nextCursor"))
        .and_then(Value::as_str)
        .filter(|cursor| !cursor.is_empty())
        .map(str::to_owned);
    Ok(McpPage { servers, next })
}

#[cfg(test)]
#[path = "listings_tests.rs"]
mod tests;
