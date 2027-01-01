//! The Foundry Local type's catalog through the host's calls: the real extension and models page over a stand-in of the program
//! (`canoa-foundry`'s `foundry_cli_standin` example, built with `cargo build -p canoa-foundry --examples`), a listing and the
//! files it names served from a world of documents. An entry whose files state a digest is downloaded and checked by the host, one
//! that states none is installed by asking the program. Nothing touches the network and nothing of the person's is read.

use std::path::PathBuf;
use std::sync::Arc;

use coqui_acp_api::Environment;
use coqui_acp_api::guatiao::library::Registry;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::super::Failed;
use super::*;
use crate::control::files::UploadLimits;
use crate::store::contract::{World, WorldTransport};
use crate::store::programs::{Options, Programs};
use crate::store::shelf::Shelf;
use crate::store::sources::Fetching;
use std::time::Duration;

const WEIGHTS: &[u8] = b"a stand-in model, a few bytes of it";
const TAMPERED: &[u8] = b"a stand-in model, a few bytes of it, changed";
const ORIGIN: &str = "https://models.example/";
const LISTING: &str = "https://models.example/foundry/listing.json";

fn digest(bytes: &[u8]) -> String {
    data_encoding::HEXLOWER.encode(&Sha256::digest(bytes))
}

fn listing() -> String {
    let file = |alias: &str| {
        json!([{"uri": format!("{ORIGIN}{alias}/model.onnx"), "name": "model.onnx",
                "bytes": WEIGHTS.len(), "sha256": digest(WEIGHTS)}])
    };
    json!({"models": [
        {"alias": "good-model", "displayName": "Good", "files": file("good-model")},
        {"alias": "bad-model", "displayName": "Bad", "files": file("bad-model")},
        // Foundry Local's program lists this alias itself, and the entry states no file for it.
        {"alias": "deepseek-r1-14b"},
        // The program does not list this one, and the entry states no file for it either.
        {"alias": "plain-model", "displayName": "Plain"},
    ]})
    .to_string()
}

fn standin() -> PathBuf {
    let exe = std::env::current_exe().expect("test path");
    let path = exe
        .ancestors()
        .skip(1)
        .find(|dir| dir.join("examples").is_dir())
        .expect("a folder with examples/ above the test binary")
        .join("examples")
        .join(if cfg!(windows) {
            "foundry_cli_standin.exe"
        } else {
            "foundry_cli_standin"
        });
    assert!(
        path.is_file(),
        "build the examples first: cargo build -p canoa-foundry --examples ({})",
        path.display()
    );
    path
}

struct Fixture {
    root: PathBuf,
    stores: Stores,
    files: Files,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn fixture(name: &str) -> Fixture {
    let root = crate::test_isolation::temp_dir().join(format!(
        "canoa-foundry-catalog-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    let bin = root.join("bin");
    let home = root.join("home");
    std::fs::create_dir_all(&bin).expect("a program folder");
    std::fs::create_dir_all(&home).expect("a home");
    std::fs::copy(
        standin(),
        bin.join(if cfg!(windows) {
            "foundry.exe"
        } else {
            "foundry"
        }),
    )
    .expect("the stand-in program");
    let options = Options {
        environment: [("PATH".to_owned(), bin.to_string_lossy().into_owned())]
            .into_iter()
            .collect::<Environment>(),
        home: Some(home.clone()),
        ..Options::default()
    };
    let mut registry = Registry::new(canoa::brand::PROGRAM, env!("CARGO_PKG_VERSION"));
    registry
        .register_local(canoa_foundry::LIBRARY, canoa_foundry::library)
        .expect("registered");
    let registry = Arc::new(registry);
    let mut world = World::new();
    world.put(LISTING, listing().as_bytes());
    world.put(format!("{ORIGIN}good-model/model.onnx"), WEIGHTS);
    world.put(format!("{ORIGIN}bad-model/model.onnx"), TAMPERED);
    let transport = WorldTransport::new(world);
    let programs = Programs::new(Shelf::unchecked(root.join("shelf")), Arc::clone(&registry))
        .transport(transport.clone())
        .options(options);
    let stores = Stores::new(Arc::new(programs), Vec::new())
        .with_included_extensions(&registry)
        .with_home(Some(home));
    let sources = stores.sources().fetching(Fetching::through(
        transport,
        Duration::from_secs(1),
        Duration::from_secs(1),
    ));
    let stores = stores.with_sources(sources);
    let files = Files::new(
        Some(root.clone()),
        Vec::new(),
        Some(root.join("canoa.cfg")),
        None,
        UploadLimits::default(),
    );
    files
        .config_set(
            &json!({"section": "store", "value": {"foundry": {"catalogs": {
                "microsoft": false,
                "mine": {"generator": "foundry_catalog", "source": LISTING, "endpoints": [ORIGIN]}
            }}}}),
            true,
        )
        .expect("the catalog entry");
    Fixture {
        root,
        stores,
        files,
    }
}

impl Fixture {
    fn list(&self) -> Value {
        self.stores
            .models_read(&json!({"type": "foundry"}), &self.files)
            .expect("listed")
    }

    fn row(&self, id: &str) -> Option<Value> {
        self.list()["models"]
            .as_array()
            .and_then(|all| all.iter().find(|row| row["id"] == id))
            .cloned()
    }

    fn act(&self, model: &str, action: &str) -> Result<Value, Failed> {
        self.stores.model_act(
            &json!({"type": "foundry", "model": model, "action": action}),
            &self.files,
        )
    }

    fn folder(&self) -> PathBuf {
        self.root.join("shelf").join("foundry").join("models")
    }
}

fn walk(folder: &std::path::Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let Ok(entries) = std::fs::read_dir(folder) else {
        return found;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(walk(&path));
        } else {
            found.push(path);
        }
    }
    found
}

#[test]
fn an_entry_with_a_digest_is_downloaded_and_checked_by_the_host() {
    let host = fixture("good");
    let page = host.list();
    assert_eq!(page["sources"][1]["label"], "mine", "{page}");
    assert_eq!(page["sources"][1]["problem"], Value::Null, "{page}");
    let good = host.row("good-model").expect("a row");
    assert_eq!(good["verified"], "SHA-256");
    assert_eq!(good["actions"][0]["steps"], json!(["fetch_files"]));
    host.act("good-model", "fetch_files").expect("installed");
    assert_eq!(
        std::fs::read(host.folder().join("good-model/model.onnx")).expect("the file"),
        WEIGHTS
    );
    assert_eq!(host.row("good-model").expect("a row")["state"], "installed");
}

#[test]
fn a_file_that_is_not_the_one_the_digest_names_is_refused_and_left_nowhere() {
    let host = fixture("tampered");
    let refused = host
        .act("bad-model", "fetch_files")
        .expect_err("a file that does not match");
    eprintln!("{refused:?}");
    let left = walk(&host.folder());
    assert!(
        left.is_empty(),
        "nothing of it stays, not even a part: {left:?}"
    );
    assert_ne!(host.row("bad-model").expect("a row")["state"], "installed");
}

#[test]
fn an_entry_with_no_digest_is_installed_by_the_program_and_never_by_a_download() {
    let host = fixture("plain");
    let plain = host.row("plain-model").expect("a row");
    assert_eq!(plain["verified"], Value::Null);
    assert_eq!(plain["files"], json!([]));
    assert_eq!(
        plain["actions"][0]["steps"],
        json!(["download"]),
        "no fetch_files: there is no file to fetch"
    );
    let done = host.act("plain-model", "download").expect("asked");
    assert_eq!(
        done["note"], "Downloaded 'plain-model' to the local cache.",
        "the program's own words, from its stand-in"
    );
    assert!(walk(&host.folder()).is_empty(), "the host kept no file");
    // The program lists this alias itself, so the page has its row and not a second one of the entry's.
    let page = host.list();
    let ids: Vec<&str> = page["models"]
        .as_array()
        .expect("rows")
        .iter()
        .filter_map(|row| row["id"].as_str())
        .collect();
    assert_eq!(
        ids.iter()
            .filter(|id| id.starts_with("deepseek-r1-14b"))
            .count(),
        1,
        "{ids:?}"
    );
}
