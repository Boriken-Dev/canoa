//! Who may name an overlay's folder over the control channel.

use std::path::PathBuf;

use serde_json::{Value, json};

use super::overlays_tests::{ask, dir, key};
use super::*;

const PIN: &str = "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const OTHER_PIN: &str = "sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

struct Rig {
    tmp: PathBuf,
    config: PathBuf,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.tmp);
    }
}

impl Rig {
    fn new(name: &str) -> (Self, Control) {
        let tmp = dir(name);
        let config = tmp.join("cfg").join("canoa.cfg");
        std::fs::create_dir_all(config.parent().expect("parent")).expect("dir");
        std::fs::write(
            &config,
            format!(
                "[overlays]\nheld = {{ dir = \"held\", pin = \"{PIN}\" }}\nopen = {{ dir = \"open\" }}\n\
                 team = \"git+https://example.org/o.git@main\"\n"
            ),
        )
        .expect("config");
        let control = Control::open(
            None,
            DEFAULT_MAX_RECORDS,
            DEFAULT_MAX_RECORD_BYTES,
            Vec::new(),
        )
        .expect("opens")
        .with_files(Files::new(
            None,
            Vec::new(),
            Some(config.clone()),
            None,
            UploadLimits::default(),
        ));
        (Self { tmp, config }, control)
    }
}

fn held() -> Value {
    json!({"dir": "held", "pin": PIN})
}

/// The table as the file holds it, with `name` set to `entry`, or taken out by a null.
fn with(name: &str, entry: Value) -> Value {
    let mut table = json!({"held": held(), "open": {"dir": "open"}, "team": "git+https://example.org/o.git@main"});
    let entries = table.as_object_mut().expect("a table");
    if entry.is_null() {
        entries.remove(name);
    } else {
        entries.insert(name.to_owned(), entry);
    }
    json!({"section": "overlays", "value": table})
}

#[test]
fn a_key_without_hosting_cannot_name_or_loosen_an_overlay_folder() {
    let (rig, control) = Rig::new("overlay-folders");
    let writer = key(
        "sha256:aa",
        &[
            Grant::ConfigRead,
            Grant::ConfigWrite,
            Grant::ConfigWriteSessions,
            Grant::OverlayWrite,
        ],
    );
    let before = std::fs::read_to_string(&rig.config).expect("config");
    for (what, params) in [
        (
            "a new folder",
            with("more", json!({"dir": "overlays/more"})),
        ),
        (
            "another folder",
            with("open", json!({"dir": "overlays/open"})),
        ),
        (
            "a new name for a folder",
            with("renamed", json!({"dir": "open"})),
        ),
        ("a pin taken away", with("held", json!({"dir": "held"}))),
        (
            "a pin written as null",
            with("held", json!({"dir": "held", "pin": null})),
        ),
        (
            "another pin",
            with("held", json!({"dir": "held", "pin": OTHER_PIN})),
        ),
        (
            "a source dropped for a folder",
            with("team", json!({"dir": "overlays/team"})),
        ),
        (
            "a source written as null",
            with("more", json!({"dir": "more", "source": null})),
        ),
    ] {
        for method in ["config/set", "config/check"] {
            let refused = ask(&control, &writer, method, params.clone());
            assert_eq!(
                refused["error"]["code"], DENIED,
                "{what}, {method}: {refused}"
            );
        }
    }
    // The other ways to write it take grants this key does not hold.
    for (method, params) in [
        (
            "config/change",
            json!({"ops": [{"op": "set", "path": ["overlays", "more", "dir"], "value": "more"}]}),
        ),
        (
            "config/advanced_set",
            json!({"path": ["overlays", "more", "dir"], "value": "more"}),
        ),
        ("config/set", json!({"section": "host", "value": {}})),
        (
            "config/set",
            json!({"section": "agents", "value": {"Claude": {"hooks": {"open": true}}}}),
        ),
    ] {
        let refused = ask(&control, &writer, method, params);
        assert_eq!(refused["error"]["code"], DENIED, "{method}: {refused}");
    }
    assert_eq!(
        std::fs::read_to_string(&rig.config).expect("config"),
        before
    );

    // What is left as it is, or narrowed, is saved. Each table is the file's first one changed, so a write that takes
    // something away comes last.
    for (what, params) in [
        ("as it is", with("held", held())),
        (
            "options beside the folder",
            with(
                "held",
                json!({"dir": "held", "pin": PIN, "options": {"a": "b"}}),
            ),
        ),
        (
            "another source",
            with("team", json!("git+https://example.org/p.git@main")),
        ),
        (
            "a pin added",
            with("open", json!({"dir": "open", "pin": PIN})),
        ),
        ("a folder removed", with("open", Value::Null)),
    ] {
        let written = ask(&control, &writer, "config/set", params);
        assert!(written["result"].is_object(), "{what}: {written}");
    }
    let trusted = key(
        "sha256:bb",
        &[
            Grant::ConfigWrite,
            Grant::ConfigWriteSessions,
            Grant::Hosting,
        ],
    );
    let allowed = ask(
        &control,
        &trusted,
        "config/set",
        with("more", json!({"dir": "more"})),
    );
    assert!(allowed["result"].is_object(), "{allowed}");
}
