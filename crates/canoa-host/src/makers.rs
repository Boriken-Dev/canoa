//! The account makers the libraries this host carries offer: `account_provider`s that no harness owns. An agent's library offers
//! `<harness>_accounts`, which signs in to that agent's accounts; a maker is offered by a library that is no agent (a gateway, a
//! proxy, a model service) and makes accounts of kinds of its own, each saying the standards it provides. The libraries are the
//! bundled ones and those canoa.cfg's extensions and agent entries load. Nothing here names a vendor or a standard.
//!
//! The host joins a maker's kinds and sign-in methods to the listing of each harness that accepts a standard the kind provides, so an
//! account is made through any of them and run by every harness whose accepted standards meet the kind's, and it asks the maker, never
//! the harness, for the account's usage and models.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a static and a thread-local are std's"
)]

use std::sync::{Arc, OnceLock};

use canoa::vendor::AgentVendor;
use coqui_acp_api::guatiao::Value;
use coqui_acp_api::guatiao::library::Registry;
use coqui_acp_api::{AccountKindInfo, AccountOffer, AccountProvider, AcpHarness};
use indexmap::IndexMap;

use crate::accounts::offered::Offered;
use crate::config::{Config, Settings};

/// What canoa.cfg's `[host.account_providers]` declares: the settings an account provider no agent owns is built with, by its id.
pub(crate) type Declared = IndexMap<String, Settings>;

/// The suffix of an account provider's id: `<harness>_accounts` serves the accounts of harness `<harness>`.
pub(crate) const ACCOUNTS_SUFFIX: &str = "_accounts";

/// One account provider that no harness owns, and what it offers.
#[derive(Clone)]
pub(crate) struct Maker {
    /// The id of the account provider.
    pub(crate) provider: String,
    /// The kinds it makes and the ways to sign in to them.
    pub(crate) accounts: AccountOffer,
    maker: Arc<dyn AccountProvider>,
    /// The registry the provider was made in when it is not the bundled one, which the provider points into: dropped after it.
    registry: Option<Arc<Registry>>,
}

impl Maker {
    /// A maker with the id `provider`, whose `maker` offers `accounts`.
    pub(crate) fn new(
        provider: impl Into<String>,
        accounts: AccountOffer,
        maker: Arc<dyn AccountProvider>,
    ) -> Self {
        Self {
            provider: provider.into(),
            accounts,
            maker,
            registry: None,
        }
    }

    /// The provider, to sign in, renew and read usage and models with.
    pub(crate) fn provider(&self) -> Arc<dyn AccountProvider> {
        crate::accounts::routed::wrap(Arc::clone(&self.maker))
    }

    /// The kind `id`, when this maker makes it.
    pub(crate) fn kind(&self, id: &str) -> Option<&AccountKindInfo> {
        self.accounts.kind(id)
    }
}

/// The account providers `registry` offers that no agent it also offers owns. A harness (an `acp_harness`) owns the one it
/// declares (`<id>_accounts` when it cannot be built with no settings to ask); an `agent_vendor` describing a program that has
/// none owns `<agent>_accounts`.
fn unowned_in(registry: &Registry) -> Vec<Offered> {
    let mut owned: Vec<String> = registry
        .offers::<dyn AcpHarness>()
        .filter_map(|offer| {
            let described =
                crate::kind::instance(registry, offer.id(), &crate::config::Settings::default())
                    .ok()
                    .and_then(|(harness, _)| harness.describe().ok());
            match described {
                Some(info) => Some(info.accounts?.provider),
                None => Some(format!("{}{ACCOUNTS_SUFFIX}", offer.id())),
            }
        })
        .collect();
    owned.extend(registry.offers::<dyn AgentVendor>().filter_map(|offer| {
        let info = offer.default_instance()?.describe().ok()?;
        Some(format!("{}{ACCOUNTS_SUFFIX}", info.agent))
    }));
    crate::accounts::offered::offers(registry)
        .into_iter()
        .filter(|offer| !owned.iter().any(|each| each == offer.id()))
        .collect()
}

/// The makers `registry` offers. A provider `declared` holds settings for is built with them; any other is the one it has with
/// none, and one that is built only from settings is not offered.
pub(crate) fn makers_in(registry: &Registry, declared: &Declared) -> Vec<Maker> {
    unowned_in(registry)
        .into_iter()
        .filter_map(|offer| maker_of(offer, declared))
        .collect()
}

fn maker_of(offer: Offered, declared: &Declared) -> Option<Maker> {
    let id = offer.id().to_owned();
    match built(offer, declared) {
        Ok(maker) => Some(maker),
        Err(why) if declared.contains_key(&id) => {
            tracing::warn!(
                provider = id.as_str(),
                "its account kinds are not offered: {why}"
            );
            None
        }
        Err(why) => {
            tracing::info!(
                provider = id.as_str(),
                "its account kinds are not offered: {why}"
            );
            None
        }
    }
}

/// `offer` as a maker, or why it is none.
fn built(offer: Offered, declared: &Declared) -> Result<Maker, String> {
    let id = offer.id().to_owned();
    // A provider whose declared settings do not build it is not offered: with its defaults it would reach another service than
    // the one declared.
    let provider = match declared.get(&id) {
        Some(settings) => offer
            .instantiate(&Value::from(settings.as_map().clone()))
            .map_err(|why| {
                format!("its [host.account_providers] settings do not build it: {why}")
            })?,
        None => offer.shared().ok_or_else(|| {
            "it is built from settings, which [host.account_providers] can declare".to_owned()
        })?,
    };
    let accounts = provider
        .offers()
        .map_err(|why| format!("it does not say what it offers: {why}"))?;
    Ok(Maker::new(id, accounts, provider))
}

/// The account providers no agent owns that `registries` offer and `declared` does not make a maker of, each with why.
fn unbuilt_in<'a>(
    registries: impl Iterator<Item = &'a Registry>,
    declared: &Declared,
) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = Vec::new();
    for offer in registries.flat_map(unowned_in) {
        let id = offer.id().to_owned();
        if crate::accounts::offered::off(&id) || found.iter().any(|(each, _)| *each == id) {
            continue;
        }
        if let Err(why) = built(offer, declared) {
            found.push((id, why));
        }
    }
    found
}

/// [`unbuilt_in`] the bundled libraries and those `config` names, less any id a maker in force has.
pub(crate) fn unbuilt(config: &Config) -> Vec<(String, String)> {
    let libraries = crate::control::providers::libraries(config);
    let offered = Makers::of(config).ids();
    let registries = crate::vendors::bundled_providers()
        .into_iter()
        .chain(libraries.iter().map(|(_, registry)| registry.as_ref()));
    let mut found = unbuilt_in(registries, &config.account_providers);
    found.retain(|(id, _)| !offered.contains(id));
    found
}

/// Whether `[host.disabled]` leaves `maker`'s provider off: its kinds are then offered to no one.
fn off(maker: &Maker) -> bool {
    crate::accounts::offered::off(&maker.provider)
}

/// The makers the bundled libraries offer, found once.
pub(crate) fn offered() -> &'static [Maker] {
    static OFFERED: OnceLock<Vec<Maker>> = OnceLock::new();
    OFFERED.get_or_init(|| {
        crate::vendors::bundled_providers()
            .map(|registry| makers_in(registry, &Declared::default()))
            .unwrap_or_default()
    })
}

/// The makers of the libraries one canoa.cfg names, found the first time they are asked for and kept for that config: the cell
/// [`Config`] carries. A copy of a config starts with none, since its entries and extensions may differ.
#[derive(Default)]
pub(crate) struct Cell(OnceLock<Arc<Makers>>);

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

/// What the cell holds is made from the config's other fields, so it takes no part in comparing two configs.
impl PartialEq for Cell {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for Cell {}

/// The kind ids and sign-in method ids the makers found so far offer: what a later library cannot offer again.
#[derive(Default)]
struct Taken {
    kinds: Vec<String>,
    methods: Vec<String>,
}

impl Taken {
    fn note(&mut self, offer: &AccountOffer) {
        self.kinds
            .extend(offer.kinds.iter().map(|kind| kind.id.clone()));
        self.methods
            .extend(offer.logins.iter().map(|login| login.id.clone()));
    }

    /// `maker` of the library `library`, less any kind and sign-in method an earlier maker offers (the log says each); `None` when no
    /// kind of it is left. What it keeps is taken from later makers.
    fn claim(&mut self, mut maker: Maker, library: &str) -> Option<Maker> {
        let provider = maker.provider.as_str();
        let mut offer = maker.accounts.clone();
        offer.kinds.retain(|kind| {
            let free = !self.kinds.contains(&kind.id);
            if !free {
                tracing::warn!(
                    library,
                    provider,
                    kind = kind.id.as_str(),
                    "its account kind is not offered: an earlier library offers a kind of that id"
                );
            }
            free
        });
        if offer.kinds.is_empty() {
            return None;
        }
        let own: Vec<String> = offer.kinds.iter().map(|kind| kind.id.clone()).collect();
        offer.logins.retain(|login| {
            let ours = own.contains(&login.produces);
            let free = ours && !self.methods.contains(&login.id);
            if ours && !free {
                tracing::warn!(
                    library,
                    provider,
                    method = login.id.as_str(),
                    "its sign-in method is not offered: an earlier library offers a method of that id"
                );
            }
            free
        });
        offer.usage.retain(|id| own.contains(id));
        self.note(&offer);
        maker.accounts = offer;
        Some(maker)
    }
}

/// Every account maker in force: the bundled libraries', and those of the libraries canoa.cfg's extensions and entries load.
#[derive(Clone, Default)]
pub(crate) struct Makers {
    /// The bundled providers canoa.cfg declares settings for, whose shared instances are not offered.
    replaced: Arc<[String]>,
    /// The bundled providers built with what canoa.cfg declares, then the makers of its own libraries, which the bundled ones
    /// outrank.
    added: Arc<[Maker]>,
}

impl Makers {
    /// The makers `config` names: the bundled libraries' and, from every library its extensions and agent entries load (an extension
    /// verified as the Store verifies it), the account providers that no harness of that library owns, each built with what
    /// `[host.account_providers]` declares for it. A kind or a sign-in method an earlier library already offers is not offered
    /// again, and the log says so: a library does not take another's place.
    pub(crate) fn of(config: &Config) -> Arc<Self> {
        Arc::clone(
            config
                .makers
                .0
                .get_or_init(|| Arc::new(Self::loaded(config))),
        )
    }

    fn loaded(config: &Config) -> Self {
        let libraries = crate::control::providers::libraries(config);
        Self::assembled(
            offered(),
            crate::vendors::bundled_providers(),
            libraries
                .iter()
                .map(|(library, registry)| (library.as_str(), registry)),
            &config.account_providers,
        )
    }

    fn assembled<'a>(
        bundled: &[Maker],
        bundled_registry: Option<&Registry>,
        libraries: impl Iterator<Item = (&'a str, &'a Arc<Registry>)>,
        declared: &Declared,
    ) -> Self {
        let mut taken = Taken::default();
        for maker in bundled {
            if !declared.contains_key(&maker.provider) {
                taken.note(&maker.accounts);
            }
        }
        let mut named: Vec<String> = Vec::new();
        let mut added: Vec<Maker> = Vec::new();
        if let Some(registry) = bundled_registry
            && !declared.is_empty()
        {
            for offer in unowned_in(registry) {
                if !declared.contains_key(offer.id()) {
                    continue;
                }
                named.push(offer.id().to_owned());
                if let Some(maker) = maker_of(offer, declared)
                    && let Some(maker) = taken.claim(maker, "bundled")
                {
                    added.push(maker);
                }
            }
        }
        for (library, registry) in libraries {
            if !declared.is_empty() {
                named.extend(unowned_in(registry).iter().map(|each| each.id().to_owned()));
            }
            for maker in makers_in(registry, declared) {
                if let Some(mut maker) = taken.claim(maker, library) {
                    maker.registry = Some(Arc::clone(registry));
                    added.push(maker);
                }
            }
        }
        for id in declared.keys() {
            if !named.iter().any(|each| each == id) {
                tracing::warn!(
                    provider = id.as_str(),
                    "[host.account_providers] names no account provider that no agent owns"
                );
            }
        }
        Self {
            replaced: declared.keys().cloned().collect(),
            added: added.into(),
        }
    }

    fn visit(&self, mut visitor: impl FnMut(&Maker) -> bool) {
        #[cfg(test)]
        if stand_ins::visit(|maker| off(maker) || !visitor(maker)) {
            return;
        }
        for maker in offered() {
            if self.replaced.contains(&maker.provider) {
                continue;
            }
            if !off(maker) && !visitor(maker) {
                return;
            }
        }
        for maker in self.added.iter() {
            if !off(maker) && !visitor(maker) {
                return;
            }
        }
    }

    /// Every maker in force: in a test the stand-ins the test's thread named, the bundled ones, then those canoa.cfg's libraries add.
    pub(crate) fn all(&self) -> Vec<Maker> {
        let mut found = Vec::new();
        self.visit(|maker| {
            found.push(maker.clone());
            true
        });
        found
    }

    /// The maker that makes accounts of `kind`.
    pub(crate) fn for_kind(&self, kind: &str) -> Option<Maker> {
        let mut found = None;
        self.visit(|maker| {
            if maker.kind(kind).is_some() {
                found = Some(maker.clone());
                return false;
            }
            true
        });
        found
    }

    /// The id of each account provider that is a maker: no agent is theirs.
    pub(crate) fn ids(&self) -> Vec<String> {
        let mut ids = Vec::new();
        self.visit(|maker| {
            ids.push(maker.provider.clone());
            true
        });
        ids
    }

    /// The maker whose sign-in method is `method`.
    pub(crate) fn login_provider(&self, method: &str) -> Option<Arc<dyn AccountProvider>> {
        let mut found = None;
        self.visit(|maker| {
            if maker
                .accounts
                .logins
                .iter()
                .any(|login| login.id == method && maker.kind(&login.produces).is_some())
            {
                found = Some(maker.provider());
                return false;
            }
            true
        });
        found
    }

    /// Whether the kind `kind` is made by a maker, not by a harness's own account provider.
    pub(crate) fn makes(&self, kind: &str) -> bool {
        let mut found = false;
        self.visit(|maker| {
            if maker.kind(kind).is_some() {
                found = true;
                return false;
            }
            true
        });
        found
    }
}

#[cfg(test)]
mod litellm_tests;
#[cfg(test)]
mod tests;

#[cfg(test)]
pub(crate) mod stand_ins {
    //! Makers a test names for its own thread, which the host then treats as it does the bundled libraries'.
    use std::cell::RefCell;

    use super::Maker;

    std::thread_local! {
        static NAMED: RefCell<Vec<Maker>> = const { RefCell::new(Vec::new()) };
    }

    /// Visits the makers named for this thread until `stop` returns true.
    pub(super) fn visit(mut stop: impl FnMut(&Maker) -> bool) -> bool {
        NAMED.with(|named| named.borrow().iter().any(&mut stop))
    }

    /// Names `makers` for this thread until the guard drops.
    pub(crate) fn serving(makers: Vec<Maker>) -> Guard {
        NAMED.with(|named| *named.borrow_mut() = makers);
        Guard
    }

    /// The makers named for this thread, for a thread it starts to name again.
    pub(crate) fn named() -> Vec<Maker> {
        NAMED.with(|named| named.borrow().clone())
    }

    /// Takes the named makers away when it drops.
    pub(crate) struct Guard;

    impl Drop for Guard {
        fn drop(&mut self) {
            NAMED.with(|named| named.borrow_mut().clear());
        }
    }
}
