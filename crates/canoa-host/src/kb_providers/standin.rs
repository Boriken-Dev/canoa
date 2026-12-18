//! A stand-in extension: a library of its own that offers knowledge providers, as an extension of canoa.cfg would.

use canoa::kb_provider::{
    KbDocument, KbHit, KbHits, KbProvider, KbProviderInfo, KbReadRequest, KbSearchRequest,
};
use canoa::reach::HostReach;
use coqui_acp_api::guatiao::Provider;
use coqui_acp_api::guatiao::library::{ProviderError, Registry};

use super::ProviderCatalog;

/// A provider tied to the overlay `team` that finds its one page for any query and reads it.
#[derive(Default, Debug, Provider)]
#[provider(KbProvider, id = "wiki_provider", crate = ::coqui_acp_api::guatiao)]
pub(crate) struct Wiki;

impl KbProvider for Wiki {
    fn describe(&self) -> Result<KbProviderInfo, ProviderError> {
        let mut info = KbProviderInfo::new("wiki", "Team wiki");
        info.overlays = vec!["team".to_owned()];
        info.reads = true;
        Ok(info)
    }

    fn search(
        &self,
        request: KbSearchRequest,
        reach: &dyn HostReach,
    ) -> Result<KbHits, ProviderError> {
        crate::reach::seen::note("kb_provider", reach);
        Ok(KbHits::new(vec![KbHit::new(
            "Deploys",
            format!("how {} is deployed", request.query),
            "wiki/deploys",
            0.9,
        )]))
    }

    fn read(
        &self,
        request: KbReadRequest,
        _reach: &dyn HostReach,
    ) -> Result<KbDocument, ProviderError> {
        Ok(KbDocument::new(
            "Deploys",
            format!("page {}", request.reference),
        ))
    }
}

/// A global provider that cannot be searched and does not read.
#[derive(Default, Debug, Provider)]
#[provider(KbProvider, id = "tickets_provider", crate = ::coqui_acp_api::guatiao)]
pub(crate) struct Tickets;

impl KbProvider for Tickets {
    fn describe(&self) -> Result<KbProviderInfo, ProviderError> {
        Ok(KbProviderInfo::new("tickets", "Tickets"))
    }

    fn search(
        &self,
        _request: KbSearchRequest,
        _reach: &dyn HostReach,
    ) -> Result<KbHits, ProviderError> {
        Err(ProviderError::new(
            coqui_acp_api::guatiao::Status::GUATIAO_ERR_GONE,
            "the ticket system is down",
        ))
    }
}

/// A provider whose id is not a word, which a host does not offer.
#[derive(Default, Debug, Provider)]
#[provider(KbProvider, id = "bad_provider", crate = ::coqui_acp_api::guatiao)]
pub(crate) struct Bad;

impl KbProvider for Bad {
    fn describe(&self) -> Result<KbProviderInfo, ProviderError> {
        Ok(KbProviderInfo::new("Bad Id", "Bad"))
    }

    fn search(
        &self,
        _request: KbSearchRequest,
        _reach: &dyn HostReach,
    ) -> Result<KbHits, ProviderError> {
        Ok(KbHits::new(Vec::new()))
    }
}

mod library {
    use super::{Bad, Tickets, Wiki};

    coqui_acp_api::guatiao::local_providers!(
        id = "knowledge",
        version = "1.0.0",
        providers = [Wiki, Tickets, Bad]
    );
}

/// The registry of the stand-in extension.
pub(crate) fn registry() -> Registry {
    let mut registry = Registry::new("canoa", env!("CARGO_PKG_VERSION"));
    let loading = registry
        .register_local("knowledge", library::library)
        .expect("registers");
    assert!(loading.loaded().is_some(), "the stand-in is accepted");
    registry
}

/// The catalog of the stand-in extension.
pub(crate) fn with_extension() -> std::sync::Arc<ProviderCatalog> {
    ProviderCatalog::from_arcs(&[("knowledge".to_owned(), std::sync::Arc::new(registry()))])
}

#[cfg(test)]
mod tests {
    use canoa::connection_layer::knowledge::KnowledgeProviders as _;

    use super::*;

    #[test]
    fn the_catalog_lists_the_providers_that_can_be_offered_and_asks_them() {
        let catalog = with_extension();
        let listed = catalog.list();
        let ids: Vec<&str> = listed.iter().map(|each| each.info.id.as_str()).collect();
        assert_eq!(
            ids,
            ["tickets", "wiki"],
            "a provider whose id is no word is left out"
        );
        assert_eq!(listed[1].origin, "knowledge");
        let found = catalog
            .search("wiki", KbSearchRequest::new("canoa", 5))
            .expect("answers");
        assert_eq!(found.hits[0].reference, "wiki/deploys");
        assert_eq!(found.hits[0].text, "how canoa is deployed");
        let page = catalog
            .read("wiki", KbReadRequest::new("wiki/deploys"))
            .expect("reads");
        assert_eq!(page.text, "page wiki/deploys");
        assert!(
            catalog
                .search("tickets", KbSearchRequest::new("x", 5))
                .is_err_and(|why| why.contains("down"))
        );
        assert!(
            catalog
                .read("tickets", KbReadRequest::new("x"))
                .is_err_and(|why| why.contains("does not read"))
        );
        assert!(
            catalog
                .search("missing", KbSearchRequest::new("x", 5))
                .is_err_and(|why| why.contains("no knowledge provider"))
        );
    }

    #[test]
    fn a_provider_an_extension_brings_is_searched_once_it_is_installed_into_the_running_host() {
        use std::sync::Arc;

        use crate::generation::Generations;
        use crate::kb_providers::FollowingProviders;

        let generations = Generations::over(vec![Arc::new(Registry::new(
            "canoa",
            env!("CARGO_PKG_VERSION"),
        ))]);
        let providers = FollowingProviders::new(Arc::clone(&generations));
        // What a host that listed its providers when it started would hold.
        let fixed = ProviderCatalog::from_arcs(&[(
            "bundled".to_owned(),
            Arc::new(Registry::new("canoa", env!("CARGO_PKG_VERSION"))),
        )]);
        assert!(providers.list().is_empty());
        assert!(
            providers
                .search("wiki", KbSearchRequest::new("canoa", 5))
                .is_err_and(|why| why.contains("no knowledge provider"))
        );

        assert_eq!(generations.replace(vec![Arc::new(registry())]), 2);
        let ids: Vec<String> = providers
            .list()
            .into_iter()
            .map(|each| each.info.id)
            .collect();
        assert_eq!(ids, ["tickets", "wiki"]);
        let found = providers
            .search("wiki", KbSearchRequest::new("canoa", 5))
            .expect("the installed provider answers");
        assert_eq!(found.hits[0].reference, "wiki/deploys");
        assert!(
            fixed.list().is_empty(),
            "a catalog made at start stays as it was"
        );
    }
}
