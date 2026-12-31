//! The rows that carry what a provider's kind describes keep the members the kind writes, and read them back.

use canoa::speech::output::{Choice, OutputInfo, SpeedRange, Voice};
use canoa::store::models::{ModelBuild, ModelRow};
use canoa::store::{Platform, StoreInfo};
use coqui_acp_api::guatiao::ToValue;
use serde_json::{Value, json};

use super::say_rows::SayEntry;
use super::store_rows::{Build, JobQuestion, JobState, JobView, ModelShown, RowBody, StoreRow};
use super::typed_wire::{Settings, Typed};

/// A model of the kind as JSON, the way the host wrote it before the rows named their types.
fn written<T: ToValue>(model: &T) -> Value {
    let value = model.to_value().expect("a value");
    serde_json::to_value(guatiao_serde::Serializable::from(&value)).expect("JSON")
}

fn object(value: Value) -> serde_json::Map<String, Value> {
    match value {
        Value::Object(map) => map,
        other => panic!("not an object: {other}"),
    }
}

#[test]
fn a_store_row_is_its_description_and_the_hosts_members_in_one_object() {
    let mut info = StoreInfo::new("tool", "Tool", "Some Publisher");
    info.homepage = Some("https://example.invalid/tool".to_owned());
    info.platforms = vec![Platform::new("linux", "x86_64")];
    let row = StoreRow {
        info: Typed(info.clone()),
        provider: "tool_store".to_owned(),
        library: Some("tools".to_owned()),
        of_type: None,
        library_title: None,
    };
    let wire = serde_json::to_value(&row).expect("JSON");
    let mut expected = object(written(&info));
    expected.insert("provider".to_owned(), json!("tool_store"));
    expected.insert("library".to_owned(), json!("tools"));
    assert_eq!(wire, Value::Object(expected));
    assert!(wire.get("type").is_none(), "an absent member stays absent");
    let back: StoreRow = serde_json::from_value(wire).expect("read back");
    assert_eq!(back, row);
}

#[test]
fn a_provider_entry_carries_its_description_and_the_models_it_lists_now() {
    let mut info = OutputInfo::new("Command", vec!["pcm_s16le".to_owned()]);
    info.models = vec![Choice::new("small", "Small")];
    info.speed = Some(SpeedRange::new(0.5, 2.0));
    let mut entry = SayEntry::named("says", Some("speech_say_command"), false, None);
    entry.info = Some(Typed(info.clone()));
    entry.voices = Some(Typed(vec![Voice::new("ana", "Ana")]));
    let wire = serde_json::to_value(&entry).expect("JSON");
    let mut expected = object(written(&info));
    for (key, value) in [
        ("name", json!("says")),
        ("provider", json!("speech_say_command")),
        ("builtin", json!(false)),
        ("settings", json!({})),
        ("voices", json!([written(&Voice::new("ana", "Ana"))])),
    ] {
        expected.insert(key.to_owned(), value);
    }
    assert_eq!(wire, Value::Object(expected));
    let back: SayEntry = serde_json::from_value(wire).expect("read back");
    assert_eq!(back, entry);
}

#[test]
fn a_provider_that_cannot_be_asked_has_no_description_members() {
    let entry = SayEntry::named("says", None, true, Some("acct"));
    let wire = serde_json::to_value(&entry).expect("JSON");
    for member in ["title", "models", "encodings", "voices", "leaves"] {
        assert!(wire.get(member).is_none(), "{member} in {wire}");
    }
    assert_eq!(wire["account"], "acct");
}

#[test]
fn a_model_row_is_its_row_without_builds_and_builds_with_their_settings() {
    let mut row = ModelRow::new("m", "A model");
    row.builds = vec![
        ModelBuild::new("b1", "One", "first"),
        ModelBuild::new("b2", "Two", "second"),
    ];
    let shown = ModelShown {
        row: RowBody(row.clone()),
        catalog: None,
        verified: None,
        values: Settings::default(),
        builds: row
            .builds
            .iter()
            .map(|build| Build {
                build: Typed(build.clone()),
                values: if build.id == "b2" {
                    Settings(object(json!({"precision": "f16"})))
                } else {
                    Settings::default()
                },
            })
            .collect(),
    };
    let wire = serde_json::to_value(&shown).expect("JSON");
    let mut expected = object(written(&row));
    expected.remove("builds");
    let kept = object(wire.clone());
    for (key, value) in &expected {
        assert_eq!(kept.get(key), Some(value), "{key}");
    }
    assert_eq!(wire["values"], json!({}));
    assert_eq!(wire["verified"], Value::Null);
    let builds = wire["builds"].as_array().expect("builds");
    assert_eq!(builds.len(), 2);
    let mut build = object(written(&row.builds[1]));
    build.insert("values".to_owned(), json!({"precision": "f16"}));
    assert_eq!(builds[1], Value::Object(build));
    let back: ModelShown = serde_json::from_value(wire).expect("read back");
    assert_eq!(back.row.0.id, "m");
}

#[test]
fn a_row_with_no_builds_lists_an_empty_array() {
    let row = ModelRow::new("m", "A model");
    // The row as the host wrote it before: `builds` is a member even when empty, and the host fills it.
    let before = written(&row);
    assert!(
        before.get("builds").is_some_and(Value::is_array),
        "{before}"
    );
    let shown = ModelShown {
        row: RowBody(row),
        catalog: None,
        verified: Some("SHA-256".to_owned()),
        values: Settings::default(),
        builds: Vec::new(),
    };
    let wire = serde_json::to_value(&shown).expect("JSON");
    assert_eq!(wire["builds"], json!([]));
    assert_eq!(wire["verified"], "SHA-256");
}

#[test]
fn a_job_row_names_every_member_with_the_ones_not_yet_known_as_null() {
    let row = JobView {
        id: "job-1".to_owned(),
        revision: 3,
        provider: "tool_store".to_owned(),
        program: "tool".to_owned(),
        title: "Tool".to_owned(),
        action: "install".to_owned(),
        version: None,
        state: JobState::Waiting,
        waiting_for: None,
        progress: None,
        lines: vec!["working".to_owned()],
        result: None,
        question: Some(JobQuestion {
            title: "Login".to_owned(),
            schema: crate::forms::Doc::from_json(&json!({"type": "object"})),
            sealing: None,
        }),
        error: None,
        created: 10,
        started: Some(11),
        ended: None,
    };
    let wire = serde_json::to_value(&row).expect("JSON");
    assert_eq!(
        wire,
        json!({
            "id": "job-1", "revision": 3, "provider": "tool_store", "program": "tool", "title": "Tool",
            "action": "install", "version": null, "state": "waiting", "waiting_for": null, "progress": null, "lines": ["working"],
            "result": null, "question": {"title": "Login", "schema": {"type": "object"}}, "error": null,
            "created": 10, "started": 11, "ended": null,
        })
    );
    let back: JobView = serde_json::from_value(wire).expect("read back");
    assert_eq!(back, row);
}
