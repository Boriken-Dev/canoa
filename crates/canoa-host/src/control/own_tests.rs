//! A key the person paired as their own device is served as the application in this process is; any other key keeps its grants.

use serde_json::json;

use super::dispatch::{Access, ROUTES};
use super::overlays_tests::{ask, dir};
use super::*;
use coqui_peer::storage::Folder;

fn open() -> Control {
    Control::open(
        None,
        DEFAULT_MAX_RECORDS,
        DEFAULT_MAX_RECORD_BYTES,
        Vec::new(),
    )
    .expect("opens")
}

fn peer(own: bool, grants: &[Grant]) -> Caller {
    Caller::Peer {
        id: "sha256:aa".to_owned(),
        grants: grants.iter().copied().collect(),
        own,
    }
}

#[test]
fn an_own_key_passes_every_owner_only_method_and_another_key_is_told_how_to_be_one() {
    let control = open();
    let own = peer(true, &[]);
    let other = peer(false, &Grant::all());
    let owner_only: Vec<&str> = ROUTES
        .iter()
        .filter(|route| matches!(route.access, Access::Owner(_)))
        .map(|route| route.method)
        .collect();
    assert!(owner_only.len() > 20, "{owner_only:?}");
    for method in ["history/stores", "telemetry/status", "history/sql"] {
        assert!(owner_only.contains(&method), "{method} is owner-only");
    }
    for method in owner_only {
        let refused = ask(&control, &other, method, json!({}));
        assert_eq!(refused["error"]["code"], DENIED, "{method}: {refused}");
        let words = refused["error"]["message"].as_str().expect("words");
        assert!(
            words.contains("own devices") && words.contains("canoa own"),
            "{method}: {words}"
        );
        let served = ask(&control, &own, method, json!({}));
        assert_ne!(served["error"]["code"], DENIED, "{method}: {served}");
    }
}

#[test]
fn an_own_key_holds_every_grant_and_a_refused_grant_says_which_and_how_to_give_it() {
    let control = open();
    let own = ask(&control, &peer(true, &[]), "host/grants", json!({}));
    assert_eq!(
        own["result"]["grants"].as_array().map(Vec::len),
        Some(Grant::all().len() + usize::from(cfg!(all(unix, feature = "portal"))))
    );
    let refused = ask(&control, &peer(false, &[]), "store/list", json!({}));
    let words = refused["error"]["message"].as_str().expect("words");
    assert!(
        words.contains("store.read")
            && words.contains("[host.control]")
            && words.contains("canoa own"),
        "{words}"
    );
    assert!(
        !words.contains("only the person at this computer"),
        "{words}"
    );
}

#[test]
fn an_own_key_sees_the_persons_records_and_another_key_sees_its_own() {
    let control = open();
    let owner = Caller::Owner;
    let own = peer(true, &[Grant::LedgerRead, Grant::LedgerWrite]);
    let mut other = peer(false, &[Grant::LedgerRead, Grant::LedgerWrite]);
    if let Caller::Peer { id, .. } = &mut other {
        *id = "sha256:bb".to_owned();
    }
    ask(
        &control,
        &owner,
        "ledger/put",
        json!({"id": "from-the-app", "record": {"title": "app"}}),
    );
    let ids = |who: &Caller| -> Vec<String> {
        ask(&control, who, "ledger/list", json!({}))["result"]["records"]
            .as_array()
            .expect("records")
            .iter()
            .map(|record| record["id"].as_str().expect("id").to_owned())
            .collect()
    };
    assert_eq!(ids(&own), ["from-the-app"]);
    assert!(ids(&other).is_empty());
}

#[test]
fn only_the_persons_own_devices_mark_a_key_and_the_mark_goes_with_the_key() {
    let home = dir("own-keys");
    let store = Arc::new(TrustStore::open(Folder::at(&home)));
    let identity =
        Arc::new(cabuya::auth::Identity::generate(cabuya::auth::Method::WebCrypto).expect("a key"));
    let control = open()
        .with_trust(Arc::clone(&store))
        .with_pairing(hosting::Pairing {
            identity,
            home: home.clone(),
        });
    // A paired key that holds `hosting` and is not the person's own cannot make a key the person's.
    let helper = peer(false, &[Grant::Hosting]);
    let key =
        coqui_peer_webcrypto::KeyMaterial::new("noise", "PUBLIC KEY", vec![7; 32]).expect("a key");
    store.record_waiting(&key, None);
    let waiting = key.id().to_string();
    let refused = ask(
        &control,
        &helper,
        "host/accept",
        json!({"id": waiting, "own": true}),
    );
    assert_eq!(refused["error"]["code"], DENIED, "{refused}");
    assert!(!crate::own::OwnKeys::at(&home).contains(&waiting));
    let refused = ask(
        &control,
        &helper,
        "host/own",
        json!({"id": waiting, "own": true}),
    );
    assert_eq!(refused["error"]["code"], DENIED, "{refused}");

    // The person accepts it as their own: it is listed so, and acts as the person.
    let accepted = ask(
        &control,
        &Caller::Owner,
        "host/accept",
        json!({"id": waiting, "own": true}),
    );
    assert_eq!(accepted["result"]["own"], true, "{accepted}");
    let listed = ask(&control, &Caller::Owner, "host/keys", json!({}));
    let key = listed["result"]["keys"]
        .as_array()
        .expect("keys")
        .iter()
        .find(|key| key["id"] == waiting.as_str())
        .expect("listed");
    assert_eq!(key["own"], true, "{listed}");
    assert!(crate::own::OwnKeys::at(&home).contains(&waiting));

    // The person takes the mark away; and removing a key removes its mark, so a key paired again is not the person's.
    let off = ask(
        &control,
        &Caller::Owner,
        "host/own",
        json!({"id": waiting, "own": false}),
    );
    assert_eq!(off["result"]["own"], false, "{off}");
    assert!(!crate::own::OwnKeys::at(&home).contains(&waiting));
    ask(
        &control,
        &Caller::Owner,
        "host/own",
        json!({"id": waiting, "own": true}),
    );
    ask(
        &control,
        &Caller::Owner,
        "host/revoke",
        json!({"id": waiting}),
    );
    assert!(!crate::own::OwnKeys::at(&home).contains(&waiting));
    let _ = std::fs::remove_dir_all(&home);
}
