//! What the host reads catalogs and documents with: the content registry (`content_source` and `catalog_generator` providers) and the
//! client it reaches the network through, and the spawner the host lends a provider.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "files and processes are std's"
)]

use std::sync::Arc;

use coqui_acp_api::guatiao::library::{Object, ProviderError, Registry};
use coqui_acp_api::guatiao::{Secret, Status};
use coqui_acp_api::{
    FileInfo, HarnessNotice, ProcessSpawner, SecretBytes, SpawnSpec, SpawnedProcess, SpawnerInfo,
};
use coqui_acp_harness::LocalSpawner;

use crate::store::tools::{HttpTransport, LocalTools, ToolsLimits, Transport};

/// The spawner a catalog generator (or a model store's methods) is handed: this machine's, with the person's own reach, so a provider
/// runs a program as the person and reads a file anywhere their account can. It writes and removes nothing.
pub(crate) struct Reach(pub(crate) LocalSpawner);

fn refused(status: Status, why: impl AsRef<str>) -> ProviderError {
    ProviderError::new(status, why.as_ref())
}

impl ProcessSpawner for Reach {
    /// What the one this passes its calls to answers: no slot here works without it.
    fn has_slot(&self, slot: canoa::environment::spawner::ProcessSpawnerSlot) -> bool {
        self.0.has_slot(slot)
    }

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

/// What the content sources reach the network with: the host's own client, so the system's proxy and the operating system's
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
}

/// The content sources and catalog generators this host offers, and the client they read through.
#[derive(Clone, Default, Debug)]
pub(crate) struct Sources {
    fetching: Fetching,
    /// The content sources and catalog generators, which read through the same client.
    content: crate::content::Content,
}

impl Sources {
    /// The providers that ship with this host: the content sources and generators it carries.
    pub(crate) fn built_in() -> Self {
        Self::default()
    }

    /// Takes the content sources and catalog generators of `registry`, brought by the extension `extension` or built in.
    pub(crate) fn add(
        &mut self,
        extension: Option<&str>,
        registry: Arc<Registry>,
    ) -> Result<(), String> {
        self.content.add(extension, &registry);
        Ok(())
    }

    /// What a provider that reads documents is handed: the registry, reaching `endpoints` and nothing else.
    pub(crate) fn host_of(&self, endpoints: &[String]) -> Object<dyn canoa::content::ContentHost> {
        self.content.host_for(endpoints)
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

    /// The text of the catalog `entry` of the type `kind`, which its generator makes (an entry whose source is the catalog is read
    /// by [`content`](Self::content)).
    ///
    /// # Errors
    ///
    /// Why the generator gave no catalog.
    pub(crate) fn make(
        &self,
        kind: &str,
        entry: &crate::store::catalogs::Entry,
    ) -> Result<String, String> {
        let Some(generator) = &entry.generator else {
            return Err(format!(
                "the catalog {} names no generator to make it",
                entry.label
            ));
        };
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
        self.content.generate(generator, request, &entry.endpoints)
    }
}

#[cfg(test)]
#[path = "sources_tests.rs"]
pub(crate) mod tests;
