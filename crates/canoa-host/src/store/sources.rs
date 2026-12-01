//! The `catalog_source` providers this host offers: the two that ship with it (`read` and `command`, scripts written with the Canoa
//! SDK) and those the extensions of canoa.cfg add, all found the same way, through a Guatiao registry.
//!
//! `read` names a place the Store type reads itself (a git source, an address or a file), so the host's own reader for the type does
//! the reading and the provider only describes the form. `command` runs a program the person named and takes what it prints. Both
//! run through the spawner each `read` is handed: the person's own reach, with no other way to start a program or open a file.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "files and processes are std's"
)]

use std::sync::{Arc, Mutex, PoisonError};

use canoa::store::source::{CatalogSourceProvider, KIND, ReadRequest, SourceFetch, SourceInfo};
use coqui_acp_api::guatiao::library::{Object, ProviderError, Registry};
use coqui_acp_api::guatiao::{Secret, Status};
use coqui_acp_api::{
    FileInfo, HarnessNotice, ProcessSpawner, SecretBytes, SpawnSpec, SpawnedProcess, SpawnerInfo,
};
use coqui_acp_harness::LocalSpawner;

use crate::scripts::Bundle;
use crate::store::tools::{HttpTransport, LocalTools, ToolsLimits, Transport};

/// The sources that ship in the host, with the SDK modules they import.
static BUNDLE: Bundle = Bundle {
    name: "catalog-sources",
    libraries: &["catalog_sources"],
    files: &[
        (
            "catalog_sources/sources.js",
            include_str!("../../extensions/catalog_sources/sources.js"),
        ),
        (
            "catalog_sources/package.json",
            include_str!("../../extensions/catalog_sources/package.json"),
        ),
        (
            "catalog_sources/canoa_catalog_sources.guatiao",
            include_str!("../../extensions/catalog_sources/canoa_catalog_sources.guatiao"),
        ),
        (
            "catalog_sources/sdk/source.js",
            include_str!("../../extensions/sdk/source.js"),
        ),
        (
            "catalog_sources/sdk/kinds.js",
            include_str!("../../extensions/sdk/kinds.js"),
        ),
        (
            "catalog_sources/sdk/model.js",
            include_str!("../../extensions/sdk/model.js"),
        ),
        (
            "catalog_sources/sdk/wait.js",
            include_str!("../../extensions/sdk/wait.js"),
        ),
    ],
};

/// The spawner a source's `read` (or a model store's methods) is handed: this machine's, with the person's own reach, so a provider
/// runs a program as the person and reads a file anywhere their account can. It writes and removes nothing.
pub(crate) struct Reach(pub(crate) LocalSpawner);

fn refused(status: Status, why: impl AsRef<str>) -> ProviderError {
    ProviderError::new(status, why.as_ref())
}

impl ProcessSpawner for Reach {
    fn describe(&self) -> Result<SpawnerInfo, ProviderError> {
        self.0.describe()
    }

    fn spawn(&self, spec: SpawnSpec) -> Result<Object<dyn SpawnedProcess>, ProviderError> {
        self.0.spawn(spec)
    }

    fn write_file(
        &self,
        _path: &str,
        _bytes: Secret<SecretBytes>,
        _private: bool,
    ) -> Result<(), ProviderError> {
        Err(refused(
            Status::GUATIAO_ERR_UNSUPPORTED,
            "this spawner keeps no file",
        ))
    }

    fn read_file(&self, path: &str, max_bytes: u64) -> Result<Secret<SecretBytes>, ProviderError> {
        let path = std::path::Path::new(path);
        if !path.is_absolute() {
            return Err(refused(
                Status::GUATIAO_ERR_BAD_VALUE,
                "a file is read by its absolute path",
            ));
        }
        let meta = std::fs::metadata(path).map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound => refused(Status::GUATIAO_ERR_NOT_FOUND, "no such file"),
            _ => refused(Status::GUATIAO_ERR_INTERNAL, error.to_string()),
        })?;
        if !meta.is_file() {
            return Err(refused(Status::GUATIAO_ERR_NOT_FOUND, "not a file"));
        }
        if meta.len() > max_bytes {
            return Err(refused(
                Status::GUATIAO_ERR_BAD_VALUE,
                format!("the file is longer than {max_bytes} bytes"),
            ));
        }
        std::fs::read(path)
            .map(|bytes| Secret::new(SecretBytes::new(bytes)))
            .map_err(|error| refused(Status::GUATIAO_ERR_INTERNAL, error.to_string()))
    }

    fn file_info(&self, path: &str) -> Result<Option<FileInfo>, ProviderError> {
        match std::fs::metadata(path) {
            Ok(meta) if meta.is_file() => {
                let modified_ms = meta
                    .modified()
                    .ok()
                    .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |since| {
                        i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
                    });
                Ok(Some(FileInfo::new(meta.len(), modified_ms)))
            }
            _ => Ok(None),
        }
    }

    fn remove_file(&self, _path: &str) -> Result<(), ProviderError> {
        Err(refused(
            Status::GUATIAO_ERR_UNSUPPORTED,
            "this spawner removes no file",
        ))
    }

    fn notice(&self, notice: HarnessNotice) -> Result<(), ProviderError> {
        self.0.notice(notice)
    }
}

/// What a source's `fetch` reaches the network with: the host's own client, so the system's proxy and the operating system's
/// certificate verifier apply, and the limits `[host.store]` sets for what is only read.
#[derive(Clone, Debug)]
pub(crate) struct Fetching {
    transport: Arc<dyn Transport>,
    limits: ToolsLimits,
}

impl Default for Fetching {
    fn default() -> Self {
        Self {
            transport: Arc::new(HttpTransport::default()),
            limits: ToolsLimits::default(),
        }
    }
}

impl Fetching {
    /// Fetching through `transport`, waiting `connect` to connect and `response` for an answer.
    pub(crate) fn through(
        transport: Arc<dyn Transport>,
        connect: core::time::Duration,
        response: core::time::Duration,
    ) -> Self {
        Self {
            transport,
            limits: ToolsLimits {
                lookup_connect: connect,
                lookup_response: response,
                ..ToolsLimits::default()
            },
        }
    }

    /// Fetching through `transport` under `limits`.
    pub(crate) fn over(transport: Arc<dyn Transport>, limits: ToolsLimits) -> Self {
        Self { transport, limits }
    }

    /// Tools that reach `endpoints` and nothing else, over this client and these limits.
    pub(crate) fn tools(&self, endpoints: Vec<String>) -> LocalTools {
        LocalTools::new(Arc::clone(&self.transport), endpoints).limits(self.limits.clone())
    }

    /// The object a source's `read` is handed: it reaches `endpoints` and nothing else.
    fn object(&self, endpoints: Vec<String>) -> Object<dyn SourceFetch> {
        Fetch {
            tools: LocalTools::new(Arc::clone(&self.transport), endpoints)
                .limits(self.limits.clone()),
        }
        .into_object()
    }
}

/// [`SourceFetch`] over the host's checked fetch of a document.
struct Fetch {
    tools: LocalTools,
}

impl SourceFetch for Fetch {
    fn get_text(&self, url: &str, max_bytes: u64) -> Result<String, ProviderError> {
        use canoa::store::InstallTools as _;
        self.tools.fetch_text(url, max_bytes)
    }

    fn get_json(&self, url: &str, max_bytes: u64) -> Result<String, ProviderError> {
        let text = self.get_text(url, max_bytes)?;
        serde_json::from_str::<serde_json::Value>(&text)
            .map_err(|_| refused(Status::GUATIAO_ERR_BAD_VALUE, format!("{url} is not JSON")))?;
        Ok(text)
    }
}

/// The places a source may fetch from for one entry: the ones its description declares, and the `https` addresses the entry's own
/// values hold, which the person wrote into canoa.cfg.
fn reach(info: &SourceInfo, fields: &str) -> Vec<String> {
    let mut places = info.endpoints.clone();
    if let Ok(serde_json::Value::Object(values)) = serde_json::from_str(fields) {
        for value in values.values() {
            if let Some(text) = value.as_str()
                && let Some(rest) = text.strip_prefix("https://")
                && !rest.is_empty()
                && !places.iter().any(|each| each == text)
            {
                places.push(text.to_owned());
            }
        }
    }
    places
}

/// One provider this host offers.
#[derive(Clone)]
struct Held {
    registry: Arc<Registry>,
    /// The extension that brought it, none for a built-in one.
    extension: Option<String>,
    info: SourceInfo,
}

/// Every `catalog_source` provider this host offers: the built-in ones first, then each extension's in the order loaded.
#[derive(Clone, Default)]
pub(crate) struct Sources {
    held: Vec<Held>,
    fetching: Fetching,
    /// The content sources and catalog generators, which read through the same client.
    content: crate::content::Content,
}

impl core::fmt::Debug for Sources {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_list()
            .entries(self.held.iter().map(|each| &each.info.id))
            .finish()
    }
}

impl Sources {
    /// The providers that ship with this host: scripts it carries, found like any extension's. The registry is made once for each
    /// place the bundled files are kept.
    pub(crate) fn built_in() -> Self {
        static MADE: Mutex<Vec<(std::path::PathBuf, Sources)>> = Mutex::new(Vec::new());
        let home = crate::scripts::root();
        let mut made = MADE.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, sources)) = made.iter().find(|(place, _)| *place == home) {
            return sources.clone();
        }
        let sources = {
            let mut sources = Self::default();
            match BUNDLE.registry(&home) {
                Ok(registry) => {
                    if let Err(why) = sources.add(None, Arc::new(registry)) {
                        tracing::warn!("the built-in catalog sources were refused: {why}");
                    }
                }
                Err(why) => tracing::warn!("the built-in catalog sources are not offered: {why}"),
            }
            sources
        };
        made.push((home, sources.clone()));
        sources
    }

    /// Takes every `catalog_source` provider of `registry`, brought by the extension `extension` or built in. Nothing is taken
    /// when one is refused, or has an id another already has.
    pub(crate) fn add(
        &mut self,
        extension: Option<&str>,
        registry: Arc<Registry>,
    ) -> Result<(), String> {
        self.content.add(extension, &registry);
        let mut found = Vec::new();
        for provider in registry.providers(KIND) {
            let id = provider.id().to_owned();
            if crate::disabled::off::<dyn CatalogSourceProvider>(&id) {
                continue;
            }
            let offer = registry
                .offer::<dyn CatalogSourceProvider>(&id)
                .ok_or_else(|| format!("no provider {id}"))?
                .map_err(|_| format!("{id} is not a catalog_source"))?;
            let info = offer
                .default_instance()
                .ok_or_else(|| format!("{id} needs settings"))?
                .describe()
                .map_err(|error| error.to_string())?;
            if info.id != id {
                return Err(format!("{id} describes itself as {}", info.id));
            }
            if let Some(problem) = info.problem() {
                return Err(problem);
            }
            if self
                .held
                .iter()
                .map(|each| &each.info)
                .chain(found.iter().map(|each: &Held| &each.info))
                .any(|taken| taken.id == info.id)
            {
                return Err(format!("the source {id:?} is already offered"));
            }
            found.push(Held {
                registry: Arc::clone(&registry),
                extension: extension.map(str::to_owned),
                info,
            });
        }
        self.held.extend(found);
        Ok(())
    }

    /// A fetch that reaches `endpoints` and nothing else, as one a source's `read` is handed.
    pub(crate) fn fetch_of(&self, endpoints: Vec<String>) -> Object<dyn SourceFetch> {
        Fetch {
            tools: self.fetching.tools(endpoints).through(self.content.clone()),
        }
        .into_object()
    }

    #[cfg(test)]
    pub(crate) fn test_source(
        mut self,
        provider: impl canoa::content::ContentSourceProvider + 'static,
    ) -> Self {
        self.content = self.content.test_source(provider);
        self
    }

    /// These sources reaching the network through `fetching`.
    pub(crate) fn fetching(mut self, fetching: Fetching) -> Self {
        self.content = self.content.fetching(fetching.clone());
        self.fetching = fetching;
        self
    }

    /// The content sources and catalog generators this host offers.
    pub(crate) const fn content(&self) -> &crate::content::Content {
        &self.content
    }

    /// These sources keeping fetched repositories and cached documents under `folder`, reading documents of at most `bytes` unless
    /// asked for less, and keeping at most `cache_bytes` of them for `ttl`.
    pub(crate) fn content_in(
        mut self,
        folder: Option<&std::path::Path>,
        bytes: Option<u64>,
        cache_bytes: Option<u64>,
        ttl: core::time::Duration,
    ) -> Self {
        let documents = folder.map(|folder| folder.join("documents"));
        self.content = self
            .content
            .keeping_in(folder.map(|folder| folder.join("git")).as_deref())
            .document_bytes(bytes)
            .caching_in(documents.as_deref(), cache_bytes, ttl);
        self
    }

    /// Each provider and the extension that brought it.
    pub(crate) fn list(&self) -> impl Iterator<Item = (&SourceInfo, Option<&str>)> {
        self.held
            .iter()
            .map(|each| (&each.info, each.extension.as_deref()))
    }

    /// What the provider `id` describes, if this host offers it.
    #[cfg(test)]
    pub(crate) fn info(&self, id: &str) -> Option<&SourceInfo> {
        self.held
            .iter()
            .map(|each| &each.info)
            .find(|info| info.id == id)
    }

    /// The text of the catalog `entry` of the type `kind`, which a generator or a provider makes (an entry whose source is the
    /// catalog is read by [`content`](Self::content)).
    ///
    /// # Errors
    ///
    /// Why the generator or provider gave no catalog.
    pub(crate) fn make(
        &self,
        kind: &str,
        entry: &crate::store::catalogs::Entry,
    ) -> Result<String, String> {
        if let Some(generator) = &entry.generator {
            let mut fields = entry.fields.clone();
            let source = fields
                .remove("source")
                .and_then(|source| source.as_str().map(str::to_owned));
            let mut request = canoa::content::GenerateRequest::new(
                kind,
                entry.label.as_str(),
                source,
                serde_json::Value::Object(fields).to_string(),
            );
            request.pin.clone_from(&entry.pin);
            request.keys.clone_from(&entry.keys);
            return self.content.generate(generator, request, &entry.endpoints);
        }
        let mut request = ReadRequest::new(
            kind,
            entry.label.as_str(),
            serde_json::Value::Object(entry.fields.clone()).to_string(),
        )
        .signed_by(entry.keys.iter().cloned());
        if let Some(pin) = &entry.pin {
            request = request.pinned(pin.as_str());
        }
        self.read(&entry.provider, request)
    }

    /// The catalog the provider `id` answers with for `request`, or why it gave none.
    pub(crate) fn read(&self, id: &str, request: ReadRequest) -> Result<String, String> {
        let held = self
            .held
            .iter()
            .find(|each| each.info.id == id)
            .ok_or_else(|| format!("this host has no catalog source {id:?}"))?;
        if !held.info.serves(&request.kind) {
            return Err(format!(
                "the source {id:?} does not serve the type {:?}",
                request.kind
            ));
        }
        let fetch = self.fetching.object(reach(&held.info, &request.fields));
        held.registry
            .offer::<dyn CatalogSourceProvider>(id)
            .ok_or_else(|| format!("no provider {id}"))?
            .map_err(|_| format!("{id} is not a catalog_source"))?
            .default_instance()
            .ok_or_else(|| format!("{id} needs settings"))?
            .read(
                request,
                Reach(LocalSpawner::new()).into_object(),
                fetch,
                &crate::reach::host(),
            )
            .map_err(|error| error.to_string())
    }
}

#[cfg(test)]
#[path = "sources_tests.rs"]
pub(crate) mod tests;
