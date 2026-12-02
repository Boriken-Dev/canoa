//! The members of the `overlay/*`, `catalog/*` and `skill/*` answers the app reads, and a parameter of the wrong type refused naming it.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a test names what it uses from std"
)]

use serde_json::{Value, json};

use super::overlays::OverlayLimits;
use super::overlays_tests::{ask, dir, repo, source};
use super::*;

fn keys(value: &Value) -> Vec<&str> {
    let mut found: Vec<&str> = value
        .as_object()
        .unwrap_or_else(|| panic!("not an object: {value}"))
        .keys()
        .map(String::as_str)
        .collect();
    found.sort_unstable();
    found
}

fn control(root: &std::path::Path) -> Control {
    Control::open(
        None,
        DEFAULT_MAX_RECORDS,
        DEFAULT_MAX_RECORD_BYTES,
        Vec::new(),
    )
    .expect("opens")
    .with_overlays(super::overlays::Overlays::new(
        Some(root.join("cfg").join("overlays")),
        OverlayLimits::default(),
    ))
}

#[test]
fn the_answers_of_the_overlay_methods_have_the_members_the_app_reads() {
    let tmp = dir("rows");
    let upstream = repo(
        &tmp,
        "up",
        &[
            ("team/OVERLAY.md", "# team\n"),
            ("team/context/a.md", "alpha\n"),
        ],
    );
    let control = control(&tmp);
    let who = Caller::Owner;
    let call = |method: &str, params: Value| {
        let answer = ask(&control, &who, method, params);
        assert!(answer.get("error").is_none(), "{method}: {answer}");
        answer["result"].clone()
    };
    let mut params = source(&upstream, "team");
    params["name"] = json!("team");
    let checked = call("overlay/check", params);
    assert_eq!(
        keys(&checked),
        [
            "added",
            "changed",
            "commit",
            "digest",
            "files",
            "from",
            "fromDigest",
            "fromSource",
            "manifest",
            "name",
            "removed",
            "skipped",
            "token"
        ]
    );
    assert_eq!(checked["from"], Value::Null);
    assert_eq!(checked["fromDigest"], Value::Null);
    let read = call("overlay/read", json!({"token": checked["token"]}));
    assert_eq!(keys(&read), ["files"]);
    let applied = call("overlay/apply", json!({"token": checked["token"]}));
    assert_eq!(
        keys(&applied),
        [
            "commit",
            "digest",
            "files",
            "installed",
            "skipped",
            "source"
        ],
        "no catalog: no member for it"
    );
    let listed = call("overlay/installed", json!({"name": "team"}));
    assert_eq!(keys(&listed), ["overlays"]);
    assert_eq!(keys(&listed["overlays"]["team"]), keys(&applied));
    let needs = call("overlay/needs", json!({"name": "team"}));
    assert_eq!(keys(&needs), ["items"]);
    let updates = call("overlay/updates", json!({}));
    assert_eq!(
        keys(&updates),
        [
            "available",
            "checked",
            "checking",
            "overlays",
            "refreshing",
            "stale"
        ]
    );
    assert_eq!(
        keys(&updates["overlays"]["team"]),
        ["installed", "state"],
        "an overlay not yet looked at is checking, with no time"
    );
    assert_eq!(updates["overlays"]["team"]["state"], "checking");
    assert_eq!(
        call("overlay/discard", json!({"name": "team"})),
        json!({"discarded": true})
    );
    assert_eq!(
        call("overlay/remove", json!({"name": "team"})),
        json!({"removed": true})
    );
    let none = call("overlay/installed", json!({}));
    assert_eq!(none, json!({"overlays": {}}));
}

#[test]
fn the_answers_of_the_catalog_and_skill_methods_have_the_members_the_app_reads() {
    let tmp = dir("rows-catalog");
    let upstream = repo(
        &tmp,
        "up",
        &[
            ("a.md", "alpha\n"),
            ("folder/b.md", "beta\n"),
            ("big.md", "0123456789\n"),
        ],
    );
    let control = control(&tmp);
    let who = Caller::Owner;
    let call = |method: &str, params: Value| {
        let answer = ask(&control, &who, method, params);
        assert!(answer.get("error").is_none(), "{method}: {answer}");
        answer["result"].clone()
    };
    let mut params = source(&upstream, "");
    params["label"] = json!("mine");
    let fetched = call("catalog/fetch", params);
    assert_eq!(keys(&fetched), ["commit"]);
    let commit = fetched["commit"].as_str().expect("commit").to_owned();
    let read = call(
        "catalog/read",
        json!({"label": "mine", "commit": commit, "paths": ["a.md", "big.md", "none.md"], "maxBytes": 8, "list": ""}),
    );
    assert_eq!(keys(&read), ["directories", "files"]);
    assert_eq!(keys(&read["files"]["a.md"]), ["data", "size"]);
    assert_eq!(keys(&read["files"]["big.md"]), ["size"], "too big to carry");
    assert_eq!(read["files"]["none.md"], Value::Null);
    assert_eq!(read["directories"], json!(["folder"]));
    let without = call(
        "catalog/read",
        json!({"label": "mine", "commit": commit, "paths": ["a.md"]}),
    );
    assert_eq!(keys(&without), ["files"], "no list asked, no directories");
    let missing = call(
        "catalog/read",
        json!({"label": "mine", "commit": commit, "paths": [], "list": "nowhere"}),
    );
    assert_eq!(missing["directories"], Value::Null);
    assert_eq!(
        call("catalog/remove", json!({"label": "mine"})),
        json!({"removed": true})
    );
    assert_eq!(call("skill/list", json!({})), json!({"skills": {}}));
    assert_eq!(
        call("skill/read", json!({"name": "absent"})),
        json!({"files": {}})
    );
    assert_eq!(
        call("skill/remove", json!({"name": "absent"})),
        json!({"removed": true})
    );
}

#[test]
fn a_parameter_of_the_wrong_type_is_refused_naming_it() {
    let tmp = dir("rows-types");
    let control = control(&tmp);
    let who = Caller::Owner;
    for (method, params, member) in [
        ("overlay/installed", json!({"name": 5}), "name"),
        ("overlay/needs", json!({}), "name"),
        ("overlay/updates", json!({"refresh": "yes"}), "refresh"),
        ("overlay/prepare", json!({"name": []}), "name"),
        ("overlay/read", json!({"token": 1}), "token"),
        ("overlay/check", json!({"name": 3}), "name"),
        ("overlay/check", json!({"name": "a", "pin": 4}), "pin"),
        ("overlay/check", json!({"name": "a", "ref": false}), "ref"),
        (
            "overlay/apply",
            json!({"token": "t", "catalog": 1}),
            "catalog",
        ),
        ("overlay/remove", json!({"name": {}}), "name"),
        ("overlay/discard", json!({}), "name"),
        ("catalog/fetch", json!({"label": 1}), "label"),
        (
            "catalog/fetch",
            json!({"label": "x", "extensions": "yes"}),
            "extensions",
        ),
        (
            "catalog/read",
            json!({"label": "x", "commit": "c", "paths": "a"}),
            "paths",
        ),
        (
            "catalog/read",
            json!({"label": "x", "commit": "c", "paths": [], "maxBytes": "big"}),
            "maxBytes",
        ),
        ("catalog/remove", json!({"label": []}), "label"),
        ("skill/read", json!({"name": 1}), "name"),
        ("skill/fetch", json!({"repo": "r", "own": "yes"}), "own"),
        ("skill/scan", json!({"repo": 1}), "repo"),
        (
            "skill/save",
            json!({"name": "a", "source": "s", "digest": "d", "files": []}),
            "files",
        ),
        ("skill/remove", json!({}), "name"),
    ] {
        let answer = ask(&control, &who, method, params);
        let error = &answer["error"];
        assert_eq!(error["code"], BAD_PARAMS, "{method}: {answer}");
        let why = error["message"].as_str().expect("a message");
        assert!(why.contains(member), "{member} in {method}: {why}");
    }
}
