//! The members of `accounts/*` and `usage/read`, and a parameter of the wrong type refused naming it.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use cabuya::auth::{Identity, Method};
use serde_json::{Value, json};

use super::accounts::Accounts;
use super::accounts_rows::{AddParams, CatalogParams, Details, LoginParams, UsageRow};
use super::params::read;
use super::{BAD_PARAMS, NOT_FOUND, TrustStore};
use crate::config::Layers;
use crate::secrets::Hub;
use coqui_peer::storage::Folder;

const CFG: &str = "[host.accounts.work]\nkind = \"openai-api-key\"\nid = \"id-w\"\n";

struct Rig {
    accounts: Accounts,
    dir: std::path::PathBuf,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn rig(name: &str, text: &str) -> Rig {
    let dir = crate::test_isolation::temp_dir()
        .join(format!("canoa-accounts-rows-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a directory");
    std::fs::write(dir.join("canoa.cfg"), text).expect("a canoa.cfg");
    Rig {
        accounts: made(&dir),
        dir,
    }
}

/// The accounts of the canoa.cfg in `dir`, with the state kept beside it.
fn made(dir: &std::path::Path) -> Accounts {
    let store = Arc::new(TrustStore::open(Folder::at(dir)));
    let host = Identity::generate(Method::WebCrypto).expect("a key");
    let hub = Hub::new(&host, &store);
    Accounts::new(
        Layers::only(dir.join("canoa.cfg")),
        dir.to_path_buf(),
        hub,
        Duration::from_secs(5),
        false,
    )
}

fn keys(value: &Value) -> BTreeSet<&str> {
    value
        .as_object()
        .expect("an object")
        .keys()
        .map(String::as_str)
        .collect()
}

fn set<'a>(names: &[&'a str]) -> BTreeSet<&'a str> {
    names.iter().copied().collect()
}

#[test]
fn the_providers_say_their_kinds_and_ways_to_sign_in_with_the_members_the_app_reads() {
    let rig = rig("providers", "");
    let answer = rig
        .accounts
        .call("accounts/providers", &json!({}))
        .expect("listed");
    assert_eq!(keys(&answer), set(&["providers"]));
    let providers = answer["providers"].as_array().expect("a list");
    assert!(!providers.is_empty());
    for provider in providers {
        assert_eq!(
            keys(provider),
            set(&[
                "id",
                "title",
                "description",
                "harness",
                "kinds",
                "logins",
                "usage",
                "local"
            ]),
            "{provider}"
        );
    }
    let kind = providers
        .iter()
        .flat_map(|provider| provider["kinds"].as_array().into_iter().flatten())
        .next()
        .expect("a kind");
    assert_eq!(keys(kind), set(&["id", "title", "types"]), "{kind}");
    let login = providers
        .iter()
        .flat_map(|provider| provider["logins"].as_array().into_iter().flatten())
        .next()
        .expect("a login");
    assert_eq!(keys(login), set(&["id", "title", "produces"]), "{login}");
}

#[test]
fn the_catalog_of_a_provider_carries_the_kinds_and_logins_its_kind_describes() {
    let rig = rig("catalog", "");
    let answer = rig
        .accounts
        .call("accounts/catalog", &json!({"provider": "claude_accounts"}))
        .expect("listed");
    assert_eq!(keys(&answer), set(&["provider", "kinds", "logins"]));
    assert_eq!(answer["provider"], "claude_accounts");
    let kind = &answer["kinds"][0];
    assert!(
        kind["id"].is_string() && kind["title"].is_string(),
        "{kind}"
    );
    let login = &answer["logins"][0];
    assert!(login["produces"].is_string(), "{login}");
    let (code, _) = rig
        .accounts
        .call("accounts/catalog", &json!({"provider": "nowhere"}))
        .expect_err("no such provider");
    assert_eq!(code, NOT_FOUND);
}

#[test]
fn the_catalog_reports_the_key_flag_from_gateway_and_openai_discovery() {
    use coqui_acp_api::AccountProvider as _;

    let rig = rig("catalog-key", "");
    let gateway = coqui_acp_gateway::ApiGatewayAccounts
        .offers()
        .expect("gateway discovery");
    let gateway_key = gateway
        .kind(coqui_acp_gateway::KIND)
        .expect("gateway kind")
        .key;
    for (provider, id, key) in [
        ("api_gateway_accounts", coqui_acp_gateway::KIND, gateway_key),
        ("openai_accounts", "openai-api-key", true),
    ] {
        let params = serde_json::to_value(CatalogParams {
            provider: provider.to_owned(),
        })
        .expect("catalog params");
        let answer = rig
            .accounts
            .call("accounts/catalog", &params)
            .expect("catalog");
        let kind = answer["kinds"]
            .as_array()
            .expect("kinds")
            .iter()
            .find(|kind| kind["id"] == id)
            .expect("account kind");
        assert_eq!(kind["key"].as_bool(), Some(key), "{id}");
    }
}

#[test]
fn a_listed_account_says_every_member_a_row_has_and_removing_it_answers_removed() {
    let rig = rig("list", CFG);
    let answer = rig
        .accounts
        .call("accounts/list", &json!({}))
        .expect("listed");
    assert_eq!(keys(&answer), set(&["accounts", "vaults"]));
    let work = answer["accounts"]
        .as_array()
        .expect("a list")
        .iter()
        .find(|row| row["name"] == "work")
        .expect("the account");
    assert_eq!(
        keys(work),
        set(&[
            "name",
            "provider",
            "agent",
            "kind",
            "id",
            "state",
            "revision",
            "expires_at",
            "types",
            "fits",
            "automatic",
            "warnings",
            "disabled",
            "via",
            "note",
            "route",
        ]),
        "{work}"
    );
    assert_eq!(work["kind"], "openai-api-key");
    assert_eq!(work["id"], "id-w");
    assert!(work["via"].is_null() && work["route"].is_null(), "{work}");
    assert_eq!(work["automatic"], false);
    let removed = rig
        .accounts
        .call("accounts/remove", &json!({"name": "work"}))
        .expect("removed");
    assert_eq!(removed, json!({"removed": true}));
}

#[test]
fn where_a_login_is_kept_and_who_may_use_it_is_written_whole_and_a_vault_that_is_none_is_refused() {
    let mine = "[secrets.providers.mine]\nprovider = \"file\"\n";
    let rig = rig("keep", &format!("{CFG}{mine}"));
    let keep = |params: Value| rig.accounts.call("accounts/keep", &params);
    let row = || {
        let listed = rig.accounts.call("accounts/list", &json!({}));
        listed.expect("listed")
    };
    let vaults = row()["vaults"].clone();
    assert!(vaults.as_array().is_some_and(|all| {
        all.contains(&json!("mine"))
            && all.contains(&json!("file"))
            && !all.contains(&json!("form"))
    }));
    let chosen = json!({"account": "work", "vault": "mine", "item": "team",
        "uses_at_once": 2, "session_copies": true});
    assert_eq!(
        keep(chosen).expect("kept"),
        json!({"account": "work", "restart": false})
    );
    let work = row()["accounts"][0].clone();
    assert_eq!(work["vault"], "mine");
    assert_eq!(work["item"], "team");
    assert_eq!(work["uses_at_once"], 2);
    assert_eq!(work["session_copies"], true);
    let text = || std::fs::read_to_string(rig.dir.join("canoa.cfg")).expect("canoa.cfg");
    let before = text();
    for (bad, code) in [
        (json!({"account": "work", "vault": "form"}), NOT_FOUND),
        (json!({"account": "work", "vault": "nowhere"}), NOT_FOUND),
        (json!({"account": "nobody"}), NOT_FOUND),
        (json!({"account": "work", "uses_at_once": 0}), BAD_PARAMS),
    ] {
        assert_eq!(keep(bad.clone()).expect_err("refused").0, code, "{bad}");
    }
    assert_eq!(text(), before, "a refusal writes nothing");
    // What is left out is taken out.
    keep(json!({"account": "work"})).expect("kept");
    let left = text();
    for key in ["vault", "item", "uses_at_once", "session_copies"] {
        assert!(!left.contains(key), "{left}");
    }
}

#[test]
fn somebodys_hold_is_listed_with_its_account_and_ended_by_its_id() {
    let rig = rig(
        "free",
        "[secrets]\naccounts = \"file\"\n\n[host.accounts.work]\nkind = \"openai-api-key\"\nid = \"id-w\"\n",
    );
    let store = crate::accounts::Accounts::in_file_of(rig.dir.join("accounts"), &rig.dir);
    let key = coqui_acp_api::Credentials::from_iter([("api_key", "k-test")]);
    store.store_login("id-w", &key, None).expect("stored");
    let config = rig.accounts.config().expect("read");
    let _held = store
        .lease_alone(&config.accounts["work"], "ana's session")
        .expect("held");
    let listed = rig.accounts.call("accounts/list", &json!({}));
    let holder = listed.expect("listed")["accounts"][0]["holders"][0].clone();
    let name = holder["name"].as_str().unwrap_or_default();
    assert!(name.starts_with("ana's session"), "{holder}");
    let free = |holder: &Value| {
        let params = json!({"account": "work", "holder": holder});
        rig.accounts.call("accounts/free", &params)
    };
    free(&json!("nobody")).expect_err("there is none");
    assert_eq!(free(&holder["id"]).expect("freed"), json!({"freed": true}));
    let listed = rig.accounts.call("accounts/list", &json!({}));
    assert!(listed.expect("listed")["accounts"][0]["holders"].is_null());
}

#[test]
fn an_entry_says_its_agent_its_accounts_what_it_accepts_and_the_pools_it_offers() {
    let rig = rig("entries", CFG);
    let answer = rig
        .accounts
        .call("accounts/entries", &json!({}))
        .expect("listed");
    assert_eq!(keys(&answer), set(&["entries"]));
    let entries = answer["entries"].as_array().expect("a list");
    assert!(!entries.is_empty());
    for entry in entries {
        assert_eq!(
            keys(entry),
            set(&[
                "name", "harness", "accounts", "open", "accepts", "usable", "pools"
            ]),
            "{entry}"
        );
        for pool in entry["pools"].as_array().expect("pools") {
            assert_eq!(
                keys(pool),
                set(&["name", "standard", "automatic", "listed", "accounts"]),
                "{pool}"
            );
        }
    }
}

#[test]
fn an_offer_answers_the_entry_the_accounts_and_whether_the_host_must_start_again() {
    let mut rig = rig("offer", CFG);
    let offer = |rig: &Rig| {
        rig.accounts
            .call(
                "accounts/offer",
                &json!({"entry": "Codex", "accounts": ["work"]}),
            )
            .expect("offered")
    };
    assert_eq!(
        offer(&rig),
        json!({"entry": "Codex", "accounts": ["work"], "restart": true}),
        "the host serves no such entry yet"
    );
    rig.accounts = made(&rig.dir).serving(vec!["Codex".to_owned()]);
    assert_eq!(
        offer(&rig),
        json!({"entry": "Codex", "accounts": ["work"], "restart": false})
    );
}

#[test]
fn a_parameter_of_the_wrong_type_is_refused_naming_it() {
    let rig = rig("wrong", CFG);
    let cases = [
        ("accounts/catalog", json!({"provider": 3}), "provider"),
        ("accounts/remove", json!({"name": ["work"]}), "name"),
        (
            "accounts/offer",
            json!({"entry": 3, "accounts": []}),
            "entry",
        ),
        (
            "accounts/offer",
            json!({"entry": "Codex", "accounts": "work"}),
            "accounts",
        ),
        (
            "accounts/offer",
            json!({"entry": "Codex", "accounts": [], "harness": 4}),
            "harness",
        ),
    ];
    for (method, params, member) in cases {
        let (code, why) = rig
            .accounts
            .call(method, &params)
            .expect_err("a wrong type is refused");
        assert_eq!(code, BAD_PARAMS, "{method}: {why}");
        assert!(
            why.contains(member) && why.contains(method),
            "{method}: {why}"
        );
    }
    let (code, why) = read::<AddParams>(
        "accounts/add",
        &json!({"name": 7, "provider": "p", "method": "m"}),
    )
    .map(|_| ())
    .expect_err("a name that is not text");
    assert_eq!(code, BAD_PARAMS);
    assert!(why.contains("name"), "{why}");
    let (_, why) = read::<AddParams>(
        "accounts/add",
        &json!({"name": "x", "provider": "p", "method": "m", "inputs": "a key"}),
    )
    .map(|_| ())
    .expect_err("inputs that are not a table");
    assert!(why.contains("inputs"), "{why}");
    let (_, why) = read::<LoginParams>("accounts/login", &json!({"name": "x", "method": 1}))
        .map(|_| ())
        .expect_err("a method that is not text");
    assert!(why.contains("method"), "{why}");
    let given = read::<AddParams>(
        "accounts/add",
        &json!({"name": "x", "provider": "p", "method": "m", "inputs": {"key": "k"}}),
    )
    .expect("a table of inputs");
    assert_eq!(given.inputs.expect("inputs").len(), 1);
}

#[test]
fn usage_read_sends_the_figures_when_the_list_of_models_hangs() {
    use crate::options::tests::{Behaviour, scripted_maker};
    use std::sync::atomic::Ordering;

    let behaviour = Arc::new(Behaviour::default());
    behaviour.hangs.store(true, Ordering::SeqCst);
    let answer = Arc::new(std::sync::Mutex::new(Ok(coqui_acp_api::ModelListing::of(
        vec![coqui_acp_api::ModelInfo::new("model-alpha")],
    ))));
    let _guard = scripted_maker("scripted-hung-read", answer, Arc::clone(&behaviour));
    let rig = rig(
        "hung",
        "[secrets]\naccounts = \"file\"\n\
         [host.agents.Claude]\nharness = \"claude\"\naccounts = [\"gw\"]\n\
         [host.accounts.gw]\nkind = \"scripted-hung-read\"\nid = \"id-hung-read\"\n",
    );
    let config = rig.accounts.config().expect("read");
    crate::accounts::Accounts::open(&config, rig.accounts.home_dir())
        .expect("opens")
        .store_login(
            "id-hung-read",
            &coqui_acp_api::Credentials::from_iter([("api_key", "k-test")]),
            None,
        )
        .expect("stored");
    let cache = super::usage_read::Cache::default();
    let began = std::time::Instant::now();
    let answered = super::params::reply(
        &super::usage_read::call(
            &rig.accounts,
            None,
            None,
            &cache,
            super::params::read("usage/read", &json!({"account": "gw"})).expect("params"),
        )
        .expect("answered"),
    );
    let waited = began.elapsed();
    behaviour.hangs.store(false, Ordering::SeqCst);
    assert!(waited < Duration::from_secs(25), "{waited:?}");
    assert_eq!(
        answered["account"]["models"]["unknown_because"],
        "its provider had not listed its models in time",
        "{answered}"
    );
}

#[test]
fn usage_read_refuses_a_parameter_of_the_wrong_type_naming_it() {
    let (code, why) = super::params::read::<super::accounts_rows::UsageParams>(
        "usage/read",
        &json!({"account": 3}),
    )
    .expect_err("refused");
    assert_eq!(code, BAD_PARAMS);
    assert!(why.contains("account"), "{why}");
    let (code, why) = super::params::read::<super::accounts_rows::UsageParams>(
        "usage/read",
        &json!({"account": "work", "harness": false}),
    )
    .expect_err("refused");
    assert_eq!(code, BAD_PARAMS);
    assert!(why.contains("harness"), "{why}");
}

#[test]
fn a_usage_row_is_the_providers_report_with_who_the_account_is_and_the_provider_beside_it() {
    let mut report = coqui_acp_api::UsageReport::new();
    report.account = Some("id-w".to_owned());
    report.observed_at = 1_794_850_000;
    let row = UsageRow {
        report,
        details: Some(Details {
            label: Some("someone@example.invalid".to_owned()),
            plan: None,
        }),
        provider: Some("claude_accounts".to_owned()),
        models: None,
        through_canoa: None,
    };
    let wire = serde_json::to_value(&row).expect("a row");
    assert_eq!(
        keys(&wire),
        set(&[
            "supported",
            "sources",
            "account",
            "revision",
            "observed_at",
            "buckets",
            "details",
            "provider"
        ]),
        "{wire}"
    );
    assert_eq!(
        wire["details"],
        json!({"label": "someone@example.invalid", "plan": null})
    );
    assert_eq!(wire["provider"], "claude_accounts");
    let bare = serde_json::to_value(UsageRow {
        report: coqui_acp_api::UsageReport::unsupported("billed by use"),
        details: None,
        provider: None,
        models: None,
        through_canoa: None,
    })
    .expect("a row");
    assert_eq!(bare["unsupported_because"], "billed by use");
    assert!(bare.get("details").is_none() && bare.get("provider").is_none());
}
