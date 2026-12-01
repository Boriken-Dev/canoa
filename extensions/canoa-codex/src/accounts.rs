//! Codex's own logins. The harness applies OpenAI API keys through its account catalog.

use alloc::string::String;
use alloc::vec::Vec;

use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_api::guatiao::{Provider, Status};
use coqui_acp_api::{
    AccountKeeper, AccountModelsQuery, AccountOffer, AccountProvider, AccountProviderInfo,
    AccountRef, AccountUsage, AccountUsageQuery, AccountWatch, LoginOutcome, LoginPrompter,
    LoginRequest, ModelListing, ProcessSpawner, RenewReport, RenewRequest, SignedInCheck,
    SignedInQuery, WatchRequest,
};

use crate::acp::accounts::{API_KEY, API_KEY_METHOD};
use crate::acp::{AccountSettings, CodexAccounts as Program};

fn refuse_kind(kind: &str) -> Result<(), ProviderError> {
    if kind == API_KEY {
        return Err(ProviderError::new(
            Status::GUATIAO_ERR_BAD_VALUE,
            "this provider keeps no account of that kind",
        ));
    }
    Ok(())
}

/// The accounts of Codex, as a provider of `account_provider` under the id `codex_accounts`.
#[derive(Provider, Debug)]
#[provider(
    AccountProvider,
    id = "codex_accounts",
    config = AccountSettings,
    new = CodexAccounts::unconfigured,
    crate = ::coqui_acp_api::guatiao
)]
pub struct CodexAccounts(Program);

impl From<AccountSettings> for CodexAccounts {
    fn from(settings: AccountSettings) -> Self {
        Self(Program::new(settings))
    }
}

impl CodexAccounts {
    fn unconfigured() -> Self {
        Self::from(AccountSettings::default())
    }
}

impl AccountProvider for CodexAccounts {
    fn describe(&self) -> Result<AccountProviderInfo, ProviderError> {
        self.0.describe()
    }

    fn offers(&self) -> Result<AccountOffer, ProviderError> {
        let mut offer = self.0.offers()?;
        offer.kinds.retain(|kind| kind.id != API_KEY);
        offer.logins.retain(|login| login.id != API_KEY_METHOD);
        offer.usage.retain(|kind| kind != API_KEY);
        Ok(offer)
    }

    fn provides(&self, account: AccountRef) -> Result<Vec<String>, ProviderError> {
        refuse_kind(&account.kind)?;
        self.0.provides(account)
    }

    fn login(
        &self,
        request: LoginRequest,
        spawner: Object<dyn ProcessSpawner>,
        prompter: Object<dyn LoginPrompter>,
    ) -> Result<LoginOutcome, ProviderError> {
        if request.method == API_KEY_METHOD {
            return Err(ProviderError::new(
                Status::GUATIAO_ERR_BAD_VALUE,
                "Codex has no such way to sign in",
            ));
        }
        self.0.login(request, spawner, prompter)
    }

    fn renew(
        &self,
        request: RenewRequest,
        spawner: Object<dyn ProcessSpawner>,
    ) -> Result<RenewReport, ProviderError> {
        refuse_kind(&request.account.kind)?;
        self.0.renew(request, spawner)
    }

    fn watch(
        &self,
        request: WatchRequest,
        spawner: Object<dyn ProcessSpawner>,
        keeper: Object<dyn AccountKeeper>,
    ) -> Result<Object<dyn AccountWatch>, ProviderError> {
        refuse_kind(&request.account.kind)?;
        self.0.watch(request, spawner, keeper)
    }

    fn signed_in(&self, query: SignedInQuery) -> Result<SignedInCheck, ProviderError> {
        self.0.signed_in(query)
    }

    fn usage(
        &self,
        query: AccountUsageQuery,
        spawner: Object<dyn ProcessSpawner>,
        keeper: Object<dyn AccountKeeper>,
    ) -> Result<AccountUsage, ProviderError> {
        refuse_kind(&query.account.kind)?;
        self.0.usage(query, spawner, keeper)
    }

    fn models(
        &self,
        query: AccountModelsQuery,
        spawner: Object<dyn ProcessSpawner>,
        keeper: Object<dyn AccountKeeper>,
    ) -> Result<ModelListing, ProviderError> {
        refuse_kind(&query.account.kind)?;
        self.0.models(query, spawner, keeper)
    }
}
