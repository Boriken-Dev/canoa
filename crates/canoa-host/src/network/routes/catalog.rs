//! The routes a host offers: the providers of the `network_route` kind the host carries and those the libraries of canoa.cfg's entries
//! and extensions add, each with its schema and form.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "the catalog is the host's"
)]

use std::sync::Arc;

use canoa::network_route::{NetworkRoute, RouteInfo};
use coqui_acp_api::guatiao::library::Registry;
use serde_json::Value;

use crate::config::Config;
use crate::forms::{Doc, Form};

/// The origin of the providers the host itself carries.
pub(crate) const BUILT_IN: &str = "built-in";

/// One provider the catalog offers.
#[derive(Clone)]
struct Offered {
    origin: String,
    registry: Arc<Registry>,
    key: String,
    id: String,
    info: RouteInfo,
    schema: Option<Doc>,
    form: Option<Form>,
}

/// A provider as a page lists it.
#[derive(Debug, Clone)]
pub(crate) struct Listed {
    pub(crate) origin: String,
    pub(crate) id: String,
    pub(crate) info: RouteInfo,
    pub(crate) schema: Option<Doc>,
    pub(crate) form: Option<Form>,
}

/// A route a provider found on this computer, as the host holds it. Its settings are for opening it and are never listed.
#[derive(Debug, Clone)]
pub(crate) struct Discovered {
    pub(crate) provider: String,
    pub(crate) id: String,
    pub(crate) title: Option<String>,
    pub(crate) capabilities: Vec<String>,
    pub(crate) settings: Value,
}

/// A route a provider found that the host does not offer, or a provider that could not say what it finds.
#[derive(Debug, Clone, serde::Serialize)]
pub(crate) struct LeftOut {
    /// What the provider calls the route; `None` when it could not be asked at all, or gave a name no route may have, which
    /// may be anything (an address with its password, say) and is told to nobody.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) name: Option<String>,
    pub(crate) provider: String,
    /// Why, in the host's own words: nothing of the route's settings and nothing the provider said.
    pub(crate) why: String,
}

impl LeftOut {
    pub(crate) fn new(name: Option<&str>, provider: &str, why: impl Into<String>) -> Self {
        let why = why.into();
        tracing::warn!(
            provider,
            route = name,
            "a discovered route is left out: {why}"
        );
        Self {
            name: name.map(str::to_owned),
            provider: provider.to_owned(),
            why,
        }
    }
}

/// The providers of the `network_route` kind this host offers.
#[derive(Clone)]
pub(crate) struct RouteCatalog {
    offered: Vec<Offered>,
}

impl core::fmt::Debug for RouteCatalog {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_list()
            .entries(self.offered.iter().map(|offered| &offered.id))
            .finish()
    }
}

fn to_guatiao(value: &Value) -> Result<coqui_acp_api::guatiao::Value, String> {
    guatiao_serde::adapt::to_value_in(value, coqui_acp_api::guatiao::Alloc::rust())
        .map_err(|_| "the settings cannot be read".to_owned())
}

fn instantiate(
    registry: &Registry,
    key: &str,
    settings: &Value,
) -> Result<Arc<dyn NetworkRoute>, String> {
    let offer = registry
        .offer::<dyn NetworkRoute>(key)
        .ok_or_else(|| format!("the provider {key} is gone"))?
        .map_err(|_| format!("{key} is not a network_route"))?;
    if offer.builds_instances() {
        let value = to_guatiao(settings)?;
        let built = offer
            .instantiate(&value)
            .map_err(|error| format!("settings: {error}"))?;
        Ok(Arc::new(built))
    } else if settings.as_object().is_none_or(serde_json::Map::is_empty) {
        offer
            .shared()
            .ok_or_else(|| format!("{key} needs settings"))
    } else {
        Err(format!("{key} takes no settings"))
    }
}

fn built_in_registry() -> Result<Registry, String> {
    let mut registry = Registry::new("canoa", env!("CARGO_PKG_VERSION"));
    let loading = registry
        .register_local("canoa-network-routes", super::library)
        .map_err(|error| format!("canoa-network-routes: {error}"))?;
    if loading.loaded().is_none() {
        return Err("canoa-network-routes was not accepted".to_owned());
    }
    Ok(registry)
}

impl RouteCatalog {
    /// The built-in providers, then those `registries` offer, each registry as its origin names it. A provider whose id an earlier one
    /// took, or that cannot be described, is left out and logged.
    pub(crate) fn from_arcs(registries: &[(String, Arc<Registry>)]) -> Self {
        let mut found: Vec<(String, Arc<Registry>)> = Vec::new();
        match built_in_registry() {
            Ok(registry) => found.push((BUILT_IN.to_owned(), Arc::new(registry))),
            Err(why) => tracing::warn!("the built-in network routes are not offered: {why}"),
        }
        found.extend(registries.iter().cloned());
        let mut offered: Vec<Offered> = Vec::new();
        for (origin, registry) in found {
            let keys: Vec<String> = registry
                .offers::<dyn NetworkRoute>()
                .filter(|offer| !crate::disabled::off::<dyn NetworkRoute>(offer.id()))
                .filter_map(|offer| offer.key().map(str::to_owned))
                .collect();
            for key in keys {
                let Some(Ok(offer)) = registry.offer::<dyn NetworkRoute>(&key) else {
                    continue;
                };
                let id = offer.id().to_owned();
                let schema = offer.config_schema().map(|schema| Doc::new(schema.clone()));
                let form = offer
                    .meta()
                    .and_then(|meta| meta.get("form"))
                    .map(|form| Form::new(form.clone()));
                let described =
                    instantiate(&registry, &key, &Value::Object(serde_json::Map::new()))
                        .and_then(|route| route.describe().map_err(|error| error.to_string()));
                let info = match described {
                    Ok(info) => info,
                    Err(why) => {
                        tracing::warn!(
                            origin,
                            provider = id,
                            "a network route cannot be described: {why}"
                        );
                        continue;
                    }
                };
                if let Some(problem) = info.problem() {
                    tracing::warn!(
                        origin,
                        provider = id,
                        "a network route is not offered: {problem}"
                    );
                    continue;
                }
                if offered.iter().any(|each| each.id == id) {
                    tracing::warn!(
                        origin,
                        provider = id,
                        "the network route {id} is already offered"
                    );
                    continue;
                }
                offered.push(Offered {
                    origin: origin.clone(),
                    registry: Arc::clone(&registry),
                    key,
                    id,
                    info,
                    schema,
                    form,
                });
            }
        }
        Self { offered }
    }

    /// The built-in providers and those the libraries of `config`'s entries and extensions add.
    pub(crate) fn of(config: &Config) -> Self {
        Self::from_arcs(&crate::control::providers::loaded(config))
    }

    /// The built-in providers alone.
    #[cfg(test)]
    pub(crate) fn built_in() -> Self {
        Self::from_arcs(&[])
    }

    /// The providers offered, in the order they were found.
    pub(crate) fn list(&self) -> Vec<Listed> {
        self.offered
            .iter()
            .map(|offered| Listed {
                origin: offered.origin.clone(),
                id: offered.id.clone(),
                info: offered.info.clone(),
                schema: offered.schema.clone(),
                form: offered.form.clone(),
            })
            .collect()
    }

    /// The routes the providers find on this computer, asked now: [`RouteCatalog::found`] without what it leaves out.
    pub(crate) fn discovered(&self) -> Vec<Discovered> {
        self.found().0
    }

    /// The routes the providers find on this computer, asked now, and what is left out with why: a provider that cannot be asked,
    /// a name no route may have, one taken by `system` or `direct` or found twice (the first provider's wins), and settings
    /// that cannot be read. Each is logged too.
    pub(crate) fn found(&self) -> (Vec<Discovered>, Vec<LeftOut>) {
        let mut found: Vec<Discovered> = Vec::new();
        let mut left_out: Vec<LeftOut> = Vec::new();
        for offered in &self.offered {
            let asked = instantiate(
                &offered.registry,
                &offered.key,
                &Value::Object(serde_json::Map::new()),
            )
            .ok()
            .and_then(|route| {
                route
                    .discover()
                    .inspect_err(|error| {
                        // Its words may hold what it was reading: a proxy's address with a password in it.
                        tracing::warn!(
                            provider = offered.id,
                            "discovery ended with {:?}",
                            error.status
                        );
                    })
                    .ok()
            });
            let Some(routes) = asked else {
                left_out.push(LeftOut::new(
                    None,
                    &offered.id,
                    "it could not say what it finds",
                ));
                continue;
            };
            for route in routes.found {
                if canoa::config_store::id_problem(&route.id).is_some() {
                    left_out.push(LeftOut::new(
                        None,
                        &offered.id,
                        "it found a route whose name is not 1 to 64 letters, digits, -, _, . and :",
                    ));
                    continue;
                }
                let mut leave =
                    |why: &str| left_out.push(LeftOut::new(Some(&route.id), &offered.id, why));
                if route.id == crate::config::SYSTEM_ROUTE
                    || route.id == crate::config::DIRECT_ROUTE
                {
                    leave("every host has a route of this name");
                    continue;
                }
                if found.iter().any(|each| each.id == route.id) {
                    leave("a route of this name was already found, and that one is used");
                    continue;
                }
                let settings = match route.settings {
                    None => Value::Object(serde_json::Map::new()),
                    Some(settings) => match guatiao_serde::adapt::from_value::<Value>(&settings) {
                        Ok(settings) => settings,
                        Err(_) => {
                            leave("its settings cannot be read");
                            continue;
                        }
                    },
                };
                found.push(Discovered {
                    provider: offered.id.clone(),
                    id: route.id,
                    title: route.title,
                    capabilities: route.capabilities,
                    settings,
                });
            }
        }
        (found, left_out)
    }

    /// The route the provider `id` makes of `settings`.
    ///
    /// # Errors
    ///
    /// No such provider, or settings it does not take.
    pub(crate) fn instance(
        &self,
        id: &str,
        settings: &Value,
    ) -> Result<Arc<dyn NetworkRoute>, String> {
        let offered = self
            .offered
            .iter()
            .find(|offered| offered.id == id)
            .ok_or_else(|| format!("no network route provider called {id}"))?;
        instantiate(&offered.registry, &offered.key, settings)
    }
}
