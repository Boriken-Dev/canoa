//! The secret providers this host offers: the form, Guácara's providers (the system's store and a sealed file among them), and each
//! provider of either kind in the libraries canoa.cfg's entries and extensions load, a script's included.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "the catalog is the host's"
)]

use std::sync::Arc;

use canoa::secret_provider::{ProviderInfo, SecretProvider};
use canoa_guacara::GuacaraSecrets;
use coqui_acp_api::guatiao::Alloc;
use coqui_acp_api::guatiao::library::Registry;
use serde_json::{Map, Value, json};

use super::builtin;
use crate::config::Config;
use crate::forms::{Doc, Form};
use crate::generation::{Following, Generations};

/// The origin of the providers the host carries.
pub(crate) const BUILT_IN: &str = "built-in";

type Library = fn(
    coqui_acp_api::guatiao::library::Host,
) -> Option<coqui_acp_api::guatiao::library::kind::LibraryParts>;

/// What makes instances of a provider.
enum Maker {
    /// The registry that has it as a `secret_provider`, and its key there.
    Own(Arc<Registry>, String),
    /// Guácara's kind, behind the same trait.
    Guacara(Box<canoa_guacara::Offered>),
}

impl Maker {
    // typed-boundary: free-form the provider names its settings
    fn instance(
        &self,
        place: &str,
        home: Option<&std::path::Path>,
        config: &Map<String, Value>,
    ) -> Result<Arc<dyn SecretProvider>, String> {
        match self {
            Self::Own(registry, key) => instantiate(registry, key, config),
            Self::Guacara(offered) => {
                let settings = to_guatiao(&Value::Object(config.clone()))?;
                Ok(Arc::new(offered.open(place, home, &settings)?))
            }
        }
    }

    /// The vault with its logins, holds and watches, which only one of Guácara's has.
    // typed-boundary: free-form the provider names its settings
    fn logins(
        &self,
        place: &str,
        home: Option<&std::path::Path>,
        config: &Map<String, Value>,
    ) -> Result<GuacaraSecrets, String> {
        match self {
            Self::Own(_, key) => Err(format!(
                "{key} keeps single secrets and no logins: name an entry of system, file or another vault of Guácara's"
            )),
            Self::Guacara(offered) => {
                offered.open(place, home, &to_guatiao(&Value::Object(config.clone()))?)
            }
        }
    }

    // typed-boundary: free-form the provider names its settings
    fn check(&self, config: &Map<String, Value>) -> Result<(), String> {
        match self {
            Self::Own(registry, key) => instantiate(registry, key, config).map(drop),
            Self::Guacara(offered) => offered.check(&to_guatiao(&Value::Object(config.clone()))?),
        }
    }
}

/// One provider a registry offers.
struct Offered {
    origin: String,
    maker: Maker,
    id: String,
    info: ProviderInfo,
    schema: Option<Doc>,
    form: Option<Form>,
}

/// A provider as the catalog lists it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Listed {
    /// Where it comes from: `built-in`, or the entry or extension that loads it.
    pub(crate) origin: String,
    /// The id entries name it by.
    pub(crate) id: String,
    pub(crate) info: ProviderInfo,
    /// The schema of the settings an entry of it takes, and the form that says how to show them.
    pub(crate) schema: Option<Doc>,
    pub(crate) form: Option<Form>,
}

impl Listed {
    /// As `secrets/providers` answers it.
    pub(crate) fn json(&self) -> Value {
        json!({
            "id": self.id, "title": self.info.title, "description": self.info.description,
            "origin": self.origin, "can_store": self.info.can_store, "can_list": self.info.can_list,
            "needs_person": self.info.needs_person, "can_lock": self.info.can_lock, "schema": self.schema, "form": self.form,
        })
    }
}

/// An instance of a provider that the provider found on this computer. Its settings make the instance and are never listed.
#[derive(Debug, Clone)]
pub(crate) struct Discovered {
    pub(crate) provider: String,
    pub(crate) id: String,
    pub(crate) title: Option<String>,
    pub(crate) capabilities: Vec<String>,
    pub(crate) config: Map<String, Value>,
}

/// The providers a host offers, from every registry it was given.
pub(crate) struct Catalog {
    offered: Vec<Offered>,
}

impl core::fmt::Debug for Catalog {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_list()
            .entries(self.offered.iter().map(|offered| &offered.id))
            .finish()
    }
}

fn to_guatiao(value: &Value) -> Result<coqui_acp_api::guatiao::Value, String> {
    guatiao_serde::adapt::to_value_in(value, Alloc::rust())
        .map_err(|_| "the settings cannot be read".to_owned())
}

fn registry_of(name: &str, library: Library) -> Result<Registry, String> {
    let mut registry = Registry::new(canoa::brand::PROGRAM, env!("CARGO_PKG_VERSION"));
    let loading = registry
        .register_local(name, library)
        .map_err(|error| format!("{name}: {error}"))?;
    if loading.loaded().is_none() {
        return Err(format!("{name} was not accepted"));
    }
    Ok(registry)
}

fn instantiate(
    registry: &Registry,
    key: &str,
    config: &Map<String, Value>,
) -> Result<Arc<dyn SecretProvider>, String> {
    let offer = registry
        .offer::<dyn SecretProvider>(key)
        .ok_or_else(|| format!("the provider {key} is gone"))?
        .map_err(|_| format!("{key} is not a secret_provider"))?;
    if offer.builds_instances() {
        let value = to_guatiao(&Value::Object(config.clone()))?;
        let built = offer
            .instantiate(&value)
            .map_err(|error| error.to_string())?;
        Ok(Arc::new(built))
    } else if config.is_empty() {
        offer
            .shared()
            .ok_or_else(|| format!("{key} needs settings"))
    } else {
        Err(format!("{key} takes no settings"))
    }
}

impl Catalog {
    /// The built-in providers alone.
    pub(crate) fn built_in() -> Self {
        Self::from_registries(Vec::new())
    }

    /// The built-in providers, then those `registries` offer, each registry as its origin names it. A provider whose id an earlier
    /// one took, or that cannot be described, is left out and logged.
    pub(crate) fn from_registries(registries: Vec<(String, Registry)>) -> Self {
        let wrapped: Vec<(String, Arc<Registry>)> = registries
            .into_iter()
            .map(|(origin, registry)| (origin, Arc::new(registry)))
            .collect();
        Self::from_arcs(&wrapped)
    }

    /// As [`Self::from_registries`], sharing cached `Arc<Registry>` handles.
    pub(crate) fn from_arcs(registries: &[(String, Arc<Registry>)]) -> Self {
        let mut found: Vec<(String, Arc<Registry>)> = Vec::new();
        match registry_of("canoa-secret-providers", builtin::library as Library) {
            Ok(registry) => found.push((BUILT_IN.to_owned(), Arc::new(registry))),
            Err(why) => tracing::warn!("the built-in secret providers are not offered: {why}"),
        }
        match canoa_guacara::built_in() {
            Ok(registry) => found.push((BUILT_IN.to_owned(), registry)),
            Err(why) => tracing::warn!("Guácara's secret providers are not offered: {why}"),
        }
        found.extend(registries.iter().cloned());
        let mut offered: Vec<Offered> = Vec::new();
        for (origin, registry) in &found {
            let keys: Vec<String> = registry
                .offers::<dyn SecretProvider>()
                .filter(|offer| !crate::disabled::off::<dyn SecretProvider>(offer.id()))
                .filter_map(|offer| offer.key().map(str::to_owned))
                .collect();
            for key in keys {
                let Some(Ok(offer)) = registry.offer::<dyn SecretProvider>(&key) else {
                    continue;
                };
                let id = offer.id().to_owned();
                let schema = offer.config_schema().map(|schema| Doc::new(schema.clone()));
                let form = offer
                    .meta()
                    .and_then(|meta| meta.get("form"))
                    .map(|form| Form::new(form.clone()));
                let described = instantiate(registry, &key, &Map::new())
                    .and_then(|provider| provider.describe().map_err(|error| error.to_string()));
                let info = match described {
                    Ok(info) => info,
                    Err(why) => {
                        tracing::warn!(
                            origin,
                            provider = id,
                            "a secret provider cannot be described: {why}"
                        );
                        continue;
                    }
                };
                if let Some(problem) = info.problem() {
                    tracing::warn!(
                        origin,
                        provider = id,
                        "a secret provider is not offered: {problem}"
                    );
                    continue;
                }
                // The host's own two vaults come after these, and keep their ids.
                if canoa_guacara::PLAIN.contains(&id.as_str())
                    || offered.iter().any(|each| each.id == id)
                {
                    tracing::warn!(
                        origin,
                        provider = id,
                        "the secret provider {id} is already offered"
                    );
                    continue;
                }
                offered.push(Offered {
                    origin: origin.clone(),
                    maker: Maker::Own(Arc::clone(registry), key),
                    id,
                    info,
                    schema,
                    form,
                });
            }
        }
        for (origin, registry) in &found {
            for vaults in canoa_guacara::offered(registry) {
                let id = vaults.id();
                if crate::disabled::off::<dyn SecretProvider>(&id) {
                    continue;
                }
                if offered.iter().any(|each| each.id == id) {
                    tracing::warn!(
                        origin,
                        provider = id,
                        "the secret provider {id} is already offered"
                    );
                    continue;
                }
                offered.push(Offered {
                    origin: origin.clone(),
                    info: vaults.info().clone(),
                    schema: vaults
                        .schema()
                        .map(|schema| Doc::new(super::rests::shown(&id, schema))),
                    form: None,
                    id,
                    maker: Maker::Guacara(Box::new(vaults)),
                });
            }
        }
        Self { offered }
    }

    /// The built-in providers, the script providers that ship in the host (kept in `home`, when the host has one) and those the
    /// libraries of `config`'s entries and extensions add.
    pub(crate) fn of(config: &Config, home: Option<&std::path::Path>) -> Self {
        let mut found = Self::bundled_scripts(home);
        found.extend(crate::control::providers::loaded(config).iter().cloned());
        Self::from_arcs(&found)
    }

    /// The providers of the libraries of whichever generation is in force when they are asked for, and the built-in ones and the
    /// script providers that ship in the host (kept in `home`, when the host has one).
    pub(crate) fn following(
        generations: Arc<Generations>,
        home: Option<&std::path::Path>,
    ) -> Following<Self> {
        let bundled = Self::bundled_scripts(home);
        Following::new(generations, move |generation| {
            let mut found = bundled.clone();
            found.extend(generation.libraries().iter().cloned());
            Arc::new(Self::from_arcs(&found))
        })
    }

    /// The script providers that ship in the host, as built-in ones.
    fn bundled_scripts(home: Option<&std::path::Path>) -> Vec<(String, Arc<Registry>)> {
        let Some(home) = home else {
            return Vec::new();
        };
        match super::bundled::registry(home) {
            Ok(registry) => vec![(BUILT_IN.to_owned(), Arc::new(registry))],
            Err(why) => {
                tracing::warn!(
                    "the script secret providers that ship in the host are not offered: {why}"
                );
                Vec::new()
            }
        }
    }

    /// The built-in providers and the script providers that ship in the host, kept in `home`.
    #[cfg(test)]
    pub(crate) fn built_in_in(home: &std::path::Path) -> Self {
        Self::from_arcs(&Self::bundled_scripts(Some(home)))
    }

    /// What ships in the host, with `home` as for [`Self::of`].
    #[cfg(test)]
    pub(crate) fn carried_in(home: Option<&std::path::Path>) -> Self {
        Self::from_arcs(&Self::bundled_scripts(home))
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

    /// The instances the providers find on this computer, asked now with the `spawner` and `reach` of the host. A provider that cannot
    /// be asked, or an id that is empty or found twice (the first provider's wins), is left out and logged.
    pub(crate) fn discovered(
        &self,
        spawner: &dyn Fn() -> coqui_acp_api::guatiao::library::Object<
            dyn coqui_acp_api::ProcessSpawner,
        >,
        reach: &dyn canoa::reach::HostReach,
    ) -> Vec<Discovered> {
        let mut found: Vec<Discovered> = Vec::new();
        // Guácara's say what they find in no other way than by their items.
        let own = |offered: &&Offered| matches!(offered.maker, Maker::Own(..));
        for offered in self.offered.iter().filter(own) {
            let asked = offered
                .maker
                .instance("", None, &Map::new())
                .and_then(|provider| {
                    provider
                        .discover(spawner(), reach)
                        .map_err(|error| error.message().to_owned())
                });
            let instances = match asked {
                Ok(instances) => instances,
                Err(why) => {
                    tracing::warn!(
                        provider = offered.id,
                        "a secret provider could not say what it finds: {why}"
                    );
                    continue;
                }
            };
            for instance in instances.found {
                if instance.id.trim().is_empty() || found.iter().any(|each| each.id == instance.id)
                {
                    tracing::warn!(
                        provider = offered.id,
                        "a discovered secret provider is left out: its id is empty or taken"
                    );
                    continue;
                }
                let config = match instance.settings {
                    None => Map::new(),
                    Some(settings) => {
                        match guatiao_serde::adapt::from_value::<Map<String, Value>>(&settings) {
                            Ok(config) => config,
                            Err(_) => {
                                tracing::warn!(
                                    provider = offered.id,
                                    "a discovered secret provider is left out: its settings cannot be read"
                                );
                                continue;
                            }
                        }
                    }
                };
                found.push(Discovered {
                    provider: offered.id.clone(),
                    id: instance.id,
                    title: instance.title,
                    capabilities: instance.capabilities,
                    config,
                });
            }
        }
        found
    }

    /// The settings of provider `id` that may be another secret: the fields its schema marks `x-from-secret`.
    pub(crate) fn secret_sourced_settings(&self, id: &str) -> Vec<String> {
        self.offered
            .iter()
            .find(|offered| offered.id == id)
            .and_then(|offered| offered.schema.as_ref())
            .map(|schema| schema.marked("x-from-secret").into_iter().collect())
            .unwrap_or_default()
    }

    /// What provider `id` says of itself.
    pub(crate) fn info(&self, id: &str) -> Option<&ProviderInfo> {
        self.offered
            .iter()
            .find(|offered| offered.id == id)
            .map(|offered| &offered.info)
    }

    /// An instance of provider `id` from `config`, its settings as an entry holds them with any other secret they name resolved.
    /// `place` names the entry in this program: what is unlocked in it stays so for the next instance with the same settings, and
    /// other settings close it. `home` is where what a server knows this installation by is kept.
    // typed-boundary: free-form the provider names its settings
    pub(crate) fn instance(
        &self,
        id: &str,
        place: &str,
        home: Option<&std::path::Path>,
        config: &Map<String, Value>,
    ) -> Result<Arc<dyn SecretProvider>, String> {
        self.maker(id)?.instance(place, home, config)
    }

    /// As [`Self::instance`], as the vault that keeps logins.
    ///
    /// # Errors
    ///
    /// It is no vault of Guácara's, or the settings are refused.
    // typed-boundary: free-form the provider names its settings
    pub(crate) fn logins(
        &self,
        id: &str,
        place: &str,
        home: Option<&std::path::Path>,
        config: &Map<String, Value>,
    ) -> Result<GuacaraSecrets, String> {
        self.maker(id)?.logins(place, home, config)
    }

    /// Whether provider `id` can keep the login of an account.
    pub(crate) fn keeps_logins(&self, id: &str) -> bool {
        self.guacara(id)
            .is_some_and(|offered| offered.info().can_store)
    }

    /// Whether provider `id` takes `config`, which opens nothing and leaves what is open as it is.
    ///
    /// # Errors
    ///
    /// Why it does not, without a value.
    // typed-boundary: free-form the provider names its settings
    pub(crate) fn check(&self, id: &str, config: &Map<String, Value>) -> Result<(), String> {
        self.maker(id)?.check(config)
    }

    fn maker(&self, id: &str) -> Result<&Maker, String> {
        let offered = self.offered.iter().find(|offered| offered.id == id);
        offered
            .map(|offered| &offered.maker)
            .ok_or_else(|| format!("this host has no secret provider {id}"))
    }

    fn guacara(&self, id: &str) -> Option<&canoa_guacara::Offered> {
        let offered = self.offered.iter().find(|offered| offered.id == id)?;
        match &offered.maker {
            Maker::Guacara(vaults) => Some(vaults),
            Maker::Own(..) => None,
        }
    }

    /// Whether provider `id` reads what another program or machine shares, which may ask a person about this one.
    pub(crate) fn reaches_out(&self, id: &str) -> bool {
        self.guacara(id)
            .is_some_and(canoa_guacara::Offered::reaches_out)
    }

    /// The setting of provider `id` that says which machine it asks, where it asks one.
    pub(crate) fn address_setting(&self, id: &str) -> Option<&str> {
        self.guacara(id)?.address_setting()
    }

    /// Whether a program an agent started leaves the entry of provider `id` with the settings `config` closed: what it reads is another
    /// program's, and the entry does not say `ask_for_agents`.
    // typed-boundary: free-form the provider names its settings
    pub(crate) fn closed_to_agents(&self, id: &str, config: &Map<String, Value>) -> bool {
        self.guacara(id).is_some_and(|offered| {
            let config = Value::Object(config.clone());
            let config = guatiao_serde::adapt::to_value_in(&config, Alloc::rust());
            offered.reaches_out() && !config.is_ok_and(|config| offered.asks_for_agents(&config))
        })
    }

    /// A setting of provider `id` that its entry leaves to the host, and its value in `home`.
    pub(crate) fn settled(&self, id: &str, home: &std::path::Path) -> Option<(String, String)> {
        let (setting, value) = self.guacara(id)?.settled(home)?;
        Some((setting.to_owned(), value))
    }

    /// What the machine named in `config`, the settings of an entry of provider `id`, knows this program by, with its key in `home`.
    // typed-boundary: free-form the provider names its settings
    pub(crate) fn known_as(
        &self,
        id: &str,
        home: &std::path::Path,
        config: &Map<String, Value>,
    ) -> Option<Result<String, String>> {
        let settings = to_guatiao(&Value::Object(config.clone())).ok()?;
        self.guacara(id)?.known_as(home, &settings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_host_offers_the_form_and_guacaras_vaults_through_the_kind() {
        let catalog = Catalog::built_in();
        let listed = catalog.list();
        let ids: Vec<&str> = listed.iter().map(|each| each.id.as_str()).collect();
        for id in ["form", "file", "system"] {
            assert_eq!(ids.iter().filter(|each| **each == id).count(), 1, "{ids:?}");
        }
        assert!(listed.iter().all(|each| each.origin == BUILT_IN));
        let of = |id: &str| listed.iter().find(|each| each.id == id).expect("offered");
        let system = of("system");
        assert!(system.info.can_store && system.info.can_list && !system.info.needs_person);
        assert!(of("form").info.needs_person);
        assert!(of("file").info.can_store && of("file").info.can_list);
        // The settings are a schema, which an application draws without knowing the provider.
        assert!(
            system
                .schema
                .as_ref()
                .is_some_and(|schema| schema.members().contains("service"))
        );
        assert!(catalog.info("ghost").is_none());
    }

    #[test]
    fn an_instance_takes_the_settings_its_schema_declares_and_no_other() {
        let catalog = Catalog::built_in();
        assert!(catalog.instance("system", "t", None, &Map::new()).is_ok());
        let mut surprise = Map::new();
        surprise.insert("surprise".to_owned(), json!(1));
        assert!(catalog.instance("system", "t", None, &surprise).is_err());
        assert!(catalog.check("form", &surprise).is_err());
        assert!(catalog.instance("ghost", "t", None, &Map::new()).is_err());
    }
}
