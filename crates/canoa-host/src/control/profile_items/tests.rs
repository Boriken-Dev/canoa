use serde_json::Value;

use crate::profile::items::ItemCatalog;
use crate::profile::items::standin::with_extension;

fn of(catalog: &ItemCatalog) -> Value {
    serde_json::to_value(super::of(catalog)).expect("serializes")
}

fn row<'a>(answer: &'a Value, id: &str) -> &'a Value {
    answer["items"]
        .as_array()
        .expect("a list")
        .iter()
        .find(|each| each["id"] == id)
        .unwrap_or_else(|| panic!("no item {id}: {answer}"))
}

#[test]
fn the_list_is_what_the_loaded_providers_say_of_their_items() {
    let answer = of(&with_extension());
    let ids: Vec<&str> = answer["items"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|each| each["id"].as_str().expect("text"))
        .collect();
    assert_eq!(
        ids,
        [
            "access", "context", "effort", "mode", "model", "identity", "network", "region"
        ]
    );
    let region = row(&answer, "region");
    assert_eq!(region["origin"], "regions");
    assert_eq!(region["stored"], "item");
    assert_eq!(region["harnesses"], serde_json::json!(["claude-code"]));
    let schema = &region["schema"];
    assert_eq!(schema["required"], serde_json::json!(["name"]));
    assert_eq!(
        schema["properties"]["tier"]["enum"],
        serde_json::json!(["standard", "fast"])
    );
    assert_eq!(schema["properties"]["tier"]["default"], "standard");
    assert_eq!(schema["properties"]["hosts"]["type"], "array");
    assert_eq!(region["form"]["sections"][0]["id"], "where");
    assert_eq!(region["form"]["fields"]["name"]["placeholder"], "eu-west");
    let token = &schema["properties"]["token"];
    assert!(
        token["x-sensitive"] == true || token["writeOnly"] == true,
        "a secret is marked in the schema the form is drawn from: {token}"
    );
    let access = row(&answer, "access");
    assert_eq!(access["stored"], "setting");
    assert_eq!(access["origin"], "built-in");
    assert_eq!(row(&answer, "network")["origin"], "bundled");
}

#[test]
fn an_extension_taken_away_takes_its_item_from_the_list() {
    let without = of(&ItemCatalog::built_in());
    assert!(
        without["items"]
            .as_array()
            .expect("a list")
            .iter()
            .all(|each| each["id"] != "region")
    );
    assert!(
        of(&with_extension())["items"]
            .as_array()
            .expect("a list")
            .iter()
            .any(|each| each["id"] == "region")
    );
}

#[test]
fn the_list_is_read_with_the_grant_that_reads_the_configuration() {
    use crate::control::{
        Caller, Control, DEFAULT_MAX_RECORD_BYTES, DEFAULT_MAX_RECORDS, DENIED, Grant,
    };
    let control = Control::open(
        None,
        DEFAULT_MAX_RECORDS,
        DEFAULT_MAX_RECORD_BYTES,
        Vec::new(),
    )
    .expect("opens");
    let ask = |grants: &[Grant]| {
        let caller = Caller::Peer {
            id: "sha256:aa".to_owned(),
            grants: grants.iter().copied().collect(),
            own: false,
        };
        let line = serde_json::to_vec(&serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "profile_items/list", "params": {}}))
            .expect("encodes");
        serde_json::from_slice::<Value>(&control.handle(&caller, &line).expect("answered"))
            .expect("JSON")
    };
    let refused = ask(&[Grant::StoreRead]);
    assert_eq!(refused["error"]["code"], DENIED, "{refused}");
    let listed = ask(&[Grant::ConfigRead]);
    assert!(
        listed["result"]["items"]
            .as_array()
            .is_some_and(|items| items.iter().any(|each| each["id"] == "network")),
        "{listed}"
    );
}

#[test]
fn the_network_item_asks_for_each_pattern_of_hosts_with_the_certificate_to_present_as_a_pick_from_the_hosts_list()
 {
    let answer = of(&ItemCatalog::built_in());
    let proxy = row(&answer, "network");
    let hosts = &proxy["schema"]["properties"]["client_certificate_hosts"];
    assert_eq!(hosts["type"], "array", "{hosts}");
    let entry = &hosts["items"];
    let members = &entry["properties"];
    assert_eq!(members["pattern"]["type"], "string", "{entry}");
    assert_eq!(members["identity"]["default"], "system", "{entry}");
    assert_eq!(entry["required"], serde_json::json!(["pattern"]), "{entry}");
    // The form is the ordinary intake one: the list's entries have a form of their own, whose identity member says which widget a
    // renderer draws (a pick from `network/client_certificates`).
    let hints = &proxy["form"]["fields"]["client_certificate_hosts"]["form"]["fields"];
    assert_eq!(hints["identity"]["widget"], "client_certificate", "{proxy}");
}

#[test]
fn the_network_item_asks_for_a_route_by_name_as_a_pick_from_the_hosts_routes() {
    let answer = of(&ItemCatalog::built_in());
    let network = row(&answer, "network");
    let route = &network["schema"]["properties"]["routes"]["items"]["properties"]["route"];
    assert_eq!(route["type"], "string", "{network}");
    assert_eq!(
        network["form"]["fields"]["routes"]["form"]["fields"]["route"]["widget"], "network_route",
        "{network}"
    );
}

#[test]
fn the_apps_fixture_is_the_network_item_this_build_lists() {
    let answer = of(&ItemCatalog::built_in());
    let listed = serde_json::json!({ "items": [row(&answer, "network")] });
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/test/fixtures/profile_items_network.json");
    if std::env::var_os("CANOA_WRITE_PROFILE_ITEMS").is_some() {
        let mut text = serde_json::to_string_pretty(&listed).expect("rows are JSON");
        text.push('\n');
        std::fs::write(&path, text).expect("the fixture is written");
    }
    let held: Value =
        serde_json::from_str(&std::fs::read_to_string(&path).expect("the fixture is committed"))
            .expect("the fixture is JSON");
    assert!(
        held == listed,
        "regenerate it: CANOA_WRITE_PROFILE_ITEMS=1 cargo test -p canoa-host --lib profile_items"
    );
}
