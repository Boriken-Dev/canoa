//! `store/source_check` against a stand-in publisher on a loopback address: a place that answers, one that refuses, one that
//! says nothing, a source declared for another platform and a store that declares none.

use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use canoa::store::recipe::{Part, Recipe, Release};
use canoa::store::{
    Check, Download, InstallTools, LatestReport, MANAGER_UNKNOWN, Platform, Source, StoreInfo,
    Updatable,
};
use coqui_acp_api::guatiao::library::{Object, ProviderError, Registry};
use coqui_syshttp::tls::TlsBuilder;
use serde_json::{Value, json};

use super::*;
use crate::store::http_tests::{Answer, Origin};
use crate::store::programs::{Options, Programs};
use crate::store::shelf::Shelf;
use crate::store::tools::HttpTransport;

/// Where the stand-in publisher is, for the recipe.
static ORIGIN: OnceLock<String> = OnceLock::new();
/// The sources the store declares now: each a path at the publisher and the system it is for.
static DECLARED: Mutex<Vec<(&str, Option<&str>)>> = Mutex::new(Vec::new());

fn origin() -> String {
    ORIGIN.get().cloned().unwrap_or_default()
}

#[derive(Clone, Debug, Default)]
struct Fetches;

impl Recipe for Fetches {
    fn info(&self) -> StoreInfo {
        let mut info = StoreInfo::new("fetches", "Fetches", "Acme");
        info.endpoints = vec![origin()];
        info.sources = DECLARED
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .map(|(path, system)| {
                Source::new(
                    format!("{}{path}", origin()),
                    system.map(|os| Platform::new(os, std::env::consts::ARCH)),
                )
            })
            .collect();
        info
    }

    fn names(&self) -> &'static [&'static str] {
        &["fetches"]
    }

    fn dirs(&self) -> &'static [&'static str] {
        &[]
    }

    fn version_args(&self) -> &'static [&'static str] {
        &["--version"]
    }

    fn parse_version(&self, line: &str) -> Option<String> {
        Some(line.trim().to_owned())
    }

    fn classify(&self, _path: &str) -> (&'static str, Updatable) {
        (
            MANAGER_UNKNOWN,
            Updatable::No {
                why: "a test's".to_owned(),
            },
        )
    }

    fn launch_environment(&self) -> std::collections::BTreeMap<String, String> {
        std::collections::BTreeMap::new()
    }

    fn latest(&self, _channel: Option<&str>, _tools: &Object<dyn InstallTools>) -> LatestReport {
        LatestReport::known("1.0.0")
    }

    fn release(
        &self,
        _version: Option<&str>,
        _channel: Option<&str>,
        _platform: &Platform,
        _tools: &Object<dyn InstallTools>,
    ) -> Result<Release, ProviderError> {
        let file = Download::new(
            format!("{}/planned", origin()),
            None,
            Check::Sha256 {
                value: "0".repeat(64),
            },
        );
        Ok(Release::new(
            "1.0.0",
            "program",
            vec![Part::new(file, "program")],
        ))
    }
}

canoa::store_provider!(
    /// A program fetched from the stand-in publisher.
    FetchesStore,
    Fetches,
    "fetches_store"
);

coqui_acp_api::guatiao::local_providers!(
    id = "fetches-library",
    version = env!("CARGO_PKG_VERSION"),
    providers = [FetchesStore]
);

fn control(dir: &std::path::Path) -> Control {
    let mut registry = Registry::new(canoa::brand::PROGRAM, env!("CARGO_PKG_VERSION"));
    registry
        .register_local("fetches-library", library)
        .expect("registered");
    let network = Arc::new(canoa::network::with_resolver(
        crate::network::tests::direct(),
        TlsBuilder::default(),
    ));
    let programs = Programs::new(Shelf::unchecked(dir.join("shelf")), Arc::new(registry))
        .transport(Arc::new(HttpTransport::on(network)))
        .options(Options {
            home: Some(dir.join("home")),
            loopback_http: true,
            ..Options::default()
        });
    let stores = Stores::new(Arc::new(programs), vec!["fetches_store".to_owned()])
        .with_home(Some(dir.join("home")));
    Control::open(
        None,
        DEFAULT_MAX_RECORDS,
        DEFAULT_MAX_RECORD_BYTES,
        Vec::new(),
    )
    .expect("opens")
    .with_stores(stores)
}

fn check(control: &Control) -> Value {
    let request = json!({"jsonrpc": "2.0", "id": 1, "method": "store/source_check",
        "params": {"provider": "fetches_store"}});
    let line = control
        .handle(
            &Caller::Owner,
            &serde_json::to_vec(&request).expect("encodes"),
        )
        .expect("answered");
    let answer: Value = serde_json::from_slice(&line).expect("JSON");
    assert!(answer.get("error").is_none(), "{answer}");
    answer["result"].clone()
}

fn declare(sources: &[(&'static str, Option<&'static str>)]) {
    *DECLARED.lock().unwrap_or_else(PoisonError::into_inner) = sources.to_vec();
}

#[test]
fn a_check_says_whether_the_place_an_install_fetches_from_answers() {
    let publisher = Origin::start(|asked| Answer {
        status: match asked.path.as_str() {
            "/there" | "/planned" => 206,
            "/slow" => 200,
            _ => 403,
        },
        etag: None,
        body: b"x".to_vec(),
        delay: if asked.path == "/slow" {
            Duration::from_secs(8)
        } else {
            Duration::ZERO
        },
    });
    ORIGIN.set(publisher.url.clone()).expect("one test");
    let dir = crate::test_isolation::temp_dir()
        .join(format!("canoa-source-check-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("home")).expect("a home");
    let place = publisher.url.trim_start_matches("http://").to_owned();
    let asked = || -> Vec<(String, Option<String>)> {
        publisher
            .seen
            .lock()
            .expect("lock")
            .drain(..)
            .map(|request| (request.path, request.range))
            .collect()
    };
    let first_byte = |path: &str| vec![(path.to_owned(), Some("bytes=0-0".to_owned()))];

    // A declared source that answers: asked for its first byte, and not again while the answer is kept.
    declare(&[("/there", None)]);
    let held = control(&dir);
    let answer = check(&held);
    assert_eq!(answer["state"], "reached", "{answer}");
    assert_eq!(answer["source"], place.as_str());
    assert_eq!(asked(), first_byte("/there"));
    assert_eq!(check(&held), answer);
    assert_eq!(asked(), Vec::new(), "the answer is kept");

    // One that refuses, with what it said, and asked again the next time: what was wrong may be mended by then.
    declare(&[("/no", None)]);
    let held = control(&dir);
    assert_eq!(check(&held)["state"], "failed");
    assert_eq!(asked(), first_byte("/no"));
    let answer = check(&held);
    assert_eq!(answer["state"], "failed", "{answer}");
    assert!(
        answer["detail"]
            .as_str()
            .is_some_and(|why| why.contains("403")),
        "{answer}"
    );
    assert_eq!(asked(), first_byte("/no"));

    // A source for another system is not asked; with none for this one, the plan's files are.
    let other = if std::env::consts::OS == "linux" {
        "windows"
    } else {
        "linux"
    };
    declare(&[("/no", Some(other)), ("/there", Some(std::env::consts::OS))]);
    assert_eq!(check(&control(&dir))["state"], "reached");
    assert_eq!(asked(), first_byte("/there"));
    declare(&[("/no", Some(other))]);
    assert_eq!(check(&control(&dir))["state"], "reached");
    assert_eq!(asked(), first_byte("/planned"));

    // One that says nothing holds the request no longer than the check waits.
    declare(&[("/slow", None)]);
    let started = std::time::Instant::now();
    let answer = check(&control(&dir));
    assert!(started.elapsed() < Duration::from_secs(8), "{answer}");
    assert!(
        answer["state"] == "no_answer" || answer["state"] == "failed",
        "{answer}"
    );
    // A model is found by listing its type's models, which reading the Store alone does not allow.
    let reader = Caller::Peer {
        id: "sha256:reader".to_owned(),
        grants: [Grant::StoreRead].into_iter().collect(),
        own: false,
    };
    let request = json!({"jsonrpc": "2.0", "id": 2, "method": "store/source_check",
        "params": {"type": "whisper", "model": "base"}});
    let line = control(&dir)
        .handle(&reader, &serde_json::to_vec(&request).expect("encodes"))
        .expect("answered");
    let answer: Value = serde_json::from_slice(&line).expect("JSON");
    assert_eq!(answer["error"]["code"], -32001, "{answer}");
    let _ = std::fs::remove_dir_all(&dir);
}
