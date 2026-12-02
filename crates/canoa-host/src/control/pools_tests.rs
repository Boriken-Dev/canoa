//! The members of `pools/*`'s answers, and a parameter of the wrong type refused naming it.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a test names what it uses from std"
)]

use serde_json::{Value, json};

use super::BAD_PARAMS;
use super::params::read;
use super::pools::{list, remove, set};
use super::pools_rows::{Limited, PoolTurn, SingleTurn, SkippedRow, Turn, TurnParams};
use crate::config::Config;
use crate::config_store::FileStore;
use crate::network::tests::Dir;

const START: &str = "[host.accounts.first]\nkind = \"k\"\nid = \"id-1\"\n";

fn keys(value: &Value) -> Vec<&str> {
    let mut found: Vec<&str> = value
        .as_object()
        .expect("an object")
        .keys()
        .map(String::as_str)
        .collect();
    found.sort_unstable();
    found
}

#[test]
fn a_declared_pool_is_listed_with_its_members() {
    let dir = Dir::new("pools-list");
    let text =
        format!("{START}\n[host.pools.team]\nstandard = \"std-one\"\naccounts = [\"first\"]\n");
    std::fs::write(dir.0.join("canoa.cfg"), &text).expect("writes");
    let config = Config::from_str_in(&text, &dir.0).expect("parses");
    let listed = list(&config);
    assert_eq!(keys(&listed), ["pools"], "{listed}");
    let row = &listed["pools"][0];
    assert_eq!(keys(row), ["accounts", "automatic", "name", "standard"]);
    assert_eq!(
        row,
        &json!({"name": "team", "standard": "std-one", "automatic": false, "accounts": ["first"]})
    );
}

#[test]
fn a_parameter_of_the_wrong_type_is_refused_naming_it() {
    let dir = Dir::new("pools-types");
    std::fs::write(dir.0.join("canoa.cfg"), START).expect("writes");
    let store = FileStore::at(&dir.0.join("canoa.cfg"));
    let config = Config::from_str_in(START, &dir.0).expect("parses");
    for (why, member) in [
        (
            set(
                &store,
                &config,
                &json!({"name": "a", "standard": "s", "accounts": "first"}),
            )
            .expect_err("refused"),
            "accounts",
        ),
        (
            set(
                &store,
                &config,
                &json!({"name": 3, "standard": "s", "accounts": []}),
            )
            .expect_err("refused"),
            "name",
        ),
        (
            set(
                &store,
                &config,
                &json!({"name": "a", "standard": "s", "accounts": [], "strategy": 2}),
            )
            .expect_err("refused"),
            "strategy",
        ),
        (
            remove(&store, &config, &json!({})).expect_err("refused"),
            "name",
        ),
        (
            read::<TurnParams>(
                "pools/turn",
                &json!({"entry": "e", "account": "a", "idle_seconds": "soon"}),
            )
            .expect_err("refused"),
            "idle_seconds",
        ),
        (
            read::<TurnParams>(
                "pools/turn",
                &json!({"entry": "e", "account": "a", "limited": [{"account": 1}]}),
            )
            .expect_err("refused"),
            "account",
        ),
    ] {
        assert_eq!(why.0, BAD_PARAMS, "{member}: {}", why.1);
        assert!(why.1.contains(member), "{member} in {}", why.1);
    }
    assert_eq!(
        std::fs::read_to_string(dir.0.join("canoa.cfg")).expect("reads"),
        START,
        "a refusal writes nothing"
    );
}

#[test]
fn a_turn_reads_its_optional_members_and_a_limit_may_lack_its_end() {
    let asked: TurnParams = read(
        "pools/turn",
        &json!({"entry": "e", "account": "a", "idle_seconds": 30, "limited": [{"account": "x"}, {"account": "y", "resets_at": 5}]}),
    )
    .expect("read");
    assert_eq!(asked.idle_seconds, Some(30));
    assert_eq!(
        asked.limited,
        Some(vec![
            Limited {
                account: "x".to_owned(),
                resets_at: None
            },
            Limited {
                account: "y".to_owned(),
                resets_at: Some(5)
            },
        ])
    );
    let bare: TurnParams = read(
        "pools/turn",
        &json!({"entry": "e", "account": "a", "model": null}),
    )
    .expect("read");
    assert_eq!((bare.model, bare.limited), (None, None));
}

#[test]
fn a_turn_answers_the_members_the_app_reads() {
    let pool = serde_json::to_value(Turn::Pool(PoolTurn {
        pool: "team".to_owned(),
        account: "first".to_owned(),
        moved: true,
        why: "exhausted".to_owned(),
        left: None,
        skipped: vec![SkippedRow {
            account: "second".to_owned(),
            why: "out".to_owned(),
        }],
    }))
    .expect("encodes");
    assert_eq!(
        keys(&pool),
        ["account", "left", "moved", "pool", "skipped", "why"]
    );
    assert_eq!(pool["left"], Value::Null);
    assert_eq!(keys(&pool["skipped"][0]), ["account", "why"]);
    let single = serde_json::to_value(Turn::Single(SingleTurn {
        pool: None,
        account: "first".to_owned(),
        moved: false,
        exhausted: false,
        left: None,
        refills_at: None,
        alternatives: Vec::new(),
    }))
    .expect("encodes");
    assert_eq!(
        keys(&single),
        [
            "account",
            "alternatives",
            "exhausted",
            "left",
            "moved",
            "pool",
            "refills_at"
        ]
    );
    assert_eq!(single["pool"], Value::Null);
}
