//! What a Store type lists is what every layer of canoa.cfg says together (the installed copy, the system's file, the person's own);
//! a change is written to the person's own layer alone.

use std::path::PathBuf;
use std::sync::Arc;

use serde_json::{Value, json};

use super::overlays_tests::{ask, dir};
use super::*;

struct Rig {
    tmp: PathBuf,
    installed: PathBuf,
    system: PathBuf,
    own: PathBuf,
}

impl Rig {
    fn new(name: &str, installed: &str, system: &str, own: &str) -> Self {
        let tmp = dir(name);
        let cfg = tmp.join("cfg");
        std::fs::create_dir_all(&cfg).expect("dir");
        let rig = Self {
            installed: cfg.join("installed.cfg"),
            system: cfg.join("system.cfg"),
            own: cfg.join("canoa.cfg"),
            tmp,
        };
        std::fs::write(&rig.installed, installed).expect("installed");
        std::fs::write(&rig.system, system).expect("system");
        std::fs::write(&rig.own, own).expect("own");
        rig
    }

    fn control(&self) -> Control {
        let layers = crate::config::Layers::from_files(vec![
            self.installed.clone(),
            self.system.clone(),
            self.own.clone(),
        ]);
        Control::open(
            None,
            DEFAULT_MAX_RECORDS,
            DEFAULT_MAX_RECORD_BYTES,
            Vec::new(),
        )
        .expect("opens")
        .with_files(
            Files::new(
                None,
                Vec::new(),
                Some(self.own.clone()),
                None,
                UploadLimits::default(),
            )
            .with_store(Arc::new(crate::config_store::FileStore::of(&layers))),
        )
    }

    fn text(&self, file: &PathBuf) -> String {
        std::fs::read_to_string(file).expect("file")
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.tmp);
    }
}

fn catalogs(answer: &Value, kind: &str) -> Vec<Value> {
    answer["result"]["types"]
        .as_array()
        .expect("types")
        .iter()
        .find(|each| each["type"] == kind)
        .unwrap_or_else(|| panic!("no type {kind} in {answer}"))["catalogs"]
        .as_array()
        .expect("catalogs")
        .clone()
}

fn labels(rows: &[Value]) -> Vec<String> {
    rows.iter()
        .map(|row| row["label"].as_str().expect("label").to_owned())
        .collect()
}

fn one<'a>(rows: &'a [Value], label: &str) -> &'a Value {
    rows.iter()
        .find(|row| row["label"] == label)
        .unwrap_or_else(|| panic!("no {label} in {rows:?}"))
}

const INSTALLED: &str = "[store.skills.catalogs]\nteam = \"owner/team\"\nshared = \"owner/shared\"\n\n\
    [store.mcps.catalogs]\ncorp = \"https://registry.example/\"\n";
const SYSTEM: &str =
    "[store.skills.catalogs]\nshared = \"owner/system-shared\"\nsite = \"owner/site\"\n";

#[test]
fn a_type_lists_the_catalogs_of_the_installed_system_and_own_layers_together_and_the_higher_layer_wins_a_label()
 {
    let rig = Rig::new(
        "layers-list",
        INSTALLED,
        SYSTEM,
        "[store.skills.catalogs]\nmine = \"owner/mine\"\n",
    );
    let control = rig.control();
    let all = ask(&control, &Caller::Owner, "store/catalogs", json!({}));
    let skills = catalogs(&all, "skills");
    assert_eq!(
        labels(&skills),
        ["anthropics", "team", "shared", "site", "mine"],
        "{all}"
    );
    assert_eq!(
        one(&skills, "shared")["source"],
        "owner/system-shared",
        "the system's file is above the installed copy"
    );
    let team = one(&skills, "team");
    assert!(
        team["layer"]
            .as_str()
            .is_some_and(|layer| layer.contains("installed.cfg")),
        "{team}"
    );
    assert_eq!(team["inherited"], true);
    assert!(
        one(&skills, "mine").get("layer").is_none(),
        "the person's own entry is nobody else's"
    );
    assert_eq!(
        labels(&catalogs(&all, "mcps")),
        ["official", "corp"],
        "another type reads its own table of the installed layer"
    );
    // What reads a catalog finds the one a lower layer gives.
    let read = ask(
        &control,
        &Caller::Owner,
        "store/catalog",
        json!({"type": "skills", "label": "team"}),
    );
    assert!(
        read["error"]["message"]
            .as_str()
            .is_none_or(|why| !why.contains("has no catalog")),
        "{read}"
    );
}

#[test]
fn an_entry_of_the_own_layer_replaces_a_lower_one_and_false_turns_it_off_and_both_are_kept_in_the_own_file_alone()
 {
    let rig = Rig::new("layers-own", INSTALLED, SYSTEM, "");
    let control = rig.control();
    let before = (rig.text(&rig.installed), rig.text(&rig.system));

    let off = ask(
        &control,
        &Caller::Owner,
        "store/catalog_set",
        json!({"type": "skills", "label": "team", "entry": false}),
    );
    let rows = off["result"]["catalogs"].as_array().expect("rows").clone();
    let team = one(&rows, "team");
    assert_eq!(team["enabled"], false, "{off}");
    assert_eq!(
        team["inherited"], true,
        "turned off, and can be turned on again"
    );
    assert!(rig.text(&rig.own).contains("team = false"));

    let replaced = ask(
        &control,
        &Caller::Owner,
        "store/catalog_set",
        json!({"type": "skills", "label": "shared", "entry": "owner/mine-instead"}),
    );
    let rows = replaced["result"]["catalogs"]
        .as_array()
        .expect("rows")
        .clone();
    let shared = one(&rows, "shared");
    assert_eq!(shared["source"], "owner/mine-instead", "{replaced}");
    assert_eq!(shared["origin"], "replaced");
    assert!(
        shared["layer"]
            .as_str()
            .is_some_and(|layer| layer.contains("system.cfg")),
        "the highest lower layer that names it: {shared}"
    );

    let listed = ask(&control, &Caller::Owner, "store/catalogs", json!({}));
    let skills = catalogs(&listed, "skills");
    assert_eq!(one(&skills, "team")["enabled"], false, "{listed}");
    assert_eq!(
        one(&skills, "site")["source"],
        "owner/site",
        "what nothing names stays"
    );

    // Taking the own entry out lets the lower layer's show again.
    let back = ask(
        &control,
        &Caller::Owner,
        "store/catalog_set",
        json!({"type": "skills", "label": "team", "entry": null}),
    );
    let rows = back["result"]["catalogs"].as_array().expect("rows").clone();
    assert_eq!(one(&rows, "team")["enabled"], true, "{back}");

    assert_eq!(
        (rig.text(&rig.installed), rig.text(&rig.system)),
        before,
        "a change reaches the person's own layer only"
    );
}
