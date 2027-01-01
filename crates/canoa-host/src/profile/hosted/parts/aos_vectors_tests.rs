//! The overlay specification's conformance vectors (`CANOA_AOS_VECTORS`, its `tests/vectors` folder) put through the host's own
//! functions where the host has code of its own for what a file checks, and through the `coqui-aos` library's runner for the
//! rest. A case is compared whole: what the host does not do is a failure or, where a case gives the consumer something the
//! host has no place for, "not applicable" with the reason.

use alloc::borrow::ToOwned;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use std::path::{Path, PathBuf};

use coqui_aos::vectors::{Report, Runner};
use coqui_aos::{self as aos, OverlayTree, StdFs};
use serde_json::{Map, Value, json};

use super::super::State;
use super::super::overlays::{layers_of, os, overlay_items, read_overlays};
use super::{finished_stack, ready_mcp};
use crate::config::{Config, HostProfile};
use crate::profile::overlay::{ScriptRuns, inspect, report};
use crate::profile::{Effective, OverlayInput, commands, merge, needs, overlay_layer, prepare};

/// What one file's cases came to.
#[derive(Default)]
struct Tally {
    file: String,
    passed: usize,
    failed: Vec<String>,
    skipped: Vec<String>,
}

/// How one case ended.
enum Outcome {
    Passed,
    Failed(String),
    NotApplicable(String),
}

impl From<Result<(), String>> for Outcome {
    fn from(result: Result<(), String>) -> Self {
        result.map_or_else(Self::Failed, |()| Self::Passed)
    }
}

impl From<Report> for Tally {
    fn from(report: Report) -> Self {
        Self {
            file: format!("{} (library)", report.file),
            passed: report.passed,
            failed: report.failed,
            skipped: report.skipped,
        }
    }
}

struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        static NEXT: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
        let next = NEXT.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        let path = crate::test_isolation::temp_dir()
            .join(format!("canoa-aos-{}-{next}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("a folder");
        Self(path)
    }

    fn write(&self, path: &str, bytes: &[u8]) -> PathBuf {
        let file = self.0.join(path);
        std::fs::create_dir_all(file.parent().expect("a parent")).expect("folders");
        std::fs::write(&file, bytes).expect("a file");
        file
    }

    fn program(&self, name: &str) {
        let file = if cfg!(windows) {
            format!("bin/{name}.exe")
        } else {
            format!("bin/{name}")
        };
        let _file = self.write(&file, b"");
        #[cfg(unix)]
        std::fs::set_permissions(_file, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .expect("executable");
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn each(dir: &Path, file: &str, label: &str, check: impl Fn(&Value) -> Outcome) -> Tally {
    let text = std::fs::read_to_string(dir.join(file)).expect("a vector file");
    let document: Value = serde_json::from_str(&text).expect("a vector file is JSON");
    let mut tally = Tally {
        file: format!("{file} ({label})"),
        ..Tally::default()
    };
    for case in document["cases"].as_array().expect("cases") {
        let id = case["id"].as_str().expect("an id");
        match check(case) {
            Outcome::Passed => tally.passed += 1,
            Outcome::Failed(why) => tally.failed.push(format!("{id}: {why}")),
            Outcome::NotApplicable(why) => tally.skipped.push(format!("{id}: {why}")),
        }
    }
    tally
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item.as_str().map(str::to_owned))
        .collect()
}

fn text_map(value: &Value) -> BTreeMap<String, String> {
    value
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(key, item)| Some((key.clone(), item.as_str()?.to_owned())))
        .collect()
}

/// A case's `files` of one overlay: a list of paths, or their texts by path.
fn files_of(value: &Value) -> BTreeMap<String, String> {
    match value {
        Value::Array(_) => strings(value)
            .into_iter()
            .map(|path| (path, String::new()))
            .collect(),
        _ => text_map(value),
    }
}

/// The `overlay.cfg` that holds `manifest`: JSON, or the empty file for an empty one.
fn manifest_file(manifest: &Value) -> Vec<u8> {
    if manifest.as_object().is_none_or(Map::is_empty) {
        Vec::new()
    } else {
        format!("#!json\n{manifest}\n").into_bytes()
    }
}

/// `files` with `manifest` among them: as `overlay.cfg`, or, where the case has an `OVERLAY.md` of its own, as keys of its
/// front matter, since an overlay has one manifest.
fn with_manifest(
    manifest: &Value,
    mut files: BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    if let Some(text) = files.get_mut("OVERLAY.md") {
        let front = text.strip_prefix("---\n");
        let keys: String = manifest
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(key, _)| {
                !front.is_some_and(|front| {
                    front
                        .lines()
                        .any(|line| line.starts_with(&format!("{key}:")))
                })
            })
            .map(|(key, value)| format!("{key}: {value}\n"))
            .collect();
        if !keys.is_empty() {
            *text = match front {
                Some(rest) => format!("---\n{keys}{rest}"),
                None => format!("---\n{keys}---\n{text}"),
            };
        }
    } else {
        files
            .entry("overlay.cfg".to_owned())
            .or_insert_with(|| String::from_utf8(manifest_file(manifest)).expect("text"));
    }
    files
}

/// `files` with, empty, each file `manifest` names that a case does not list: an overlay that applies has them.
fn with_named_files(
    manifest: &Value,
    mut files: BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    let entries = |value: &Value| value.as_array().cloned().unwrap_or_default();
    let setup = entries(&manifest["setup"])
        .into_iter()
        .map(|variant| variant["path"].clone());
    let dependencies = ["python", "node"]
        .into_iter()
        .flat_map(|runtime| entries(&manifest["runtime"][runtime]))
        .flat_map(|variant| [variant["lock"].clone(), variant["requirements"].clone()]);
    let commands = manifest["scripts"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(_, target)| {
            if target.is_string() {
                target.clone()
            } else {
                target["path"].clone()
            }
        });
    for path in setup
        .chain(dependencies)
        .chain(commands)
        .chain(entries(&manifest["context"]))
    {
        if let Some(path) = path.as_str() {
            files.entry(path.to_owned()).or_default();
        }
    }
    files
}

/// A variable of `env`, its name compared as the OS of the case compares names.
fn variable(env: &BTreeMap<String, String>, name: &str, windows: bool) -> Option<String> {
    env.iter()
        .find(|(held, _)| *held == name || windows && held.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.clone())
}

/// `env` as two environments of that OS are compared: on Windows the case of a name says nothing. Later entries of
/// `set` replace those of `env`.
fn environment(
    env: &BTreeMap<String, String>,
    set: impl IntoIterator<Item = (String, String)>,
    windows: bool,
) -> BTreeMap<String, String> {
    env.clone()
        .into_iter()
        .chain(set)
        .map(|(name, value)| {
            let name = if windows {
                name.to_ascii_uppercase()
            } else {
                name
            };
            (name, value)
        })
        .collect()
}

/// Installs the `overlays` of a case in a folder of their own as the app does (files, and the record naming their digest), and
/// reads them back through the host, whose profile lists only `identities`. Returns the profile, the layers' merge and what
/// was noted.
fn install(
    temp: &Temp,
    overlays: &Value,
    files: &Value,
    identities: &[String],
) -> Result<(HostProfile, Effective, Vec<super::super::Item>), String> {
    for (identity, manifest) in overlays.as_object().into_iter().flatten() {
        let listed = with_named_files(manifest, files_of(&files[identity]));
        for (path, text) in with_manifest(manifest, listed) {
            temp.write(&format!("overlays/{identity}/{path}"), text.as_bytes());
        }
        let (_, digest) = aos::read_tree(
            &StdFs,
            &temp.0.join("overlays").join(identity),
            &aos::Settings::default(),
        )
        .map_err(|error| error.to_string())?;
        temp.write(
            &format!("overlays/{identity}.json"),
            json!({"digest": digest.digest.to_string()})
                .to_string()
                .as_bytes(),
        );
    }
    let text = format!(
        "[host.agents.a]\nprogram = \"agent\"\nprofiles = [\"main\"]\n[host.profiles.main]\noverlays = {}\n",
        json!(identities)
    );
    let config = Config::from_str_in(&text, &temp.0).map_err(|error| error.to_string())?;
    let host = config.profiles.get("main").expect("the profile").clone();
    let mut notes = Vec::new();
    let read = read_overlays(&host, &mut notes);
    let layers = layers_of(&host, &read, &BTreeMap::new(), None, &mut notes);
    Ok((host, merge(&layers), notes))
}

/// The root `identity` was installed at, as the host holds it.
fn installed_root(host: &HostProfile, identity: &str) -> String {
    host.directory
        .join("overlays")
        .join(identity)
        .to_string_lossy()
        .into_owned()
}

fn other_os(case_os: &Value) -> Option<Outcome> {
    (case_os.as_str() != Some(os())).then(|| {
        Outcome::NotApplicable(format!(
            "the case is for {}; the host reads an installed overlay for the OS it runs on",
            case_os.as_str().unwrap_or("?")
        ))
    })
}

fn commands_case(case: &Value) -> Outcome {
    let facts = &case["facts"];
    if let Some(skip) = other_os(&facts["os"]) {
        return skip;
    }
    if let Some(discovers) = facts.get("discovers") {
        // What is discovered is only in the case; a case that expects one of those commands asks for discovery.
        let found: BTreeSet<&String> = discovers
            .as_object()
            .into_iter()
            .flatten()
            .flat_map(|(_, names)| names.as_object().into_iter().flatten().map(|(n, _)| n))
            .collect();
        if case["expect"]["commands"]
            .as_object()
            .into_iter()
            .flatten()
            .any(|(name, command)| {
                found.contains(name)
                    && case["overlays"][command["overlay"].as_str().unwrap_or_default()]["scripts"]
                        [name]
                        .is_null()
            })
        {
            return Outcome::NotApplicable(
                "the case expects a discovered command; the host discovers none".to_owned(),
            );
        }
    }
    let temp = Temp::new();
    let requested = strings(&case["requested"]);
    let (host, effective, mut notes) =
        match install(&temp, &case["overlays"], &Value::Null, &requested) {
            Ok(installed) => installed,
            Err(why) => return Outcome::Failed(why),
        };
    for interpreter in strings(&facts["interpreters"]) {
        temp.program(match interpreter.as_str() {
            "powershell" => "pwsh",
            "python" if cfg!(not(windows)) => "python3",
            other => other,
        });
    }
    let bin = temp.0.join("bin").to_string_lossy().into_owned();
    let finder = needs::Finder::new(
        &|name| match name {
            "PATH" => Some(bin.clone()),
            "PATHEXT" => Some(".EXE".to_owned()),
            _ => None,
        },
        &[],
    );
    let home = prepare::Home::new(host.directory.join("overlays"));
    overlay_items(&effective.aos, &home, &finder, &mut notes);

    let mut made = Map::new();
    let mut left_out = BTreeSet::new();
    let mut collisions: BTreeMap<String, BTreeSet<(String, String)>> = BTreeMap::new();
    for aos in &effective.aos {
        let Ok(listed) = std::fs::read_dir(home.commands(&aos.identity)) else {
            continue;
        };
        for entry in listed.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let name = name.strip_suffix(".cmd").unwrap_or(&name).to_owned();
            let text = std::fs::read_to_string(entry.path()).expect("a launcher");
            // The program and the script are the first and the last quoted words of the launcher's line.
            let line = text.lines().nth(1).unwrap_or_default();
            let quote = if cfg!(windows) { '"' } else { '\'' };
            let quoted: Vec<&str> = line.split(quote).skip(1).step_by(2).collect();
            let (Some(program), Some(script)) = (quoted.first(), quoted.last()) else {
                return Outcome::Failed(format!("launcher {name} is {text:?}"));
            };
            let interpreter = match Path::new(program)
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or_default()
            {
                "pwsh" => "powershell",
                "python3" => "python",
                other => other,
            };
            made.insert(
                name,
                json!({"overlay": aos.identity, "interpreter": interpreter, "script": script}),
            );
        }
    }
    for item in &notes {
        let Some(name) = item.key.strip_prefix("scripts.") else {
            continue;
        };
        let identity = item.layer.trim_start_matches("overlay:").to_owned();
        match item.state {
            State::Off => {
                let interpreter = effective
                    .aos
                    .iter()
                    .filter(|aos| aos.identity == identity)
                    .flat_map(|aos| commands::declared(&aos.manifest, &aos.os))
                    .find(|command| command.name == name)
                    .map(|command| command.interpreter)
                    .unwrap_or_default();
                left_out.insert((identity, name.to_owned(), interpreter));
            }
            State::Refused => {
                collisions
                    .entry(name.to_ascii_lowercase())
                    .or_default()
                    .insert((identity, name.to_owned()));
            }
            _ => {}
        }
    }
    let expect = &case["expect"];
    let mut wanted = expect["commands"].clone();
    for (_, command) in wanted.as_object_mut().into_iter().flatten() {
        let identity = command["overlay"].as_str().unwrap_or_default().to_owned();
        let root = facts["roots"][&identity].as_str().unwrap_or_default();
        let script = command["script"].as_str().unwrap_or_default();
        let script = script.replacen(root, &installed_root(&host, &identity), 1);
        command["script"] = json!(script);
    }
    let got = json!({
        "commands": made,
        "left_out": left_out,
        "collisions": collisions.values().collect::<Vec<_>>(),
    });
    let wanted = json!({
        "commands": wanted,
        "left_out": expect["left_out"],
        "collisions": expect["collisions"],
    });
    (got == wanted)
        .then_some(())
        .ok_or(format!("expected {wanted}, got {got}"))
        .into()
}

/// What the agent and then a stdio server of it start with: the case's base environment, what the host gives the agent, and
/// the variables of the server's entry.
fn servers_case(case: &Value) -> Outcome {
    let facts = &case["facts"];
    if let Some(skip) = other_os(&facts["os"]) {
        return skip;
    }
    if facts.get("secrets").is_some() {
        return Outcome::NotApplicable(
            "the case gives the consumer a secret store; the host holds no secrets for overlays"
                .to_owned(),
        );
    }
    let temp = Temp::new();
    let requested = strings(&case["requested"]);
    let (host, effective, _) = match install(&temp, &case["overlays"], &case["files"], &requested) {
        Ok(installed) => installed,
        Err(why) => return Outcome::Failed(why),
    };
    let windows = facts["os"] == "windows";
    let base = text_map(&facts["base_env"]);
    let mut process = base.clone();
    process.extend(text_map(&facts["host_env"]));
    // The server's command is a program the computer has: a stand-in, on a `PATH` no case's text reads.
    temp.program("node");
    let bin = temp.0.join("bin").to_string_lossy().into_owned();
    let lookup = |name: &str| {
        variable(&process, name, windows).or_else(|| match name {
            "PATH" => Some(bin.clone()),
            "PATHEXT" => Some(".EXE".to_owned()),
            _ => None,
        })
    };
    let expect = &case["expect"];
    let refused = |why: &str| -> Outcome {
        let subject = expect["subject"].as_str().unwrap_or_default();
        let named = why.contains(&format!(".env.{subject}"));
        eprintln!("servers refusal for {expect}: {why}");
        (expect.get("error").is_some() && named)
            .then_some(())
            .ok_or(format!("expected {expect}, refused: {why}"))
            .into()
    };
    let agent = match effective.environment(lookup) {
        Ok(agent) => agent,
        Err(error) => return refused(&error.to_string()),
    };
    let finished = finished_stack(
        &effective,
        &lookup,
        &BTreeMap::new(),
        &ScriptRuns::default(),
    );
    let name = case["server"].as_str().expect("a server");
    let Some(sourced) = effective.mcp.get(name) else {
        return Outcome::Failed(format!("the host has no server {name}"));
    };
    let ready = ready_mcp(name, sourced, &effective, &finished, &lookup);
    if let Some(why) = &ready.refused {
        return refused(why);
    }
    let Some(acp) = &ready.acp else {
        return Outcome::Failed("the server has no entry".to_owned());
    };
    let env = environment(
        &base,
        agent
            .iter()
            .map(|(name, value)| (name.clone(), value.expose().to_owned()))
            .chain(acp.pairs.iter().cloned()),
        windows,
    );
    let ungranted: Vec<String> = ready
        .withheld
        .iter()
        .map(|why| {
            why.split_once('$')
                .and_then(|(_, rest)| rest.split(' ').next())
                .map_or_else(|| why.clone(), |variable| format!("env:{variable}"))
        })
        .collect();
    let got = json!({"env": env, "ungranted": ungranted});
    let mut wanted = expect.clone();
    for (_, value) in wanted["env"].as_object_mut().into_iter().flatten() {
        let mut text = value.as_str().unwrap_or_default().to_owned();
        for identity in &requested {
            let root = facts["roots"][identity].as_str().unwrap_or_default();
            // The vector's root stands for the folder the overlay was installed in here.
            if let Some(rest) = text.strip_prefix(root) {
                text = format!("{}{rest}", installed_root(&host, identity));
            }
        }
        *value = json!(text);
    }
    if wanted["env"].is_object() {
        wanted["env"] = json!(environment(&text_map(&wanted["env"]), [], windows));
    }
    (got == wanted)
        .then_some(())
        .ok_or(format!("expected {wanted}, got {got}"))
        .into()
}

fn tree_of(manifest: &Value, files: &Value) -> OverlayTree {
    OverlayTree::from_texts(with_manifest(manifest, files_of(files)))
}

fn harness_case(case: &Value) -> Outcome {
    let id = case["harness"].as_str().expect("a harness");
    let mut files = files_of(&case["files"]);
    for path in files.values_mut() {
        "notes\n".clone_into(path);
    }
    let tree = tree_of(&case["manifest"], &json!(files));
    let mut input = OverlayInput::new("tools", "/ov/tools", os(), &tree);
    input.harness = Some(id);
    let layer = match overlay_layer(&input) {
        Ok(layer) => layer,
        Err(refusal) => return Outcome::Failed(format!("left out: {refusal}")),
    };
    let prefix = format!("harness.{id}.");
    let named: BTreeSet<String> = layer
        .aos
        .as_ref()
        .expect("an overlay")
        .not_applied
        .iter()
        .filter_map(|line| line.strip_prefix(&prefix))
        .filter_map(|line| line.split(':').next())
        .map(str::to_owned)
        .collect();
    let profile = &layer.profile;
    let context: Vec<String> = profile
        .contexts
        .iter()
        .map(|context| match context {
            crate::profile::Context::Template(path) => path.clone(),
            other => format!("{other:?}"),
        })
        .collect();
    let delegate = &profile.delegate;
    let delegate = (delegate.default.is_some()
        || delegate.sources.is_some()
        || delegate.max_running.is_some())
    .then(|| {
        json!({"default": delegate.default, "sources": delegate.sources,
               "max_running": delegate.max_running})
    });
    let expect = &case["expect"];
    // What is applied: the host delivers skills as the harness does natively whatever the hint says, and lists a `false`
    // as not applied. That listing is no name of the harness's own key.
    let skills = true;
    let own: Vec<&String> = named.iter().filter(|name| *name != "skills").collect();
    let got = json!({"context": context, "skills": skills, "model": profile.model,
                     "effort": profile.effort, "delegate": delegate, "not_applied": own});
    (got == *expect)
        .then_some(())
        .ok_or(format!("expected {expect}, got {got}"))
        .into()
}

/// The host's own reading of a dependency file, through preparing an installed overlay with a `PATH` that holds no Python:
/// a file it takes gets as far as looking for one.
fn requirements_case(case: &Value) -> Outcome {
    let temp = Temp::new();
    let locked = case["locked"].as_bool().expect("locked");
    let key = if locked { "lock" } else { "requirements" };
    let manifest = json!({"runtime": {"python": [{key: "deps.txt"}]}});
    temp.write("overlays/tools/overlay.cfg", &manifest_file(&manifest));
    temp.write(
        "overlays/tools/deps.txt",
        case["text"].as_str().expect("text").as_bytes(),
    );
    std::fs::create_dir_all(temp.0.join("empty")).expect("a folder");
    let root = temp.0.join("overlays/tools");
    let digest = match aos::read_tree(&StdFs, &root, &aos::Settings::default()) {
        Ok((_, digest)) => digest.digest.to_string(),
        Err(error) => return Outcome::Failed(error.to_string()),
    };
    let empty = temp.0.join("empty").to_string_lossy().into_owned();
    let finder = needs::Finder::new(&|name| (name == "PATH").then(|| empty.clone()), &[]);
    let home = prepare::Home::new(temp.0.join("overlays"));
    let why = match prepare::Plan::of("tools", &root, os(), &digest) {
        Ok(plan) => match prepare::run(&plan, aos::Change::Add, &home, &finder, &[]) {
            Ok(done) => return Outcome::Failed(format!("prepared without a Python: {done:?}")),
            Err(failure) => failure.what,
        },
        Err(why) => why,
    };
    let taken = why.contains("python is not on the PATH");
    let expect = &case["expect"];
    let right = match expect["error"].as_str() {
        Some(class) => !taken && why.contains(class),
        None => taken,
    };
    right
        .then_some(())
        .ok_or(format!("expected {expect}, got: {why}"))
        .into()
}

/// Why the host has no place for what a case's facts give the consumer, if it has none.
fn not_taken(facts: &Value) -> Option<&'static str> {
    let has = |key: &str| facts.get(key).is_some();
    if has("secrets") || has("secret_files") || has("provider_values") || has("providers") {
        Some("the case gives a secret store or provider; the host holds none for overlays")
    } else if has("grants") {
        Some("the case configures grants; the host has no grants and reads its own environment")
    } else if has("change") {
        Some("setup phases run only by preparing, which starts programs")
    } else if has("enforces_network") || has("env_scripts_enabled") {
        Some("the host has no such setting")
    } else if has("packages") || has("state") {
        Some("the case gives prepared packages or state; the host takes them from its own record")
    } else if has("interpreters") {
        Some("the host finds its interpreters on the computer when a session starts")
    } else {
        None
    }
}

/// The settings the host's report of an overlay lists, of those the specification has.
const REPORTED: [&str; 5] = [
    "unpinned",
    "env-passthrough",
    "secret-read",
    "env-sensitive",
    "plain-transport",
];

/// `effective.json` against what the host itself makes of an overlay: the environment a session starts with, what it needs
/// and has to prepare, and the non-default settings its report lists.
fn effective_case(case: &Value) -> Outcome {
    let facts = &case["facts"];
    if let Some(why) = not_taken(facts) {
        return Outcome::NotApplicable(why.to_owned());
    }
    let expect = &case["expect"];
    let identity = facts["identity"].as_str().expect("an identity");
    let root = facts["root"].as_str().expect("a root");
    let mut files = files_of(&facts["files"]);
    // A case that expects a refusal keeps only the files it lists: what is missing may be what it is about.
    if expect.get("error").is_none() {
        files = with_named_files(&case["manifest"], files);
    }
    let tree = OverlayTree::from_texts(with_manifest(&case["manifest"], files));
    let mut input = OverlayInput::new(identity, root, facts["os"].as_str().expect("os"), &tree);
    input.pinned = facts["pinned"].as_bool().unwrap_or(false);
    let refused = |why: String| -> Outcome {
        let subject = expect["subject"].as_str().unwrap_or_default();
        (expect.get("error").is_some() && why.contains(subject))
            .then_some(())
            .ok_or(format!("expected {expect}, refused: {why}"))
            .into()
    };
    let mut layer = match overlay_layer(&input) {
        Ok(layer) => layer,
        Err(refusal) => return refused(refusal.to_string()),
    };
    if let Some(aos) = layer.aos.as_mut() {
        if let Some(digest) = facts["digest"].as_str() {
            digest.clone_into(&mut aos.digest);
        }
        // A case that names no digest is of a consumer that asks for none: for this host, which runs env scripts by
        // digest alone, that is the overlay allowed as it is.
        aos.allowed = if facts.get("digest").is_none() && facts.get("allowed").is_none() {
            Some(aos.digest.clone())
        } else {
            facts["allowed"].as_str().map(str::to_owned)
        };
    }
    let effective = merge(core::slice::from_ref(&layer));
    let windows = facts["os"] == "windows";
    let base = text_map(&facts["base_env"]);
    let mut process = base.clone();
    process.extend(text_map(&facts["host_env"]));
    let agent = match effective.environment(|name| variable(&process, name, windows)) {
        Ok(agent) => agent,
        Err(error) => return refused(error.to_string()),
    };
    if expect.get("error").is_some() {
        // What applying does not refuse, preparing the overlay may.
        return match prepare::Plan::from_tree(identity, input.os, "", tree.clone()) {
            Err(why) => refused(why),
            Ok(_) => Outcome::Failed(format!("expected {expect}, and the host applied it")),
        };
    }
    let env = environment(
        &base,
        agent
            .iter()
            .map(|(name, value)| (name.clone(), value.expose().to_owned())),
        windows,
    );
    let aos = layer.aos.as_ref().expect("an overlay");
    let Some(inspected) = inspect(aos) else {
        return Outcome::Failed("the host cannot inspect it".to_owned());
    };
    // A runtime the overlay needs, with the version it asks for when it asks for one.
    let version = |runtime: &str| {
        (!expect[runtime].is_null()
            || strings(&expect["needs"]["interpreters"])
                .iter()
                .any(|name| name == runtime))
        .then(|| json!({"version": expect[runtime]["version"]}))
    };
    let asked = |wanted: &Option<Option<String>>| {
        wanted.as_ref().map(|version| json!({"version": version}))
    };
    let other: Vec<String> = strings(&expect["needs"]["interpreters"])
        .into_iter()
        .filter(|name| !matches!(name.as_str(), "python" | "node"))
        .collect();
    let dependencies: Vec<Value> = inspected
        .dependencies
        .iter()
        .map(|dependency| {
            json!({"runtime": dependency.runtime.as_str(), "file": dependency.file,
                   "lock": dependency.lock, "environment": dependency.environment})
        })
        .collect();
    let setup = inspected.setup.as_ref().map(|setup| {
        json!({"interpreter": setup.interpreter, "path": setup.path, "args": setup.args,
               "timeout": setup.timeout, "network": setup.network})
    });
    let listed = |pairs: Vec<(String, String)>| -> BTreeSet<(String, String)> {
        pairs
            .into_iter()
            .filter(|(id, _)| REPORTED.contains(&id.as_str()))
            .collect()
    };
    let got_settings = listed(
        report(&layer.id, aos)
            .non_defaults
            .iter()
            .map(|each| (each.id.as_str().to_owned(), each.subject.clone()))
            .collect(),
    );
    let wanted_settings = listed(
        expect["non_defaults"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|pair| {
                let part = |at: usize| pair[at].as_str().unwrap_or_default().to_owned();
                (part(0), part(1))
            })
            .collect(),
    );
    let required = &inspected.required;
    let got = json!({
        "env": env,
        "supported": required.other_os.is_none(),
        "python": asked(&required.python),
        "node": asked(&required.node),
        "interpreters": required.interpreters,
        "commands": required.commands,
        "dependencies": dependencies,
        "setup": setup,
        "non_defaults": got_settings,
    });
    let wanted = json!({
        "env": environment(&text_map(&expect["env"]), [], windows),
        "supported": expect["supported"],
        "python": version("python"),
        "node": version("node"),
        "interpreters": other,
        "commands": expect["needs"]["commands"],
        "dependencies": expect["dependencies"],
        "setup": expect["setup"],
        "non_defaults": wanted_settings,
    });
    let differs: Vec<String> = got
        .as_object()
        .expect("an object")
        .iter()
        .filter(|(key, value)| wanted[key.as_str()] != **value)
        .map(|(key, value)| format!("{key}: expected {}, got {value}", wanted[key.as_str()]))
        .collect();
    differs
        .is_empty()
        .then_some(())
        .ok_or(differs.join("; "))
        .into()
}

/// `compose.json` against what the host composes of the overlays a profile names: their order and, with facts, the
/// environment.
fn compose_case(case: &Value) -> Outcome {
    let expect = &case["expect"];
    let facts = case.get("facts");
    if let Some(facts) = facts {
        if let Some(skip) = other_os(&facts["os"]) {
            return skip;
        }
        if facts.get("pre_env").is_some() || facts.get("removed").is_some() {
            return Outcome::NotApplicable(
                "the case gives hook runs or a removal; the host gets them from running programs"
                    .to_owned(),
            );
        }
        if let Some(why) = not_taken(facts) {
            return Outcome::NotApplicable(why.to_owned());
        }
    }
    let temp = Temp::new();
    let requested = strings(&case["requested"]);
    let (host, effective, notes) =
        match install(&temp, &case["overlays"], &case["files"], &requested) {
            Ok(installed) => installed,
            Err(why) => return Outcome::Failed(why),
        };
    let active: Vec<&str> = effective
        .aos
        .iter()
        .map(|aos| aos.identity.as_str())
        .collect();
    let said: Vec<String> = notes
        .iter()
        .filter(|item| item.state == State::Refused)
        .map(|item| format!("{} {}: {}", item.layer, item.key, item.how))
        .collect();
    if expect.get("error").is_some() {
        // The host leaves out what is in the cycle, and says the chain of each.
        let chain = strings(&expect["chain"]);
        let reported = expect["error"] == "cycle"
            && !chain.is_empty()
            && chain.iter().all(|name| {
                !active.contains(&name.as_str())
                    && said.iter().any(|said| {
                        said.starts_with(&format!("overlay:{name} overlay: "))
                            && said.contains(&format!("({})", chain.join(" -> ")))
                    })
            });
        return if reported {
            Outcome::Passed
        } else {
            Outcome::Failed(format!(
                "expected {expect}, the host activates {active:?} and says {said:?}"
            ))
        };
    }
    if json!(active) != expect["active"] {
        return Outcome::Failed(format!(
            "expected active {}, got {active:?} {said:?}",
            expect["active"]
        ));
    }
    for missing in expect["missing"].as_array().into_iter().flatten() {
        let (by, name) = (
            missing[0].as_str().unwrap_or_default(),
            missing[1].as_str().unwrap_or_default(),
        );
        if !said.iter().any(|said| {
            said.starts_with(&format!("overlay:{name} overlay: "))
                && (by.is_empty() || said.contains(&format!("required by {by}")))
        }) {
            return Outcome::Failed(format!(
                "expected {name} missing for {by:?}, the host says {said:?}"
            ));
        }
    }
    let Some(facts) = facts else {
        return Outcome::Passed;
    };
    let windows = facts["os"] == "windows";
    let base = text_map(&facts["base_env"]);
    let env = match effective.environment(|name| variable(&base, name, windows)) {
        Ok(agent) => environment(
            &base,
            agent
                .iter()
                .map(|(name, value)| (name.clone(), value.expose().to_owned())),
            windows,
        ),
        Err(error) => {
            let subject = expect["env"]["subject"].as_str().unwrap_or("?");
            return (expect["env"].get("error").is_some() && error.to_string().contains(subject))
                .then_some(())
                .ok_or(format!("expected {}, refused: {error}", expect["env"]))
                .into();
        }
    };
    let mut wanted = expect["env"].clone();
    for (_, value) in wanted.as_object_mut().into_iter().flatten() {
        let mut text = value.as_str().unwrap_or_default().to_owned();
        for identity in &requested {
            if let Some(root) = facts["roots"][identity].as_str() {
                text = text.replace(root, &installed_root(&host, identity));
            }
        }
        *value = json!(text);
    }
    let wanted = json!(environment(&text_map(&wanted), [], windows));
    (json!(env) == wanted)
        .then_some(())
        .ok_or(format!("expected env {wanted}, got {}", json!(env)))
        .into()
}

/// The files the library's runner does not know, by what the host has of them.
fn hosts_own(dir: &Path) -> Vec<Tally> {
    let archive = "the host reads no overlay from an archive: overlays come as files of a git tree";
    Vec::from([
        each(dir, "commands.json", "host", commands_case),
        each(dir, "servers.json", "host", servers_case),
        each(dir, "harness.json", "host", harness_case),
        each(dir, "requirements.json", "host", requirements_case),
        each(dir, "effective.json", "host", effective_case),
        each(dir, "compose.json", "host", compose_case),
        each(dir, "archive.json", "host", |_| {
            Outcome::NotApplicable(archive.to_owned())
        }),
    ])
}

#[test]
#[ignore = "needs CANOA_AOS_VECTORS, a checkout of the overlay specification's tests/vectors"]
fn the_specifications_vectors_hold_for_the_hosts_own_reading_of_overlays() {
    let dir = PathBuf::from(
        std::env::var_os("CANOA_AOS_VECTORS").expect("CANOA_AOS_VECTORS names tests/vectors"),
    );
    let runner = Runner::new(&dir);
    let mut tallies = hosts_own(&dir);
    let own = [
        "archive.json",
        "commands.json",
        "harness.json",
        "requirements.json",
        "servers.json",
    ];
    for file in runner.unrun() {
        assert!(own.contains(&file.as_str()), "{file} is run by nothing");
    }
    tallies.extend(runner.run_all().into_iter().map(Tally::from));
    let mut failed = 0;
    for tally in &tallies {
        eprintln!(
            "{}: {} passed, {} failed, {} not applicable",
            tally.file,
            tally.passed,
            tally.failed.len(),
            tally.skipped.len()
        );
        for why in &tally.failed {
            eprintln!("  FAILED {why}");
        }
        for why in &tally.skipped {
            eprintln!("  n/a {why}");
        }
        failed += tally.failed.len();
    }
    assert_eq!(failed, 0, "cases failed: they are listed above");
}
