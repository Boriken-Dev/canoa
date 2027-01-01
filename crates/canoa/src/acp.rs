//! Canoa's account kind: coqui-acp's `account_provider` with what the host lends a call added to it.
//!
//! [`CanoaAccountProvider`] (`canoa_account_provider`) has every slot of [`AccountProvider`], with the same models, and each slot that
//! does work takes the call's [`HostReach`] as its last argument, as every kind of this crate that reaches the host does. coqui-acp
//! stays as it is: its kind knows nothing of a route, an environment or a scope, and Canoa extends it here instead of copying it.
//!
//! Linked and loaded providers can use the HTTP capability of their reach. Version 1 uses the account's selected route and
//! trust and permits HTTP and HTTPS requests only to the account's declared origins, including each followed redirect.
//! A provider written for coqui-acp can use [`adapt`] and continue to make its requests through coqui-acp's own client.
//!
//! The reach is lent for one call and ends with it:
//!
//! | Slot | Reach | Scope the host lends |
//! | --- | --- | --- |
//! | `describe`, `offers`, `provides`, `session_copy` | none: cheap, the same on every call, and they start nothing | |
//! | `login` | yes | `account:ID` for a repeat sign-in, `host` for a new account |
//! | `renew`, `usage`, `models` | yes | `account:ID`: the route the account names, else the host's |
//! | `watch` | yes, for the call that starts the watch | `account:ID`; what it handed out ends when `watch` returns |
//! | `signed_in` | yes | `host`: the query names no account |
//!
//! A watch's work outlives the call, so the reach does not: a provider may use it to look at the account when it starts, and the
//! thread of its own the watch runs reads the files through the spawner it was handed, as it does for any account provider.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_api::{
    AccountKeeper, AccountModelsQuery, AccountOffer, AccountProvider, AccountProviderInfo,
    AccountRef, AccountUsage, AccountUsageQuery, AccountWatch, LoginOutcome, LoginPrompter,
    LoginRequest, ModelListing, ProcessSpawner, RenewReport, RenewRequest, SessionCopy,
    SessionCopyRequest, SignedInCheck, SignedInQuery, WatchRequest,
};

use crate::reach::HostReach;

/// The name of the kind.
pub const KIND: &str = "canoa_account_provider";

/// Origin-scoped HTTP through the account's selected route, announced by `ReachScope::account_http_version`.
pub const ACCOUNT_HTTP_VERSION: u32 = 1;

/// Owns accounts as [`AccountProvider`] does, and is lent what the host lets the call reach.
///
/// Every method means what it means there; the slots that work take the call's reach last (see the module). A slot that fails before
/// it uses an object it was handed still destroys the object, as the kind it extends says.
/// Check `reach.scope().account_http_version` for the versioned HTTP capability. Version 1 applies the selected route and trust,
/// and checks the origin of each request against the account's declared endpoints.
#[coqui_acp_api::guatiao::kind(name = "canoa_account_provider", crate = ::coqui_acp_api::guatiao)]
pub trait CanoaAccountProvider: Send + Sync {
    /// Who the provider is, for a host listing its providers. Cheap, and the same on every call.
    fn describe(&self) -> Result<AccountProviderInfo, ProviderError>;

    /// The kinds of account it makes, the ways to sign in, and which kinds report usage. Cheap, the same on every call, and answered
    /// as configured.
    fn offers(&self) -> Result<AccountOffer, ProviderError>;

    /// The standards the account `account` provides, as [`AccountProvider::provides`].
    fn provides(&self, account: AccountRef) -> Result<Vec<String>, ProviderError>;

    /// Signs in as [`AccountProvider::login`]. A repeat sign-in uses the stored account's reach, a first sign-in uses the host's.
    fn login(
        &self,
        request: LoginRequest,
        spawner: Object<dyn ProcessSpawner>,
        prompter: Object<dyn LoginPrompter>,
        reach: &dyn HostReach,
    ) -> Result<LoginOutcome, ProviderError>;

    /// A session's copy of the login `request.account` holds, as [`AccountProvider::session_copy`]. It reads what it is given and
    /// reaches nothing. `GUATIAO_ERR_UNSUPPORTED` for a kind that has no such copy.
    fn session_copy(&self, request: SessionCopyRequest) -> Result<SessionCopy, ProviderError>;

    /// Renews the credentials of `request.account`, as [`AccountProvider::renew`]. `reach` leaves by the account's route.
    fn renew(
        &self,
        request: RenewRequest,
        spawner: Object<dyn ProcessSpawner>,
        reach: &dyn HostReach,
    ) -> Result<RenewReport, ProviderError>;

    /// Starts watching an account, as [`AccountProvider::watch`]. `reach` ends when this returns, not when the watch does.
    fn watch(
        &self,
        request: WatchRequest,
        spawner: Object<dyn ProcessSpawner>,
        keeper: Object<dyn AccountKeeper>,
        reach: &dyn HostReach,
    ) -> Result<Object<dyn AccountWatch>, ProviderError>;

    /// What the plan behind `query.account` has used and has left, as [`AccountProvider::usage`]. `reach` leaves by the account's route.
    fn usage(
        &self,
        query: AccountUsageQuery,
        spawner: Object<dyn ProcessSpawner>,
        keeper: Object<dyn AccountKeeper>,
        reach: &dyn HostReach,
    ) -> Result<AccountUsage, ProviderError>;

    /// The models the account behind `query.account` may use, as [`AccountProvider::models`]. `reach` leaves by the account's route.
    fn models(
        &self,
        query: AccountModelsQuery,
        spawner: Object<dyn ProcessSpawner>,
        keeper: Object<dyn AccountKeeper>,
        reach: &dyn HostReach,
    ) -> Result<ModelListing, ProviderError>;

    /// Whether the program's own login exists, as [`AccountProvider::signed_in`]. The query names no account, so `reach` is the
    /// host's own.
    fn signed_in(
        &self,
        query: SignedInQuery,
        reach: &dyn HostReach,
    ) -> Result<SignedInCheck, ProviderError>;
}

/// A coqui-acp account provider as [`CanoaAccountProvider`]: every call is passed on and the reach is dropped.
///
/// The provider's requests are made by coqui-acp's own client, which the host reaches by running the call on the account's network
/// (`crate::network::within`), so a provider of coqui-acp's kind needs no copy of its code to be offered as Canoa's.
pub struct Adapted {
    inner: Arc<dyn AccountProvider>,
}

/// `inner` offered as a [`CanoaAccountProvider`].
#[must_use]
pub fn adapt(inner: Arc<dyn AccountProvider>) -> Adapted {
    Adapted { inner }
}

impl Adapted {
    /// The provider this one passes its calls to.
    #[must_use]
    pub fn inner(&self) -> &Arc<dyn AccountProvider> {
        &self.inner
    }
}

impl core::fmt::Debug for Adapted {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Adapted").finish_non_exhaustive()
    }
}

impl CanoaAccountProvider for Adapted {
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
        _reach: &dyn HostReach,
    ) -> Result<LoginOutcome, ProviderError> {
        self.inner.login(request, spawner, prompter)
    }

    fn session_copy(&self, request: SessionCopyRequest) -> Result<SessionCopy, ProviderError> {
        self.inner.session_copy(request)
    }

    fn renew(
        &self,
        request: RenewRequest,
        spawner: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<RenewReport, ProviderError> {
        self.inner.renew(request, spawner)
    }

    fn watch(
        &self,
        request: WatchRequest,
        spawner: Object<dyn ProcessSpawner>,
        keeper: Object<dyn AccountKeeper>,
        _reach: &dyn HostReach,
    ) -> Result<Object<dyn AccountWatch>, ProviderError> {
        self.inner.watch(request, spawner, keeper)
    }

    fn usage(
        &self,
        query: AccountUsageQuery,
        spawner: Object<dyn ProcessSpawner>,
        keeper: Object<dyn AccountKeeper>,
        _reach: &dyn HostReach,
    ) -> Result<AccountUsage, ProviderError> {
        self.inner.usage(query, spawner, keeper)
    }

    fn models(
        &self,
        query: AccountModelsQuery,
        spawner: Object<dyn ProcessSpawner>,
        keeper: Object<dyn AccountKeeper>,
        _reach: &dyn HostReach,
    ) -> Result<ModelListing, ProviderError> {
        self.inner.models(query, spawner, keeper)
    }

    fn signed_in(
        &self,
        query: SignedInQuery,
        _reach: &dyn HostReach,
    ) -> Result<SignedInCheck, ProviderError> {
        self.inner.signed_in(query)
    }
}
