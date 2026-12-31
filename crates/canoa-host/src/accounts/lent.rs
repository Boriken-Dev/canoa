//! A provider of Canoa's account kind, as an [`AccountProvider`] whose calls are lent the reach of the account they are made for.
//!
//! A provider of [`CanoaAccountProvider`] receives the versioned HTTP reach of the declared origins for each account call. A first
//! sign-in uses the host's route and the selected method's endpoint inputs and defaults.

use alloc::sync::Arc;

use canoa::acp::CanoaAccountProvider;
use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_api::guatiao::{Map, TryAsRef};
use coqui_acp_api::{
    AccountGrant, AccountKeeper, AccountKindInfo, AccountModelsQuery, AccountOffer,
    AccountProvider, AccountProviderInfo, AccountRef, AccountStandards, AccountUsage,
    AccountUsageQuery, AccountWatch, LoginOutcome, LoginPrompter, LoginRequest, ModelListing,
    ProcessSpawner, RenewReport, RenewRequest, SessionCopy, SessionCopyRequest, SignedInCheck,
    SignedInQuery, WatchRequest,
};

/// `inner`, called with the reach of the account each call is for.
pub(crate) struct Lent {
    inner: Arc<dyn CanoaAccountProvider>,
}

impl Lent {
    /// `inner` as the interface the accounts code calls.
    pub(crate) fn over(inner: Arc<dyn CanoaAccountProvider>) -> Arc<dyn AccountProvider> {
        Arc::new(Self { inner })
    }

    fn account_reach(&self, account: &AccountGrant) -> crate::reach::Reach {
        let offer = self.inner.offers().ok();
        let kind = offer.as_ref().and_then(|offer| offer.kind(&account.kind));
        let settings = TryAsRef::<Map>::try_as_ref(&account.settings);
        let origins = origins(kind, settings, &account.provides);
        crate::reach::account(&account.id).for_account_provider(account.id.clone(), origins)
    }
}

fn provided(kind: Option<&AccountKindInfo>, settings: Option<&Map>) -> Vec<String> {
    kind.map(|kind| AccountStandards::new(kind).provided(settings))
        .unwrap_or_default()
}

/// The hosts an account of `kind` with `settings` sends its credential to: those its kind says and those of `set`, the addresses
/// among what it sets for its program. `None` when the kind names none, or one of them without saying where it is.
pub(crate) fn service_hosts(
    kind: &AccountKindInfo,
    settings: Option<&Map>,
    set: &[(String, String)],
) -> Option<Vec<String>> {
    let standards = AccountStandards::new(kind);
    let mut addresses = Vec::new();
    for slot in &kind.endpoints {
        let own = slot
            .key
            .as_ref()
            .and_then(|key| settings?.get(key))
            .and_then(TryAsRef::<str>::try_as_ref);
        addresses.push(own.or(slot.default.as_deref())?.to_owned());
    }
    if addresses.is_empty() {
        return None;
    }
    addresses.extend(
        provided(Some(kind), settings)
            .iter()
            .filter_map(|standard| standards.applied_as(settings, standard).base_url),
    );
    let mut hosts = Vec::new();
    for address in addresses {
        hosts.push(host_of(&address)?);
    }
    hosts.extend(set.iter().filter_map(|(_, value)| host_of(value)));
    hosts.sort_unstable();
    hosts.dedup();
    Some(hosts)
}

/// The host of the web address `address`, a v6 one without its brackets.
fn host_of(address: &str) -> Option<String> {
    let url = url::Url::parse(address).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let host = url.host_str()?;
    Some(host.trim_matches(['[', ']']).to_owned())
}

/// Resolves endpoint slots and per-standard addresses from the settings sent with this call.
fn origins(
    kind: Option<&AccountKindInfo>,
    settings: Option<&Map>,
    provided: &[String],
) -> Vec<url::Origin> {
    let Some(kind) = kind else {
        return Vec::new();
    };
    let standards = AccountStandards::new(kind);
    kind.endpoints
        .iter()
        .filter_map(|slot| {
            slot.key
                .as_ref()
                .and_then(|key| settings?.get(key))
                .and_then(TryAsRef::<str>::try_as_ref)
                .or(slot.default.as_deref())
                .map(str::to_owned)
        })
        .chain(
            provided
                .iter()
                .filter_map(|standard| standards.applied_as(settings, standard).base_url),
        )
        .filter_map(|address| url::Url::parse(&address).ok())
        .filter(|url| matches!(url.scheme(), "http" | "https"))
        .map(|url| url.origin())
        .collect()
}

impl coqui_acp_api::AccountProviderOffers for Lent {}

impl AccountProvider for Lent {
    fn describe(&self) -> Result<AccountProviderInfo, ProviderError> {
        self.inner.describe()
    }

    fn offers(&self) -> Result<AccountOffer, ProviderError> {
        self.inner.offers()
    }

    fn provides(&self, account: AccountRef) -> Result<Vec<String>, ProviderError> {
        self.inner.provides(account)
    }

    fn login(
        &self,
        request: LoginRequest,
        spawner: Object<dyn ProcessSpawner>,
        prompter: Object<dyn LoginPrompter>,
    ) -> Result<LoginOutcome, ProviderError> {
        let offer = self.inner.offers().unwrap_or_default();
        if let Some((account, route)) = super::login::account() {
            let kind = offer.kind(&account.kind);
            let settings = TryAsRef::<Map>::try_as_ref(&account.settings);
            let origins = origins(kind, settings, &provided(kind, settings));
            let reach = crate::reach::account_sign_in(&account.id, route)
                .for_account_provider(account.id, origins);
            return self.inner.login(request, spawner, prompter, &reach);
        }
        let kind = offer
            .logins
            .iter()
            .find(|login| login.id == request.method)
            .and_then(|login| offer.kind(&login.produces));
        let settings = TryAsRef::<Map>::try_as_ref(&request.inputs);
        let origins = origins(kind, settings, &provided(kind, settings));
        let reach = crate::reach::host().for_account_provider(request.method.clone(), origins);
        self.inner.login(request, spawner, prompter, &reach)
    }

    fn session_copy(&self, request: SessionCopyRequest) -> Result<SessionCopy, ProviderError> {
        self.inner.session_copy(request)
    }

    fn renew(
        &self,
        request: RenewRequest,
        spawner: Object<dyn ProcessSpawner>,
    ) -> Result<RenewReport, ProviderError> {
        let reach = self.account_reach(&request.account);
        self.inner.renew(request, spawner, &reach)
    }

    fn watch(
        &self,
        request: WatchRequest,
        spawner: Object<dyn ProcessSpawner>,
        keeper: Object<dyn AccountKeeper>,
    ) -> Result<Object<dyn AccountWatch>, ProviderError> {
        let reach = self.account_reach(&request.account);
        self.inner.watch(request, spawner, keeper, &reach)
    }

    fn usage(
        &self,
        query: AccountUsageQuery,
        spawner: Object<dyn ProcessSpawner>,
        keeper: Object<dyn AccountKeeper>,
    ) -> Result<AccountUsage, ProviderError> {
        let reach = self.account_reach(&query.account);
        self.inner.usage(query, spawner, keeper, &reach)
    }

    fn models(
        &self,
        query: AccountModelsQuery,
        spawner: Object<dyn ProcessSpawner>,
        keeper: Object<dyn AccountKeeper>,
    ) -> Result<ModelListing, ProviderError> {
        let reach = self.account_reach(&query.account);
        self.inner.models(query, spawner, keeper, &reach)
    }

    fn signed_in(&self, query: SignedInQuery) -> Result<SignedInCheck, ProviderError> {
        self.inner.signed_in(query, &crate::reach::host())
    }
}
