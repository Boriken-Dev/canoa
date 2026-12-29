//! The index of every catalog this host lists: one normalized entry per overlay and skill, kept on disk under the host's own
//! home and answered from there while it is fresh. Nothing from a source runs; a source is read out of git's object store.
//!
//! A source is fetched at most once per refresh. A fresh index answers with no process started; one past its time answers at once
//! as `refreshing` and is refreshed in the background, first by asking the remote which commit the ref names and fetching only
//! when it moved. `stale` means the last refresh failed, and `problem` says why.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "files, threads and clocks are std's"
)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use coqui_aos::{OverlayTree, Settings, valid_overlay_name};
use serde_json::{Value, json};

use crate::content::tree::{TreeSource, aos_to_uri};
use crate::control::Overlays;
use crate::control::index_rows::{
    Carries, CatalogEntry, CatalogSourceRow, ExtensionFacts, FailedSourceRow, Icon, Origin,
    SourceRow,
};
use crate::control::overlay_rows::{CatalogReadParams, FetchParams};
use crate::profile::OverlaySource;

/// How long an index answers without asking anyone, unless `[host.store] index_ttl` says otherwise.
pub const DEFAULT_TTL: Duration = Duration::from_secs(5 * 60);
/// What the cached icons may take in all, unless `[host.store] index_cache_bytes` says otherwise.
pub const DEFAULT_CACHE_BYTES: u64 = 64 * 1024 * 1024;
/// The form of `index.json`; it is part of the folder name, so a reader never meets a form it does not know.
const SCHEMA: u32 = 1;
/// The most entries of one catalog the index keeps.
const MAX_ENTRIES: usize = 2000;
/// The largest catalog file read.
const CATALOG_BYTES: u64 = 4 * 1024 * 1024;
/// The largest manifest read for an entry's contents.
const MANIFEST_BYTES: u64 = 256 * 1024;
/// The paths one read asks for, so that one answer stays within what a read carries.
const MANIFEST_CHUNK: usize = 32;
const ICON_CHUNK: usize = 16;

/// A catalog the host's canoa.cfg lists: a git source whose `#path` names the catalog file, or a directory of overlays.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CatalogSource {
    pub(crate) label: String,
    /// The source as canoa.cfg writes it.
    pub(crate) spec: String,
    pub(crate) repo: String,
    pub(crate) reference: String,
    pub(crate) path: String,
    /// Whether the file is an extensions catalog (`[store.extensions.catalogs]`) and not an overlay catalog
    /// (`[store.overlays.catalogs]`).
    pub(crate) extensions: bool,
    /// The `catalog_generator` that makes it from `source`, when the entry names one.
    pub(crate) generator: Option<String>,
    /// What the generator's form holds, `source` among it.
    pub(crate) fields: serde_json::Map<String, Value>,
}

impl CatalogSource {
    /// The key this source is kept under in the index: an extensions catalog's has a `:`, which no overlay catalog's label (a
    /// valid overlay name) holds, so the two never share a slot.
    fn kept(&self) -> String {
        if self.extensions {
            format!("extensions:{}", self.label)
        } else {
            self.label.clone()
        }
    }

    /// The folder of the source's index under `<home>/cache/store`; the prefix differs, so no label of one kind names the other's.
    fn folder_name(&self) -> String {
        format!(
            "s{SCHEMA}-{}-{}",
            if self.extensions {
                "extensions"
            } else {
                "catalog"
            },
            self.label
        )
    }
}

/// One row of a type's catalogs: the source, or why it is no source. A bad row still shows as a source with its reason.
pub(crate) type Row = Result<CatalogSource, (String, String)>;

/// The label and source of the catalog offered first, until `[store.overlays.catalogs]` names the label: `false` removes it, a source
/// replaces it. canoa.cfg's reader in the app holds the same pair.
pub(crate) const DEFAULT_CATALOG_LABEL: &str = "boriken";
pub(crate) const DEFAULT_CATALOG_SPEC: &str =
    "git+https://github.com/Boriken-Dev/agent-overlays.git!/catalog.toml?ref=main";

/// The catalogs in effect: the default one, unless the table names its label, then the table's own rows.
pub(crate) fn catalog_rows(section: &Value) -> Vec<Row> {
    let named = section.as_object().is_some_and(|table| {
        table.keys().any(|label| {
            coqui_aos::normalize_name(label) == coqui_aos::normalize_name(DEFAULT_CATALOG_LABEL)
        })
    });
    let mut rows = if named {
        Vec::new()
    } else {
        parse_sources(&json!({ DEFAULT_CATALOG_LABEL: DEFAULT_CATALOG_SPEC }))
    };
    rows.extend(parse_sources(section));
    // The person's own catalog under the default's label still comes first.
    rows.sort_by_key(|row| {
        let label = row
            .as_ref()
            .map_or_else(|(label, _)| label, |source| &source.label);
        coqui_aos::normalize_name(label) != coqui_aos::normalize_name(DEFAULT_CATALOG_LABEL)
    });
    rows
}

/// Reads a type's table of catalogs, as `[store.overlays.catalogs]` has it, in the order of the labels. A label set to `false`
/// lists nothing.
pub(crate) fn parse_sources(section: &Value) -> Vec<Row> {
    parse_table(section, false)
}

/// Reads `[store.extensions.catalogs]` as [`parse_sources`] reads `[store.overlays.catalogs]`. No label is offered until the
/// table names one.
pub(crate) fn parse_extension_sources(section: &Value) -> Vec<Row> {
    parse_table(section, true)
}

fn parse_table(section: &Value, extensions: bool) -> Vec<Row> {
    super::catalogs::read(section)
        .into_iter()
        .map(|parsed| {
            let entry = parsed?;
            let problem = |why: &str| (entry.label.clone(), why.to_owned());
            if !entry.is_document() {
                return Ok(CatalogSource {
                    label: entry.label.clone(),
                    spec: entry.spec(),
                    repo: String::new(),
                    reference: String::new(),
                    path: String::new(),
                    extensions,
                    generator: entry.generator.clone(),
                    fields: entry.fields.clone(),
                });
            }
            let spec = entry.source().ok_or_else(|| {
                problem("It names no source: write git+https://host/owner/repo.git!/catalog.toml")
            })?;
            let tree = TreeSource::parse(spec).map_err(|why| problem(&why))?;
            if tree.path.is_empty() {
                return Err(problem(
                    "It names no catalog file: add !/catalog.toml after the repository",
                ));
            }
            Ok(CatalogSource {
                label: entry.label.clone(),
                spec: spec.to_owned(),
                repo: tree.repo,
                reference: tree
                    .reference
                    .unwrap_or_else(|| crate::control::HEAD.to_owned()),
                path: tree.path,
                extensions,
                generator: None,
                fields: entry.fields.clone(),
            })
        })
        .collect()
}

/// What the index holds of one source.
#[derive(Clone, Debug)]
struct Cached {
    spec: String,
    commit: String,
    /// Milliseconds since the epoch of the last time the index was known to match the remote.
    checked: u64,
    /// Milliseconds since the epoch of the last time a refresh was tried, whether it worked or not.
    attempted: u64,
    name: Option<String>,
    description: Option<String>,
    entries: Arc<Vec<CatalogEntry>>,
    /// Why the last refresh failed; the entries are then the last good ones.
    problem: Option<String>,
}

#[derive(Debug, Default)]
struct Slot {
    /// One refresh at a time.
    gate: Mutex<()>,
    /// How many refreshes have begun. A caller that waited at the gate takes the result of one that began after it arrived; the
    /// clock cannot say which that is, since two refreshes can fall in one millisecond.
    begun: AtomicU64,
    state: Mutex<Option<Cached>>,
    background: AtomicBool,
}

/// What `store/index` answers for one source.
#[derive(Debug)]
pub(crate) struct Answer {
    pub(crate) source: SourceRow,
    pub(crate) entries: Vec<CatalogEntry>,
}

/// The catalogs' index and its cache.
#[derive(Debug)]
pub(crate) struct StoreIndex {
    /// `<home>/cache/store`; none keeps the index in memory only.
    dir: Option<PathBuf>,
    ttl: Duration,
    cache_bytes: u64,
    slots: Mutex<BTreeMap<String, Arc<Slot>>>,
    /// The providers a catalog that is not a git source is read through.
    sources: Mutex<super::sources::Sources>,
    /// What the age of everything the index keeps is told by.
    clock: fn() -> u64,
    /// The threads of the refreshes it started in the background, so that a test can wait for them to end.
    #[cfg(test)]
    background: Mutex<Vec<std::thread::JoinHandle<()>>>,
}

impl Default for StoreIndex {
    fn default() -> Self {
        Self::new(None, DEFAULT_TTL, DEFAULT_CACHE_BYTES)
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}

impl StoreIndex {
    pub(crate) fn new(dir: Option<PathBuf>, ttl: Duration, cache_bytes: u64) -> Self {
        Self {
            dir,
            ttl,
            cache_bytes,
            slots: Mutex::new(BTreeMap::new()),
            sources: Mutex::new(super::sources::Sources::built_in()),
            clock: now_millis,
            #[cfg(test)]
            background: Mutex::default(),
        }
    }

    /// Tells the time by `clock`, so that a test decides what is old.
    #[cfg(test)]
    pub(crate) fn with_clock(mut self, clock: fn() -> u64) -> Self {
        self.clock = clock;
        self
    }

    /// Reads the catalogs that are not git sources through `sources` from now on.
    pub(crate) fn use_sources(&self, sources: super::sources::Sources) {
        *lock(&self.sources) = sources;
    }

    fn slot(&self, label: &str) -> Arc<Slot> {
        Arc::clone(lock(&self.slots).entry(label.to_owned()).or_default())
    }

    /// Waits for every refresh started in the background to end.
    #[cfg(test)]
    pub(crate) fn settle(&self) {
        loop {
            let Some(thread) = lock(&self.background).pop() else {
                return;
            };
            thread.join().expect("a background refresh ends");
        }
    }

    /// The answer for each row. `refresh` makes every source be asked and, when it moved, fetched before this returns.
    #[cfg(test)]
    pub(crate) fn catalogs(
        self: &Arc<Self>,
        overlays: &Arc<Overlays>,
        rows: &[Row],
        refresh: bool,
    ) -> Vec<Answer> {
        self.catalogs_spaced(overlays, rows, refresh, Duration::ZERO)
    }

    /// As [`Self::catalogs`], but a refresh is asked of a source only when its last attempt, worked or not, is at least `gap`
    /// old; otherwise the source answers from what it holds, as it would with no refresh asked.
    pub(crate) fn catalogs_spaced(
        self: &Arc<Self>,
        overlays: &Arc<Overlays>,
        rows: &[Row],
        refresh: bool,
        gap: Duration,
    ) -> Vec<Answer> {
        rows.iter()
            .map(|row| match row {
                Ok(source) => self.view(overlays, source, refresh, gap),
                Err((label, why)) => Answer {
                    source: SourceRow::Failed(FailedSourceRow {
                        id: format!("catalog:{label}"),
                        kind: "catalog",
                        label: label.clone(),
                        stale: true,
                        problem: why.clone(),
                        entries: 0,
                    }),
                    entries: Vec::new(),
                },
            })
            .collect()
    }

    fn view(
        self: &Arc<Self>,
        overlays: &Arc<Overlays>,
        source: &CatalogSource,
        refresh: bool,
        gap: Duration,
    ) -> Answer {
        let slot = self.slot(&source.kept());
        let mut held = lock(&slot.state).clone();
        if held.is_none() {
            held = self.read_disk(source);
            if let Some(cached) = &held {
                *lock(&slot.state) = Some(cached.clone());
            }
        }
        // A source that canoa.cfg now writes otherwise is another source: nothing of the old one answers for it.
        let held = held.filter(|cached| cached.spec == source.spec);
        let ttl = u64::try_from(self.ttl.as_millis()).unwrap_or(u64::MAX);
        let now = (self.clock)();
        let gap = u64::try_from(gap.as_millis()).unwrap_or(u64::MAX);
        let refresh = refresh
            && held
                .as_ref()
                .is_none_or(|cached| now.saturating_sub(cached.attempted) >= gap);
        match held {
            Some(cached)
                if !refresh
                    && cached.problem.is_none()
                    && now.saturating_sub(cached.checked) < ttl =>
            {
                answer_of(
                    source,
                    &cached,
                    false,
                    slot.background.load(Ordering::SeqCst),
                )
            }
            Some(cached) if !refresh => {
                let due = now.saturating_sub(cached.attempted) >= ttl;
                let started = due && self.refresh_in_background(&slot, overlays, source);
                // Past its time with no failure on record, it is being asked again; with one, it is stale and says why.
                let running =
                    started || slot.background.load(Ordering::SeqCst) || cached.problem.is_none();
                answer_of(source, &cached, cached.problem.is_some(), running)
            }
            _ => {
                let cached = self.refresh(&slot, overlays, source);
                answer_of(source, &cached, cached.problem.is_some(), false)
            }
        }
    }

    /// Refreshes, on this thread, each of `rows` that is already kept and whose last attempt is at least the time to live old:
    /// what the background renewal does, which never fetches a source nobody asked for.
    pub(crate) fn keep_fresh(self: &Arc<Self>, overlays: &Arc<Overlays>, rows: &[Row]) {
        if self.ttl.is_zero() {
            return;
        }
        let ttl = u64::try_from(self.ttl.as_millis()).unwrap_or(u64::MAX);
        for source in rows.iter().flatten() {
            let slot = self.slot(&source.kept());
            let mut held = lock(&slot.state).clone();
            if held.is_none() {
                held = self.read_disk(source);
                if let Some(cached) = &held {
                    *lock(&slot.state) = Some(cached.clone());
                }
            }
            let Some(cached) = held.filter(|cached| cached.spec == source.spec) else {
                continue;
            };
            if (self.clock)().saturating_sub(cached.attempted) >= ttl {
                let _ = self.refresh(&slot, overlays, source);
            }
        }
    }

    /// Starts a refresh on its own thread unless one is running. Whether this call started it.
    fn refresh_in_background(
        self: &Arc<Self>,
        slot: &Arc<Slot>,
        overlays: &Arc<Overlays>,
        source: &CatalogSource,
    ) -> bool {
        if slot
            .background
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return false;
        }
        let (index, slot, overlays, source) = (
            Arc::clone(self),
            Arc::clone(slot),
            Arc::clone(overlays),
            source.clone(),
        );
        let spawned = std::thread::Builder::new()
            .name("store-index".to_owned())
            .spawn({
                let slot = Arc::clone(&slot);
                move || {
                    let _ = index.refresh(&slot, &overlays, &source);
                    slot.background.store(false, Ordering::SeqCst);
                }
            });
        let Ok(_thread) = spawned else {
            slot.background.store(false, Ordering::SeqCst);
            return false;
        };
        #[cfg(test)]
        lock(&self.background).push(_thread);
        true
    }

    /// Asks the remote and, when the ref moved, fetches and indexes it. One at a time per source: a caller that waited behind
    /// another's refresh takes its result.
    fn refresh(&self, slot: &Slot, overlays: &Overlays, source: &CatalogSource) -> Cached {
        let arrived = slot.begun.load(Ordering::SeqCst);
        let _one = lock(&slot.gate);
        let prior = lock(&slot.state)
            .clone()
            .filter(|cached| cached.spec == source.spec);
        if let Some(prior) = &prior
            && slot.begun.load(Ordering::SeqCst) != arrived
        {
            return prior.clone();
        }
        slot.begun.fetch_add(1, Ordering::SeqCst);
        let attempt = (self.clock)();
        let next = match self.refresh_once(overlays, source, prior.as_ref(), attempt) {
            Ok(next) => next,
            Err(why) => match prior {
                Some(mut kept) => {
                    kept.attempted = attempt;
                    kept.problem = Some(why);
                    kept
                }
                None => Cached {
                    spec: source.spec.clone(),
                    commit: String::new(),
                    checked: 0,
                    attempted: attempt,
                    name: None,
                    description: None,
                    entries: Arc::new(Vec::new()),
                    problem: Some(why),
                },
            },
        };
        *lock(&slot.state) = Some(next.clone());
        next
    }

    fn refresh_once(
        &self,
        overlays: &Overlays,
        source: &CatalogSource,
        prior: Option<&Cached>,
        attempt: u64,
    ) -> Result<Cached, String> {
        if source.generator.is_some() {
            return self.refresh_read(source, prior, attempt);
        }
        let revision = overlays
            .remote_revision(&source.repo, &source.reference)
            .map_err(|(_, why)| why)?;
        if let Some(prior) = prior
            && prior.problem.is_none()
            && !prior.commit.is_empty()
            && prior.commit == revision
        {
            let mut same = prior.clone();
            same.checked = attempt;
            same.attempted = attempt;
            self.write(source, &same);
            return Ok(same);
        }
        let asked = FetchParams {
            label: source.label.clone(),
            repo: Some(source.repo.clone()),
            reference: Some(source.reference.clone()),
            path: Some(source.path.clone()),
            extensions: Some(source.extensions),
            ..FetchParams::default()
        };
        let commit = overlays
            .catalog_fetch(&asked, &|_| true)
            .map_err(|(_, why)| why)?
            .commit;
        let built = self.build(overlays, source, &commit)?;
        let next = Cached {
            spec: source.spec.clone(),
            commit,
            checked: attempt,
            attempted: attempt,
            name: built.name,
            description: built.description,
            entries: Arc::new(built.entries),
            problem: None,
        };
        self.write(source, &next);
        self.prune(source, &next.commit);
        Ok(next)
    }

    /// Asks the catalog's generator for its text, on every refresh, and indexes it as a fetched catalog is. A generator that fails
    /// leaves the last good index as it was (the caller keeps it) and says why.
    fn refresh_read(
        &self,
        source: &CatalogSource,
        prior: Option<&Cached>,
        attempt: u64,
    ) -> Result<Cached, String> {
        use sha2::Digest as _;

        let sources = lock(&self.sources).clone();
        let kind = if source.extensions {
            "extensions"
        } else {
            "overlays"
        };
        let entry = super::catalogs::Entry::made(
            source.label.as_str(),
            source.generator.clone(),
            source.fields.clone(),
        );
        let text = sources.make(kind, &entry)?;
        let commit = data_encoding::HEXLOWER.encode(&sha2::Sha256::digest(text.as_bytes()));
        if let Some(prior) = prior
            && prior.problem.is_none()
            && prior.commit == commit
        {
            let mut same = prior.clone();
            same.checked = attempt;
            same.attempted = attempt;
            self.write(source, &same);
            return Ok(same);
        }
        // The text is the one file there is: the catalog, named for the format it is in.
        let mut generated = source.clone();
        generated.path = if text.trim_start().starts_with('{') {
            "catalog.json"
        } else if source.extensions {
            "extensions.toml"
        } else {
            "catalog.toml"
        }
        .to_owned();
        let served = generated.path.clone();
        let bytes = text.into_bytes();
        let at = move |paths: &[String], _max: u64, list: Option<&str>| -> Result<Files, String> {
            let files = paths
                .iter()
                .map(|path| {
                    let found =
                        (*path == served).then(|| (bytes.len() as u64, Some(bytes.clone())));
                    (path.clone(), found)
                })
                .collect();
            Ok((files, list.map(|_| None)))
        };
        let built = self.build_with(&generated, &commit, &at)?;
        let next = Cached {
            spec: source.spec.clone(),
            commit,
            checked: attempt,
            attempted: attempt,
            name: built.name,
            description: built.description,
            entries: Arc::new(built.entries),
            problem: None,
        };
        self.write(source, &next);
        self.prune(source, &next.commit);
        Ok(next)
    }

    /// The folder of a source's index: the form's number and the label, which is a valid overlay name.
    fn source_dir(&self, source: &CatalogSource) -> Option<PathBuf> {
        Some(self.dir.as_ref()?.join(source.folder_name()))
    }

    /// Writes `index.json` for the commit beside a temporary file and renames it over, so a stop leaves the old one whole.
    fn write(&self, source: &CatalogSource, cached: &Cached) {
        let Some(dir) = self.source_dir(source) else {
            return;
        };
        let folder = dir.join(&cached.commit);
        if crate::control::private_dir(&folder).is_err() {
            return;
        }
        let text = json!({
            "schema": SCHEMA,
            "spec": cached.spec,
            "commit": cached.commit,
            "checked": cached.checked,
            "name": cached.name,
            "description": cached.description,
            "entries": &*cached.entries,
        });
        let Ok(bytes) = serde_json::to_vec(&text) else {
            return;
        };
        let _ = crate::replace::write_file_in_folder(
            &folder.join("index.json"),
            &bytes,
            crate::replace::SHARED,
        );
    }

    /// The newest index on disk for the source, if one reads.
    fn read_disk(&self, source: &CatalogSource) -> Option<Cached> {
        let dir = self.source_dir(source)?;
        let mut best: Option<Cached> = None;
        for found in fs::read_dir(&dir).ok()?.flatten() {
            let Ok(bytes) = fs::read(found.path().join("index.json")) else {
                continue;
            };
            let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
                continue;
            };
            if value.get("schema").and_then(Value::as_u64) != Some(u64::from(SCHEMA)) {
                continue;
            }
            let text = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_owned);
            let (Some(spec), Some(commit)) = (text("spec"), text("commit")) else {
                continue;
            };
            let checked = value.get("checked").and_then(Value::as_u64).unwrap_or(0);
            if best.as_ref().is_some_and(|best| best.checked >= checked) {
                continue;
            }
            best = Some(Cached {
                spec,
                commit,
                checked,
                attempted: checked,
                name: text("name"),
                description: text("description"),
                entries: Arc::new(
                    value
                        .get("entries")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .filter_map(|each| serde_json::from_value(each.clone()).ok())
                        .collect(),
                ),
                problem: None,
            });
        }
        best
    }

    /// Keeps the newest commit's folder of a source and removes the older ones, so the cache does not grow with every change.
    fn prune(&self, source: &CatalogSource, keep: &str) {
        let Some(dir) = self.source_dir(source) else {
            return;
        };
        let Ok(reader) = fs::read_dir(&dir) else {
            return;
        };
        for found in reader.flatten() {
            let name = found.file_name();
            let Some(name) = name.to_str() else { continue };
            let commit_like = (40..=64).contains(&name.len())
                && name.bytes().all(|byte| byte.is_ascii_hexdigit());
            if name != keep && commit_like && found.path().is_dir() {
                let _ = fs::remove_dir_all(found.path());
            }
        }
    }

    /// The icon bytes of an entry, for an answer that asks for them.
    pub(crate) fn icon_bytes(
        &self,
        source: &CatalogSource,
        commit: &str,
        file: &str,
    ) -> Option<Vec<u8>> {
        if file.contains(['/', '\\']) || file.contains("..") {
            return None;
        }
        fs::read(
            self.source_dir(source)?
                .join(commit)
                .join("icons")
                .join(file),
        )
        .ok()
    }

    fn build(
        &self,
        overlays: &Overlays,
        source: &CatalogSource,
        commit: &str,
    ) -> Result<Built, String> {
        let at = |paths: &[String], max: u64, list: Option<&str>| {
            read_files(overlays, source, commit, paths, max, list)
        };
        self.build_with(source, commit, &at)
    }

    /// The index of the catalog `source` names, reading its files through `at`.
    fn build_with(
        &self,
        source: &CatalogSource,
        commit: &str,
        at: &Reader,
    ) -> Result<Built, String> {
        let (files, dirs) = at(
            std::slice::from_ref(&source.path),
            CATALOG_BYTES,
            Some(&source.path),
        )?;
        // A catalog a provider answered with is in no repository, so nothing in it is relative to one.
        let base = (!source.repo.is_empty())
            .then(|| format!("git+{}@{}#{}", source.repo, source.reference, source.path));
        let mut listed: Vec<Listed> = Vec::new();
        let (mut name, mut description) = (None, None);
        if source.extensions {
            let bytes = match files.get(&source.path) {
                Some(Some((size, _))) if *size > CATALOG_BYTES => {
                    return Err(format!(
                        "Its file holds {size} bytes, more than the {CATALOG_BYTES} this host reads"
                    ));
                }
                Some(Some((_, Some(bytes)))) => bytes,
                _ => return Err(format!("It has no file {} at that commit", source.path)),
            };
            let text = std::str::from_utf8(bytes).map_err(|_| "It is not text".to_owned())?;
            let read = super::extension_catalog::read(
                text,
                &super::extension_catalog::Base {
                    repo: &source.repo,
                    reference: &source.reference,
                    path: &source.path,
                },
            )?;
            (name, description) = (read.name.clone(), read.description.clone());
            for entry in read.entries.values() {
                listed.push(Listed::of_extension(entry));
            }
            for (refused, why) in &read.refused {
                listed.push(Listed::refused_of("extension", refused, why.as_str()));
            }
        } else {
            match files.get(&source.path) {
                Some(Some((size, _))) if *size > CATALOG_BYTES => {
                    return Err(format!(
                        "Its file holds {size} bytes, more than the {CATALOG_BYTES} this host reads"
                    ));
                }
                Some(Some((_, Some(bytes)))) => {
                    let read = coqui_aos::read_catalog(
                        bytes,
                        &source.path,
                        base.as_deref(),
                        &Settings::default(),
                    )
                    .map_err(|error| {
                        format!("It is not a catalog Canoa reads ({})", error.class)
                    })?;
                    (name, description) = (read.name.clone(), read.description.clone());
                    for (entry_name, entry) in &read.overlays.entries {
                        listed.push(Listed::of("overlay", entry_name, entry, source));
                    }
                    if let Some(skills) = &read.skills {
                        for (entry_name, entry) in &skills.entries {
                            listed.push(Listed::of("skill", entry_name, entry, source));
                        }
                    }
                    for (refused, class) in read
                        .overlays
                        .refused
                        .iter()
                        .chain(read.skills.iter().flat_map(|skills| &skills.refused))
                    {
                        listed.push(Listed::refused(refused, class.as_str()));
                    }
                }
                _ => {
                    // A directory is a catalog in its minimal form: each subdirectory is an overlay of that name.
                    let Some(Some(names)) = dirs else {
                        return Err(format!("It has no file {} at that commit", source.path));
                    };
                    for entry_name in names {
                        if !valid_overlay_name(&entry_name) {
                            listed.push(Listed::refused(&entry_name, "invalid-name"));
                            continue;
                        }
                        let folder = if source.path.is_empty() {
                            entry_name.clone()
                        } else {
                            format!("{}/{entry_name}", source.path)
                        };
                        // The same source as the content kind reads it, which the Store resolves and pins by.
                        let uri = aos_to_uri(&OverlaySource::Git {
                            repo: source.repo.clone(),
                            reference: source.reference.clone(),
                            path: folder.clone(),
                        })
                        .ok();
                        listed.push(Listed {
                            kind: "overlay",
                            name: entry_name,
                            here: Some(folder.clone()),
                            base: Some(folder.clone()),
                            shown: uri.clone().unwrap_or_else(|| {
                                format!("{}@{}#{folder}", source.repo, source.reference)
                            }),
                            origin: Some(Origin {
                                kind: "git".to_owned(),
                                location: source.repo.clone(),
                                reference: Some(source.reference.clone()),
                                path: Some(folder.clone()),
                                uri: uri.clone(),
                            }),
                            pin: None,
                            description: None,
                            about: None,
                            refusal: None,
                            extension: None,
                        });
                    }
                }
            }
        }
        listed.sort_by(|a, b| (a.kind, &a.name).cmp(&(b.kind, &b.name)));
        listed.truncate(MAX_ENTRIES);
        // A relative icon is relative to the catalog file's folder.
        let folder = source
            .path
            .rsplit_once('/')
            .map_or("", |(folder, _)| folder);
        for item in &mut listed {
            if item.base.is_none() {
                item.base = Some(folder.to_owned());
            }
        }
        let manifests = self.read_manifests(at, &listed);
        let icons = self.read_icons(at, &listed);
        let mut entries = Vec::new();
        let mut icon_budget = self.icon_room();
        let icon_dir = self
            .source_dir(source)
            .map(|dir| dir.join(commit).join("icons"));
        for (index, item) in listed.iter().enumerate() {
            let mut entry = CatalogEntry {
                id: format!("{}:{}:{}", source.label, item.kind, item.name),
                kind: item.kind.to_owned(),
                catalog: source.label.clone(),
                name: item.name.clone(),
                summary: item.summary(),
                source: item.shown.clone(),
                origin: item.origin.clone(),
                version: None,
                tags: item.about_list("tags"),
                requirements: Vec::new(),
                pin: item.pin.clone(),
                contents: None,
                icon: None,
                homepage: item.about_text("homepage"),
                repository: item.about_text("repository"),
                license: item.about_text("license"),
                authors: item.about_list("authors"),
                extension: item.extension.clone(),
                problem: item
                    .refusal
                    .as_ref()
                    .map(|why| format!("The catalog's entry was refused ({why})")),
            };
            if let Some(Ok(read)) = manifests.get(&index) {
                entry.contents = Some(contents_of(&read.manifest));
                entry.requirements = list_of(read.manifest.get("requires"));
            } else if let Some(Err(why)) = manifests.get(&index) {
                entry.problem = Some(why.clone());
            }
            if let Some(Ok((path, bytes))) = icons.get(&index)
                && let Some(icon_dir) = &icon_dir
                && (bytes.len() as u64) <= icon_budget
                && let Ok(icon) = coqui_aos::read_icon(bytes, path, &Settings::default())
            {
                let file = format!("icon-{index}.{}", icon.format.as_str());
                if crate::control::private_dir(icon_dir).is_ok()
                    && fs::write(icon_dir.join(&file), bytes).is_ok()
                {
                    icon_budget = icon_budget.saturating_sub(bytes.len() as u64);
                    entry.icon = Some(Icon {
                        file,
                        format: icon.format.as_str().to_owned(),
                        width: icon.width,
                        height: icon.height,
                        bytes: bytes.len(),
                        data: None,
                    });
                }
            }
            entries.push(entry);
        }
        Ok(Built {
            name,
            description,
            entries,
        })
    }

    /// What the icon cache may still take.
    fn icon_room(&self) -> u64 {
        self.dir
            .as_deref()
            .map_or(0, |dir| self.cache_bytes.saturating_sub(folder_bytes(dir)))
    }

    fn read_manifests(
        &self,
        at: &Reader,
        listed: &[Listed],
    ) -> BTreeMap<usize, Result<coqui_aos::OverlayRead, String>> {
        let mut out = BTreeMap::new();
        let wanted: Vec<(usize, &str)> = listed
            .iter()
            .enumerate()
            .filter(|(_, item)| item.kind == "overlay")
            .filter_map(|(index, item)| Some((index, item.here.as_deref()?)))
            .collect();
        for chunk in wanted.chunks(MANIFEST_CHUNK) {
            let paths: Vec<String> = chunk
                .iter()
                .flat_map(|(_, folder)| {
                    ["OVERLAY.md", "overlay.cfg"].map(|name| join_path(folder, name))
                })
                .collect();
            let files = match at(&paths, MANIFEST_BYTES, None) {
                Ok((files, _)) => files,
                Err(why) => {
                    for (index, _) in chunk {
                        out.insert(
                            *index,
                            Err(format!("Its manifest could not be read ({why})")),
                        );
                    }
                    continue;
                }
            };
            for (index, folder) in chunk {
                let found: Vec<(&str, &Vec<u8>)> = ["OVERLAY.md", "overlay.cfg"]
                    .into_iter()
                    .filter_map(|name| match files.get(&join_path(folder, name)) {
                        Some(Some((_, Some(bytes)))) => Some((name, bytes)),
                        _ => None,
                    })
                    .collect();
                let Some(&(name, bytes)) = found.first() else {
                    out.insert(
                        *index,
                        Err("It has no OVERLAY.md or overlay.cfg".to_owned()),
                    );
                    continue;
                };
                if found.len() > 1 {
                    out.insert(
                        *index,
                        Err("It has both OVERLAY.md and overlay.cfg".to_owned()),
                    );
                    continue;
                }
                let tree =
                    OverlayTree::from_texts([(name, String::from_utf8_lossy(bytes).into_owned())]);
                out.insert(
                    *index,
                    coqui_aos::read_overlay(&tree, &Settings::default()).map_err(|error| {
                        format!("Its manifest is not one Canoa reads ({})", error.class)
                    }),
                );
            }
        }
        out
    }

    fn read_icons(
        &self,
        at: &Reader,
        listed: &[Listed],
    ) -> BTreeMap<usize, Result<(String, Vec<u8>), String>> {
        let mut out = BTreeMap::new();
        if self.dir.is_none() {
            return out;
        }
        let wanted: Vec<(usize, String)> = listed
            .iter()
            .enumerate()
            .filter_map(|(index, item)| {
                let icon = item.about_text("icon")?;
                Some((index, join_path(item.base.as_deref()?, &icon)))
            })
            .collect();
        for chunk in wanted.chunks(ICON_CHUNK) {
            let paths: Vec<String> = chunk.iter().map(|(_, path)| path.clone()).collect();
            let Ok((files, _)) = at(&paths, 512 * 1024, None) else {
                continue;
            };
            for (index, path) in chunk {
                if let Some(Some((_, Some(bytes)))) = files.get(path) {
                    out.insert(*index, Ok((path.clone(), bytes.clone())));
                }
            }
        }
        out
    }
}

type Files = (
    BTreeMap<String, Option<(u64, Option<Vec<u8>>)>>,
    Option<Option<Vec<String>>>,
);

/// Reads files of the catalog at its commit: the paths, the most bytes of one, and a directory to list.
type Reader<'a> = dyn Fn(&[String], u64, Option<&str>) -> Result<Files, String> + 'a;

struct Built {
    name: Option<String>,
    description: Option<String>,
    entries: Vec<CatalogEntry>,
}

/// An entry of a catalog on its way to the index.
struct Listed {
    kind: &'static str,
    name: String,
    /// Its folder in the catalog's own repository, when that is where it lives.
    here: Option<String>,
    /// Where the catalog's own folder is, for the paths of fields that are relative to it.
    base: Option<String>,
    shown: String,
    /// The source in parts, without user information or query, so a client need not guess what kind of source the text names.
    origin: Option<Origin>,
    pin: Option<String>,
    description: Option<String>,
    about: Option<serde_json::Map<String, Value>>,
    refusal: Option<String>,
    /// For an extension: what it offers, the digest it is pinned by and what it needs.
    extension: Option<ExtensionFacts>,
}

impl Listed {
    fn of(
        kind: &'static str,
        name: &str,
        entry: &coqui_aos::CatalogEntry,
        catalog: &CatalogSource,
    ) -> Self {
        // An entry that lives in the catalog's own repository is read from it; one elsewhere is the catalog's claim only.
        let here = (entry.source.kind == coqui_aos::SourceKind::Git
            && entry.source.location == catalog.repo
            && entry.source.reference.as_deref() == Some(catalog.reference.as_str()))
        .then(|| entry.source.path.clone().unwrap_or_default());
        Self {
            kind,
            name: name.to_owned(),
            here,
            base: None,
            shown: entry.source.shown(),
            origin: Some(origin_of(&entry.source)),
            pin: entry.pin.clone(),
            description: entry.description.clone(),
            about: entry.about.clone(),
            refusal: None,
            extension: None,
        }
    }

    /// An extension of an extensions catalog: the catalog's claim only, since nothing of it is fetched until the person
    /// installs it. A relative icon is relative to the catalog file's folder, as an overlay's is.
    fn of_extension(entry: &super::extension_catalog::Entry) -> Self {
        Self {
            kind: "extension",
            name: entry.name.clone(),
            here: None,
            base: None,
            shown: match &entry.source {
                super::extension_catalog::Source::Git {
                    repo,
                    reference,
                    path,
                } => format!(
                    "{repo}{}{}",
                    reference
                        .as_ref()
                        .map(|each| format!("@{each}"))
                        .unwrap_or_default(),
                    path.as_ref()
                        .map(|each| format!("#{each}"))
                        .unwrap_or_default()
                ),
                super::extension_catalog::Source::Url(url) => url.clone(),
            },
            origin: Some(entry.origin()),
            pin: None,
            description: entry.description.clone(),
            about: (!entry.about.is_empty()).then(|| entry.about.clone()),
            refusal: None,
            extension: Some(entry.facts()),
        }
    }

    fn refused(name: &str, class: &str) -> Self {
        Self::refused_of("overlay", name, class)
    }

    fn refused_of(kind: &'static str, name: &str, class: &str) -> Self {
        Self {
            kind,
            name: name.to_owned(),
            here: None,
            base: None,
            shown: String::new(),
            origin: None,
            pin: None,
            description: None,
            about: None,
            refusal: Some(class.to_owned()),
            extension: None,
        }
    }

    fn summary(&self) -> Option<String> {
        self.about_text("summary")
            .or_else(|| self.description.clone())
    }

    fn about_text(&self, field: &str) -> Option<String> {
        self.about.as_ref()?.get(field)?.as_str().map(str::to_owned)
    }

    fn about_list(&self, field: &str) -> Vec<String> {
        list_of(self.about.as_ref().and_then(|about| about.get(field)))
    }
}

fn origin_of(source: &coqui_aos::Source) -> Origin {
    let kind = match source.kind {
        coqui_aos::SourceKind::Git => "git",
        coqui_aos::SourceKind::Url => "url",
        _ => "directory",
    };
    let mut bare = source.clone();
    bare.path = None;
    Origin {
        kind: kind.to_owned(),
        location: bare.shown_with(None),
        reference: source.reference.clone(),
        path: source.path.clone(),
        uri: None,
    }
}

fn list_of(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|item| item.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

fn join_path(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        name.to_owned()
    } else {
        format!("{folder}/{name}")
    }
}

/// What an overlay's manifest says it carries: skills, hooks, environment scripts and MCP servers, by name.
fn contents_of(manifest: &serde_json::Map<String, Value>) -> Carries {
    let names = |value: Option<&Value>, key: &str| -> Vec<String> {
        value
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(|item| match item {
                        Value::String(text) => Some(text.clone()),
                        Value::Object(map) => {
                            map.get(key).and_then(Value::as_str).map(str::to_owned)
                        }
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    let hooks: Vec<String> = manifest
        .get("hooks")
        .and_then(Value::as_object)
        .map(|hooks| {
            hooks
                .iter()
                .filter(|(_, hook)| **hook != Value::Bool(false))
                .map(|(event, _)| event.clone())
                .collect()
        })
        .unwrap_or_default();
    let servers = manifest
        .get("mcp")
        .and_then(Value::as_object)
        .and_then(|mcp| mcp.get("servers"));
    Carries {
        skills: names(manifest.get("skills"), "name"),
        hooks,
        env_scripts: names(manifest.get("env_scripts"), "run"),
        mcp_servers: names(servers, "name"),
    }
}

/// `catalog/read` for these paths at `commit`: for each path its size and, when it is within `max`, its bytes; and, when `list`
/// names a directory, the names of its subdirectories.
fn read_files(
    overlays: &Overlays,
    source: &CatalogSource,
    commit: &str,
    paths: &[String],
    max: u64,
    list: Option<&str>,
) -> Result<Files, String> {
    let asked = CatalogReadParams {
        label: source.label.clone(),
        commit: commit.to_owned(),
        paths: paths.to_vec(),
        max_bytes: Some(max),
        list: list.map(str::to_owned),
        extensions: Some(source.extensions),
    };
    let answer = overlays.catalog_read(&asked).map_err(|(_, why)| why)?;
    let files = answer
        .files
        .into_iter()
        .map(|(path, found)| {
            let entry = found.map(|found| {
                let data = found
                    .data
                    .and_then(|text| data_encoding::BASE64.decode(text.as_bytes()).ok());
                (found.size, data)
            });
            (path, entry)
        })
        .collect();
    Ok((files, answer.directories))
}

/// The bytes the files under `dir` hold.
fn folder_bytes(dir: &Path) -> u64 {
    let Ok(reader) = fs::read_dir(dir) else {
        return 0;
    };
    reader
        .flatten()
        .map(|found| match found.metadata() {
            Ok(meta) if meta.is_dir() => folder_bytes(&found.path()),
            Ok(meta) => meta.len(),
            Err(_) => 0,
        })
        .sum()
}

fn answer_of(source: &CatalogSource, cached: &Cached, stale: bool, refreshing: bool) -> Answer {
    Answer {
        source: SourceRow::Catalog(Box::new(CatalogSourceRow {
            id: format!(
                "{}:{}",
                if source.extensions {
                    "extensions"
                } else {
                    "catalog"
                },
                source.label
            ),
            kind: if source.extensions {
                "extension_catalog"
            } else {
                "catalog"
            }
            .to_owned(),
            of_type: if source.extensions {
                "extensions"
            } else {
                "overlays"
            }
            .to_owned(),
            label: source.label.clone(),
            generator: source.generator.clone(),
            spec: source.spec.clone(),
            commit: cached.commit.clone(),
            checked: cached.checked,
            stale,
            refreshing,
            name: cached.name.clone(),
            description: cached.description.clone(),
            problem: cached.problem.clone(),
            entries: cached.entries.len(),
        })),
        entries: cached.entries.as_ref().clone(),
    }
}
