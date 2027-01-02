//! `routes/unlock`, `routes/lock`, `routes/list` and `routes/test` for a route that asks to be unlocked: the answer and the lease
//! belong to the verified key and the link they came on, end with the link, and touch no account and no canoa.cfg.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a test names what it uses from std"
)]

use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::link::{self, Link};
use super::params::{read, reply};
use super::{BAD_PARAMS, Caller, REFUSED};
use crate::config::Config;
use crate::network::routes::RouteCatalog;
use crate::network::routes::unlocks::tests::catalog;
use crate::network::tests::Dir;

fn list(config: &Config, catalog: &RouteCatalog, caller: &Caller) -> Value {
    reply(&super::route_unlock::list(config, catalog, caller))
}

fn unlock(
    config: &Config,
    catalog: &RouteCatalog,
    caller: &Caller,
    params: &Value,
) -> Result<Value, (i32, String)> {
    let asked = read("routes/unlock", params)?;
    super::route_unlock::unlock(config, catalog, caller, asked).map(|answer| reply(&answer))
}

fn lock(caller: &Caller, params: &Value) -> Result<Value, (i32, String)> {
    let asked = read("routes/lock", params)?;
    super::route_unlock::lock(caller, asked).map(|answer| reply(&answer))
}

fn test(
    config: &Config,
    catalog: &RouteCatalog,
    caller: &Caller,
    params: &Value,
) -> Result<Value, (i32, String)> {
    let asked = read("routes/test", params)?;
    super::route_unlock::test(config, catalog, caller, asked).map(|answer| reply(&answer))
}

/// The passphrase the stand-in identity opens with, and one it refuses.
const RIGHT: &str = "correct horse";
const WRONG: &str = "not-the-passphrase-7c1e";

const TEXT: &str = "[network.routes.office]\nprovider = \"sealed-test\"\n";

fn key(id: &str) -> Caller {
    Caller::Peer {
        id: id.to_owned(),
        grants: BTreeSet::new(),
        own: false,
    }
}

fn config(dir: &Dir) -> Config {
    std::fs::write(dir.0.join("canoa.cfg"), TEXT).expect("writes");
    Config::from_str_in(TEXT, &dir.0).expect("parses")
}

fn office(answer: &str) -> Value {
    json!({"name": "office", "answer": answer})
}

fn row(listed: &Value) -> Value {
    listed["routes"]
        .as_array()
        .expect("rows")
        .iter()
        .find(|each| each["name"] == "office")
        .cloned()
        .unwrap_or_else(|| panic!("no row: {listed}"))
}

#[test]
fn an_unlock_needs_the_link_it_belongs_to() {
    let dir = Dir::new("unlock-no-link");
    let (code, why) =
        unlock(&config(&dir), &catalog(), &key("sha256:aa"), &office(RIGHT)).expect_err("no link");
    assert_eq!(code, REFUSED, "{why}");
    assert!(why.contains("connection"), "{why}");
    let (code, _) = unlock(
        &config(&dir),
        &catalog(),
        &key("sha256:aa"),
        &json!({"name": "office"}),
    )
    .expect_err("no answer");
    assert_eq!(code, BAD_PARAMS);
}

#[test]
fn what_a_key_unlocks_is_its_own_on_its_link_and_listed_so_to_it_alone() {
    let dir = Dir::new("unlock-bound-control");
    let config = config(&dir);
    let catalog = catalog();
    let (mine, other) = (key("sha256:aa"), key("sha256:bb"));
    let (first, second) = (Link::open(), Link::open());
    {
        let _on = link::answering(first.id());
        let said = unlock(&config, &catalog, &mine, &office(RIGHT)).expect("unlocks");
        assert_eq!(said["unlocked"], true, "{said}");
        assert_eq!(
            said["link"],
            first.id(),
            "the answer names the link a session names to reach the route"
        );
        assert!(!said.to_string().contains(RIGHT), "{said}");
        let listed = list(&config, &catalog, &mine);
        assert_eq!(listed["link"], first.id(), "{listed}");
        assert_eq!(row(&listed)["unlock"]["unlocked"], true, "{listed}");
        assert_eq!(
            row(&listed)["unlock"]["title"],
            "Passphrase of the office identity"
        );
        assert!(!listed.to_string().contains(RIGHT), "{listed}");
        let tried = test(
            &config,
            &catalog,
            &mine,
            &json!({"name": "office", "url": "http://example.test/"}),
        )
        .expect("tested");
        assert_eq!(tried["ok"], true, "{tried}");
    }
    // Another key on a link of its own, and the same key on another link, see it locked and cannot use it.
    for (who, on) in [(&other, &second), (&mine, &second)] {
        let _on = link::answering(on.id());
        let listed = list(&config, &catalog, who);
        assert_eq!(row(&listed)["unlock"]["unlocked"], false, "{listed}");
        let tried = test(
            &config,
            &catalog,
            who,
            &json!({"name": "office", "url": "http://example.test/"}),
        )
        .expect("answered");
        assert_eq!(tried["ok"], false, "{tried}");
        assert!(
            tried["why"]
                .as_str()
                .is_some_and(|why| why.contains("unlocked")),
            "{tried}"
        );
    }
    // The key itself on the first link is told the same wherever the request comes from.
    let _on = link::answering(first.id());
    assert_eq!(
        row(&list(&config, &catalog, &other))["unlock"]["unlocked"],
        false,
        "a link's unlock is its key's: another key on it has none"
    );
}

#[test]
fn a_wrong_answer_is_refused_without_the_value_and_lock_and_the_end_of_the_link_revoke() {
    let dir = Dir::new("unlock-revoked");
    let config = config(&dir);
    let catalog = catalog();
    let mine = key("sha256:aa");
    let first = Link::open();
    {
        let _on = link::answering(first.id());
        let (code, why) =
            unlock(&config, &catalog, &mine, &office(WRONG)).expect_err("wrong answer");
        assert_eq!(code, REFUSED);
        assert!(why.contains("does not open"), "{why}");
        assert!(!why.contains(WRONG), "{why}");
        unlock(&config, &catalog, &mine, &office(RIGHT)).expect("unlocks");
        let locked = lock(&mine, &json!({"name": "office"})).expect("locks");
        assert_eq!(locked["was_unlocked"], true, "{locked}");
        assert_eq!(
            row(&list(&config, &catalog, &mine))["unlock"]["unlocked"],
            false
        );
        unlock(&config, &catalog, &mine, &office(RIGHT)).expect("unlocks again");
    }
    let id = first.id();
    drop(first);
    let _on = link::answering(id);
    assert_eq!(
        row(&list(&config, &catalog, &mine))["unlock"]["unlocked"],
        false,
        "the link ended, and what it unlocked with it"
    );
}

#[test]
fn unlocking_touches_no_account_and_writes_no_configuration() {
    let dir = Dir::new("unlock-no-accounts");
    let config = config(&dir);
    let names = |dir: &Dir| {
        let mut names: Vec<String> = std::fs::read_dir(&dir.0)
            .expect("reads")
            .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
            .collect();
        names.sort();
        names
    };
    let before = (
        names(&dir),
        std::fs::read_to_string(dir.0.join("canoa.cfg")).expect("reads"),
    );
    let mine = key("sha256:aa");
    let link = Link::open();
    let _on = link::answering(link.id());
    unlock(&config, &catalog(), &mine, &office(RIGHT)).expect("unlocks");
    let after = (
        names(&dir),
        std::fs::read_to_string(dir.0.join("canoa.cfg")).expect("reads"),
    );
    assert_eq!(before, after, "no file made or changed");
    assert_eq!(before.0, ["canoa.cfg"]);
}
