//! Overlays and skills read their trees through the content registry: a scheme a library adds serves them as `git+` does, whether it
//! lists everything below a folder or only a folder's own entries, and a link in a tree refuses it whichever scheme served it.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a test names what it uses from std"
)]

use canoa::reach::HostReach;
use std::path::PathBuf;
use std::sync::Arc;

use canoa::content::{
    ContentInfo, ContentSourceProvider, EntryKind, ListAnswer, ListEntry, ListRequest, Listing,
    OpenAnswer, OpenRequest, Opened, RefusalKind, ResolveAnswer, SchemeInfo, Stat, StatAnswer,
    Target,
};
use coqui_acp_api::guatiao::Provider;
use coqui_acp_api::guatiao::library::{ProviderError, Registry};
use serde_json::{Value, json};

use super::overlays_tests::{ask, dir};
use super::*;
use crate::store::programs::Programs;
use crate::store::shelf::Shelf;
use crate::store::sources::Sources;

fn skill_md(name: &str) -> String {
    format!("---\nname: {name}\ndescription: The {name} skill.\n---\n# {name}\n")
}

/// The trees the stand-in serves, by name: a path and its text. A path ending `->` is a link.
fn tree(name: &str) -> Vec<(String, String)> {
    let files: Vec<(&str, String)> = match name {
        "overlay" => vec![
            ("OVERLAY.md", "# a packed overlay\n".to_owned()),
            ("rules/one.md", "one\n".to_owned()),
            ("rules/deep/two.md", "two\n".to_owned()),
            ("rules/deep/__pycache__/x.pyc", "skipped\n".to_owned()),
        ],
        "skills" => vec![
            ("skills/alpha/SKILL.md", skill_md("alpha")),
            ("skills/alpha/notes.md", "notes\n".to_owned()),
            ("skills/beta/SKILL.md", skill_md("beta")),
            ("README.md", "# the pack\n".to_owned()),
        ],
        "linked" => vec![
            ("OVERLAY.md", "# a tree with a link\n".to_owned()),
            ("rules/link->", "../elsewhere".to_owned()),
        ],
        _ => Vec::new(),
    };
    files
        .into_iter()
        .map(|(path, text)| (path.to_owned(), text))
        .collect()
}

/// `pack` lists everything below a folder when asked; `flat` lists only a folder's own entries. Neither has revisions.
#[derive(Default, Provider)]
#[provider(ContentSourceProvider, id = "trees", crate = ::coqui_acp_api::guatiao)]
struct Trees;

fn split(uri: &str) -> (&str, String, String) {
    let (scheme, rest) = uri.split_once("://").unwrap_or_default();
    let rest = rest.split('?').next().unwrap_or_default();
    let (name, path) = rest.split_once('/').unwrap_or((rest, ""));
    (scheme, name.to_owned(), path.trim_matches('/').to_owned())
}

impl ContentSourceProvider for Trees {
    fn describe(&self) -> Result<ContentInfo, ProviderError> {
        Ok(ContentInfo::new("trees", "Stand-in trees")
            .serving(SchemeInfo::new("pack", "Pack", "pack://name[/path]").listing())
            .serving(SchemeInfo::new("flat", "Flat", "flat://name[/path]").listing()))
    }

    fn stat(&self, target: Target, _reach: &dyn HostReach) -> Result<StatAnswer, ProviderError> {
        let (_, name, path) = split(&target.uri);
        let held = tree(&name);
        Ok(match held.iter().find(|(each, _)| *each == path) {
            Some((_, text)) => StatAnswer::found(Stat::file().sized(text.len() as u64)),
            None => StatAnswer::found(Stat::dir()),
        })
    }

    fn list(
        &self,
        request: ListRequest,
        _reach: &dyn HostReach,
    ) -> Result<ListAnswer, ProviderError> {
        let (scheme, name, path) = split(&request.target.uri);
        let prefix = if path.is_empty() {
            String::new()
        } else {
            format!("{path}/")
        };
        let mut entries: Vec<ListEntry> = Vec::new();
        for (file, text) in tree(&name) {
            let Some(relative) = file.strip_prefix(&prefix) else {
                continue;
            };
            let deep = scheme == "pack" && request.recursive;
            let (shown, kind) = match relative.split_once('/') {
                Some((folder, _)) if !deep => (folder.to_owned(), EntryKind::Dir),
                _ => (relative.to_owned(), EntryKind::File),
            };
            if kind == EntryKind::Dir && entries.iter().any(|each| each.path == shown) {
                continue;
            }
            let mut entry = ListEntry::new(shown.clone(), kind);
            if kind == EntryKind::File {
                let mut stat = Stat::file().sized(text.len() as u64);
                if let Some(linked) = shown.strip_suffix("->") {
                    entry.path = linked.to_owned();
                    stat.content_type = Some("inode/symlink".to_owned());
                }
                entry.stat = Some(stat);
            }
            entries.push(entry);
        }
        Ok(ListAnswer::found(Listing::of(entries)))
    }

    fn open(
        &self,
        request: OpenRequest,
        _reach: &dyn HostReach,
    ) -> Result<OpenAnswer, ProviderError> {
        let (_, name, path) = split(&request.target.uri);
        Ok(
            match tree(&name).into_iter().find(|(each, _)| *each == path) {
                Some((_, text)) => {
                    OpenAnswer::found(Opened::inline(Stat::file(), text.into_bytes()))
                }
                None => OpenAnswer::refused(canoa::content::Refusal::new(
                    RefusalKind::NotFound,
                    format!("{path} is not in {name}"),
                )),
            },
        )
    }

    fn resolve(
        &self,
        _target: Target,
        _reach: &dyn HostReach,
    ) -> Result<ResolveAnswer, ProviderError> {
        Err(canoa::status::unsupported("these trees have no revisions"))
    }
}

coqui_acp_api::guatiao::local_providers!(
    id = "canoa-standin-trees",
    version = "0",
    providers = [Trees]
);

struct Rig {
    tmp: PathBuf,
    control: Control,
}

impl Rig {
    fn new(name: &str) -> Self {
        let tmp = dir(name);
        let mut registry = Registry::new("canoa", "0");
        let loading = registry
            .register_local("trees", library)
            .expect("registers");
        assert!(loading.loaded().is_some());
        let mut sources = Sources::built_in();
        sources
            .add(Some("trees_ext"), Arc::new(registry))
            .expect("added");
        let programs = Programs::new(
            Shelf::unchecked(tmp.join("programs")),
            crate::store::registry::built_in().expect("the built-in stores"),
        );
        let control = Control::open(
            None,
            DEFAULT_MAX_RECORDS,
            DEFAULT_MAX_RECORD_BYTES,
            Vec::new(),
        )
        .expect("opens")
        .with_overlays(Overlays::new(
            Some(tmp.join("cfg").join("overlays")),
            OverlayLimits::default(),
        ))
        .with_stores(Stores::new(Arc::new(programs), Vec::new()).with_sources(sources));
        Self { tmp, control }
    }

    fn ask(&self, method: &str, params: Value) -> Value {
        ask(&self.control, &Caller::Owner, method, params)
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.tmp);
    }
}

#[test]
fn an_overlay_is_checked_and_installed_from_a_scheme_a_library_adds() {
    let rig = Rig::new("trees-overlay");
    let mut digests = Vec::new();
    for scheme in ["pack", "flat"] {
        let name = format!("from-{scheme}");
        let checked = rig.ask(
            "overlay/check",
            json!({"name": name, "uri": format!("{scheme}://overlay")}),
        );
        let result = &checked["result"];
        assert!(result["token"].is_string(), "{scheme}: {checked}");
        let files: Vec<&str> = result["files"]
            .as_object()
            .expect("files")
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            files,
            ["OVERLAY.md", "rules/deep/two.md", "rules/one.md"],
            "{scheme}: a folder and what is under an excluded name are left out"
        );
        assert_eq!(result["skipped"], json!(["rules/deep/__pycache__/x.pyc"]));
        assert!(
            result["manifest"]
                .as_str()
                .is_some_and(|text| text.contains("packed"))
        );
        digests.push(result["digest"].as_str().expect("digest").to_owned());

        let applied = rig.ask("overlay/apply", json!({"token": result["token"]}));
        assert!(
            applied["result"]["digest"].is_string(),
            "{scheme}: {applied}"
        );
        let home = rig.tmp.join("cfg").join("overlays").join(&name);
        assert_eq!(
            std::fs::read_to_string(home.join("rules/deep/two.md")).expect("installed"),
            "two\n"
        );
        assert!(!home.join("rules/deep/__pycache__").exists());
        assert_eq!(applied["result"]["source"], format!("{scheme}://overlay"));
    }
    assert_eq!(
        digests[0], digests[1],
        "the tree digest is of the files, not of how the scheme listed them"
    );
}

#[test]
fn a_link_in_a_tree_refuses_it_whichever_scheme_served_it() {
    let rig = Rig::new("trees-link");
    let answer = rig.ask(
        "overlay/check",
        json!({"name": "linked", "uri": "pack://linked"}),
    );
    assert!(
        answer["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("link or a submodule")),
        "{answer}"
    );
}

#[test]
fn skills_are_scanned_and_fetched_from_a_scheme_a_library_adds() {
    let rig = Rig::new("trees-skills");
    for scheme in ["pack", "flat"] {
        let scanned = rig.ask("skill/scan", json!({"uri": format!("{scheme}://skills")}));
        let names: Vec<&str> = scanned["result"]["skills"]
            .as_array()
            .unwrap_or_else(|| panic!("{scheme}: {scanned}"))
            .iter()
            .filter_map(|skill| skill["name"].as_str())
            .collect();
        assert_eq!(names, ["alpha", "beta"], "{scheme}");

        let fetched = rig.ask(
            "skill/fetch",
            json!({"uri": format!("{scheme}://skills/skills/alpha")}),
        );
        let files: Vec<&str> = fetched["result"]["files"]
            .as_object()
            .unwrap_or_else(|| panic!("{scheme}: {fetched}"))
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(files, ["SKILL.md", "notes.md"], "{scheme}");
    }
}

#[test]
fn a_place_that_names_no_scheme_is_refused() {
    let rig = Rig::new("trees-bare");
    let answer = rig.ask("skill/scan", json!({"uri": "skills/alpha"}));
    assert!(answer["error"].is_object(), "{answer}");
    let unknown = rig.ask("skill/scan", json!({"uri": "nothing://skills"}));
    assert!(
        unknown["error"]["message"].is_string(),
        "a scheme no provider serves says so: {unknown}"
    );
}
