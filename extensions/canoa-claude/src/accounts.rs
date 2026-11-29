//! Claude Code's account provider as this crate offers it: the program's own logins and nothing else.
//!
//! The Anthropic API key is Anthropic's to make (`canoa-anthropic`, whose kind has the same id), and a gateway's bearer token is an
//! `api-gateway` account that speaks `anthropic-api`. The kinds stay in what the harness applies, so an account of either runs on
//! Claude Code; this provider no longer offers, signs in or reads them.

use alloc::vec::Vec;

use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_api::guatiao::{Provider, Status};
use coqui_acp_api::{
    AccountKeeper, AccountModelsQuery, AccountOffer, AccountProvider, AccountProviderInfo,
    AccountRef, AccountUsage, AccountUsageQuery, AccountWatch, LoginOutcome, LoginPrompter,
    LoginRequest, ModelListing, ProcessSpawner, RenewReport, RenewRequest, SignedInCheck,
    SignedInQuery, WatchRequest,
};

use crate::acp::accounts::{API_KEY, API_KEY_METHOD, AUTH_TOKEN, AUTH_TOKEN_METHOD};
use crate::acp::{AccountSettings, ClaudeAccounts as Program};

/// The kinds the program's provider can make that belong to the API's vendor or to a gateway.
const NOT_OURS: [&str; 2] = [API_KEY, AUTH_TOKEN];
/// The sign-in methods that make them.
const NOT_OUR_METHODS: [&str; 2] = [API_KEY_METHOD, AUTH_TOKEN_METHOD];

fn refuse_kind(kind: &str) -> Result<(), ProviderError> {
    if NOT_OURS.contains(&kind) {
        return Err(ProviderError::new(
            Status::GUATIAO_ERR_BAD_VALUE,
            "this provider keeps no account of that kind",
        ));
    }
    Ok(())
}

/// The accounts of Claude Code, as a provider of `account_provider` under the id `claude_accounts`.
#[derive(Provider, Debug)]
#[provider(
    AccountProvider,
    id = "claude_accounts",
    config = AccountSettings,
    new = ClaudeAccounts::unconfigured,
    crate = ::coqui_acp_api::guatiao
)]
pub struct ClaudeAccounts(Program);

impl From<AccountSettings> for ClaudeAccounts {
    fn from(settings: AccountSettings) -> Self {
        Self(Program::new(settings))
    }
}

impl ClaudeAccounts {
    fn unconfigured() -> Self {
        Self::from(AccountSettings::default())
    }
}

impl AccountProvider for ClaudeAccounts {
    fn describe(&self) -> Result<AccountProviderInfo, ProviderError> {
        self.0.describe()
    }

    fn offers(&self) -> Result<AccountOffer, ProviderError> {
        let mut offer = self.0.offers()?;
        offer
            .kinds
            .retain(|kind| !NOT_OURS.contains(&kind.id.as_str()));
        offer
            .logins
            .retain(|login| !NOT_OUR_METHODS.contains(&login.id.as_str()));
        offer
            .usage
            .retain(|kind| !NOT_OURS.contains(&kind.as_str()));
        Ok(offer)
    }

    fn provides(&self, account: AccountRef) -> Result<Vec<alloc::string::String>, ProviderError> {
        refuse_kind(&account.kind)?;
        self.0.provides(account)
    }

    fn login(
        &self,
        request: LoginRequest,
        spawner: Object<dyn ProcessSpawner>,
        prompter: Object<dyn LoginPrompter>,
    ) -> Result<LoginOutcome, ProviderError> {
        if NOT_OUR_METHODS.contains(&request.method.as_str()) {
            return Err(ProviderError::new(
                Status::GUATIAO_ERR_BAD_VALUE,
                "Claude Code has no such way to sign in",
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_offer_is_the_programs_own_logins_and_no_key_kind() {
        let offer = ClaudeAccounts::unconfigured().offers().expect("an offer");
        let kinds: Vec<&str> = offer.kinds.iter().map(|kind| kind.id.as_str()).collect();
        assert_eq!(
            kinds,
            ["claude-login", "claude-console", "claude-oauth-token"]
        );
        let ways: Vec<&str> = offer.logins.iter().map(|way| way.id.as_str()).collect();
        assert_eq!(ways, ["subscription", "console"]);
        assert!(
            offer
                .usage
                .iter()
                .all(|kind| !NOT_OURS.contains(&kind.as_str()))
        );
    }

    #[test]
    fn a_key_kind_is_refused_everywhere() {
        let provider = ClaudeAccounts::unconfigured();
        for kind in NOT_OURS {
            let why = provider
                .provides(AccountRef::new("id-one", kind))
                .expect_err("not this provider's kind");
            assert_eq!(why.status, Status::GUATIAO_ERR_BAD_VALUE, "{kind}");
        }
    }
}
