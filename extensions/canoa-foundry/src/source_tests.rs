//! The source over listings of its own: an entry whose files all state a digest is a download the host checks, any other is an
//! install Foundry Local's program makes. Nothing is fetched from the network.

use std::sync::Mutex;

use canoa::content::{CatalogGeneratorProvider, Listing, Resolved, Stat};
use canoa::store::catalog::parse_models;
use coqui_acp_api::ProcessSpawner as _;
use coqui_acp_api::guatiao::Bytes;
use coqui_acp_harness::LocalSpawner;

use super::*;
use crate::STORE_TYPE;

const SHA256: &str = "b0d9b9f8c3e6a1f4d5c2e7a8b9c0d1e2f3a4b5c6d7e8f9a0b1c2d3e4f5a6b7c8";
const ADDRESS: &str = "https://models.example/listing.json";

fn listing() -> String {
    serde_json::json!({"models": [
        {"alias": "checked", "displayName": "Checked", "publisher": "Acme", "license": "MIT", "fileSizeMb": 3,
         "type": "chat", "device": "cpu",
         "files": [{"uri": "https://models.example/checked/model.onnx", "name": "model.onnx", "bytes": 12, "sha256": SHA256.to_uppercase()},
                   {"uri": "https://models.example/checked/config.json", "name": "config.json", "md5": "0123456789abcdef0123456789abcdef"}]},
        {"alias": "partly", "files": [{"uri": "https://models.example/partly/a.bin", "name": "a.bin", "sha256": SHA256},
                                       {"uri": "https://models.example/partly/b.bin", "name": "b.bin"}]},
        {"alias": "listed-only", "displayName": "Listed only"},
        {"alias": "checked"},
        {"displayName": "no name"}
    ]})
    .to_string()
}

struct Recorded {
    asked: Mutex<Vec<String>>,
    repeat_token: bool,
}

impl ContentHost for Recorded {
    fn stat(&self, _: &str) -> Result<Stat, ProviderError> {
        panic!("unexpected stat")
    }

    fn list(&self, _: &str, _: u32) -> Result<Listing, ProviderError> {
        panic!("unexpected list")
    }

    fn open_text(&self, url: &str, max: u64) -> Result<String, ProviderError> {
        self.open_json(url, max)
    }

    fn open_json(&self, url: &str, _max: u64) -> Result<String, ProviderError> {
        assert_eq!(url, ADDRESS);
        self.asked.lock().expect("lock").push(url.to_owned());
        Ok(listing())
    }

    fn open_bytes(&self, _: &str, _: u64) -> Result<Bytes, ProviderError> {
        panic!("unexpected byte read")
    }

    fn resolve(&self, _: &str) -> Result<Resolved, ProviderError> {
        panic!("unexpected resolve")
    }

    fn child(&self, _: &str, _: &str) -> Result<String, ProviderError> {
        panic!("unexpected child")
    }

    fn post_json(&self, uri: &str, body: &str, _: u64) -> Result<String, ProviderError> {
        assert_eq!(uri, CATALOG);
        let query: Value = serde_json::from_str(body).expect("query JSON");
        assert_eq!(query["pageSize"], 50);
        assert_eq!(query["filters"][5]["values"][0], "cpu");
        assert_eq!(query["filters"][6]["values"][0], "CPU");
        let mut asked = self.asked.lock().expect("lock");
        let first = asked.is_empty();
        if first {
            assert!(query["continuationToken"].is_null());
        } else {
            assert_eq!(query["continuationToken"], "next");
        }
        asked.push(body.to_owned());
        let alias = if first { "one" } else { "two" };
        Ok(json!({
            "value": [{
                "annotations": {"tags": {"alias": alias, "license": "MIT"}},
                "properties": {"variantInfo": {"variantMetadata": {"device":"cpu","fileSizeBytes":1234567}}}
            }],
            "continuationToken": if first || self.repeat_token { Some("next") } else { None },
        }).to_string())
    }
}

fn read(source: Option<String>) -> Result<String, ProviderError> {
    FoundryCatalog.generate(
        GenerateRequest::new(STORE_TYPE, "mine", source, "{}"),
        LocalSpawner::new().into_object(),
        Recorded {
            asked: Mutex::default(),
            repeat_token: false,
        }
        .into_object(),
        &canoa::reach::NoReach,
    )
}

#[test]
fn fields_of_the_wrong_type_are_refused_naming_the_member() {
    let why = FoundryCatalog
        .generate(
            GenerateRequest::new(
                STORE_TYPE,
                "mine",
                Some(CATALOG.to_owned()),
                r#"{"post":"yes"}"#,
            ),
            LocalSpawner::new().into_object(),
            Recorded {
                asked: Mutex::default(),
                repeat_token: false,
            }
            .into_object(),
            &canoa::reach::NoReach,
        )
        .expect_err("fields")
        .to_string();
    assert!(why.contains("post"), "{why}");
}

#[test]
fn the_portal_query_keeps_its_filters_and_follows_the_catalog_continuation() {
    let host = Recorded {
        asked: Mutex::default(),
        repeat_token: false,
    }
    .into_object();
    let mut items = Vec::new();
    query_portal(CATALOG, &host, "cpu", "CPU", &mut items).expect("two pages");
    assert_eq!(
        items
            .iter()
            .map(|item| item.id.as_str())
            .collect::<Vec<_>>(),
        ["one", "two"]
    );
    assert!(
        items
            .iter()
            .all(|item| item.files.is_empty() && item.engines[0].make.as_deref() == Some(INSTALL))
    );
}

#[test]
fn the_portal_query_refuses_a_repeated_continuation() {
    let host = Recorded {
        asked: Mutex::default(),
        repeat_token: true,
    }
    .into_object();
    let why = query_portal(CATALOG, &host, "cpu", "CPU", &mut Vec::new()).unwrap_err();
    assert!(why.message().contains("repeated continuation token"));
}

#[test]
fn an_entry_whose_files_all_state_a_digest_is_downloaded_and_checked_and_any_other_is_installed_by_foundry_local()
 {
    let text = read(Some(ADDRESS.to_owned())).expect("a catalog");
    let catalog = parse_models(&text).expect("a document");
    let ids: Vec<&str> = catalog.items.iter().map(|item| item.id.as_str()).collect();
    assert_eq!(
        ids,
        ["checked", "partly", "listed-only"],
        "one item for each alias, none for an entry with no name"
    );

    let checked = &catalog.items[0];
    assert_eq!(checked.label, "Checked");
    assert_eq!(checked.by.as_deref(), Some("Acme"));
    assert_eq!(checked.license.as_deref(), Some("MIT"));
    assert_eq!(checked.tags, ["chat", "cpu"]);
    assert_eq!(checked.facts, [("Size".to_owned(), "3 MB".to_owned())]);
    let files: Vec<(&str, Option<&FileCheck>)> = checked
        .files
        .iter()
        .map(|file| (file.file.as_str(), file.check.as_ref()))
        .collect();
    assert_eq!(
        files,
        [
            (
                "checked/model.onnx",
                Some(&FileCheck::Sha256(SHA256.to_owned()))
            ),
            (
                "checked/config.json",
                Some(&FileCheck::Md5(
                    "0123456789abcdef0123456789abcdef".to_owned()
                ))
            ),
        ],
        "each file keeps the digest its entry states, in the algorithm it states"
    );
    assert_eq!(checked.files[0].bytes, Some(12));
    assert_eq!(
        checked.engines[0].make, None,
        "the host's download is the install"
    );
    assert_eq!(checked.verified_with().as_deref(), Some("SHA-256, MD5"));

    for unchecked in [&catalog.items[1], &catalog.items[2]] {
        assert!(
            unchecked.files.is_empty(),
            "{}: a file nothing checks is not kept by the host",
            unchecked.id
        );
        assert_eq!(
            unchecked.engines[0].make.as_deref(),
            Some("download"),
            "{}: Foundry Local installs it",
            unchecked.id
        );
        assert_eq!(unchecked.verified_with(), None);
    }
}

#[test]
fn a_listing_that_is_not_one_or_names_no_address_is_refused_with_why() {
    let no_address = read(None).expect_err("no address");
    assert!(
        no_address.message().contains("source URI"),
        "{}",
        no_address.message()
    );
    assert!(
        catalog_of("not json", None)
            .expect_err("text")
            .contains("not JSON")
    );
    assert!(
        catalog_of("{\"models\": []}", None)
            .expect_err("empty")
            .contains("no model")
    );
    assert!(
        catalog_of("{\"nothing\": 1}", None)
            .expect_err("shape")
            .contains("no list")
    );
    assert_eq!(
        catalog_of("[{\"alias\": \"bare\"}]", Some("r".to_owned()))
            .expect("a bare list")
            .revision
            .as_deref(),
        Some("r")
    );
}

#[test]
fn the_source_describes_itself_for_the_type_and_asks_for_the_address() {
    let info = FoundryCatalog.describe().expect("described");
    assert_eq!(info.problem(), None);
    assert!(info.serves(STORE_TYPE) && !info.serves("whisper"));
    assert!(
        info.endpoints.is_empty(),
        "the address an entry names is the only place it reads"
    );
    assert!(info.schema.is_some());
}
