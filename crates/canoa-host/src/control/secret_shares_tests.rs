//! `secret_shares/*` over a canoa.cfg of their own: what each writes, what each refuses, and that a refusal writes nothing.

use serde_json::{Value, json};

use super::BAD_PARAMS;
use super::params::{Refusal, read, reply};
use super::secret_shares::{list, set};
use crate::config::Config;
use crate::config_store::FileStore;
use crate::network::tests::Dir;
use canoa::config_store::ConfigStore;

const START: &str = "[host.accounts.work]\nkind = \"k\"\nid = \"id-1\"\n";

fn home(name: &str) -> Dir {
    let dir = Dir::new(name);
    std::fs::write(dir.0.join("canoa.cfg"), START).expect("writes");
    dir
}

fn config(dir: &Dir) -> Config {
    let text = std::fs::read_to_string(dir.0.join("canoa.cfg")).expect("reads");
    Config::from_str_in(&text, &dir.0).expect("parses")
}

/// `secret_shares/list` as the control channel answers it.
fn listed(config: &Config) -> Value {
    reply(&list(config))
}

/// `secret_shares/set` as the control channel answers it.
fn shared(store: &dyn ConfigStore, params: &Value) -> Result<Value, Refusal> {
    set(store, read("secret_shares/set", params)?).map(|answer| reply(&answer))
}

#[test]
fn a_share_is_written_listed_read_back_and_taken_away_by_an_empty_list() {
    let dir = home("shares-set");
    let store = FileStore::at(&dir.0.join("canoa.cfg"));
    assert_eq!(listed(&config(&dir)), json!({"shared": []}));
    let answer = shared(
        &store,
        &json!({"id": "work-key", "share_with": ["account:work", "session:*"]}),
    )
    .expect("written");
    assert_eq!(answer["restart"], true);
    let now = config(&dir);
    assert_eq!(
        listed(&now),
        json!({"shared": [{"id": "work-key", "share_with": ["account:work", "session:*"]}]})
    );
    assert!(
        now.secrets_shared["work-key"].shared_with("session:s1"),
        "the configuration reads it as the host does"
    );
    shared(&store, &json!({"id": "work-key", "share_with": []})).expect("taken away");
    assert_eq!(listed(&config(&dir)), json!({"shared": []}));
    assert!(
        !std::fs::read_to_string(dir.0.join("canoa.cfg"))
            .expect("reads")
            .contains("work-key")
    );
}

#[test]
fn a_scope_that_is_none_of_the_forms_is_refused_and_nothing_is_written() {
    let dir = home("shares-bad");
    let store = FileStore::at(&dir.0.join("canoa.cfg"));
    let before = std::fs::read_to_string(dir.0.join("canoa.cfg")).expect("reads");
    let (code, why) =
        shared(&store, &json!({"id": "k", "share_with": ["everyone"]})).expect_err("refused");
    assert_eq!(code, BAD_PARAMS);
    assert!(why.contains("everyone"), "{why}");
    let (code, _) =
        shared(&store, &json!({"id": "has space", "share_with": ["host"]})).expect_err("refused");
    assert_eq!(code, BAD_PARAMS);
    assert_eq!(
        std::fs::read_to_string(dir.0.join("canoa.cfg")).expect("reads"),
        before
    );
}
