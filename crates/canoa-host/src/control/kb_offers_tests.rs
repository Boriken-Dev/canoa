use alloc::sync::Arc;

use serde_json::json;

use super::kb_offers::{call_offers, call_test};
use super::params::{read, reply};
use crate::kb_providers::ProviderCatalog;

use super::{Caller, DENIED, Grant, REFUSED};
use crate::assist::testing::StandIn;
use crate::assist::{Assist, Backend, Operation};
use crate::config::Config;

type Answered = Result<serde_json::Value, (i32, String)>;

fn call(
    accounts: Option<&super::accounts::Accounts>,
    live: Option<&Arc<Assist>>,
    stores: Option<&super::Stores>,
    caller: &Caller,
    method: &str,
    params: &serde_json::Value,
) -> Answered {
    match method {
        "kb/offers" => {
            let asked = read(method, params)?;
            call_offers(accounts, live, stores, caller, &asked).map(|answer| reply(&answer))
        }
        "kb/test" => {
            let asked = read(method, params)?;
            call_test(accounts, live, stores, caller, &asked).map(|answer| reply(&answer))
        }
        _ => Err((super::NO_METHOD, "this host has no such method".to_owned())),
    }
}

fn offers_of(
    assist: &Assist,
    config: &Config,
    catalog: &ProviderCatalog,
    params: &serde_json::Value,
) -> Answered {
    let asked = read("kb/offers", params)?;
    Ok(reply(&super::kb_offers::offers(
        assist, config, catalog, &asked,
    )))
}

fn test_of(
    assist: &Arc<Assist>,
    catalog: &ProviderCatalog,
    params: &serde_json::Value,
) -> Answered {
    let asked = read("kb/test", params)?;
    super::kb_offers::test(assist, catalog, &asked).map(|answer| reply(&answer))
}

fn offers(assist: &Assist, config: &Config, params: &serde_json::Value) -> Answered {
    offers_of(assist, config, &ProviderCatalog::none(), params)
}

fn test(assist: &Arc<Assist>, params: &serde_json::Value) -> Answered {
    test_of(assist, &ProviderCatalog::none(), params)
}

fn config(text: &str) -> Config {
    Config::from_str_in(text, std::path::Path::new("")).expect("parses")
}

fn service(backends: Vec<Arc<StandIn>>, config: &Config) -> Arc<Assist> {
    Assist::new(
        backends
            .into_iter()
            .map(|each| each as Arc<dyn Backend>)
            .collect(),
        config.assist.operations.clone(),
        core::time::Duration::from_secs(60),
    )
}

#[test]
fn each_operation_lists_what_can_do_it_in_the_order_canoa_cfg_gives() {
    let config = config(
        "[assist.embed]\nuse = \"second\"\nfallback = [\"first\"]\n[assist_harness.mine]\nsource = \"Claude\"\n",
    );
    let first = StandIn::new("first", &[Operation::Embed, Operation::Complete]);
    let second = StandIn::new("second", &[Operation::Embed]);
    let assist = service(vec![first, second], &config);
    let answer = offers(&assist, &config, &json!({})).expect("offers");
    let operations = answer["operations"].as_array().expect("operations");
    let embed = operations
        .iter()
        .find(|each| each["id"] == "embed")
        .expect("embed");
    assert_eq!(embed["use"], "second");
    assert_eq!(embed["fallback"], json!(["first"]));
    assert_eq!(embed["asked"], json!(["second", "first"]));
    assert_eq!(embed["capability"], "embed");
    let ids: Vec<_> = embed["offers"]
        .as_array()
        .expect("offers")
        .iter()
        .map(|offer| offer["id"].as_str().expect("id"))
        .collect();
    assert_eq!(ids, ["first", "second"]);
    // A backend that cannot rank is not offered it, and the operation says why nothing can.
    let rerank = operations
        .iter()
        .find(|each| each["id"] == "rerank")
        .expect("rerank");
    assert_eq!(rerank["offers"], json!([]));
    assert_eq!(rerank["asked"], json!([]));
    assert!(
        rerank["problem"]
            .as_str()
            .is_some_and(|why| why.contains("no backend")),
        "{rerank}"
    );
    // What the person can make of the agents their canoa.cfg has, and the pool as it stands.
    assert_eq!(answer["pool"]["idle_seconds"], 120);
    assert_eq!(answer["pool"]["max_sessions"], 2);
    assert!(answer["harnesses"].is_array());
    // No model was listed for anyone: that is a request to a service.
    assert!(embed["offers"][0].get("models").is_none());
}

#[test]
fn the_models_of_the_offer_named_are_listed_and_split_by_what_they_report() {
    let config = config("");
    let one = StandIn::new("one", &[Operation::Embed]);
    let assist = service(vec![one], &config);
    let answer = offers(&assist, &config, &json!({"offer": "one"})).expect("offers");
    let embed = answer["operations"]
        .as_array()
        .expect("operations")
        .iter()
        .find(|each| each["id"] == "embed")
        .expect("embed");
    let models = &embed["offers"][0]["models"];
    assert_eq!(models["listed"], true);
    // The stand-in's one model reports nothing: it is apart from the models that report `embed`, not hidden.
    assert_eq!(models["offered"], json!([]));
    assert_eq!(models["unreported"][0]["id"], "stand-in");
}

#[test]
fn an_embedder_is_tried_with_a_sample_and_the_answer_says_what_came_back() {
    let one = StandIn::new("one", &[Operation::Embed]);
    let assist = service(vec![one], &config(""));
    let answer = test(
        &assist,
        &json!({"role": "embedder", "use": "one", "model": "m"}),
    )
    .expect("tried");
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(answer["backend"], "one");
    assert_eq!(answer["vectors"], 2);
    assert_eq!(answer["length"], 4);
    let failing = StandIn::new("down", &[Operation::Embed]);
    failing
        .failing
        .store(true, core::sync::atomic::Ordering::SeqCst);
    let assist = service(vec![failing], &config(""));
    let answer = test(
        &assist,
        &json!({"role": "embedder", "use": "down", "model": "m"}),
    )
    .expect("tried");
    assert_eq!(answer["ok"], false);
    assert!(
        answer["why"]
            .as_str()
            .is_some_and(|why| why.contains("down"))
    );
}

#[test]
fn a_ranker_is_tried_and_says_whether_the_best_passage_came_first() {
    let one = StandIn::new("one", &[Operation::Rerank]);
    let assist = service(vec![one], &config(""));
    let answer = test(
        &assist,
        &json!({"role": "ranker", "use": "one", "model": "m"}),
    )
    .expect("tried");
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(answer["best_first"], true);
    assert_eq!(answer["native"], true);
    // A chat model that answers no number is no ranker, and the answer says so.
    let chat = StandIn::new("chat", &[Operation::Complete]);
    *chat.says.lock().expect("not poisoned") = "I cannot say".to_owned();
    let assist = service(vec![chat], &config(""));
    let answer = test(
        &assist,
        &json!({"role": "ranker", "use": "chat", "model": "m"}),
    )
    .expect("tried");
    assert_eq!(answer["ok"], false, "{answer}");
}

#[test]
fn a_test_needs_a_role_and_a_model() {
    let assist = service(vec![], &config(""));
    assert!(test(&assist, &json!({"model": "m"})).is_err());
    assert!(test(&assist, &json!({"role": "embedder"})).is_err());
    assert!(test(&assist, &json!({"role": "nothing", "model": "m"})).is_err());
}

#[test]
fn only_a_key_with_the_accounts_grant_asks_and_a_host_that_keeps_none_refuses() {
    let key = Caller::Peer {
        id: "sha256:aa".to_owned(),
        grants: Default::default(),
        own: false,
    };
    assert_eq!(
        call(None, None, None, &key, "kb/offers", &json!({}))
            .expect_err("denied")
            .0,
        DENIED
    );
    let holding = Caller::Peer {
        id: "sha256:bb".to_owned(),
        grants: [Grant::Accounts].into_iter().collect(),
        own: false,
    };
    assert_eq!(
        call(None, None, None, &holding, "kb/test", &json!({}))
            .expect_err("no accounts")
            .0,
        REFUSED
    );
}

#[test]
fn a_parameter_of_the_wrong_type_is_refused_naming_it() {
    let one = StandIn::new("one", &[Operation::Embed]);
    let assist = service(vec![one], &config(""));
    let (code, why) = test(&assist, &json!({"role": "embedder", "model": 3})).expect_err("refused");
    assert_eq!(code, super::BAD_PARAMS);
    assert!(why.contains("model"), "{why}");
    let (code, why) = test(&assist, &json!({"model": "m"})).expect_err("a role is needed");
    assert_eq!(code, super::BAD_PARAMS);
    assert!(why.contains("role"), "{why}");
    let config = config("");
    let (code, why) = offers(&assist, &config, &json!({"offer": 7})).expect_err("refused");
    assert_eq!(code, super::BAD_PARAMS);
    assert!(why.contains("offer"), "{why}");
}

#[test]
fn the_knowledge_providers_the_host_loaded_are_listed_with_what_they_cover() {
    let config = config("");
    let assist = service(vec![], &config);
    let none = offers(&assist, &config, &json!({})).expect("offers");
    assert_eq!(none["providers"], json!([]));
    let catalog = crate::kb_providers::standin::with_extension();
    let answer = offers_of(&assist, &config, &catalog, &json!({})).expect("offers");
    assert_eq!(
        answer["providers"],
        json!([
            {"id": "tickets", "title": "Tickets", "help": null, "overlays": [], "reads": false, "origin": "knowledge"},
            {"id": "wiki", "title": "Team wiki", "help": null, "overlays": ["team"], "reads": true, "origin": "knowledge"},
        ])
    );
}

#[test]
fn a_knowledge_provider_is_tried_with_a_query_and_what_it_found_is_said() {
    let assist = service(vec![], &config(""));
    let catalog = crate::kb_providers::standin::with_extension();
    let found = test_of(
        &assist,
        &catalog,
        &json!({"role": "provider", "provider": "wiki", "query": "deploys"}),
    )
    .expect("tried");
    assert_eq!(found["ok"], true, "{found}");
    assert_eq!(found["provider"], "wiki");
    assert_eq!(
        found["hits"],
        json!([{"title": "Deploys", "text": "how deploys is deployed", "reference": "wiki/deploys", "score": 0.9}])
    );
    let page = test_of(
        &assist,
        &catalog,
        &json!({"role": "provider", "provider": "wiki", "reference": "wiki/deploys"}),
    )
    .expect("read");
    assert_eq!(
        (page["ok"].clone(), page["text"].clone()),
        (json!(true), json!("page wiki/deploys")),
        "{page}"
    );
    let down = test_of(
        &assist,
        &catalog,
        &json!({"role": "provider", "provider": "tickets"}),
    )
    .expect("tried");
    assert_eq!(down["ok"], false, "{down}");
    assert!(
        down["why"].as_str().is_some_and(|why| why.contains("down")),
        "{down}"
    );
    // A provider this host does not have, and a call that names none, are refused; a host with no providers has none.
    for params in [
        json!({"role": "provider", "provider": "missing"}),
        json!({"role": "provider"}),
    ] {
        assert_eq!(
            test_of(&assist, &catalog, &params).expect_err("refused").0,
            super::BAD_PARAMS,
            "{params}"
        );
    }
    assert!(test(&assist, &json!({"role": "provider", "provider": "wiki"})).is_err());
}

#[test]
fn voice_is_listed_beside_the_knowledge_operations_with_the_same_choices() {
    let config = config("[assist.transcribe]\nuse = \"local\"\nfallback = [\"cloud\"]\n");
    let local = StandIn::new("local", &[Operation::Transcribe]);
    let cloud = StandIn::new("cloud", &[Operation::Transcribe, Operation::Speak]);
    let assist = service(vec![local, cloud], &config);
    let answer = offers(&assist, &config, &json!({})).expect("offers");
    let operations = answer["operations"].as_array().expect("operations");
    let transcribe = operations
        .iter()
        .find(|each| each["id"] == "transcribe")
        .expect("transcribe");
    assert_eq!(transcribe["capability"], "speech_to_text");
    assert_eq!(transcribe["asked"], json!(["local", "cloud"]));
    let speak = operations
        .iter()
        .find(|each| each["id"] == "speak")
        .expect("speak");
    assert_eq!(speak["capability"], "text_to_speech");
    assert_eq!(speak["asked"], json!(["cloud"]));
}
