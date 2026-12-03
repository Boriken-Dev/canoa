//! A provider of Canoa's account kind, as an [`AccountProvider`] whose calls are lent the reach of the account they are made for.
//!
//! The host's accounts code calls one interface, coqui-acp's. A provider of [`CanoaAccountProvider`] is put behind it here: each call
//! that names an account is lent [`crate::reach::account`] of that account, so what a script fetches leaves by the route the account
//! names (the host's when it names none). A sign-in has no account yet, and the check of the program's own login names none, so
//! those two are lent [`crate::reach::host`]: the host's own route.

use alloc::sync::Arc;

use canoa::acp::CanoaAccountProvider;
use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_api::{
    AccountKeeper, AccountModelsQuery, AccountOffer, AccountProvider, AccountProviderInfo,
    AccountRef, AccountUsage, AccountUsageQuery, AccountWatch, LoginOutcome, LoginPrompter,
    LoginRequest, ModelListing, ProcessSpawner, RenewReport, RenewRequest, SignedInCheck,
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
}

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
        self.inner
            .login(request, spawner, prompter, &crate::reach::host())
    }

    fn renew(
        &self,
        request: RenewRequest,
        spawner: Object<dyn ProcessSpawner>,
    ) -> Result<RenewReport, ProviderError> {
        let reach = crate::reach::account(&request.account.id);
        self.inner.renew(request, spawner, &reach)
    }

    fn watch(
        &self,
        request: WatchRequest,
        spawner: Object<dyn ProcessSpawner>,
        keeper: Object<dyn AccountKeeper>,
    ) -> Result<Object<dyn AccountWatch>, ProviderError> {
        let reach = crate::reach::account(&request.account.id);
        self.inner.watch(request, spawner, keeper, &reach)
    }

    fn usage(
        &self,
        query: AccountUsageQuery,
        spawner: Object<dyn ProcessSpawner>,
        keeper: Object<dyn AccountKeeper>,
    ) -> Result<AccountUsage, ProviderError> {
        let reach = crate::reach::account(&query.account.id);
        self.inner.usage(query, spawner, keeper, &reach)
    }

    fn models(
        &self,
        query: AccountModelsQuery,
        spawner: Object<dyn ProcessSpawner>,
        keeper: Object<dyn AccountKeeper>,
    ) -> Result<ModelListing, ProviderError> {
        let reach = crate::reach::account(&query.account.id);
        self.inner.models(query, spawner, keeper, &reach)
    }

    fn signed_in(&self, query: SignedInQuery) -> Result<SignedInCheck, ProviderError> {
        self.inner.signed_in(query, &crate::reach::host())
    }
}
