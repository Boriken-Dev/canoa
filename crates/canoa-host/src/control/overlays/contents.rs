//! `store/read_ahead`: what the entries of a catalog provide, read here so the app asks once for a batch and holds none of the
//! fetching, reading or discarding. Nothing is installed and nothing runs; each overlay is fetched as a review fetches it and
//! discarded when nothing is installed under its name.

use std::collections::BTreeMap;

use coqui_aos::{
    Document, INTERPRETERS, OverlayTree, Settings, SkillOrigin, default_on, dependencies_of,
    hooks_of, read_front_matter, read_overlay, rules_of, skill_entries,
};
use serde_json::Value;

use super::super::params::{read, reply};
use super::contents_rows::{
    Contents, KnowledgeRow, OverlayContents, Read, ReadAhead, ReadAheadEntry, ReadAheadParams,
    SkillContents, SkillRow, ViewRow,
};
use super::rows::{CheckParams, SkillSourceParams};
use super::{Caller, Overlays, PoisonError, Trust, bad, refused};

type Outcome = Result<Value, (i32, String)>;

/// The most entries one call reads, so one answer and one request stay a size a link carries.
const MAX_ENTRIES: usize = 32;

/// The most view files one overlay's answer carries, and the most bytes one of them may hold: a view is a small document, and a
/// larger file is left out rather than relayed.
const MAX_VIEW_FILES: usize = 16;
const MAX_VIEW_BYTES: usize = 128 * 1024;

const SCRIPT_EXTENSIONS: [&str; 7] = [".py", ".js", ".mjs", ".cjs", ".ps1", ".bash", ".sh"];

impl Overlays {
    /// `store/read_ahead` `{"os"?, "entries": [{"id", "kind": "overlay"|"skill", "name", "repo", "ref", "path"?}]}` ->
    /// `{"entries": {id: {"contents": {...}} | {"problem": text}}}`. An entry that cannot be read is noted against it and the rest go
    /// on. `local` says whether a source on this computer may be read.
    pub(crate) fn read_ahead(
        &self,
        caller: &Caller,
        params: &Value,
        local: &dyn Fn(&str) -> bool,
    ) -> Outcome {
        let ReadAheadParams { os, entries } = read("store/read_ahead", params)?;
        let os = os.as_deref().unwrap_or("linux");
        if entries.len() > MAX_ENTRIES {
            return Err(bad(&format!("entries holds at most {MAX_ENTRIES}")));
        }
        let mut answer = BTreeMap::new();
        for entry in &entries {
            let read = match entry.kind.as_str() {
                "overlay" => self.read_overlay_entry(caller, entry, os, local),
                "skill" => self.read_skill_entry(entry, local),
                _ => Err(bad("kind is overlay or skill")),
            };
            let said = match read {
                Ok(contents) => Read::Contents { contents },
                Err((_, problem)) => Read::Problem { problem },
            };
            answer.insert(entry.id.clone(), said);
        }
        Ok(reply(&ReadAhead { entries: answer }))
    }

    /// One overlay: fetched and checked under its name, read, then discarded. Reading the same name is one at a time.
    fn read_overlay_entry(
        &self,
        caller: &Caller,
        entry: &ReadAheadEntry,
        os: &str,
        local: &dyn Fn(&str) -> bool,
    ) -> Result<Contents, (i32, String)> {
        let name = entry.name.as_str();
        let gate = self.gate(&format!("read-ahead:{name}"));
        let _one = gate.lock().unwrap_or_else(PoisonError::into_inner);
        let asked = CheckParams {
            name: name.to_owned(),
            repo: entry.repo.clone(),
            reference: entry.reference.clone(),
            path: entry.path.clone(),
            ..CheckParams::default()
        };
        let planned = self.check_as(self.content(), Trust::Isolated, caller, &asked, local)?;
        let (token, digest) = (planned.token, planned.digest);
        let read = self.read(caller, &token);
        self.forget_plan(caller, &token);
        let _ = self.discard(name);
        let files = decoded(&read?.files)?;
        let label = entry.label.as_deref().unwrap_or(name);
        contents_of(&files, label, os, &digest)
            .map(|contents| Contents::Overlay(Box::new(contents)))
    }

    /// One skill: its files fetched from its own source and read for the description its SKILL.md gives.
    fn read_skill_entry(
        &self,
        entry: &ReadAheadEntry,
        local: &dyn Fn(&str) -> bool,
    ) -> Result<Contents, (i32, String)> {
        let asked = SkillSourceParams {
            repo: entry.repo.clone(),
            reference: entry.reference.clone(),
            path: entry.path.clone(),
            ..SkillSourceParams::default()
        };
        let fetched = self.skill_fetch(&asked, local)?;
        let files = decoded(&fetched.files)?;
        let description = files
            .get("SKILL.md")
            .and_then(|bytes| description_of(bytes));
        Ok(Contents::Skill(SkillContents {
            skills: vec![skill_row(&entry.name, description)],
        }))
    }
}

/// The `files` of an answer, decoded.
fn decoded(files: &BTreeMap<String, String>) -> Result<BTreeMap<String, Vec<u8>>, (i32, String)> {
    files
        .iter()
        .map(|(path, data)| {
            let bytes = data_encoding::BASE64
                .decode(data.as_bytes())
                .ok()
                .ok_or_else(|| refused("a file came back that is not base64"))?;
            Ok((path.clone(), bytes))
        })
        .collect()
}

/// The files of the overlay's views and their catalogs, `surfaces/NAME.json` and `catalogs/NAME.json`, as `{path, text}`. The app
/// reads them; nothing here does.
fn views_of(files: &BTreeMap<String, Vec<u8>>) -> Vec<ViewRow> {
    files
        .iter()
        .filter(|(path, bytes)| {
            let folder = path.split_once('/').map(|(folder, _)| folder);
            matches!(folder, Some("surfaces" | "catalogs"))
                && path.matches('/').count() == 1
                && path.ends_with(".json")
                && bytes.len() <= MAX_VIEW_BYTES
        })
        .filter_map(|(path, bytes)| {
            let text = std::str::from_utf8(bytes).ok()?;
            Some(ViewRow {
                path: path.clone(),
                text: text.to_owned(),
            })
        })
        .take(MAX_VIEW_FILES)
        .collect()
}

fn skill_row(name: &str, description: Option<String>) -> SkillRow {
    SkillRow {
        name: name.to_owned(),
        description,
    }
}

/// The description a SKILL.md's front matter gives, when it has one.
fn description_of(file: &[u8]) -> Option<String> {
    let read = read_front_matter(file, &Settings::default());
    let text = read.data?.get("description")?.as_str()?.trim().to_owned();
    (!text.is_empty()).then_some(text)
}

/// The skill folders a source with no manifest holds by the conventions of skill repositories: `skills/NAME/SKILL.md`, or
/// `NAME/SKILL.md` at the root, or a SKILL.md at the root alone (named `fallback`).
fn skill_directories(files: &BTreeMap<String, Vec<u8>>, fallback: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for path in files.keys() {
        let parts: Vec<&str> = path.split('/').collect();
        if parts.last() != Some(&"SKILL.md") {
            continue;
        }
        match parts.as_slice() {
            ["skills", name, _] | [name, _] => found.push(((*name).to_owned(), path.clone())),
            [_] => found.push((fallback.to_owned(), path.clone())),
            _ => {}
        }
    }
    found
}

/// The overlay.cfg Canoa generates for a source that has none, from what it holds.
fn generated_manifest(name: &str, skills: &[(String, Option<String>)]) -> String {
    let quote = |text: &str| {
        format!(
            "\"{}\"",
            text.replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('\n', " ")
        )
    };
    let first = skills
        .iter()
        .find_map(|(_, description)| description.clone());
    let summary = first.unwrap_or_else(|| {
        if skills.is_empty() {
            name.to_owned()
        } else {
            format!("{} skills", skills.len())
        }
    });
    [
        "# Generated by Canoa: this source has no overlay.cfg. It is read, never written into the source.".to_owned(),
        format!("name = {}", quote(name)),
        String::new(),
        "[about]".to_owned(),
        format!("summary = {}", quote(&summary)),
        String::new(),
    ]
    .join("\n")
}

fn texts(manifest: &Document, key: &str) -> Vec<String> {
    manifest
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.get("path")?.as_str().map(str::to_owned))
        .collect()
}

/// What the overlay whose files are `files` provides, as the document the app keeps: its skills, rules and context, knowledge,
/// hooks, environment scripts, setup, MCP servers, `bin` commands and requirements. `name` is the entry's name, for the manifest
/// generated when the files hold none.
fn contents_of(
    files: &BTreeMap<String, Vec<u8>>,
    name: &str,
    os: &str,
    digest: &str,
) -> Result<OverlayContents, (i32, String)> {
    let mut tree = OverlayTree::from_paths(files.keys().cloned());
    for (path, bytes) in files {
        tree = tree.with_bytes(path, bytes.clone());
    }
    let paths = OverlayTree::from_paths(files.keys().cloned());
    let has_manifest = files.contains_key("OVERLAY.md") || files.contains_key("overlay.cfg");
    let mut manifest = Document::new();
    let mut context = Vec::new();
    let mut issues = Vec::new();
    if has_manifest {
        let read = read_overlay(&tree, &Settings::default()).map_err(|error| {
            refused(format!(
                "Its files cannot be read as an overlay ({})",
                error.class.as_str()
            ))
        })?;
        manifest = read.manifest;
        context = read.context;
        issues = read.issues;
    }
    let skill_of = |path: &str| files.get(path).and_then(|bytes| description_of(bytes));

    let conventions = skill_directories(files, name);
    let skills: Vec<(String, Option<String>)> = if has_manifest || conventions.is_empty() {
        skill_entries(&manifest, &paths)
            .into_iter()
            .map(|entry| {
                let description = (entry.origin == SkillOrigin::Bundled)
                    .then(|| skill_of(&format!("skills/{}/SKILL.md", entry.name)))
                    .flatten();
                (entry.name, description)
            })
            .collect()
    } else {
        conventions
            .iter()
            .map(|(skill, path)| (skill.clone(), skill_of(path)))
            .collect()
    };

    let served = manifest
        .get("knowledge")
        .and_then(|knowledge| knowledge.get("serve"))
        == Some(&Value::Bool(true));
    let rules = rules_of(&manifest, &paths);
    let mut knowledge: Vec<String> = Vec::new();
    for path in rules.iter().chain(context.iter()) {
        if path != "OVERLAY.md" && !knowledge.contains(path) {
            knowledge.push(path.clone());
        }
    }

    let interpreters: Vec<String> = INTERPRETERS.iter().map(|each| (*each).to_owned()).collect();
    let (found, not_run) = hooks_of(&manifest, &paths, os, &interpreters);
    let mut hooks: Vec<String> = found
        .iter()
        .map(|hook| match &hook.path {
            Some(path) => format!("{}: {path}", hook.event.as_str()),
            None => hook.event.as_str().to_owned(),
        })
        .collect();
    hooks.extend(
        not_run
            .iter()
            .map(|path| format!("{path} (no interpreter to run it)")),
    );

    let mut scripts = texts(&manifest, "env_scripts");
    let mut setup = texts(&manifest, "setup");
    if default_on(&manifest, "env_scripts") {
        for extension in SCRIPT_EXTENSIONS {
            let path = format!("env{extension}");
            if files.contains_key(&path) && !scripts.contains(&path) {
                scripts.push(path);
            }
        }
    }
    if default_on(&manifest, "setup") {
        for extension in SCRIPT_EXTENSIONS {
            let path = format!("setup{extension}");
            if files.contains_key(&path) && !setup.contains(&path) {
                setup.push(path);
            }
        }
    }

    let mcp: Vec<String> = manifest
        .get("mcp")
        .and_then(|mcp| mcp.get("servers"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|server| server.is_object())
        .map(|server| {
            let field = |key: &str, otherwise: &str| {
                server
                    .get(key)
                    .and_then(Value::as_str)
                    .unwrap_or(otherwise)
                    .to_owned()
            };
            format!("{} ({})", field("name", ""), field("transport", "stdio"))
        })
        .collect();

    let bin: Vec<String> = files
        .keys()
        .filter_map(|path| path.strip_prefix("bin/"))
        .filter(|rest| !rest.contains('/'))
        .map(str::to_owned)
        .collect();

    let mut requirements: Vec<String> = manifest
        .get("requires")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|item| match item.as_str() {
            Some(text) => format!("overlay {text}"),
            None => format!("overlay {item}"),
        })
        .collect();
    if let Ok(dependencies) = dependencies_of(&manifest, &paths, os) {
        requirements.extend(
            dependencies
                .iter()
                .map(|dependency| format!("{}: {}", dependency.runtime.as_str(), dependency.file)),
        );
    }

    let skills_listed: Vec<SkillRow> = skills
        .iter()
        .map(|(skill, description)| skill_row(skill, description.clone()))
        .collect();
    let mut contents = OverlayContents {
        skills: skills_listed,
        rules,
        context,
        knowledge: knowledge
            .into_iter()
            .map(|path| KnowledgeRow { path, served })
            .collect(),
        hooks,
        env_scripts: scripts,
        setup,
        mcp_servers: mcp,
        bin,
        requirements,
        views: views_of(files),
        extensions: crate::overlay_extensions::packages(&tree)
            .into_iter()
            .filter_map(|package| package.info())
            .collect(),
        generated: !has_manifest,
        digest: digest.to_owned(),
        issues,
        manifest: None,
        prepares: None,
    };
    if !has_manifest {
        contents.manifest = Some(generated_manifest(name, &skills));
    }
    // What installing it would run, for the person to read before saying yes.
    if has_manifest
        && let Ok(plan) = crate::profile::prepare::Plan::from_tree(name, os, digest, tree)
    {
        let lines = plan.lines();
        if !lines.is_empty() {
            contents.prepares = Some(lines);
        }
    }
    Ok(contents)
}

#[cfg(test)]
mod views_tests {
    use super::*;

    #[test]
    fn the_overlay_contents_describe_a_script_package_at_its_own_tree_digest() {
        let manifest =
            b"type = \"js\"\nname = \"files\"\nmain = \"files.js\"\nkinds = [\"panel_tab\"]\n";
        let files = BTreeMap::from([
            ("overlay.cfg".to_owned(), b"name = \"team\"\n".to_vec()),
            (
                "canoa/extensions/files/files.guatiao".to_owned(),
                manifest.to_vec(),
            ),
            (
                "canoa/extensions/files/files.js".to_owned(),
                b"export default [];".to_vec(),
            ),
        ]);
        let listed = contents_of(&files, "team", "linux", "overlay digest").expect("contents");
        let [package] = listed.extensions.as_slice() else {
            panic!("one extension is listed: {:?}", listed.extensions);
        };
        assert_eq!(package.name, "files");
        assert_eq!(package.runtime, "js");
        assert_eq!(package.kinds, ["panel_tab"]);
        let expected = coqui_aos::digest_entries([
            (
                vec![b"files.guatiao".as_slice()],
                &coqui_aos::TreeEntry::File(manifest.to_vec()),
            ),
            (
                vec![b"files.js".as_slice()],
                &coqui_aos::TreeEntry::File(b"export default [];".to_vec()),
            ),
        ])
        .expect("digest");
        assert_eq!(package.digest, expected.digest.to_string());
    }

    #[test]
    fn views_are_json_files_of_two_folders_within_the_size_and_count_limits() {
        let mut files = BTreeMap::new();
        files.insert(
            "surfaces/big.json".to_owned(),
            vec![b' '; MAX_VIEW_BYTES + 1],
        );
        files.insert("surfaces/binary.json".to_owned(), vec![0xff, 0xfe]);
        files.insert("surfaces/ok.json".to_owned(), b"{}".to_vec());
        files.insert("other/ok.json".to_owned(), b"{}".to_vec());
        let listed = views_of(&files);
        assert_eq!(
            listed,
            vec![ViewRow {
                path: "surfaces/ok.json".to_owned(),
                text: "{}".to_owned(),
            }]
        );

        let many: BTreeMap<String, Vec<u8>> = (0..MAX_VIEW_FILES + 5)
            .map(|i| (format!("surfaces/v{i:02}.json"), b"{}".to_vec()))
            .collect();
        assert_eq!(views_of(&many).len(), MAX_VIEW_FILES);
    }
}
