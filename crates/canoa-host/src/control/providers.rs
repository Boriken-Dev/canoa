//! `providers/list`: the agents this host has loaded, as what each says of itself. Nothing here names an agent: a row is made of the
//! `acp_harness`, `account_provider` and `agent_vendor` providers the bundled libraries and the libraries and sources of
//! canoa.cfg's entries and extensions offer, so an agent that is not loaded is not listed, and one an outside library adds is
//! listed the same way as one Canoa carries.

use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use canoa::usage_reader::UsageReader;
use canoa::vendor::{AgentVendor, VendorInfo};
use coqui_acp_api::guatiao::library::Registry;
use coqui_acp_api::{AccountProvider, AccountsLink, AcpHarness};
use serde_json::Value;

use crate::bundled::{self, Bundle};
use crate::config::{Config, EntryKind, Origin, Settings};
use crate::generation::{Checked, OpenError};
use crate::kind::{account_instance, account_provider, instance};
use crate::makers::{ACCOUNTS_SUFFIX, Makers, makers_in};

use super::provider_rows::{
    Accounts, GatewayRow, Launch, Listing, Login, ProviderRow, ReaderRow, Registered,
    RegisteredRow, Titled,
};

pub(crate) type LoadedRegistries = Arc<[(String, Arc<Registry>)]>;

/// Cached opened provider registries per [`Config`]; cloned configs start empty so modified entries/extensions reload cleanly.
#[derive(Default)]
pub(crate) struct Cell {
    libraries: OnceLock<LoadedRegistries>,
    loaded: OnceLock<LoadedRegistries>,
}

impl Cell {
    /// A cell holding the registries this one has opened, so a configuration made from the same libraries does not open them again.
    pub(crate) fn shared_with(&self) -> Self {
        let own = Self::default();
        if let Some(found) = self.libraries.get() {
            let _ = own.libraries.set(Arc::clone(found));
        }
        if let Some(found) = self.loaded.get() {
            let _ = own.loaded.set(Arc::clone(found));
        }
        own
    }
}

impl Clone for Cell {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl core::fmt::Debug for Cell {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Cell").finish_non_exhaustive()
    }
}

impl PartialEq for Cell {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for Cell {}

/// What the loaded providers say of one agent, from every registry that offers a part of it.
#[derive(Default)]
struct Row {
    /// Where its providers come from: `bundled`, or the name of the entry or extension that loads them.
    origin: String,
    vendor: Option<VendorInfo>,
    harness: Option<String>,
    accounts: Option<Accounts>,
    /// The id of the account provider the agent has that `[host.disabled]` leaves off: no account of it is offered, and the
    /// accounts canoa.cfg holds for it are shown as off.
    accounts_off: Option<String>,
    /// The title the harness or account provider gives, when no vendor description does.
    title: Option<String>,
}

/// `{"providers": [...]}`: one row per agent, in the order the bundled agents are offered, then the loaded ones' as they were found,
/// with the readers of an agent's quota, the gateways and the forms of an agent entry (`agent_entry`, `local_agent`).
pub(crate) fn list(config: &Config) -> Listing {
    let registries = loaded(config);
    let loaded: Vec<(&str, &Registry)> = registries
        .iter()
        .map(|(origin, registry)| (origin.as_str(), registry.as_ref()))
        .collect();
    Listing {
        providers: rows_of(&loaded, bundled::ALL, &Makers::of(config)),
        usage_readers: usage_readers_of(&loaded),
        gateways: gateways_of(&loaded),
        agent_entry: super::agent_entries::agent_entry(),
        local_agent: super::agent_entries::local_agent(),
    }
}

/// The agents `providers/list` lists, as `(id, title)`: the one list every page that offers an agent starts from.
pub(crate) fn agents(config: &Config) -> Vec<(String, String)> {
    list(config)
        .providers
        .into_iter()
        .map(|row| (row.id, row.title))
        .collect()
}

/// Every provider the loaded libraries register, as `(kind, id)`, a provider that serves several kinds once for each.
pub(crate) fn pairs(config: &Config) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = Vec::new();
    for (_, registry) in loaded(config).iter() {
        for provider in registry.all() {
            for kind in provider.kinds() {
                let pair = (kind.clone(), provider.id().to_owned());
                if !found.contains(&pair) {
                    found.push(pair);
                }
            }
        }
    }
    found
}

/// `providers/registered`: every provider the loaded libraries register, by kind, with whether `[host.disabled]` leaves it off, and
/// what `[host.disabled]` names that no library offers. `{"providers": [{"kind", "id", "title", "library", "origin", "off",
/// "kinds"?}], "unknown": [text], "disabled": {kind: [id]}}`; `kinds`, for an account provider, are the account kinds it makes.
pub(crate) fn registered(config: &Config) -> Registered {
    let mut rows: Vec<RegisteredRow> = Vec::new();
    let mut seen: Vec<(String, String)> = Vec::new();
    for (origin, registry) in loaded(config).iter() {
        for provider in registry.all() {
            for kind in provider.kinds() {
                let pair = (kind.clone(), provider.id().to_owned());
                if seen.contains(&pair) {
                    continue;
                }
                seen.push(pair);
                let mut row = RegisteredRow {
                    kind: kind.clone(),
                    id: provider.id().to_owned(),
                    title: provider.display_name().to_owned(),
                    library: provider.library().to_owned(),
                    origin: origin.clone(),
                    off: config.disabled.is_off(kind, provider.id()),
                    kinds: None,
                };
                if (kind
                    == <dyn AccountProvider as coqui_acp_api::guatiao::library::kind::Kind>::NAME
                    || kind
                        == <dyn canoa::acp::CanoaAccountProvider as coqui_acp_api::guatiao::library::kind::Kind>::NAME)
                    && let Ok(Some(made)) = crate::kind::account_instance_unchecked(
                        registry,
                        provider.id(),
                        &[],
                        &Settings::default(),
                        &Settings::default(),
                    )
                    && let Ok(offered) = made.offers()
                {
                    row.kinds = Some(offered.kinds.iter().map(|kind| kind.id.clone()).collect());
                }
                rows.push(row);
            }
        }
    }
    rows.sort_by(|a, b| (&a.kind, &a.id).cmp(&(&b.kind, &b.id)));
    Registered {
        providers: rows,
        unknown: config.disabled.unknown(&seen),
        disabled: config.disabled.table(),
    }
}

/// The gateways `registries` offer for the sessions of accounts that run a model on this computer: each `{kind, vendor,
/// provider, title}`, the account kind it serves, the vendor of what runs the model, the account provider that makes the kind and
/// the kind's name.
pub(crate) fn gateways_of(registries: &[(&str, &Registry)]) -> Vec<GatewayRow> {
    crate::gateways::offered_in(registries)
        .into_iter()
        .map(|offer| {
            let title = offer.kind().map(|kind| kind.title.clone());
            GatewayRow {
                kind: offer.info.kind.clone(),
                vendor: offer.info.vendor.clone(),
                provider: offer.provider.clone(),
                title,
            }
        })
        .collect()
}

/// The `usage_reader` providers `registries` offer, each `{id, origin}` (`origin` as a row's): the ids an agent entry's `usage` may
/// name, bundled first. An id is listed once, as the first registry that offers it, which is the one the host reads through.
pub(crate) fn usage_readers_of(registries: &[(&str, &Registry)]) -> Vec<ReaderRow> {
    let mut readers: Vec<ReaderRow> = Vec::new();
    for (origin, registry) in registries {
        for offer in registry.offers::<dyn UsageReader>() {
            if crate::disabled::off::<dyn UsageReader>(offer.id()) {
                continue;
            }
            let Some(info) = offer
                .default_instance()
                .and_then(|reader| reader.describe().ok())
                .filter(|info| info.problem().is_none())
            else {
                continue;
            };
            if readers.iter().all(|each| each.id != info.id.as_str()) {
                readers.push(ReaderRow {
                    id: info.id.clone(),
                    origin: (*origin).to_owned(),
                });
            }
        }
    }
    readers
}

/// The loaded registries of `config`: the bundled agents' and each entry's and extension's own, cached per config.
pub(crate) fn loaded(config: &Config) -> LoadedRegistries {
    Arc::clone(config.providers.loaded.get_or_init(|| {
        let mut registries: Vec<(String, Arc<Registry>)> = Vec::new();
        if let Some(registry) = crate::vendors::bundled_providers_arc() {
            registries.push(("bundled".to_owned(), registry));
        }
        registries.extend(libraries(config).iter().cloned());
        registries.into()
    }))
}

/// The registries available for the session services' backends and the speech providers: `loaded(config)` when `Some`, else the carried libraries alone.
pub(crate) fn registries_of(config: Option<&Config>) -> Vec<Arc<Registry>> {
    if let Some(config) = config {
        return loaded(config)
            .iter()
            .map(|(_, registry)| Arc::clone(registry))
            .collect();
    }
    let mut carried = Registry::new(canoa::brand::PROGRAM, env!("CARGO_PKG_VERSION"));
    if let Err(why) = crate::bundled::register_included(&mut carried) {
        tracing::warn!("the carried libraries could not be loaded: {why}");
    }
    vec![Arc::new(carried)]
}

/// Every library or source `config` names, as `(name, origin, entry)`: the agent entries', the extensions', the notifiers' and the
/// history stores', where `entry` is false for an extension.
pub(crate) fn origins(config: &Config) -> Vec<(&str, &Origin, bool)> {
    config
        .entries
        .iter()
        .filter_map(|entry| match &entry.kind {
            EntryKind::Harness {
                origin: Some(origin),
                ..
            } => Some((entry.name.as_str(), origin, true)),
            _ => None,
        })
        .chain(
            config
                .extensions
                .iter()
                .map(|extension| (extension.name.as_str(), &extension.origin, false)),
        )
        .chain(
            config
                .notifications
                .notifiers
                .iter()
                .filter_map(|(name, notifier)| {
                    notifier
                        .origin
                        .as_ref()
                        .map(|origin| (name.as_str(), origin, true))
                }),
        )
        .chain(config.history.stores.iter().filter_map(|(name, store)| {
            store
                .origin
                .as_ref()
                .map(|origin| (name.as_str(), origin, true))
        }))
        .collect()
}

/// The registries of the libraries and sources `config` names, each with the name of the entry or extension that loads it: the
/// agent entries' and the extensions' (an extension verified as the Store verifies it), each origin once, cached per config.
pub(crate) fn libraries(config: &Config) -> LoadedRegistries {
    Arc::clone(config.providers.libraries.get_or_init(|| {
        let mut registries: Vec<(String, Arc<Registry>)> = Vec::new();
        let mut seen: Vec<Origin> = Vec::new();
        for (name, origin, entry) in origins(config) {
            if seen.contains(origin) {
                continue;
            }
            // An origin an installed extension names is that extension's, whichever entry reaches it first.
            let checked = match config
                .extensions
                .iter()
                .find(|each| &each.origin == origin && each.check.is_some())
                .or_else(|| {
                    config
                        .extensions
                        .iter()
                        .find(|each| !entry && each.name == name)
                }) {
                Some(extension) => Checked::extension(extension),
                None => Checked::named(origin),
            };
            // A library is opened once per process, so a later reader gets the registry the first one made.
            match crate::generation::open(&checked) {
                Ok(registry) => {
                    seen.push(origin.clone());
                    registries.push((name.to_owned(), registry));
                }
                Err(OpenError::Tampered(refused)) => {
                    tracing::warn!(extension = name, "not listed: {refused}");
                }
                Err(why) => tracing::warn!(entry = name, "its providers are not listed: {why}"),
            }
        }
        registries.extend(crate::overlay_extensions::open(config));
        join(
            &registries
                .iter()
                .map(|(_, registry)| Arc::clone(registry))
                .collect::<Vec<_>>(),
        );
        registries.into()
    }))
}

/// The digest canoa.cfg records for `extension`'s bytes; empty when it records none.
pub(crate) fn extension_digest(extension: &crate::config::Extension) -> String {
    use crate::config::ExtensionCheck;
    match extension.check.as_ref() {
        Some(ExtensionCheck::Tree { pin, .. }) => pin.clone(),
        Some(ExtensionCheck::File { sha256 }) => sha256.clone(),
        _ => String::new(),
    }
}

/// Has each of `registries` answer, to the libraries it loaded, for the others too, its own providers first: a script provider's
/// `host.providers(kind)`, `get` and `bind` then find a provider of any of them (and, since `provider::open` makes the libraries this
/// program carries every registry's peer, of those). The registries stay apart, each under its origin's name, and only what a host
/// answers is joined.
pub(crate) fn join(registries: &[Arc<Registry>]) {
    for (at, registry) in registries.iter().enumerate() {
        for (other, peer) in registries.iter().enumerate() {
            if other != at {
                registry.add_peer(peer);
            }
        }
    }
}

/// The look documents the loaded agents carry, each a JSON object with an `id`, in the order the agents were found.
pub(crate) fn looks_of(registries: &[(&str, &Registry)]) -> Vec<Value> {
    let mut looks: Vec<Value> = Vec::new();
    for (_, registry) in registries {
        for offer in registry.offers::<dyn AgentVendor>() {
            let Some(info) = offer
                .default_instance()
                .and_then(|vendor| vendor.describe().ok())
                .filter(|info| info.problem().is_none())
            else {
                continue;
            };
            let Some(document) = info
                .look
                .as_deref()
                .and_then(|text| serde_json::from_str::<Value>(text).ok())
            else {
                continue;
            };
            let id = document
                .get("id")
                .and_then(Value::as_str)
                .map(str::to_owned);
            if id.is_some()
                && !looks
                    .iter()
                    .any(|each| each.get("id").and_then(Value::as_str) == id.as_deref())
            {
                looks.push(document);
            }
        }
    }
    looks
}

/// A registry holding the libraries of `bundles`, and the ones this build carries that are no agent.
pub(crate) fn bundled_registry(bundles: &[Bundle]) -> Result<Registry, String> {
    let mut registry = Registry::new(canoa::brand::PROGRAM, env!("CARGO_PKG_VERSION"));
    bundled::register(&mut registry, bundles)?;
    bundled::register_included(&mut registry)?;
    Ok(registry)
}

/// The row of agent `id`, made when no registry has said of it yet.
fn touch(
    rows: &mut BTreeMap<String, Row>,
    order: &mut Vec<String>,
    id: &str,
    origin: &str,
) -> String {
    if !rows.contains_key(id) {
        order.push(id.to_owned());
        rows.insert(
            id.to_owned(),
            Row {
                origin: origin.to_owned(),
                ..Row::default()
            },
        );
    }
    id.to_owned()
}

/// The rows of `registries` (each with the origin it is named by), the sources of `bundles` joined to the agents they start.
pub(crate) fn rows_of(
    registries: &[(&str, &Registry)],
    bundles: &[Bundle],
    makers: &Makers,
) -> Vec<ProviderRow> {
    let mut rows: BTreeMap<String, Row> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();
    for (origin, registry) in registries {
        // The account providers the harnesses of this registry declare, with the harness each belongs to.
        let mut declared: BTreeMap<String, (String, AccountsLink)> = BTreeMap::new();
        for offer in registry.offers::<dyn AgentVendor>() {
            if crate::disabled::off::<dyn AgentVendor>(offer.id()) {
                continue;
            }
            let Some(info) = offer
                .default_instance()
                .and_then(|vendor| vendor.describe().ok())
            else {
                continue;
            };
            if let Some(problem) = info.problem() {
                tracing::warn!(
                    provider = offer.id(),
                    "its description is not used: {problem}"
                );
                continue;
            }
            let id = touch(&mut rows, &mut order, &info.agent, origin);
            if let Some(slot) = rows.get_mut(&id) {
                slot.vendor.get_or_insert(info);
            }
        }
        for offer in registry.offers::<dyn AcpHarness>() {
            if crate::disabled::off::<dyn AcpHarness>(offer.id()) {
                continue;
            }
            let id = touch(&mut rows, &mut order, offer.id(), origin);
            let Some(slot) = rows.get_mut(&id) else {
                continue;
            };
            slot.harness = Some(offer.id().to_owned());
            if let Ok((harness, _)) = instance(registry, offer.id(), &Settings::default())
                && let Ok(info) = harness.describe()
            {
                slot.title.get_or_insert(info.title);
                if let Some(link) = info.accounts {
                    declared.insert(link.provider.clone(), (offer.id().to_owned(), link));
                }
            }
        }
        let made: Vec<String> = makers_in(registry)
            .into_iter()
            .map(|maker| maker.provider)
            .collect();
        for offer in crate::accounts::offered::offers(registry) {
            let provider_id = offer.id().to_owned();
            // The kinds of a maker's accounts join the listings of the harnesses that can run them: no agent is theirs.
            if made.contains(&provider_id) || makers.ids().contains(&provider_id) {
                continue;
            }
            // A harness names its account provider; one no harness names belongs to the agent its id says (`<agent>_accounts`).
            let (harness, provider) = match declared.get(&provider_id) {
                Some((harness, link)) => (
                    harness.clone(),
                    account_provider(registry, link, &Settings::default(), &Settings::default())
                        .ok()
                        .flatten(),
                ),
                None => {
                    let agent = provider_id
                        .strip_suffix(ACCOUNTS_SUFFIX)
                        .unwrap_or(&provider_id)
                        .to_owned();
                    let provider = if provider_id.ends_with(ACCOUNTS_SUFFIX) {
                        account_instance(
                            registry,
                            &provider_id,
                            &[],
                            &Settings::default(),
                            &Settings::default(),
                        )
                        .ok()
                        .flatten()
                    } else {
                        offer.shared()
                    };
                    (agent, provider)
                }
            };
            let id = touch(&mut rows, &mut order, &harness, origin);
            let Some(slot) = rows.get_mut(&id) else {
                continue;
            };
            if crate::accounts::offered::off(&provider_id) {
                slot.accounts_off = Some(provider_id);
                continue;
            }
            if let Some(provider) = provider
                && let Ok(about) = provider.describe()
                && let Ok(offered) = provider.offers()
            {
                slot.title.get_or_insert_with(|| about.title.clone());
                slot.accounts = Some(Accounts {
                    provider: provider_id,
                    title: about.title,
                    description: about.description,
                    kinds: offered
                        .kinds
                        .iter()
                        .map(|kind| Titled {
                            id: kind.id.clone(),
                            title: kind.title.clone(),
                        })
                        .collect(),
                    logins: offered
                        .logins
                        .iter()
                        .map(|login| Login {
                            id: login.id.clone(),
                            title: login.title.clone(),
                            produces: login.produces.clone(),
                        })
                        .collect(),
                    usage: offered.usage,
                    local: offered.local,
                });
            }
        }
    }
    // The bundled agents come in the order their crates are listed, and the others after them as they were found: a registry
    // answers by id, which is not an order anyone chose.
    let place = |id: &String| {
        bundles
            .iter()
            .position(|bundle| bundle.preset.agent_id() == *id)
            .unwrap_or(usize::MAX)
    };
    order.sort_by_key(place);
    order
        .iter()
        .filter_map(|id| rows.get(id).map(|row| (id, row)))
        .map(|(id, row)| {
            let preset = bundles
                .iter()
                .map(|bundle| &bundle.preset)
                .find(|preset| preset.agent_id() == *id);
            let source = preset.map(|preset| preset.name);
            // How the host starts a program of the agent that reports its quota itself, so a command a person writes that is the
            // same program is read the same way.
            let launch = preset
                .filter(|preset| preset.usage.is_some())
                .map(|preset| Launch {
                    program: preset.program.to_owned(),
                    args: preset.args.iter().map(|arg| (*arg).to_owned()).collect(),
                    usage: preset.usage.map(str::to_owned),
                });
            let vendor = row.vendor.as_ref();
            let title = vendor
                .map(|vendor| vendor.title.clone())
                .or_else(|| row.title.clone())
                .unwrap_or_else(|| id.clone());
            ProviderRow {
                id: id.clone(),
                program: vendor
                    .and_then(|vendor| vendor.program.clone())
                    .unwrap_or_else(|| title.clone()),
                title,
                vendor: vendor.and_then(|vendor| vendor.vendor.clone()),
                aos: vendor.and_then(|vendor| vendor.aos.clone()),
                model_variable: vendor.and_then(|vendor| vendor.model_variable.clone()),
                standards: vendor
                    .map(|vendor| {
                        vendor
                            .standards
                            .iter()
                            .map(|each| Titled {
                                id: each.id.clone(),
                                title: each.title.clone(),
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                names: vendor
                    .map(|vendor| vendor.names.clone())
                    .unwrap_or_default(),
                modes: vendor
                    .map(|vendor| {
                        vendor
                            .modes
                            .iter()
                            .map(|each| Titled {
                                id: each.id.clone(),
                                title: each.title.clone(),
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                mark: vendor.and_then(|vendor| vendor.mark.clone()),
                look: vendor
                    .and_then(|vendor| vendor.look.as_deref())
                    .and_then(|text| serde_json::from_str::<Value>(text).ok())
                    .and_then(|look| look.get("id").and_then(Value::as_str).map(str::to_owned)),
                harness: row.harness.is_some(),
                imports: super::import::imports(id),
                markers: vendor
                    .map(|vendor| vendor.markers.clone())
                    .unwrap_or_default(),
                accounts: row.accounts.clone(),
                accounts_off: row.accounts_off.clone(),
                source: source.map(str::to_owned),
                launch,
                origin: row.origin.clone(),
            }
        })
        .collect()
}
