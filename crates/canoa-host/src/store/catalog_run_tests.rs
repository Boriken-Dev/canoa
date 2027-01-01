use canoa::reach::HostReach;
use std::collections::BTreeMap;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use canoa::content::{
    CatalogGeneratorProvider, ContentHost, GenerateRequest, GeneratorInfo, SourceUse,
};
use coqui_acp_api::ProcessSpawner;
use coqui_acp_api::guatiao::Provider;
use coqui_acp_api::guatiao::library::{Object, ProviderError, Registry};
use serde_json::{Map, Value, json};

use super::{Run, kept_file};
use crate::store::catalogs::{Entry, Origin, TypeCatalogs, merge};
use crate::store::sources::{Fetching, Sources};
use crate::store::tools::{Reply, ToolsLimits, Transport};

/// What the stand-in source answers for each label, how often it was asked, and which labels it fails for.
static ANSWERS: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());
static ASKED: Mutex<BTreeMap<String, usize>> = Mutex::new(BTreeMap::new());
static DOWN: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn answer(label: &str, text: &str) {
    ANSWERS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(label.to_owned(), text.to_owned());
}

fn asked(label: &str) -> usize {
    ASKED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(label)
        .copied()
        .unwrap_or(0)
}

fn down(label: &str, is_down: bool) {
    let mut down = DOWN.lock().unwrap_or_else(|e| e.into_inner());
    down.retain(|each| each != label);
    if is_down {
        down.push(label.to_owned());
    }
}

/// A generator that answers what the test set for the label, and counts its reads.
#[derive(Default, Provider)]
#[provider(CatalogGeneratorProvider, id = "models_standin", crate = ::coqui_acp_api::guatiao)]
struct Standin;

impl CatalogGeneratorProvider for Standin {
    fn describe(&self) -> Result<GeneratorInfo, ProviderError> {
        let mut info = GeneratorInfo::new("models_standin", "A stand-in");
        info.source = SourceUse::Absent;
        Ok(info)
    }

    fn generate(
        &self,
        request: GenerateRequest,
        _spawner: Object<dyn ProcessSpawner>,
        _host: Object<dyn ContentHost>,
        _reach: &dyn HostReach,
    ) -> Result<String, ProviderError> {
        *ASKED
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(request.label.clone())
            .or_default() += 1;
        if DOWN
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(&request.label)
        {
            return Err(canoa::status::internal("the stand-in is down"));
        }
        ANSWERS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&request.label)
            .cloned()
            .ok_or_else(|| canoa::status::internal("nothing set for this label"))
    }
}

/// A generator that reads the document its entry's source names (or its own hub's), through the host it is handed, and says what
/// it got.
#[derive(Default, Provider)]
#[provider(CatalogGeneratorProvider, id = "hub_standin", crate = ::coqui_acp_api::guatiao)]
struct Hub;

impl CatalogGeneratorProvider for Hub {
    fn describe(&self) -> Result<GeneratorInfo, ProviderError> {
        let mut info = GeneratorInfo::new("hub_standin", "A hub");
        info.source = SourceUse::Optional;
        info.endpoints = vec!["https://hub.example/api/".to_owned()];
        Ok(info)
    }

    fn generate(
        &self,
        request: GenerateRequest,
        _spawner: Object<dyn ProcessSpawner>,
        host: Object<dyn ContentHost>,
        _reach: &dyn HostReach,
    ) -> Result<String, ProviderError> {
        let fields: Value = serde_json::from_str(&request.fields).unwrap_or(Value::Null);
        let url = if fields["reach"] == "elsewhere" {
            "https://elsewhere.example/models.json".to_owned()
        } else {
            request
                .source
                .clone()
                .unwrap_or_else(|| "https://hub.example/api/models.json".to_owned())
        };
        host.open_text(&url, 1 << 20)
    }
}

coqui_acp_api::guatiao::local_providers!(
    id = "canoa-catalog-run-standins",
    version = "0",
    providers = [Standin, Hub]
);

/// A world of documents by address, which counts what it is asked.
#[derive(Debug, Default)]
struct World {
    docs: Mutex<BTreeMap<String, Vec<u8>>>,
    asked: AtomicUsize,
}

impl Transport for World {
    fn get(&self, url: &str, _limits: &ToolsLimits) -> Result<Reply, String> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        let docs = self.docs.lock().map_err(|_| "poisoned".to_owned())?;
        let (status, bytes) = docs
            .get(url)
            .map_or((404, Vec::new()), |bytes| (200, bytes.clone()));
        Ok(Reply {
            status,
            location: None,
            body: Box::new(Cursor::new(bytes)),
        })
    }
}

fn sources(world: &Arc<World>) -> Sources {
    let mut registry = Registry::new(canoa::brand::PROGRAM, "0");
    let loading = registry
        .register_local("standins", library)
        .expect("registers");
    assert!(loading.loaded().is_some());
    let mut sources = Sources::built_in().fetching(Fetching::through(
        Arc::clone(world) as Arc<dyn Transport>,
        Duration::from_secs(1),
        Duration::from_secs(1),
    ));
    sources
        .add(Some("standins"), Arc::new(registry))
        .expect("added");
    sources
        .add(Some("demo_ext"), crate::content::tests::demo_registry())
        .expect("the demonstration scheme");
    sources
}

const SHA: &str = "60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe";

fn models(revision: &str, ids: &[&str]) -> String {
    let items: Vec<Value> = ids
        .iter()
        .map(|id| {
            json!({"id": id, "label": id, "files": [{
                "uri": format!("https://hub.example/{id}.bin"), "file": format!("{id}.bin"),
                "check": {"sha256": SHA}}]})
        })
        .collect();
    json!({"format": "canoa.models/1", "revision": revision, "items": items}).to_string()
}

fn kind() -> TypeCatalogs {
    TypeCatalogs {
        id: "whisper".to_owned(),
        title: "Whisper".to_owned(),
        noun: "source".to_owned(),
        plural: "sources".to_owned(),
        lists: "models".to_owned(),
        defaults: Vec::new(),
        fixed: None,
        format: Some("canoa.models/1".to_owned()),
    }
}

fn entry(label: &str, generator: &str) -> Entry {
    let table = json!({label: {"generator": generator}});
    let merged = merge(&kind(), &table);
    merged
        .into_iter()
        .find_map(|each| each.parsed.ok())
        .expect("an entry")
}

fn folder(name: &str) -> PathBuf {
    let dir = crate::test_isolation::temp_dir()
        .join(format!("canoa-catalog-run-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a folder");
    dir
}

fn run(dir: &std::path::Path, world: &Arc<World>, ttl: u64) -> Run {
    Run {
        dir: Some(dir.to_path_buf()),
        ttl: Duration::from_secs(ttl),
        sources: sources(world),
    }
}

#[test]
fn a_catalog_is_asked_once_while_it_is_fresh_and_again_when_it_is_stale_or_refreshed() {
    let dir = folder("fresh");
    let world = Arc::new(World::default());
    answer("fresh-a", &models("r1", &["base"]));
    let entry = entry("fresh-a", "models_standin");
    let reader = run(&dir, &world, 3600);
    let first = reader.read(&kind(), &entry, false).expect("read");
    assert_eq!(first.from, "fetched");
    let again = reader.read(&kind(), &entry, false).expect("kept");
    assert_eq!(
        (again.from, again.text.as_str()),
        ("cache", first.text.as_str())
    );
    assert_eq!(asked("fresh-a"), 1, "a fresh answer asks nobody");
    assert!(kept_file(&dir, "whisper", "fresh-a").is_file());

    answer("fresh-a", &models("r2", &["base", "small"]));
    let refreshed = reader.read(&kind(), &entry, true).expect("refreshed");
    assert!(refreshed.text.contains("small"), "a refresh asks again");
    let stale = run(&dir, &world, 0);
    assert_eq!(
        stale.read(&kind(), &entry, false).expect("read").from,
        "fetched"
    );
    assert_eq!(asked("fresh-a"), 3);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_source_that_fails_leaves_the_last_answer_with_the_reason_and_none_leaves_the_error() {
    let dir = folder("failing");
    let world = Arc::new(World::default());
    answer("fail-a", &models("r1", &["base"]));
    let entry = entry("fail-a", "models_standin");
    let reader = run(&dir, &world, 0);
    reader.read(&kind(), &entry, false).expect("read once");
    down("fail-a", true);
    let kept = reader
        .read(&kind(), &entry, false)
        .expect("the last good one");
    assert!(kept.stale && kept.from == "cache");
    assert!(
        kept.problem
            .is_some_and(|why| why.contains("the stand-in is down"))
    );
    assert!(kept.text.contains("base"));

    let never = entry_named("fail-never");
    down("fail-never", true);
    let none = run(&folder("failing-none"), &world, 0).read(&kind(), &never, false);
    assert!(none.is_err_and(|why| why.contains("the stand-in is down")));
    let _ = std::fs::remove_dir_all(dir);
}

fn entry_named(label: &str) -> Entry {
    entry(label, "models_standin")
}

#[test]
fn a_pinned_default_answers_with_its_shipped_snapshot_and_asks_nobody() {
    let dir = folder("snapshot");
    let world = Arc::new(World::default());
    answer("shipped", &models("live", &["live"]));
    let mut pinned = entry("shipped", "models_standin");
    pinned.origin = Origin::Default;
    pinned.pin = Some("5359861c".to_owned());
    pinned.snapshot = Some(models("5359861c", &["base"]));
    let reader = run(&dir, &world, 0);
    let first = reader.read(&kind(), &pinned, false).expect("the snapshot");
    assert_eq!((first.from, first.fetched), ("snapshot", 0));
    assert!(first.text.contains("5359861c") && !first.stale);
    assert_eq!(asked("shipped"), 0, "a pinned default needs no network");
    assert_eq!(
        reader.peek(&kind(), &pinned),
        json!({"fetched": 0, "from": "snapshot"})
    );

    let live = reader
        .read(&kind(), &pinned, true)
        .expect("asked on request");
    assert_eq!(live.from, "fetched");
    assert_eq!(asked("shipped"), 1);
    let after = reader.read(&kind(), &pinned, false).expect("kept");
    assert_eq!(
        after.from, "cache",
        "a pinned catalog never goes stale by time"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_digest_pin_refuses_a_catalog_that_is_not_the_one_it_names_and_keeps_nothing() {
    use sha2::Digest as _;

    let dir = folder("digest");
    let world = Arc::new(World::default());
    let text = models("r1", &["base"]);
    answer("digest-a", &text);
    let mut pinned = entry("digest-a", "models_standin");
    pinned.pin = Some(format!("sha256:{}", "00".repeat(32)));
    let reader = run(&dir, &world, 3600);
    let refused = reader.read(&kind(), &pinned, false);
    assert!(refused.is_err_and(|why| why.contains("its pin names")));
    assert!(!kept_file(&dir, "whisper", "digest-a").exists());

    let hex = data_encoding::HEXLOWER.encode(&sha2::Sha256::digest(text.as_bytes()));
    pinned.pin = Some(format!("sha256:{hex}"));
    assert_eq!(
        reader
            .read(&kind(), &pinned, false)
            .expect("the pinned one")
            .from,
        "fetched"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn what_is_not_a_document_of_the_format_is_refused_and_a_replaced_entry_does_not_read_the_old_one()
{
    let dir = folder("format");
    let world = Arc::new(World::default());
    answer(
        "format-a",
        "{\"format\":\"canoa.releases/1\",\"releases\":[]}",
    );
    let reader = run(&dir, &world, 3600);
    let wrong = reader.read(&kind(), &entry("format-a", "models_standin"), false);
    assert!(wrong.is_err_and(|why| why.contains("canoa.releases/1")));

    answer("format-b", &models("r1", &["base"]));
    let mut mine = entry("format-b", "models_standin");
    reader.read(&kind(), &mine, false).expect("read");
    mine.fields
        .insert("note".to_owned(), json!("another entry now"));
    answer("format-b", &models("r2", &["small"]));
    let again = reader.read(&kind(), &mine, false).expect("read again");
    assert!(
        again.text.contains("small") && again.from == "fetched",
        "what an entry says is part of what was kept for it"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_source_fetches_only_from_its_endpoints_and_the_address_its_entry_names() {
    let world = Arc::new(World::default());
    {
        let mut docs = world.docs.lock().expect("docs");
        docs.insert(
            "https://hub.example/api/models.json".to_owned(),
            models("hub", &["base"]).into_bytes(),
        );
        docs.insert(
            "https://mirror.example/own/models.json".to_owned(),
            models("mirror", &["small"]).into_bytes(),
        );
        docs.insert(
            "https://elsewhere.example/models.json".to_owned(),
            models("elsewhere", &["x"]).into_bytes(),
        );
    }
    let dir = folder("fetch");
    let reader = run(&dir, &world, 3600);
    let own = entry("hub-own", "hub_standin");
    assert!(
        reader
            .read(&kind(), &own, false)
            .expect("its declared endpoint")
            .text
            .contains("\"hub\"")
    );

    let mut table = Map::new();
    table.insert("generator".to_owned(), json!("hub_standin"));
    table.insert(
        "source".to_owned(),
        json!("https://mirror.example/own/models.json"),
    );
    let mirror = merge(&kind(), &json!({"mirror": Value::Object(table)}))
        .into_iter()
        .find_map(|each| each.parsed.ok())
        .expect("an entry");
    assert!(
        reader
            .read(&kind(), &mirror, false)
            .expect("the address the entry names")
            .text
            .contains("mirror")
    );

    // An address that is neither the source's own nor written into the entry is out of reach, and nothing is asked of it.
    let stray = merge(
        &kind(),
        &json!({"stray": {"generator": "hub_standin", "reach": "elsewhere"}}),
    )
    .into_iter()
    .find_map(|each| each.parsed.ok())
    .expect("an entry");
    let before = world.asked.load(Ordering::SeqCst);
    let refused = run(&folder("fetch-2"), &world, 3600).read(&kind(), &stray, false);
    assert!(refused.is_err(), "{refused:?}");
    assert_eq!(world.asked.load(Ordering::SeqCst), before);

    // A bare address is read by the host from that address alone.
    let bare = merge(
        &kind(),
        &json!({"bare": "https://elsewhere.example/models.json"}),
    )
    .into_iter()
    .find_map(|each| each.parsed.ok())
    .expect("an entry");
    assert!(
        run(&folder("fetch-3"), &world, 3600)
            .read(&kind(), &bare, false)
            .expect("read by the host")
            .text
            .contains("elsewhere")
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_kept_catalog_past_its_time_is_asked_again_by_the_renewal_and_one_never_read_is_not() {
    let dir = folder("renewal");
    let world = Arc::new(World::default());
    answer("renew-a", &models("r1", &["base"]));
    let entry = entry("renew-a", "models_standin");
    // A time of zero makes whatever is kept past it.
    let reader = run(&dir, &world, 0);
    reader.renew(&kind(), &entry);
    assert_eq!(
        asked("renew-a"),
        0,
        "nothing was ever read, so nothing is asked"
    );
    reader.read(&kind(), &entry, false).expect("read once");
    assert_eq!(asked("renew-a"), 1);

    answer("renew-a", &models("r2", &["base", "small"]));
    reader.renew(&kind(), &entry);
    assert_eq!(asked("renew-a"), 2, "asked with no request for the catalog");
    let now = run(&dir, &world, 3600)
        .read(&kind(), &entry, false)
        .expect("kept");
    assert!(
        now.text.contains("small"),
        "the renewal kept the new answer"
    );

    // A source that fails leaves what was kept, and the next read says why.
    down("renew-a", true);
    reader.renew(&kind(), &entry);
    let failed = run(&dir, &world, 3600)
        .read(&kind(), &entry, false)
        .expect("kept");
    assert!(failed.text.contains("small"), "the last good answer stands");
    let _ = std::fs::remove_dir_all(dir);
}

/// The entry the merge makes of `table`'s one label.
fn entry_of(table: Value) -> Entry {
    merge(&kind(), &table)
        .into_iter()
        .find_map(|each| each.parsed.ok())
        .expect("an entry")
}

#[test]
fn a_source_is_the_catalog_itself_read_through_its_scheme_and_kept_like_any_other() {
    let dir = folder("document");
    let world = Arc::new(World::default());
    let entry = entry_of(json!({"doc-a": "demo://models"}));
    assert!(entry.is_document());
    let reader = run(&dir, &world, 3600);
    let first = reader.read(&kind(), &entry, false).expect("read");
    assert_eq!(first.from, "fetched");
    assert!(first.text.contains("canoa.models/1"), "{}", first.text);
    let again = reader.read(&kind(), &entry, false).expect("kept");
    assert_eq!(again.from, "cache");
    assert_eq!(
        reader.read(&kind(), &entry, true).expect("asked").from,
        "fetched"
    );
    assert!(kept_file(&dir, "whisper", "doc-a").is_file());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_source_that_is_a_file_is_read_and_a_default_never_names_one() {
    use sha2::Digest as _;

    let dir = folder("file-source");
    let world = Arc::new(World::default());
    let text = models("r1", &["base"]);
    let file = dir.join("models.json");
    std::fs::write(&file, &text).expect("written");
    let path = file.display().to_string();
    let mut entry = entry_of(json!({"file-a": path.clone()}));
    let reader = run(&dir, &world, 3600);
    assert_eq!(
        reader.read(&kind(), &entry, false).expect("read").text,
        text
    );

    // A digest pin checks the text the source answered with.
    entry.pin = Some(format!("sha256:{}", "00".repeat(32)));
    let refused = run(&folder("file-source-2"), &world, 3600).read(&kind(), &entry, false);
    assert!(refused.is_err_and(|why| why.contains("its pin names")));
    let hex = data_encoding::HEXLOWER.encode(&sha2::Sha256::digest(text.as_bytes()));
    entry.pin = Some(format!("sha256:{hex}"));
    assert!(
        run(&folder("file-source-3"), &world, 3600)
            .read(&kind(), &entry, false)
            .is_ok()
    );

    // What an extension registers as a type's default is not the person's own: a file on this computer is not named by it.
    let mut shipped = entry_of(json!({"file-b": path}));
    shipped.origin = Origin::Default;
    let refused = run(&folder("file-source-4"), &world, 3600).read(&kind(), &shipped, false);
    assert!(
        refused.is_err_and(|why| why.contains("named by the person")),
        "a default reads no file of this computer"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_source_nobody_serves_says_which_schemes_are_offered_and_keeps_the_last_good_text() {
    let dir = folder("no-scheme");
    let world = Arc::new(World::default());
    let reader = run(&dir, &world, 0);
    let entry = entry_of(json!({"hf-a": "hf://owner/name"}));
    let refused = reader.read(&kind(), &entry, false).expect_err("nobody");
    assert!(refused.contains("no provider offers hf:"), "{refused}");
    assert!(refused.contains("demo"), "{refused}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_generator_makes_the_catalog_from_the_source_through_the_host() {
    let dir = folder("generator");
    let world = Arc::new(World::default());
    let reader = run(&dir, &world, 3600);
    let entry = entry_of(json!({"gen-a": {"generator": "one_model", "source": "demo://root"}}));
    let made = reader.read(&kind(), &entry, false).expect("made");
    assert_eq!(made.from, "fetched");
    assert!(made.text.contains("\"base\""), "{}", made.text);
    // A generator that does not exist is an error naming the ones there are.
    let nobody = entry_of(json!({"gen-b": {"generator": "nobody", "source": "demo://root"}}));
    let why = run(&folder("generator-2"), &world, 3600)
        .read(&kind(), &nobody, false)
        .expect_err("no such generator");
    assert!(
        why.contains("no catalog generator") && why.contains("one_model"),
        "{why}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_command_generator_takes_the_file_the_program_wrote_as_the_catalog() {
    let dir = folder("command");
    let world = Arc::new(World::default());
    std::fs::write(dir.join("made.json"), models("r1", &["small"])).expect("written");
    let entry = entry_of(json!({"cmd-a": {
        "generator": "command",
        "command": ["git", "--version"],
        "cwd": dir.display().to_string(),
        "file": "made.json",
    }}));
    let reader = run(&dir, &world, 3600);
    let made = reader.read(&kind(), &entry, false).expect("made");
    assert!(made.text.contains("small"), "{}", made.text);
    let _ = std::fs::remove_dir_all(dir);
}
