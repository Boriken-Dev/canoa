//! The knowledge providers of this host: each is a provider of the `kb_provider` kind, which the libraries of canoa.cfg's entries and
//! extensions add. Nothing here names a provider or a wiki: the knowledge tools of `canoa-kb` fan a search out to what this lists.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "the catalog is the host's"
)]

use std::sync::Arc;

use canoa::connection_layer::knowledge::{KnowledgeProviders, LoadedProvider};
use canoa::kb_provider::{
    KbDocument, KbHits, KbProvider, KbProviderInfo, KbReadRequest, KbSearchRequest,
};
use coqui_acp_api::guatiao::library::{ProviderError, Registry};

use crate::generation::{Following, Generations};

#[cfg(test)]
pub(crate) mod standin;

/// One provider a registry offers.
struct Entry {
    origin: String,
    registry: Arc<Registry>,
    key: String,
    info: KbProviderInfo,
}

impl Entry {
    fn with<T>(
        &self,
        body: impl FnOnce(&dyn KbProvider) -> Result<T, ProviderError>,
    ) -> Result<T, String> {
        let offer = self
            .registry
            .offer::<dyn KbProvider>(&self.key)
            .ok_or_else(|| format!("the provider {} is gone", self.key))?
            .map_err(|_| format!("{} is not a kb_provider", self.key))?;
        let instance = offer
            .default_instance()
            .ok_or_else(|| format!("{} needs settings", self.key))?;
        body(instance).map_err(|error| error.to_string())
    }
}

/// The knowledge providers this host offers, from every registry it was given.
pub(crate) struct ProviderCatalog {
    entries: Vec<Entry>,
}

impl core::fmt::Debug for ProviderCatalog {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_list()
            .entries(self.entries.iter().map(|entry| &entry.info.id))
            .finish()
    }
}

impl ProviderCatalog {
    /// A host that loaded none.
    #[cfg(test)]
    pub(crate) fn none() -> Arc<Self> {
        Arc::new(Self {
            entries: Vec::new(),
        })
    }

    /// The providers `registries` offer, each registry as its origin names it. A provider whose id an earlier one took, or that
    /// cannot be described, is left out and logged.
    pub(crate) fn from_arcs(registries: &[(String, Arc<Registry>)]) -> Arc<Self> {
        let mut entries: Vec<Entry> = Vec::new();
        for (origin, registry) in registries {
            let keys: Vec<String> = registry
                .offers::<dyn KbProvider>()
                .filter(|offer| !crate::disabled::off::<dyn KbProvider>(offer.id()))
                .filter_map(|offer| offer.key().map(str::to_owned))
                .collect();
            for key in keys {
                let Some(Ok(offer)) = registry.offer::<dyn KbProvider>(&key) else {
                    continue;
                };
                let Some(info) = offer
                    .default_instance()
                    .and_then(|provider| provider.describe().ok())
                else {
                    tracing::warn!(
                        origin,
                        provider = key,
                        "a knowledge provider cannot be described"
                    );
                    continue;
                };
                if let Some(problem) = info.problem() {
                    tracing::warn!(
                        origin,
                        provider = key,
                        "a knowledge provider is not offered: {problem}"
                    );
                    continue;
                }
                if entries.iter().any(|each| each.info.id == info.id) {
                    tracing::warn!(
                        origin,
                        provider = key,
                        "the knowledge provider {} is already offered",
                        info.id
                    );
                    continue;
                }
                entries.push(Entry {
                    origin: origin.clone(),
                    registry: Arc::clone(registry),
                    key,
                    info,
                });
            }
        }
        Arc::new(Self { entries })
    }

    /// The providers the libraries of `config`'s entries and extensions add.
    pub(crate) fn of(config: &crate::config::Config) -> Arc<Self> {
        Self::from_arcs(&crate::control::providers::loaded(config))
    }

    fn entry(&self, id: &str) -> Result<&Entry, String> {
        self.entries
            .iter()
            .find(|entry| entry.info.id == id)
            .ok_or_else(|| format!("this host has no knowledge provider {id}"))
    }
}

/// The knowledge providers of whatever generation is in force when a search or a read asks, so a provider an extension installed
/// into the running host is searched by the next one.
pub(crate) struct FollowingProviders(Following<ProviderCatalog>);

impl FollowingProviders {
    /// The providers of each generation `generations` publishes.
    pub(crate) fn new(generations: Arc<Generations>) -> Arc<Self> {
        Arc::new(Self(Following::new(generations, |generation| {
            ProviderCatalog::from_arcs(generation.libraries())
        })))
    }
}

impl KnowledgeProviders for FollowingProviders {
    fn list(&self) -> Vec<LoadedProvider> {
        self.0.get().list()
    }

    fn search(&self, provider: &str, request: KbSearchRequest) -> Result<KbHits, String> {
        self.0.get().search(provider, request)
    }

    fn read(&self, provider: &str, request: KbReadRequest) -> Result<KbDocument, String> {
        self.0.get().read(provider, request)
    }
}

impl KnowledgeProviders for ProviderCatalog {
    fn list(&self) -> Vec<LoadedProvider> {
        self.entries
            .iter()
            .map(|entry| LoadedProvider::new(entry.info.clone(), entry.origin.clone()))
            .collect()
    }

    fn search(&self, provider: &str, request: KbSearchRequest) -> Result<KbHits, String> {
        self.entry(provider)?
            .with(|each| each.search(request, &crate::reach::host()))
    }

    fn read(&self, provider: &str, request: KbReadRequest) -> Result<KbDocument, String> {
        let entry = self.entry(provider)?;
        if !entry.info.reads {
            return Err(format!("the knowledge provider {provider} does not read"));
        }
        entry.with(|each| each.read(request, &crate::reach::host()))
    }
}
