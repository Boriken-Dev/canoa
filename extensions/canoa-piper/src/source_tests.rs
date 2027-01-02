use std::sync::Mutex;

use canoa::content::{
    CatalogGeneratorProvider as _, ContentHost, Digest, GenerateRequest, Listing, Resolved, Stat,
};
use canoa::store::catalog::{MODELS_FORMAT, parse_models};
use coqui_acp_api::ProcessSpawner as _;
use coqui_acp_api::guatiao::Bytes;
use coqui_acp_harness::LocalSpawner;

use super::*;
use crate::STORE_TYPE;
use crate::catalog::{DEFAULT_REPO, default_catalog};

/// The commit the recordings were taken at.
const REVISION: &str = "4a409e3cbfd0a189930b38f127a38e107677e8ac";

/// A trimmed copy of what Hugging Face answered for `voices.json` at [`REVISION`]: three of its voices, as it gave them.
const VOICES: &str = include_str!("../tests/fixtures/voices_4a409e3c.json");

/// What Hugging Face answered for each voice's folder at [`REVISION`], keyed by the folder.
const TREES: &str = include_str!("../tests/fixtures/trees_4a409e3c.json");

fn listing(folder: &str) -> Result<String, ProviderError> {
    let trees: Value = serde_json::from_str(TREES).expect("JSON");
    trees
        .get(folder)
        .map(Value::to_string)
        .ok_or_else(|| ProviderError::new(Status::GUATIAO_ERR_UNSUPPORTED, "no such folder"))
}

/// The two voices whose listings the recordings hold, as the reviewed values below were read for them.
const VOICES_LOOKED_AT: [&str; 2] = ["en_US-ljspeech-medium", "es_MX-claude-high"];

fn default_voices() -> ModelsCatalog {
    let include: Vec<String> = VOICES_LOOKED_AT.map(str::to_owned).to_vec();
    catalog_of(DEFAULT_REPO, REVISION, VOICES, &include, &[], listing).expect("a catalog")
}

fn snapshot() -> String {
    default_voices().to_json()
}

/// What Hugging Face answered for `voices.json` at [`REVISION`], whole: every voice the publisher lists.
const ALL_VOICES: &str = include_str!("../tests/fixtures/voices_all_4a409e3c.json");

/// A folder's listing made from `voices.json`'s own file names, for the voices whose recordings are not kept: a size and a digest
/// that depend only on the name.
fn made_listing(folder: &str) -> Result<String, ProviderError> {
    let all: Value = serde_json::from_str(ALL_VOICES).expect("JSON");
    let mut files = Vec::new();
    for voice in all.as_object().expect("an object").values() {
        for path in voice["files"].as_object().expect("files").keys() {
            if path.rsplit_once('/').is_some_and(|(of, _)| of == folder)
                && (path.ends_with(".onnx") || path.ends_with(".onnx.json"))
            {
                let digest = format!("{:0>64x}", path.len());
                files.push(if path.ends_with(".onnx") {
                    serde_json::json!({"type": "file", "path": path, "size": 100, "oid": "a", "lfs": {"oid": digest}})
                } else {
                    serde_json::json!({"type": "file", "path": path, "size": 10, "oid": "b"})
                });
            }
        }
    }
    Ok(Value::Array(files).to_string())
}

#[test]
fn the_catalog_lists_every_voice_voices_json_holds() {
    let all: Value = serde_json::from_str(ALL_VOICES).expect("JSON");
    let keys: alloc::collections::BTreeSet<&str> = all
        .as_object()
        .expect("an object")
        .keys()
        .map(String::as_str)
        .collect();
    assert!(
        keys.len() > 100,
        "the recording is the whole file: {}",
        keys.len()
    );
    let fields = default_catalog().fields.unwrap_or_else(|| "{}".to_owned());
    let fields: Value = serde_json::from_str(&fields).expect("JSON");
    assert!(
        fields.get("include").is_none(),
        "the default names no voice"
    );
    let made =
        catalog_of(DEFAULT_REPO, REVISION, ALL_VOICES, &[], &[], made_listing).expect("a catalog");
    let ids: alloc::collections::BTreeSet<&str> =
        made.items.iter().map(|item| item.id.as_str()).collect();
    assert_eq!(made.items.len(), ids.len(), "no voice is listed twice");
    assert_eq!(ids, keys, "the voices the catalog lists are the file's");
}

#[test]
fn the_recorded_voices_have_their_reviewed_digests() {
    let catalog = parse_models(&snapshot()).expect("a catalog");
    assert_eq!(catalog.revision.as_deref(), Some(REVISION));
    let ids: Vec<&str> = catalog.items.iter().map(|item| item.id.as_str()).collect();
    assert_eq!(ids, VOICES_LOOKED_AT);
    // The model's SHA-256 and size as reviewed, and the size of its description.
    let golden = [
        (
            "6f52a751e2349abe7a76735eb09dc1875298c77ea2342ffd2fef79ff81b87f22",
            63_531_379_u64,
            4972_u64,
        ),
        (
            "3ef40a71ea63852cd8ab7e6fa7d2ecdcfa67a0b47c9c48e3f10e02ee02083ea0",
            63_122_309,
            4963,
        ),
    ];
    for (item, (sha256, bytes, json_bytes)) in catalog.items.iter().zip(golden) {
        let [model, description] = item.files.as_slice() else {
            panic!("two files: {item:?}");
        };
        assert_eq!(model.file, format!("{}.onnx", item.id));
        assert_eq!(model.check, Some(FileCheck::Sha256(sha256.to_owned())));
        assert_eq!(model.bytes, Some(bytes));
        assert_eq!(description.file, format!("{}.onnx.json", item.id));
        assert_eq!(description.bytes, Some(json_bytes));
        assert!(matches!(description.check, Some(FileCheck::GitBlob(_))));
        assert!(
            description.uri.contains(REVISION) && model.uri.contains(REVISION),
            "both are read at the commit"
        );
        assert_eq!(
            item.license, None,
            "no licence is claimed for a voice whose card was not read"
        );
        assert!(item.verified_with().is_some(), "{}", item.id);
        let language = item.facts[0].1.split(',').next().expect("a language");
        assert_eq!(
            item.tags[0], language,
            "the first tag is the language by name, which the page's chips filter by"
        );
    }
}

#[test]
fn the_default_catalog_registers_a_source_the_host_can_read() {
    let default = default_catalog();
    assert_eq!(default.problem(Some(MODELS_FORMAT)), None);
    assert_eq!(
        default.pin, None,
        "it follows the repository's default branch"
    );
    assert_eq!(default.snapshot, None, "no list is shipped");
    assert_eq!(default.generator.as_deref(), Some(SOURCE));
    assert_eq!(default.source.as_deref(), Some("hf://rhasspy/piper-voices"));
    let info = PiperVoices.describe().expect("described");
    assert_eq!(info.problem(), None);
    assert!(info.serves(STORE_TYPE) && !info.serves("whisper"));
}

#[test]
fn languages_and_patterns_choose_voices_and_a_wider_entry_lists_every_one_of_the_file() {
    let all = catalog_of(DEFAULT_REPO, REVISION, VOICES, &[], &[], listing).expect("a catalog");
    assert_eq!(all.items.len(), 3);
    let spanish = catalog_of(
        DEFAULT_REPO,
        REVISION,
        VOICES,
        &[],
        &["es".to_owned()],
        listing,
    )
    .expect("a catalog");
    let ids: Vec<&str> = spanish.items.iter().map(|item| item.id.as_str()).collect();
    assert_eq!(ids, ["es_MX-claude-high"]);
    let english = catalog_of(
        DEFAULT_REPO,
        REVISION,
        VOICES,
        &["en_GB-*".to_owned(), "en_US-*".to_owned()],
        &[],
        listing,
    )
    .expect("a catalog");
    let ids: Vec<&str> = english.items.iter().map(|item| item.id.as_str()).collect();
    assert_eq!(
        ids,
        ["en_GB-alan-low", "en_US-ljspeech-medium"],
        "the order of the patterns"
    );
    assert!(
        english.items[0].license.is_none(),
        "no licence is claimed for a voice whose card was not read"
    );
}

#[test]
fn a_voice_the_listing_lacks_digests_for_is_refused() {
    let nothing = catalog_of(
        DEFAULT_REPO,
        REVISION,
        VOICES,
        &["nothing-*".to_owned()],
        &[],
        listing,
    );
    assert!(nothing.is_err_and(|why| why.contains("no voice")));
    let plain = |_: &str| {
        Ok(r#"[{"type":"file","path":"es/es_MX/claude/high/es_MX-claude-high.onnx","size":5,"oid":"1799"}]"#.to_owned())
    };
    let refused = catalog_of(
        DEFAULT_REPO,
        REVISION,
        VOICES,
        &["es_*".to_owned()],
        &[],
        plain,
    );
    assert!(refused.is_err_and(|why| why.contains("no SHA-256")));
    assert!(
        catalog_of(DEFAULT_REPO, REVISION, "[]", &[], &[], listing).is_err(),
        "voices.json is an object"
    );
}

/// A Hugging Face content host that answers from the recordings and notes what it was asked.
struct Recorded {
    asked: Mutex<Vec<String>>,
}

impl Recorded {
    fn record(&self, what: &str, uri: &str) {
        self.asked
            .lock()
            .expect("lock")
            .push(format!("{what}:{uri}"));
    }

    fn path_of(uri: &str) -> Result<(&str, Option<&str>), ProviderError> {
        let (bare, query) = uri
            .split_once('?')
            .map_or((uri, None), |(b, q)| (b, Some(q)));
        let path = bare
            .strip_prefix("hf://rhasspy/piper-voices")
            .map(|rest| rest.trim_start_matches('/'))
            .ok_or_else(|| bad(format!("no such repository: {uri}")))?;
        let reference = query.and_then(|q| q.strip_prefix("ref="));
        Ok((path, reference))
    }

    fn entry_of(path: &str) -> Result<Value, ProviderError> {
        let (folder, _) = path
            .rsplit_once('/')
            .ok_or_else(|| bad(format!("{path} is not in a folder")))?;
        let text = listing(folder)?;
        let tree: Value = serde_json::from_str(&text).expect("JSON");
        tree.as_array()
            .expect("array")
            .iter()
            .find(|each| each["path"].as_str() == Some(path))
            .cloned()
            .ok_or_else(|| bad(format!("{path} is not in {folder}")))
    }
}

impl ContentHost for Recorded {
    fn stat(&self, uri: &str) -> Result<Stat, ProviderError> {
        self.record("stat", uri);
        let (path, _) = Self::path_of(uri)?;
        let entry = Self::entry_of(path)?;
        let mut stat = Stat::file();
        if let Some(size) = entry["size"].as_u64() {
            stat = stat.sized(size);
        }
        if let Some(sha256) = entry.pointer("/lfs/oid").and_then(Value::as_str) {
            stat.digests
                .push(Digest::published("sha256", sha256.to_ascii_lowercase()));
        } else if let Some(oid) = entry["oid"].as_str() {
            stat.digests
                .push(Digest::published("git_blob", oid.to_ascii_lowercase()));
        }
        Ok(stat)
    }

    fn list(&self, uri: &str, _max_entries: u32) -> Result<Listing, ProviderError> {
        self.record("list", uri);
        Err(ProviderError::new(
            Status::GUATIAO_ERR_UNSUPPORTED,
            "not used",
        ))
    }

    fn open_text(&self, uri: &str, _max_bytes: u64) -> Result<String, ProviderError> {
        self.record("open_text", uri);
        let (path, _) = Self::path_of(uri)?;
        if path == "voices.json" {
            return Ok(VOICES.to_owned());
        }
        Err(bad(format!("no such file: {uri}")))
    }

    fn open_json(&self, uri: &str, max_bytes: u64) -> Result<String, ProviderError> {
        self.open_text(uri, max_bytes)
    }

    fn open_bytes(&self, uri: &str, _max_bytes: u64) -> Result<Bytes, ProviderError> {
        self.record("open_bytes", uri);
        let (path, _) = Self::path_of(uri)?;
        let _ = Self::entry_of(path)?;
        Ok(Bytes(format!(r#"{{"file":{path:?}}}"#).into_bytes()))
    }

    fn resolve(&self, uri: &str) -> Result<Resolved, ProviderError> {
        self.record("resolve", uri);
        let (path, reference) = Self::path_of(uri)?;
        if !path.is_empty() {
            return Err(bad(format!("unexpected path in resolve: {uri}")));
        }
        let rev = reference.filter(|rev| *rev != "main").unwrap_or(REVISION);
        Ok(Resolved::new(
            format!("hf://{DEFAULT_REPO}?ref={rev}"),
            rev,
            true,
        ))
    }

    fn child(&self, base: &str, name: &str) -> Result<String, ProviderError> {
        guamo::Uri::parse(base)
            .and_then(|uri| uri.child(name))
            .map(|uri| uri.as_str().to_owned())
            .map_err(bad)
    }
}

fn generate(mut request: GenerateRequest) -> (Result<String, ProviderError>, Vec<String>) {
    let host = alloc::sync::Arc::new(Recorded {
        asked: Mutex::new(Vec::new()),
    });
    if request.source.is_none() {
        request.source = Some(format!("hf://{DEFAULT_REPO}"));
    }
    let answer = PiperVoices.generate(
        request,
        LocalSpawner::new().into_object(),
        Forward(alloc::sync::Arc::clone(&host)).into_object(),
        &canoa::reach::NoReach,
    );
    let asked = host.asked.lock().expect("lock").clone();
    (answer, asked)
}

/// The recorded Hugging Face, shared with the test that reads what it was asked.
struct Forward(alloc::sync::Arc<Recorded>);

impl ContentHost for Forward {
    fn stat(&self, uri: &str) -> Result<Stat, ProviderError> {
        self.0.stat(uri)
    }

    fn list(&self, uri: &str, max_entries: u32) -> Result<Listing, ProviderError> {
        self.0.list(uri, max_entries)
    }

    fn open_text(&self, uri: &str, max_bytes: u64) -> Result<String, ProviderError> {
        self.0.open_text(uri, max_bytes)
    }

    fn open_json(&self, uri: &str, max_bytes: u64) -> Result<String, ProviderError> {
        self.0.open_json(uri, max_bytes)
    }

    fn open_bytes(&self, uri: &str, max_bytes: u64) -> Result<Bytes, ProviderError> {
        self.0.open_bytes(uri, max_bytes)
    }

    fn resolve(&self, uri: &str) -> Result<Resolved, ProviderError> {
        self.0.resolve(uri)
    }

    fn child(&self, base: &str, name: &str) -> Result<String, ProviderError> {
        self.0.child(base, name)
    }
}

#[test]
fn the_source_reads_the_commit_it_is_pinned_at_and_answers_the_catalog() {
    let mut request = GenerateRequest::new("piper", "rhasspy", default_catalog().source, "{}");
    request.pin = Some(REVISION.to_owned());
    let (answer, asked) = generate(request);
    let made = parse_models(&answer.expect("a catalog")).expect("a document");
    assert_eq!(made.items.len(), 3, "every voice the recording holds");
    assert!(
        asked[0] == format!("resolve:hf://{DEFAULT_REPO}?ref={REVISION}"),
        "{asked:?}"
    );
    for item in &made.items {
        assert!(item.files[1].derived, "description digest is derived");
        assert!(matches!(item.files[1].check, Some(FileCheck::Sha256(_))));
        assert!(item.files[1].uri.contains(REVISION));
    }
}

#[test]
fn a_source_that_follows_a_branch_reads_the_commit_it_is_at_now() {
    let (answer, asked) = generate(GenerateRequest::new(
        "piper",
        "mine",
        Some(format!("hf://{DEFAULT_REPO}")),
        r#"{"include":["es_MX-claude-high"]}"#,
    ));
    let catalog = parse_models(&answer.expect("a catalog")).expect("a document");
    assert_eq!(catalog.revision.as_deref(), Some(REVISION));
    assert_eq!(asked[0], format!("resolve:hf://{DEFAULT_REPO}"));
    assert_eq!(
        asked[1],
        format!("open_text:hf://{DEFAULT_REPO}/voices.json?ref={REVISION}")
    );
}

#[test]
fn fields_of_the_wrong_type_are_refused_naming_the_member() {
    let (answer, asked) = generate(GenerateRequest::new(
        "piper",
        "rhasspy",
        default_catalog().source,
        r#"{"languages":"en"}"#,
    ));
    let why = answer.expect_err("fields").to_string();
    assert!(
        why.contains("languages") && why.contains("rhasspy"),
        "{why}"
    );
    assert!(asked.is_empty(), "nothing was read: {asked:?}");
}

#[test]
fn a_source_that_is_not_hf_is_refused() {
    let (answer, _) = generate(GenerateRequest::new(
        "piper",
        "mine",
        Some("https://example.org/voices.json".to_owned()),
        "{}",
    ));
    assert!(answer.is_err_and(|why| why.to_string().contains("Hugging Face")));
}

/// The real Hugging Face, through `curl`.
struct Live;

fn curl(url: &str) -> Vec<u8> {
    let out = std::process::Command::new("curl")
        .args(["-sfL", "--retry", "2", url])
        .output()
        .expect("curl runs");
    assert!(out.status.success(), "{url} could not be fetched");
    out.stdout
}

impl ContentHost for Live {
    fn stat(&self, uri: &str) -> Result<Stat, ProviderError> {
        let (path, rev) = Recorded::path_of(uri)?;
        let rev = rev.unwrap_or("main");
        let (folder, _) = path.rsplit_once('/').unwrap_or(("", path));
        let url = format!("{HUGGING_FACE}api/models/{DEFAULT_REPO}/tree/{rev}/{folder}");
        let tree: Value = serde_json::from_slice(&curl(&url)).expect("JSON");
        let entry = tree
            .as_array()
            .and_then(|rows| rows.iter().find(|row| row["path"].as_str() == Some(path)))
            .ok_or_else(|| bad(format!("{path} not found")))?;
        let mut stat = Stat::file();
        if let Some(size) = entry["size"].as_u64() {
            stat = stat.sized(size);
        }
        if let Some(sha256) = entry.pointer("/lfs/oid").and_then(Value::as_str) {
            stat.digests
                .push(Digest::published("sha256", sha256.to_ascii_lowercase()));
        }
        Ok(stat)
    }

    fn list(&self, _uri: &str, _max_entries: u32) -> Result<Listing, ProviderError> {
        Err(ProviderError::new(
            Status::GUATIAO_ERR_UNSUPPORTED,
            "not used",
        ))
    }

    fn open_text(&self, uri: &str, _max_bytes: u64) -> Result<String, ProviderError> {
        let (path, rev) = Recorded::path_of(uri)?;
        let rev = rev.unwrap_or("main");
        let url = format!("{HUGGING_FACE}{DEFAULT_REPO}/raw/{rev}/{path}");
        Ok(String::from_utf8_lossy(&curl(&url)).into_owned())
    }

    fn open_json(&self, uri: &str, max_bytes: u64) -> Result<String, ProviderError> {
        self.open_text(uri, max_bytes)
    }

    fn open_bytes(&self, uri: &str, _max_bytes: u64) -> Result<Bytes, ProviderError> {
        let (path, rev) = Recorded::path_of(uri)?;
        let rev = rev.unwrap_or("main");
        let url = format!("{HUGGING_FACE}{DEFAULT_REPO}/raw/{rev}/{path}");
        Ok(Bytes(curl(&url)))
    }

    fn resolve(&self, uri: &str) -> Result<Resolved, ProviderError> {
        let (_, rev) = Recorded::path_of(uri)?;
        let rev = rev.unwrap_or("main");
        Ok(Resolved::new(
            format!("hf://{DEFAULT_REPO}?ref={rev}"),
            rev,
            true,
        ))
    }

    fn child(&self, base: &str, name: &str) -> Result<String, ProviderError> {
        guamo::Uri::parse(base)
            .and_then(|uri| uri.child(name))
            .map(|uri| uri.as_str().to_owned())
            .map_err(bad)
    }
}

#[test]
#[ignore = "reaches huggingface.co"]
fn the_real_descriptions_at_the_pinned_commit_match_the_recorded_sha256_digests() {
    let fields = serde_json::json!({"include": VOICES_LOOKED_AT}).to_string();
    let mut request = GenerateRequest::new(
        "piper",
        "rhasspy",
        Some(format!("hf://{DEFAULT_REPO}")),
        fields,
    );
    request.pin = Some(REVISION.to_owned());
    let answer = PiperVoices
        .generate(
            request,
            LocalSpawner::new().into_object(),
            Live.into_object(),
            &canoa::reach::NoReach,
        )
        .expect("a catalog");
    let catalog = parse_models(&answer).expect("a document");
    let golden = [
        "141d612cc0a95ed7efc1ca936b845c2364967f2e9217c5dbfcf69fc4d6c65860",
        "1afc81f703c0e4cb3b4d7c0dca096b8b54a98806807f0170cf5eb5557723c12d",
    ];
    for (item, sha256) in catalog.items.iter().zip(golden) {
        let file = &item.files[1];
        assert_eq!(Some(FileCheck::Sha256(sha256.to_owned())), file.check);
        assert!(file.derived);
    }
}

#[test]
fn every_fact_label_of_a_voice_has_a_spanish_word() {
    let mut missing = Vec::new();
    for item in &default_voices().items {
        for (label, _) in &item.facts {
            if !crate::SPANISH.iter().any(|(english, _)| english == label) {
                missing.push(label.clone());
            }
        }
    }
    assert!(missing.is_empty(), "no Spanish word for {missing:?}");
}
