//! The program Store on the control channel: `store/list`, `store/report`, `store/latest`, `store/plan`, `store/apply`,
//! `store/rollback` and `store/remove`, over [`Programs`]. The params and results are the JSON of `canoa::store`'s models.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "threads, channels and the clock are std's"
)]

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use canoa::store::extension::{ExtensionType, StoreExtension};
use canoa::store::{Action, InstallPlan, ProgramStore, StoreSettings};
use coqui_acp_api::guatiao::{Alloc, FromValue, ToValue};
use coqui_acp_api::jsonrpc::{Notification, Version};
use coqui_transport::{Channel, Failure};
use serde_json::Value;

use super::params::{read, reply};
use super::store_jobs::{Jobs, Run, Spec, Tell};
use super::store_rows::{
    Applied, JobChanged, JobRow, JobRows, JobView, LatestParams, ListParams, Overview, OverviewRow,
    PlanParams, Progress, QueueParams, Removed, Reply, ReportParams, RolledBack, StoreList,
    StoreParams, StoreRow, TypeModels, TypeRow, Types,
};
use super::typed_wire::Typed;
use super::{BAD_PARAMS, NO_METHOD, POLL, REFUSED, error_line};
use crate::store::programs::{Event, Programs, StoreError};
use crate::store::registry::agent_stores;
use crate::store::runtimes::runtimes_in;
use crate::store::shelf::Shelf;

/// Nothing was found under that name.
const NOT_FOUND: i32 = -32003;

/// The stores this host offers, and the programs it keeps through them.
#[derive(Clone)]
pub(crate) struct Stores {
    programs: Arc<Programs>,
    providers: Vec<String>,
    /// The stores no agent and no type claims (Node, Python and the like), listed by `store/list` with the other programs.
    runtimes: Vec<String>,
    /// The store types the extensions of canoa.cfg add.
    types: Vec<AddedType>,
    /// The catalog sources the host has built in and the extensions add.
    sources: crate::store::sources::Sources,
    /// The `model_store` providers of the types that list models.
    models: models::ModelStores,
    /// The person's home folder, which a program of a type keeps its own files in.
    home: Option<std::path::PathBuf>,
    /// What the Store keeps so that opening it asks nobody: the newest versions, the models and the catalogs' entries.
    caches: Arc<crate::store::caches::StoreCaches>,
    /// canoa.cfg's `[store]` as the last Store call saw it, which what reads a program's catalogs reads its entries from.
    section: Arc<std::sync::RwLock<Value>>,
    /// The installs, updates and removals the host carries out, queued and followed by any link.
    jobs: Arc<Jobs>,
    /// What the last checks of a source said, for the short while each is kept.
    checked: Arc<source::Checked>,
}

/// Checks the bytes of an extension the Store installed against the digest it recorded, before any of it is loaded, so a file that
/// changed since is not run. An extension named by hand has no digest to check.
#[cfg(test)]
pub(crate) fn verify_extension(extension: &crate::config::Extension) -> Result<(), String> {
    checked_extension(extension).map(|_| ())
}

/// The verified member digests, when the extension records a whole tree.
pub(crate) fn checked_extension(
    extension: &crate::config::Extension,
) -> Result<Option<coqui_aos::TreeDigest>, String> {
    use sha2::Digest as _;

    use crate::config::{ExtensionCheck, Origin};
    let Some(check) = &extension.check else {
        return Ok(None);
    };
    match (check, &extension.origin) {
        (ExtensionCheck::File { sha256 }, Origin::Library(path)) => {
            let bytes = std::fs::read(path)
                .map_err(|error| format!("{} cannot be read: {error}", path.display()))?;
            let got = data_encoding::HEXLOWER.encode(&sha2::Sha256::digest(&bytes));
            if got.eq_ignore_ascii_case(sha256) {
                Ok(None)
            } else {
                Err("the library no longer has the SHA-256 the Store recorded for it".to_owned())
            }
        }
        (ExtensionCheck::Tree { root, pin }, origin) => {
            if let Origin::Library(path) = origin
                && (!path.starts_with(root)
                    || path
                        .components()
                        .any(|part| part == std::path::Component::ParentDir))
            {
                return Err("the library is not inside the folder the Store recorded".to_owned());
            }
            let wanted = coqui_aos::Digest::parse(pin).map_err(|error| error.to_string())?;
            let found = coqui_aos::tree_digest(
                &coqui_aos::StdFs,
                root,
                &super::extension_install::tree_settings(),
            )
            .map_err(|error| format!("{} cannot be read: {error}", root.display()))?;
            if found.digest == wanted {
                Ok(Some(found))
            } else {
                Err("the folder no longer has the tree digest the Store recorded for it".to_owned())
            }
        }
        _ => Err("a SHA-256 check goes with a library file".to_owned()),
    }
}

/// A store type an extension adds, with the extension it comes from.
#[derive(Clone, Debug)]
struct AddedType {
    info: ExtensionType,
    extension: String,
    extension_title: String,
    publisher: String,
}

impl core::fmt::Debug for Stores {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Stores")
            .field("providers", &self.providers)
            .field("runtimes", &self.runtimes)
            .finish_non_exhaustive()
    }
}

impl Stores {
    /// Whether a program is being installed, updated or removed now.
    pub(crate) fn installing(&self) -> bool {
        self.programs.installing()
    }

    /// The programs `programs` keeps, through the stores named `providers`.
    pub(crate) fn new(programs: Arc<Programs>, providers: Vec<String>) -> Self {
        // The catalog sources of the libraries the programs' registry holds (each agent's releases) are offered beside the built-in ones.
        let mut sources = crate::store::sources::Sources::built_in();
        if let Err(why) = sources.add(None, programs.registry()) {
            tracing::warn!("the catalog sources of the bundled libraries were refused: {why}");
        }
        Self {
            programs,
            providers,
            runtimes: Vec::new(),
            types: Vec::new(),
            sources,
            models: models::ModelStores::default(),
            home: crate::user_home(),
            caches: Arc::new(crate::store::caches::StoreCaches::in_memory()),
            section: Arc::new(std::sync::RwLock::new(Value::Null)),
            jobs: Arc::new(Jobs::default()),
            checked: Arc::default(),
        }
        .arm()
    }

    /// Makes what reads the catalogs of a program's scope this, as it is now: it keeps a copy, which a builder that changes the
    /// stores replaces, so the one in use is always the last.
    fn arm(self) -> Self {
        self.install_reader();
        self
    }

    fn install_reader(&self) {
        let me = self.clone();
        self.programs.read_releases_with(Arc::new(move |program| {
            let section = me
                .section
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone();
            me.releases_of(program, &section)
        }));
        let me = self.clone();
        self.programs
            .read_content_with(Arc::new(move || me.sources.content().clone()));
    }

    /// These stores keeping what they learn in `caches`, which the host that serves them also reads and renews.
    pub(crate) fn with_caches(mut self, caches: Arc<crate::store::caches::StoreCaches>) -> Self {
        self.programs.lookups(
            caches.lookup_connect,
            caches.lookup_response,
            caches.dir.as_ref().map(|dir| dir.join("http")).as_deref(),
        );
        let folder = caches
            .dir
            .as_ref()
            .and_then(|dir| dir.parent())
            .map(|cache| cache.join("content"));
        self.sources = self
            .sources
            .clone()
            .fetching(crate::store::sources::Fetching::through(
                self.programs.shared_transport(),
                caches.lookup_connect,
                caches.lookup_response,
            ))
            .content_in(
                folder.as_deref(),
                caches.document_bytes,
                caches.cache_bytes,
                caches.source_ttl,
            );
        self.caches = caches;
        self.arm()
    }

    /// These stores keeping the person's home at `home`, as a test that must not touch the real one does.
    #[cfg(test)]
    pub(crate) fn with_home(mut self, home: Option<std::path::PathBuf>) -> Self {
        self.home = home;
        self
    }

    /// The ids of the store types the extensions added, for a test.
    #[cfg(test)]
    pub(crate) fn added_type_ids(&self) -> Vec<String> {
        self.types
            .iter()
            .map(|added| added.info.id.clone())
            .collect()
    }

    /// These stores offering `sources`, as a host with the extensions that add them loaded does.
    #[cfg(test)]
    pub(crate) fn with_sources(mut self, sources: crate::store::sources::Sources) -> Self {
        self.sources = sources;
        self
    }

    /// The catalog sources this host offers.
    pub(crate) fn sources(&self) -> crate::store::sources::Sources {
        self.sources.clone()
    }

    /// Takes the `[store]` section of canoa.cfg as it is now: the further places each program's files are downloaded from, and
    /// the reader of its catalogs.
    pub(crate) fn trust_from(&self, store: &Value) {
        let mut places = std::collections::BTreeMap::new();
        for scope in self.catalog_types() {
            let more: Vec<String> = crate::store::catalogs::merge(
                &scope,
                crate::store::catalogs::table_of(store, &scope.id),
            )
            .into_iter()
            .filter_map(|merged| merged.parsed.ok())
            .filter(|entry| entry.enabled)
            .flat_map(|entry| entry.endpoints)
            .collect();
            if !more.is_empty() {
                places.insert(scope.id, more);
            }
        }
        self.programs.download_from(places);
        *self
            .section
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = store.clone();
    }

    /// The `canoa.releases/1` document the catalogs of the program `program` make together: each catalog its scope has on, in the
    /// order they are merged, read through its source; the version a channel is at is the first catalog's that names it, and a
    /// version two catalogs list is the first one's. A catalog that cannot be read is left out, and why is the answer only when
    /// none could be.
    fn releases_of(&self, program: &str, store: &Value) -> Result<String, String> {
        use canoa::store::catalog::{RELEASES_FORMAT, ReleasesCatalog, parse_releases};
        let scope = self
            .catalog_types()
            .into_iter()
            .find(|scope| scope.id == program && scope.format.as_deref() == Some(RELEASES_FORMAT))
            .ok_or_else(|| format!("{program} registers no catalog of releases"))?;
        let run = self.catalog_run();
        let mut merged = ReleasesCatalog::new(std::collections::BTreeMap::new(), Vec::new());
        let mut problems: Vec<String> = Vec::new();
        let mut any = false;
        for each in crate::store::catalogs::merge(
            &scope,
            crate::store::catalogs::table_of(store, &scope.id),
        ) {
            let entry = match each.parsed {
                Ok(entry) => entry,
                Err((label, why)) => {
                    problems.push(format!("{label}: {why}"));
                    continue;
                }
            };
            if !entry.enabled {
                continue;
            }
            let read = run
                .read(&scope, &entry, false)
                .and_then(|reading| parse_releases(&reading.text));
            match read {
                Ok(catalog) => {
                    any = true;
                    for (channel, version) in catalog.channels {
                        merged.channels.entry(channel).or_insert(version);
                    }
                    for release in catalog.releases {
                        match merged
                            .releases
                            .iter_mut()
                            .find(|have| have.version == release.version)
                        {
                            Some(have) => {
                                for (platform, files) in release.platforms {
                                    have.platforms.entry(platform).or_insert(files);
                                }
                                for channel in release.channels {
                                    if !have.channels.contains(&channel) {
                                        have.channels.push(channel);
                                    }
                                }
                            }
                            None => merged.releases.push(release),
                        }
                    }
                    if merged.signed.is_none() {
                        merged.signed = catalog.signed;
                    }
                }
                Err(why) => problems.push(format!("{}: {why}", entry.label)),
            }
        }
        if any {
            Ok(merged.to_json())
        } else if problems.is_empty() {
            Err(format!("every catalog of {program} is turned off"))
        } else {
            Err(format!(
                "no catalog of {program} could be read: {}",
                problems.join("; ")
            ))
        }
    }

    /// What a provider that reads documents is handed: the content registry, reaching `endpoints` and nothing else, and how long what
    /// it reads is kept (`[host.content] ttl`).
    pub(crate) fn content_host_of(
        &self,
        endpoints: &[String],
    ) -> (
        coqui_acp_api::guatiao::library::Object<dyn canoa::content::ContentHost>,
        Duration,
    ) {
        (self.sources.host_of(endpoints), self.caches.source_ttl)
    }

    /// Forgets what the models pages and the catalogs' entries listed, since canoa.cfg's catalogs changed.
    pub(crate) fn forget_listings(&self) {
        self.caches.models.clear();
        self.caches.catalog.clear();
    }

    /// What reads the catalogs of the scopes whose catalogs answer in a format of the host's: where they are kept, how long they
    /// answer, and the sources that read them.
    pub(crate) fn catalog_run(&self) -> crate::store::catalog_run::Run {
        crate::store::catalog_run::Run {
            dir: self.caches.dir.clone(),
            ttl: self.caches.source_ttl,
            sources: self.sources.clone(),
        }
    }

    /// The scopes that read catalogs, in the words each gave: the store types the extensions add, and the program stores that
    /// register catalogs for their own releases. A default an extension registers that is no valid label, or that names a format
    /// its type does not, is left out and logged.
    pub(crate) fn catalog_types(&self) -> Vec<crate::store::catalogs::TypeCatalogs> {
        let scope = |id: &str, title: &str, words: &canoa::store::extension::CatalogWords| {
            let mut defaults = Vec::new();
            for each in &words.defaults {
                match crate::store::catalogs::Default::registered(each) {
                    Ok(default) => defaults.push(default),
                    Err(why) => tracing::warn!(scope = id, "a catalog is not offered: {why}"),
                }
            }
            crate::store::catalogs::TypeCatalogs {
                id: id.to_owned(),
                title: title.to_owned(),
                noun: words.noun.clone(),
                plural: words.plural.clone(),
                lists: words.lists.clone(),
                defaults,
                fixed: None,
                format: words.format.clone(),
            }
        };
        let mut scopes: Vec<_> = self
            .types
            .iter()
            .filter_map(|added| {
                let words = added.info.catalogs.as_ref()?;
                Some(scope(&added.info.id, &added.info.title, words))
            })
            .collect();
        for provider in self
            .providers
            .iter()
            .chain(&self.runtimes)
            .chain(self.types.iter().flat_map(|t| &t.info.stores))
        {
            let Ok(store) = self.programs.store(provider, &StoreSettings::default()) else {
                continue;
            };
            let Ok(info) = store.describe() else {
                continue;
            };
            if let Some(words) = &info.catalogs
                && !scopes.iter().any(|each| each.id == info.program)
            {
                scopes.push(scope(&info.program, &info.title, words));
            }
        }
        scopes
    }

    /// The same, also offering the store types the `extensions` of canoa.cfg add. Each extension's library is loaded into a
    /// registry of its own, so an id it offers is resolved from its file and a built-in store is never replaced. One that does
    /// not load, or that adds a type already taken or a store it does not offer, is skipped and logged: the others stay.
    pub(crate) fn extended(mut self, extensions: &[crate::config::Extension]) -> Self {
        let mut opened = Vec::new();
        for extension in extensions {
            match self.load_extension(extension) {
                Ok(Some(registry)) => opened.push(registry),
                Ok(None) => {}
                Err(why) => {
                    tracing::warn!(extension = extension.name.as_str(), "not loaded: {why}");
                }
            }
        }
        // A script of one extension asks its host for the providers of the others, as one of `providers::libraries` does.
        super::providers::join(&opened);
        self.arm()
    }

    fn load_extension(
        &mut self,
        extension: &crate::config::Extension,
    ) -> Result<Option<Arc<coqui_acp_api::guatiao::library::Registry>>, String> {
        if crate::disabled::off::<dyn StoreExtension>(&extension.provider) {
            return Ok(None);
        }
        // The library is the one every other reader of canoa.cfg has: it is opened once per process, and checked first.
        let registry = crate::generation::open(&crate::generation::Checked::extension(extension))?;
        let Some(found) = registry.offer::<dyn StoreExtension>(&extension.provider) else {
            return Err(format!("no provider {}", extension.provider));
        };
        // A library of another kind (secret providers, say) adds no store types; the host offers its providers where they belong.
        let Ok(offer) = found else {
            tracing::debug!(
                extension = extension.name.as_str(),
                "it adds no store types"
            );
            return Ok(None);
        };
        let info = offer
            .default_instance()
            .ok_or_else(|| "it needs settings".to_owned())?
            .describe()
            .map_err(|e| e.to_string())?;
        let mut added = Vec::new();
        for kind in info.types {
            if let Some(problem) = kind.problem() {
                return Err(problem);
            }
            if self
                .types
                .iter()
                .chain(&added)
                .any(|t: &AddedType| t.info.id == kind.id)
            {
                return Err(format!("the type {:?} is already added", kind.id));
            }
            for store in &kind.stores {
                let taken = self
                    .providers
                    .iter()
                    .chain(&self.runtimes)
                    .chain(self.types.iter().flat_map(|t| &t.info.stores))
                    .any(|id| id == store);
                if taken || registry.offer::<dyn ProgramStore>(store).is_none() {
                    return Err(format!(
                        "the store {store:?} is taken or not one this extension offers"
                    ));
                }
            }
            if let Some(provider) = &kind.models
                && !models::offered(&registry, provider)
            {
                return Err(format!(
                    "the models provider {provider:?} is not one this extension offers"
                ));
            }
            added.push(AddedType {
                info: kind,
                extension: extension.name.clone(),
                extension_title: info.title.clone(),
                publisher: info.publisher.clone(),
            });
        }
        drop(offer);
        let mut listing = self.models.clone();
        for each in &added {
            if let Some(provider) = &each.info.models {
                listing.add(&each.info.id, provider, &registry)?;
            }
        }
        let mut sources = self.sources.clone();
        sources.add(Some(&extension.name), Arc::clone(&registry))?;
        self.sources = sources;
        self.programs.add_registry(Arc::clone(&registry));
        self.models = listing;
        self.types.extend(added);
        Ok(Some(registry))
    }

    /// The same, also keeping the runtimes the stores named `runtimes` install.
    pub(crate) fn with_runtimes(mut self, runtimes: Vec<String>) -> Self {
        self.runtimes = runtimes;
        self.arm()
    }

    /// The same, deriving the runtime stores from `registry` (every non-agent, non-extension `program_store` that supports this OS).
    pub(crate) fn with_included_runtimes(
        self,
        registry: &Arc<coqui_acp_api::guatiao::library::Registry>,
    ) -> Self {
        let claimed: Vec<String> = self
            .types
            .iter()
            .flat_map(|added| added.info.stores.iter().cloned())
            .collect();
        let runtimes = runtimes_in(registry, &self.providers, &claimed, std::env::consts::OS);
        self.with_runtimes(runtimes)
    }

    /// The same, also listing the store types the libraries this build carries add (the `store_extension` providers of `registry`),
    /// each made of stores `registry` offers. One that adds a type already taken or a store it does not offer is skipped and
    /// logged: the others stay.
    pub(crate) fn with_included_extensions(
        self,
        registry: &Arc<coqui_acp_api::guatiao::library::Registry>,
    ) -> Self {
        self.with_registry_extensions(registry, "built-in")
    }

    pub(crate) fn with_overlay_extensions(mut self, config: &crate::config::Config) -> Self {
        for (origin, registry) in super::providers::libraries(config).iter() {
            if crate::overlay_extensions::identity(origin).is_none() {
                continue;
            }
            if let Err(why) = self.sources.add(Some(origin), Arc::clone(registry)) {
                tracing::warn!(origin, "overlay content sources are not listed: {why}");
            }
            self.programs.add_registry(Arc::clone(registry));
            self = self.with_registry_extensions(registry, origin);
        }
        self
    }

    fn with_registry_extensions(
        mut self,
        registry: &Arc<coqui_acp_api::guatiao::library::Registry>,
        origin: &str,
    ) -> Self {
        for offer in registry.offers::<dyn StoreExtension>() {
            let id = offer.id().to_owned();
            if crate::disabled::off::<dyn StoreExtension>(&id) {
                continue;
            }
            let Some(info) = offer
                .default_instance()
                .and_then(|extension| extension.describe().ok())
            else {
                continue;
            };
            for kind in info.types {
                let problem = kind.problem().or_else(|| {
                    self.types
                        .iter()
                        .any(|each| each.info.id == kind.id)
                        .then(|| format!("the type {:?} is already added", kind.id))
                });
                let problem = problem.or_else(|| {
                    kind.stores.iter().find_map(|store| {
                        let taken = self
                            .providers
                            .iter()
                            .chain(&self.runtimes)
                            .chain(self.types.iter().flat_map(|t| &t.info.stores))
                            .any(|each| each == store);
                        (taken || registry.offer::<dyn ProgramStore>(store).is_none()).then(|| {
                            format!("the store {store:?} is taken or not one this build offers")
                        })
                    })
                });
                let problem = problem.or_else(|| {
                    let provider = kind.models.as_deref()?;
                    self.models
                        .add(&kind.id, provider, registry)
                        .err()
                        .map(|why| format!("its models are not listed: {why}"))
                });
                if let Some(problem) = problem {
                    tracing::warn!(extension = id.as_str(), "not listed: {problem}");
                    continue;
                }
                self.types.push(AddedType {
                    info: kind,
                    extension: origin.to_owned(),
                    extension_title: info.title.clone(),
                    publisher: info.publisher.clone(),
                });
            }
        }
        self.arm()
    }

    /// The built-in stores over this user's programs folder, with the options `[host.store]` of `config` sets.
    pub(crate) fn built_in(config: &crate::config::Config) -> Result<Self, String> {
        let root = Shelf::default_root().ok_or("this user has no data folder")?;
        let shelf = Shelf::configured(root).map_err(|error| error.to_string())?;
        Self::built_in_over(shelf, crate::store::programs::Options::from_config(config))
    }

    /// The built-in stores over `shelf`, run with `options`.
    fn built_in_over(
        shelf: Shelf,
        options: crate::store::programs::Options,
    ) -> Result<Self, String> {
        let registry = crate::store::registry::built_in()?;
        Ok(Self::new(
            Arc::new(Programs::new(shelf, Arc::clone(&registry)).options(options)),
            agent_stores(crate::bundled::ALL),
        )
        .with_included_extensions(&registry)
        .with_included_runtimes(&registry))
    }
}

impl Stores {
    /// The rows of `store/list`: the Agents type's stores, or with `{"kind": "programs"}` every other program a library offers.
    pub(super) fn list_rows(&self, asked: &ListParams) -> Result<Vec<StoreRow>, Failed> {
        // The Agents type's stores, or with `{"kind": "programs"}` every other program a library offers: the runtimes and
        // the programs of each type a library adds, each row naming its library and, when a type claims it, the type and
        // the library's title.
        let programs = match asked.kind.as_deref() {
            None | Some("agents") => false,
            Some("programs") => true,
            Some(_) => {
                return Err((BAD_PARAMS, "kind is agents or programs".to_owned()));
            }
        };
        let mut rows: Vec<(&str, Option<&str>)> = Vec::new();
        if programs {
            rows.extend(self.runtimes.iter().map(|id| (id.as_str(), None)));
            for added in &self.types {
                rows.extend(
                    added
                        .info
                        .stores
                        .iter()
                        .map(|id| (id.as_str(), Some(added.info.id.as_str()))),
                );
            }
        } else {
            rows.extend(self.providers.iter().map(|id| (id.as_str(), None)));
        }
        let ids: Vec<&str> = rows.iter().map(|(id, _)| *id).collect();
        let listed = self.programs.list(&ids).map_err(|error| refusal(&error))?;
        let mut stores = Vec::new();
        for (each, (_, of_type)) in listed.iter().zip(&rows) {
            let mut row = StoreRow {
                info: Typed(each.info.clone()),
                provider: each.provider.clone(),
                library: None,
                of_type: None,
                library_title: None,
            };
            if programs {
                row.library = self.programs.library_of(&each.provider);
                if let Some(of_type) = of_type {
                    row.of_type = Some((*of_type).to_owned());
                    // The library's own name for itself: the title of the extension that adds the type.
                    if let Some(added) = self.types.iter().find(|added| added.info.id == *of_type) {
                        row.library_title = Some(added.extension_title.clone());
                    }
                }
            }
            stores.push(row);
        }
        Ok(stores)
    }

    /// The request that asks `store`'s publisher for its newest version, as the cache runs it.
    fn asker(
        &self,
        store: Arc<dyn canoa::store::ProgramStore>,
        channel: Option<String>,
    ) -> crate::store::caches::Fetch {
        let programs = Arc::clone(&self.programs);
        Arc::new(move || {
            let latest = programs
                .latest(&*store, channel.clone())
                .map_err(|error| refusal(&error))?;
            json_of(&latest)
        })
    }

    /// `store/overview` `{"kind"?}` -> `{"stores": [row]}`: each row of `store/list` with its `report` (the copies found, as
    /// `store/report` answers with no probe) or, when that cannot be had, a `problem`, and the newest version the cache keeps
    /// as `latest` with `checked` (milliseconds since the epoch) and `stale`. Nothing asks a publisher, so one round trip shows
    /// the Store; a program with no `latest` is asked about with `store/latest`.
    fn overview(&self, params: &Value) -> Result<Value, Failed> {
        let asked: ListParams = read("store/overview", params)?;
        let mut stores = Vec::new();
        for row in self.list_rows(&asked)? {
            let provider = row.provider.clone();
            let mut shown = OverviewRow {
                row,
                report: None,
                problem: None,
                latest: None,
            };
            let report = self.store_named(&provider).and_then(|(_, store)| {
                self.programs
                    .report(&*store, false, None)
                    .map_err(|error| refusal(&error))
                    .map(Typed)
            });
            match report {
                Ok(report) => shown.report = Some(report),
                Err((_, why)) => shown.problem = Some(why),
            }
            shown.latest = self.caches.latest.peek(&provider, None);
            stores.push(shown);
        }
        Ok(reply(&Overview { stores }))
    }

    /// Lists again, on this thread, the models of each Store type whose kept list is past `[host.store] models_ttl`.
    pub(crate) fn refresh_models(&self) {
        for type_id in self.caches.models.expired() {
            if let Some(held) = self.models.of(&type_id) {
                let _ = self.model_rows_asked(held, true);
            }
        }
    }

    /// Asks again, on this thread, each catalog kept for a Store type that is past its time, in the `[store]` table `store`.
    pub(crate) fn refresh_sources(&self, store: &Value) {
        let run = self.catalog_run();
        for scope in self.catalog_types() {
            if scope.format.is_none() {
                continue;
            }
            for merged in crate::store::catalogs::merge(
                &scope,
                crate::store::catalogs::table_of(store, &scope.id),
            ) {
                if let Ok(entry) = merged.parsed {
                    run.renew(&scope, &entry);
                }
            }
        }
    }

    /// Asks again, on this thread, the publishers whose kept version has gone stale.
    pub(crate) fn refresh_latest(&self) {
        for (provider, channel) in self.caches.latest.stale() {
            let Ok((_, store)) = self.store_named(&provider) else {
                continue;
            };
            let fetch = self.asker(store, channel.clone());
            self.caches
                .latest
                .renew(&provider, channel.as_deref(), &fetch);
        }
    }
}

mod models;
mod models_catalog;
#[cfg(test)]
#[path = "stores/releases_tests.rs"]
mod releases_tests;
mod source;

type Failed = (i32, String);

fn json_of<T: ToValue>(value: &T) -> Result<Value, Failed> {
    let value = value
        .to_value()
        .map_err(|error| (REFUSED, error.to_string()))?;
    serde_json::to_value(guatiao_serde::Serializable::from(&value))
        .map_err(|error| (REFUSED, error.to_string()))
}

fn from_json<T: FromValue>(value: &Value, what: &str) -> Result<T, Failed> {
    let value = guatiao_serde::adapt::to_value_in(value, Alloc::rust())
        .map_err(|_| (BAD_PARAMS, format!("{what} cannot be read")))?;
    T::from_value(&value).map_err(|error| (BAD_PARAMS, format!("{what}: {error}")))
}

fn text<'a>(params: &'a Value, key: &str) -> Result<&'a str, Failed> {
    params
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| (BAD_PARAMS, format!("{key} is missing or not text")))
}

fn refusal(error: &StoreError) -> Failed {
    match error {
        StoreError::Unknown(_) => (NOT_FOUND, error.to_string()),
        StoreError::Settings(_) => (BAD_PARAMS, error.to_string()),
        _ => (REFUSED, error.to_string()),
    }
}

impl Stores {
    /// The store the provider `provider` is, when this host has it.
    fn store_named(
        &self,
        provider: &str,
    ) -> Result<(String, Arc<dyn canoa::store::ProgramStore>), Failed> {
        if !self
            .providers
            .iter()
            .chain(&self.runtimes)
            .chain(self.types.iter().flat_map(|t| &t.info.stores))
            .any(|known| known == provider)
        {
            return Err((NOT_FOUND, format!("this host has no store {provider}")));
        }
        let store = self
            .programs
            .store(provider, &StoreSettings::default())
            .map_err(|error| refusal(&error))?;
        Ok((provider.to_owned(), store))
    }

    /// The answer to a read: `store/list`, `store/report`, `store/latest` or `store/plan`.
    pub(crate) fn read(
        &self,
        method: &str,
        params: &Value,
        owner: Option<&str>,
    ) -> Result<Value, Failed> {
        if method == "store/extensions" {
            let types: Vec<TypeRow> = self
                .types
                .iter()
                .map(|t| TypeRow {
                    id: t.info.id.clone(),
                    title: t.info.title.clone(),
                    icon: t.info.icon.clone(),
                    stores: t.info.stores.clone(),
                    extension: t.extension.clone(),
                    extension_title: t.extension_title.clone(),
                    publisher: t.publisher.clone(),
                    models: self.models.of(&t.info.id).map(|held| TypeModels {
                        provider: t.info.models.clone(),
                        title: held.info.title.clone(),
                    }),
                })
                .collect();
            return Ok(reply(&Types { types }));
        }
        if method == "store/list" {
            let asked: ListParams = read(method, params)?;
            return Ok(reply(&StoreList {
                stores: self.list_rows(&asked)?,
            }));
        }
        if method == "store/overview" {
            return self.overview(params);
        }
        match method {
            "store/report" => {
                let asked: ReportParams = read(method, params)?;
                let (_, store) = self.store_named(&asked.provider)?;
                let report = self
                    .programs
                    .report(&*store, asked.probe == Some(true), asked.pick.as_deref())
                    .map_err(|error| refusal(&error))?;
                Ok(reply(&Typed(report)))
            }
            "store/latest" => {
                let asked: LatestParams = read(method, params)?;
                let (provider, store) = self.store_named(&asked.provider)?;
                self.caches.latest.get(
                    &provider,
                    asked.channel.as_deref(),
                    asked.refresh == Some(true),
                    self.asker(store, asked.channel.clone()),
                )
            }
            "store/plan" => {
                let asked: PlanParams = read(method, params)?;
                let (provider, store) = self.store_named(&asked.provider)?;
                let plan = self.plan_of(
                    (&provider, &*store),
                    asked.action,
                    (asked.channel, asked.version),
                    owner,
                )?;
                Ok(reply(&Typed(plan)))
            }
            _ => Err((NO_METHOD, "this host has no such method".to_owned())),
        }
    }

    /// The plan of `action` for the program of `store`, kept for `owner` alone so that only the caller that may apply it can: a
    /// read-only key's is not kept, and one caller's cannot replace or push out another one's.
    fn plan_of(
        &self,
        (provider, store): (&str, &dyn canoa::store::ProgramStore),
        action: Action,
        (channel, version): (Option<String>, Option<String>),
        owner: Option<&str>,
    ) -> Result<InstallPlan, Failed> {
        let mut plan = match owner {
            Some(owner) => self
                .programs
                .plan_for(owner, provider, store, action, channel, version),
            None => self
                .programs
                .plan_to_read(provider, store, action, channel, version),
        }
        .map_err(|error| refusal(&error))?;
        if action == Action::Uninstall
            && let Some(note) = self.removal_note(provider)
        {
            plan.notices.push(note);
        }
        Ok(plan)
    }

    /// `store/rollback` and `store/remove`.
    pub(crate) fn change(&self, method: &str, params: &Value) -> Result<Value, Failed> {
        let named: StoreParams = read(method, params)?;
        match method {
            "store/rollback" => self
                .rollback_provider(&named.provider)
                .map(|row| reply(&row)),
            "store/remove" => self.remove_provider(&named.provider).map(|row| reply(&row)),
            _ => Err((NO_METHOD, "this host has no such method".to_owned())),
        }
    }

    /// `store/rollback` of the program of the store `provider`.
    pub(crate) fn rollback_provider(&self, provider: &str) -> Result<RolledBack, Failed> {
        let (provider, store) = self.store_named(provider)?;
        let _forget = models::Forget(&self.caches.models);
        let current = self
            .programs
            .rollback(&*store)
            .map_err(|error| refusal(&error))?;
        Ok(RolledBack {
            provider,
            version: current.version,
            dir: current.dir,
        })
    }

    /// `store/remove` of the program of the store `provider`.
    pub(crate) fn remove_provider(&self, provider: &str) -> Result<Removed, Failed> {
        let (provider, store) = self.store_named(provider)?;
        let _forget = models::Forget(&self.caches.models);
        self.programs
            .remove(&*store)
            .map_err(|error| refusal(&error))?;
        Ok(Removed {
            provider,
            removed: true,
        })
    }
}

impl Stores {
    /// A program's plan for `action`, kept under `owner` alone so that only `owner` can apply it.
    pub(crate) fn plan_kept_for(
        &self,
        owner: &str,
        provider: &str,
        action: Action,
        version: Option<&str>,
    ) -> Result<InstallPlan, Failed> {
        let (provider, store) = self.store_named(provider)?;
        self.plan_of(
            (&provider, &*store),
            action,
            (None, version.map(str::to_owned)),
            Some(owner),
        )
    }

    /// The plan kept for `owner` under `token`, as it would be applied.
    pub(crate) fn kept(&self, owner: &str, provider: &str, token: &str) -> Option<InstallPlan> {
        self.programs.kept_plan(owner, provider, token)
    }

    /// The plan for `action` that no key holds: made to be read, so no apply can name it.
    pub(crate) fn plan_to_show(
        &self,
        provider: &str,
        action: &str,
        version: Option<&str>,
    ) -> Result<InstallPlan, Failed> {
        let action: Action = from_json(
            &Value::String(action.to_owned()),
            "action (install, update or uninstall)",
        )?;
        let (provider, store) = self.store_named(provider)?;
        self.plan_of(
            (&provider, &*store),
            action,
            (None, version.map(str::to_owned)),
            None,
        )
    }

    /// Gives up the plan kept for `owner` under `token`.
    pub(crate) fn forget(&self, owner: &str, provider: &str, token: &str) {
        self.programs.forget_plan(owner, provider, token);
    }

    /// Whether `path` is on, in or holding a place of the protected list.
    pub(crate) fn protects(&self, path: &std::path::Path) -> bool {
        self.programs.protects_place(path)
    }

    /// The version the managed copy of `provider`'s program would go back to.
    pub(crate) fn previous_version(&self, provider: &str) -> Result<Option<String>, Failed> {
        let (_, store) = self.store_named(provider)?;
        self.programs
            .previous_version(&*store)
            .map_err(|error| refusal(&error))
    }

    /// The version of the copy the host manages for `provider`'s program.
    pub(crate) fn managed_version(&self, provider: &str) -> Result<Option<String>, Failed> {
        let (_, store) = self.store_named(provider)?;
        self.programs
            .managed_version(&*store)
            .map_err(|error| refusal(&error))
    }

    /// The start of the managed copy of `provider`'s program, once its files check out against what was recorded; `None` when the
    /// host manages no copy of it.
    pub(crate) fn managed_launch(&self, provider: &str) -> Result<Option<String>, Failed> {
        let (_, store) = self.store_named(provider)?;
        if self
            .programs
            .managed_version(&*store)
            .map_err(|error| refusal(&error))?
            .is_none()
        {
            return Ok(None);
        }
        self.programs
            .launch(&*store)
            .map(|launch| Some(launch.path))
            .map_err(|error| refusal(&error))
    }

    /// Carries out the plan kept for `owner` under `token` with no one to ask: an install that needs a typed answer fails.
    pub(crate) fn apply_kept(
        &self,
        owner: &str,
        provider: &str,
        token: &str,
        cancel: Arc<AtomicBool>,
    ) -> Result<Applied, Failed> {
        let (provider, store) = self.store_named(provider)?;
        let plan = self.programs.kept_plan(owner, &provider, token).ok_or((
            REFUSED,
            "this host holds no such plan any more: plan again".to_owned(),
        ))?;
        let done = self.programs.apply_store_for(
            owner,
            store,
            &provider,
            &plan,
            Arc::new(crate::store::programs::Recorder::default()),
            cancel,
        );
        applied(&done)
    }
}

fn notification(request: &Value, job: &str, event: &Event) -> Vec<u8> {
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    let params = match event {
        Event::Say(line) => Progress {
            id,
            job: job.to_owned(),
            text: line.clone(),
            fraction: None,
        },
        Event::Progress(progress) => Progress {
            id,
            job: job.to_owned(),
            text: progress.label.clone(),
            fraction: progress.total.filter(|total| *total > 0).map(|total| {
                #[allow(clippy::cast_precision_loss, reason = "a fraction for a bar")]
                let fraction = (progress.done as f64 / total as f64).clamp(0.0, 1.0);
                fraction
            }),
        },
    };
    serde_json::to_vec(&Notification::new("store/progress", params)).unwrap_or_default()
}

/// What `store/apply` reports when it ends.
fn applied(
    done: &Result<Option<crate::store::programs::Applied>, StoreError>,
) -> Result<Applied, Failed> {
    match done {
        Ok(Some(applied)) => Ok(Applied {
            applied: true,
            version: Some(applied.current.version.clone()),
            dir: Some(applied.current.dir.clone()),
            lines: Some(applied.lines.clone()),
            job: None,
        }),
        Ok(None) => Ok(Applied {
            applied: false,
            version: None,
            dir: None,
            lines: None,
            job: None,
        }),
        Err(error) => Err(refusal(error)),
    }
}

impl Stores {
    /// A job that carries out the plan `params` names, put at the end of the queue; its row. The host takes its own copy of the
    /// plan now, so a plan does not expire while the jobs ahead of it run. `attach` is the link that follows the job.
    pub(crate) fn enqueue(
        &self,
        owner: &str,
        params: &Value,
        attach: Option<mpsc::Sender<Tell>>,
    ) -> Result<JobView, Failed> {
        let QueueParams { provider, plan } = read("store/queue", params)?;
        let (provider, store) = self.store_named(&provider)?;
        let held = self
            .programs
            .hold_plan(owner, &provider, &plan)
            .map_err(|error| refusal(&error))?;
        let info = store
            .describe()
            .map_err(|error| refusal(&StoreError::from(error)))?;
        let spec = Spec {
            owner: owner.to_owned(),
            provider: provider.clone(),
            program: info.program,
            title: info.title,
            action: json_of(&plan.action)?
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            version: plan.version.clone(),
        };
        let programs = Arc::clone(&self.programs);
        let caches = Arc::clone(&self.caches);
        let run: Run = Box::new(move |sink, cancel| {
            let done = match held {
                Some(made) => programs.apply_held(store, &provider, &made, sink, cancel),
                None => Ok(None),
            };
            // An install, update or removal changes what a Store type's models say.
            caches.models.clear();
            applied(&done)
        });
        Ok(self.jobs.submit(spec, run, attach))
    }

    /// `store/queue`, `store/jobs` and `store/job_cancel`.
    pub(crate) fn job_call(
        &self,
        owner: &str,
        method: &str,
        params: &Value,
    ) -> Result<Value, Failed> {
        match method {
            "store/queue" => Ok(reply(&JobRow {
                job: self.enqueue(owner, params, None)?,
            })),
            "store/job_cancel" => Ok(reply(&JobRow {
                job: self.jobs.cancel(text(params, "id")?)?,
            })),
            "store/job_answer" => Ok(reply(&JobRow {
                job: self.jobs.answer(
                    text(params, "id")?,
                    params.get("answer").unwrap_or(&Value::Null),
                )?,
            })),
            "store/jobs" => {
                if params
                    .get("watch")
                    .is_some_and(|watch| watch != &Value::Bool(false))
                {
                    return Err((
                        REFUSED,
                        "watching the jobs needs a link that can carry what they say".to_owned(),
                    ));
                }
                Ok(reply(&JobRows {
                    jobs: self.jobs.rows(),
                }))
            }
            _ => Err((NO_METHOD, "this host has no such method".to_owned())),
        }
    }

    /// The jobs, for a link that also watches them.
    pub(crate) fn jobs(&self) -> &Arc<Jobs> {
        &self.jobs
    }

    /// `store/apply`: starts a job for the plan the host made and handed back, and follows it on `channel`, which carries
    /// `store/progress` and `store/job` (its row, as its state or its question changes) until the answer. A question the install
    /// asks waits in the job for `store/job_answer`, on this link or any other. The link ending leaves the job to run. Other
    /// requests on the link are answered as they come by `others`.
    pub(crate) fn apply<C: Channel>(
        &self,
        owner: &str,
        request: &Value,
        channel: &C,
        others: &dyn Fn(&[u8]) -> Option<Vec<u8>>,
    ) -> Vec<u8> {
        let id = request.get("id").cloned().unwrap_or(Value::Null);
        let params = request.get("params").cloned().unwrap_or(Value::Null);
        let (out, events) = mpsc::channel();
        let row = match self.enqueue(owner, &params, Some(out)) {
            Ok(row) => row,
            Err((code, message)) => return error_line(&id, code, &message),
        };
        let job = row.id.clone();
        let gone = || {
            self.jobs.detach(&job);
            error_line(&id, REFUSED, "the link ended; the job goes on without it")
        };
        let row_line = |row: &JobView| {
            serde_json::to_vec(&Notification::new(
                "store/job",
                JobChanged {
                    id: id.clone(),
                    job: row.clone(),
                },
            ))
            .unwrap_or_default()
        };
        // The link is told which job its request became before anything else, so it can stop the job at once.
        if channel.send(&row_line(&row)).is_err() {
            return gone();
        }
        loop {
            match events.recv_timeout(POLL) {
                Ok(Tell::Event(event)) => {
                    if channel.send(&notification(request, &job, &event)).is_err() {
                        return gone();
                    }
                }
                Ok(Tell::Row(row)) => {
                    if channel.send(&row_line(&row)).is_err() {
                        return gone();
                    }
                }
                Ok(Tell::Done(done)) => {
                    return match done {
                        Ok(mut result) => {
                            result.job = Some(job.clone());
                            serde_json::to_vec(&Reply {
                                jsonrpc: Version,
                                id: id.clone(),
                                result,
                            })
                            .unwrap_or_default()
                        }
                        Err((code, message)) => error_line(&id, code, &message),
                    };
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    return error_line(&id, REFUSED, "the install ended without an answer");
                }
            }
            match channel.receive(Some(Duration::from_millis(1))) {
                Ok(Some(line)) => {
                    if let Some(reply) = others(&line)
                        && channel.send(&reply).is_err()
                    {
                        return gone();
                    }
                }
                Err(Failure::Timeout) => {}
                Ok(None) | Err(_) => return gone(),
            }
        }
    }
}

#[cfg(test)]
mod programs_tests {
    use serde_json::json;

    #[test]
    fn the_stores_run_with_the_store_options_of_canoa_cfg() {
        let root = crate::test_isolation::temp_dir()
            .join(format!("canoa-store-options-{}", std::process::id()));
        let text = "[host.store]
protected = [\"/private-place\"]
credential_variables = [\"*\"]
verify_copies = true
";
        let config = crate::config::Config::from_str_in(text, std::path::Path::new("."))
            .expect("the config parses");
        let stores = Stores::built_in_over(
            Shelf::unchecked(&root),
            crate::store::programs::Options::from_config(&config),
        )
        .expect("the built-in stores");
        let options = stores.programs.settings();
        assert_eq!(options.protected, vec!["/private-place".to_owned()]);
        assert_eq!(options.credential_variables, vec!["*".to_owned()]);
        assert!(options.environment.is_empty());
        assert!(options.verify_copies);

        let plain = crate::config::Config::from_str_in("", std::path::Path::new("."))
            .expect("an empty config parses");
        let stores = Stores::built_in_over(
            Shelf::unchecked(&root),
            crate::store::programs::Options::from_config(&plain),
        )
        .expect("the built-in stores");
        assert_ne!(stores.programs.settings().protected, options.protected);
        assert!(!stores.programs.settings().environment.is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    use super::*;
    use crate::store::runtimes::extension_store_ids;

    fn stores(name: &str) -> (Stores, std::path::PathBuf) {
        let root = crate::test_isolation::temp_dir()
            .join(format!("canoa-program-list-{name}-{}", std::process::id()));
        let registry = crate::store::registry::built_in().expect("the built-in stores");
        let programs = Programs::new(Shelf::unchecked(&root), Arc::clone(&registry));
        let stores = Stores::new(Arc::new(programs), agent_stores(crate::bundled::ALL))
            .with_included_extensions(&registry)
            .with_included_runtimes(&registry);
        (stores, root)
    }

    fn programs(stores: &Stores) -> Value {
        stores
            .read("store/list", &json!({"kind": "programs"}), None)
            .expect("the programs")
    }

    fn programs_of(listed: &Value) -> Vec<(String, String)> {
        listed["stores"]
            .as_array()
            .expect("a list")
            .iter()
            .map(|store| {
                (
                    store["provider"].as_str().expect("provider").to_owned(),
                    store["program"].as_str().expect("program").to_owned(),
                )
            })
            .collect()
    }

    fn row<'a>(listed: &'a Value, provider: &str) -> &'a Value {
        listed["stores"]
            .as_array()
            .expect("a list")
            .iter()
            .find(|store| store["provider"] == provider)
            .unwrap_or_else(|| panic!("{provider} is listed in {listed}"))
    }

    #[test]
    fn every_catalog_a_scope_offers_names_a_generator_this_host_has() {
        let (stores, root) = stores("sources");
        let sources = stores.sources();
        let mut checked = 0;
        for scope in stores.catalog_types() {
            for default in &scope.defaults {
                if let Some(generator) = &default.generator {
                    assert!(
                        sources
                            .content()
                            .generators()
                            .any(|(info, _)| info.id == *generator),
                        "the catalog {:?} of {:?} names the generator {generator:?}, which this host does not offer",
                        default.label,
                        scope.id
                    );
                }
                checked += 1;
            }
        }
        assert!(checked > 5, "the scopes offer their catalogs: {checked}");
        assert!(
            sources
                .content()
                .generators()
                .any(|(info, _)| info.id == "agy_releases"),
            "Antigravity's releases are a generator"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn every_program_a_library_offers_is_listed_in_one_store_apart_from_the_agents() {
        let (stores, root) = stores("all");
        let registry = crate::store::registry::built_in().expect("the built-in stores");
        let agents = agent_stores(crate::bundled::ALL);
        let in_types = extension_store_ids(&registry);
        let mut expected = runtimes_in(&registry, &agents, &in_types, std::env::consts::OS);
        expected.extend(in_types);
        // PowerShell is offered on Windows and Linux only, so macOS has the five of the node, python, piper, foundry and bitwarden
        // stores.
        assert!(
            expected.len() > 4,
            "the libraries offer the runtimes and the programs of their types: {expected:?}"
        );
        let listed = programs(&stores);
        let found: Vec<String> = programs_of(&listed)
            .into_iter()
            .map(|(provider, _)| provider)
            .collect();
        let mut sorted = found.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), found.len(), "a program is listed once");
        for id in &expected {
            assert!(found.contains(id), "{id} is listed in {found:?}");
        }
        assert_eq!(found.len(), expected.len(), "nothing else is listed");
        assert!(
            found.iter().all(|id| !agents.contains(id)),
            "no agent's store is listed with the programs: {found:?}"
        );
        for store in listed["stores"].as_array().expect("a list") {
            assert!(
                store["library"]
                    .as_str()
                    .is_some_and(|name| !name.is_empty()),
                "each program names the library that offers it: {store}"
            );
            assert!(
                store["icon"].is_string()
                    && store["summary"].is_string()
                    && store["commands"].is_array(),
                "each says what it is, its icon and which commands it provides: {store}"
            );
        }
        let agent_list = stores
            .read("store/list", &json!({}), None)
            .expect("the agents");
        assert!(
            programs_of(&agent_list)
                .iter()
                .all(|(provider, _)| !found.contains(provider)),
            "an agent's program is the agents' alone"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_parameter_of_the_wrong_type_is_refused_naming_it() {
        let (stores, root) = stores("typed");
        let refused = |method: &str, params: Value, member: &str| {
            let (code, why) = stores.read(method, &params, None).expect_err("refused");
            assert_eq!(code, BAD_PARAMS, "{why}");
            assert!(why.contains(member), "{member} in {why}");
        };
        refused("store/list", json!({"kind": 3}), "kind");
        refused("store/report", json!({"provider": 3}), "provider");
        refused("store/plan", json!({"provider": "node_store"}), "action");
        refused(
            "store/plan",
            json!({"provider": "node_store", "action": 3}),
            "action",
        );
        refused(
            "store/report",
            json!({"provider": "node_store", "probe": "yes"}),
            "probe",
        );
        refused(
            "store/report",
            json!({"provider": "node_store", "pick": 4}),
            "pick",
        );
        refused(
            "store/latest",
            json!({"provider": "node_store", "refresh": "now"}),
            "refresh",
        );
        refused(
            "store/latest",
            json!({"provider": "node_store", "channel": 1}),
            "channel",
        );
        let (code, why) = stores
            .enqueue(
                "owner",
                &json!({"provider": "node_store", "plan": "x"}),
                None,
            )
            .expect_err("refused");
        assert_eq!(code, BAD_PARAMS, "{why}");
        assert!(why.contains("plan"), "plan in {why}");
        refused(
            "store/plan",
            json!({"provider": "node_store", "action": "install", "channel": 4}),
            "channel",
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_types_and_the_stores_have_the_members_the_app_reads() {
        let (stores, root) = stores("members");
        let types = stores
            .read("store/extensions", &json!({}), None)
            .expect("the types");
        let piper = types["types"]
            .as_array()
            .expect("a list")
            .iter()
            .find(|each| each["id"] == canoa_piper::STORE_TYPE)
            .expect("piper's type");
        for member in [
            "id",
            "title",
            "icon",
            "stores",
            "extension",
            "extension_title",
            "publisher",
            "models",
        ] {
            assert!(piper.get(member).is_some(), "{member} in {piper}");
        }
        let overview = stores
            .read("store/overview", &json!({"kind": "programs"}), None)
            .expect("the overview");
        let node = row(&overview, "node_store");
        assert!(
            node.get("report").is_some() || node.get("problem").is_some(),
            "a row says what was found or why not: {node}"
        );
        assert!(node["provider"].is_string() && node["program"].is_string());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_program_names_its_library_and_the_type_that_claims_it_and_the_old_kinds_are_gone() {
        let (stores, root) = stores("kinds");
        let listed = programs(&stores);
        let node = row(&listed, "node_store");
        assert_eq!(node["library"], canoa_node::LIBRARY);
        assert!(node["type"].is_null(), "a runtime belongs to no type");
        for (provider, library, kind) in [
            ("piper_store", canoa_piper::LIBRARY, canoa_piper::STORE_TYPE),
            (
                "foundry_store",
                canoa_foundry::LIBRARY,
                canoa_foundry::STORE_TYPE,
            ),
        ] {
            let each = row(&listed, provider);
            assert_eq!(each["library"], library, "{provider}");
            assert_eq!(each["type"], kind, "{provider}");
        }
        assert_eq!(row(&listed, "bitwarden_store")["type"], "secrets");
        for old in ["runtimes", "extension", "toys"] {
            let refused = stores.read("store/list", &json!({"kind": old}), None);
            assert_eq!(refused.expect_err("refused").0, BAD_PARAMS, "{old}");
        }
        let found = programs_of(&listed);
        for program in ["node", "python", "rust"] {
            assert!(found.iter().any(|(_, each)| each == program), "{program}");
        }
        assert_eq!(
            found.iter().any(|(_, each)| each == "git-bash"),
            cfg!(windows)
        );
        assert_eq!(
            found.iter().any(|(_, each)| each == "powershell"),
            cfg!(any(windows, target_os = "linux"))
        );
        // Nothing is installed: a report asks the shelf and the search path, and each program's store answers it.
        for provider in ["node_store", "piper_store", "foundry_store"] {
            let report = stores.read("store/report", &json!({"provider": provider}), None);
            assert!(report.is_ok(), "{provider}: {report:?}");
        }
        let unknown = stores.read("store/report", &json!({"provider": "bun_store"}), None);
        assert_eq!(unknown.expect_err("unknown").0, NOT_FOUND);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_rust_program_is_a_runtime_with_its_releases_as_a_catalog_of_its_own_and_the_commands_it_puts_on_the_path()
     {
        let (stores, root) = stores("rust");
        let listed = programs(&stores);
        let rust = row(&listed, "rust_store");
        assert_eq!(rust["library"], canoa_rust::LIBRARY);
        assert!(rust["type"].is_null(), "a runtime belongs to no type");
        assert_eq!(rust["commands"], json!(["rustc", "cargo", "rustdoc"]));
        let scope = stores
            .catalog_types()
            .into_iter()
            .find(|scope| scope.id == "rust")
            .expect("the program's releases are a catalog scope");
        assert_eq!(scope.format.as_deref(), Some("canoa.releases/1"));
        let [default] = scope.defaults.as_slice() else {
            panic!("one default catalog: {:?}", scope.defaults);
        };
        assert_eq!(default.label, "rustlang", "a label the host keeps");
        assert_eq!(default.generator.as_deref(), Some("rust_releases"));
        assert_eq!(
            default.fields.get("source").and_then(Value::as_str),
            Some("https://static.rust-lang.org/dist/")
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_models_of_a_type_are_asked_apart_from_its_programs() {
        let (stores, root) = stores("models");
        let types = stores
            .read("store/extensions", &json!({}), None)
            .expect("the types");
        let types = types["types"].as_array().expect("a list");
        for (kind, models) in [
            (canoa_whisper::STORE_TYPE, "whisper_models"),
            (canoa_piper::STORE_TYPE, "piper_models"),
        ] {
            let added = types
                .iter()
                .find(|each| each["id"] == kind)
                .unwrap_or_else(|| panic!("{kind} is listed"));
            assert_eq!(added["models"]["provider"], models);
            assert_eq!(added["extension"], "built-in");
        }
        let secrets = types
            .iter()
            .find(|each| each["id"] == "secrets")
            .expect("the Secret providers type is listed");
        assert_eq!(secrets["stores"], json!(["bitwarden_store"]));
        assert!(secrets["models"].is_null());
        let voices = stores
            .voice_services()
            .contains(&("piper".to_owned(), "speech_say_piper".to_owned()));
        assert!(
            voices,
            "the type names the provider that speaks with its program"
        );
        assert!(
            stores.voice_settings("piper").is_none(),
            "nothing is installed, so no settings"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
