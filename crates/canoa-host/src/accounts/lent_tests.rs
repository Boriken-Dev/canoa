//! A provider of Canoa's account kind behind the interface the accounts code calls: the reach each slot is lent says where it is for,
//! and a provider of coqui-acp's kind is offered as Canoa's without being written again.

use std::sync::Mutex;

use alloc::sync::Arc;

use canoa::acp::{CanoaAccountProvider, adapt};
use canoa::reach::HostReach;
use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_api::{
    AccountGrant, AccountKeeper, AccountModelsQuery, AccountOffer, AccountProvider,
    AccountProviderInfo, AccountRef, AccountUsage, AccountUsageQuery, AccountWatch, LoginAnswer,
    LoginForm, LoginOutcome, LoginPrompter, LoginRequest, ModelListing, OpenUrl, ProcessSpawner,
    RenewReport, RenewRequest, SignedInCheck, SignedInQuery, WatchRequest,
};
use coqui_acp_harness::LocalSpawner;

use super::NoAccounts;
use super::lent::Lent;

/// What a reach said it was for: its scope's kind and name.
type Scope = (String, Option<String>);

/// A provider that records the scope of the reach each slot was lent, and refuses everything else.
struct Recording {
    seen: Mutex<Vec<(&'static str, Scope)>>,
}

impl Recording {
    fn note(&self, slot: &'static str, reach: &dyn HostReach) {
        let scope = reach.scope().expect("a scope");
        self.seen
            .lock()
            .expect("a lock")
            .push((slot, (scope.kind, scope.name)));
    }
}

fn refused() -> ProviderError {
    canoa::status::unsupported("a stand-in")
}

impl CanoaAccountProvider for Recording {
    fn describe(&self) -> Result<AccountProviderInfo, ProviderError> {
        Ok(AccountProviderInfo::new("Recording"))
    }
    fn offers(&self) -> Result<AccountOffer, ProviderError> {
        Ok(AccountOffer::new())
    }
    fn provides(&self, _: AccountRef) -> Result<Vec<String>, ProviderError> {
        Ok(Vec::new())
    }
    fn login(
        &self,
        _: LoginRequest,
        _: Object<dyn ProcessSpawner>,
        _: Object<dyn LoginPrompter>,
        reach: &dyn HostReach,
    ) -> Result<LoginOutcome, ProviderError> {
        self.note("login", reach);
        Err(refused())
    }
    fn renew(
        &self,
        _: RenewRequest,
        _: Object<dyn ProcessSpawner>,
        reach: &dyn HostReach,
    ) -> Result<RenewReport, ProviderError> {
        self.note("renew", reach);
        Err(refused())
    }
    fn watch(
        &self,
        _: WatchRequest,
        _: Object<dyn ProcessSpawner>,
        _: Object<dyn AccountKeeper>,
        reach: &dyn HostReach,
    ) -> Result<Object<dyn AccountWatch>, ProviderError> {
        self.note("watch", reach);
        Err(refused())
    }
    fn usage(
        &self,
        _: AccountUsageQuery,
        _: Object<dyn ProcessSpawner>,
        _: Object<dyn AccountKeeper>,
        reach: &dyn HostReach,
    ) -> Result<AccountUsage, ProviderError> {
        self.note("usage", reach);
        Ok(AccountUsage::unsupported("a stand-in"))
    }
    fn models(
        &self,
        _: AccountModelsQuery,
        _: Object<dyn ProcessSpawner>,
        _: Object<dyn AccountKeeper>,
        reach: &dyn HostReach,
    ) -> Result<ModelListing, ProviderError> {
        self.note("models", reach);
        Ok(ModelListing::unknown("a stand-in"))
    }
    fn signed_in(
        &self,
        _: SignedInQuery,
        reach: &dyn HostReach,
    ) -> Result<SignedInCheck, ProviderError> {
        self.note("signed_in", reach);
        Ok(SignedInCheck::signed_in())
    }
}

/// A prompter that is never asked.
struct Quiet;

impl LoginPrompter for Quiet {
    fn say(&self, _: &str) -> Result<(), ProviderError> {
        Ok(())
    }
    fn open_url(&self, _: OpenUrl) -> Result<(), ProviderError> {
        Ok(())
    }
    fn ask(&self, _: LoginForm) -> Result<LoginAnswer, ProviderError> {
        Err(refused())
    }
    fn cancelled(&self) -> Result<bool, ProviderError> {
        Ok(false)
    }
}

fn spawner() -> Object<dyn ProcessSpawner> {
    LocalSpawner::new().into_object()
}

fn keeper() -> Object<dyn AccountKeeper> {
    NoAccounts.into_object()
}

#[test]
fn each_slot_is_lent_the_reach_of_the_account_it_is_for_and_the_hosts_own_where_there_is_none() {
    let inner = Arc::new(Recording {
        seen: Mutex::new(Vec::new()),
    });
    let lent = Lent::over(Arc::clone(&inner) as Arc<dyn CanoaAccountProvider>);
    let grant = || AccountGrant::new("acct-1", "k");
    let _ = lent.login(
        LoginRequest::new("m", "d"),
        spawner(),
        Quiet.into_object(),
    );
    let _ = lent.renew(RenewRequest::new(grant()), spawner());
    let _ = lent.watch(WatchRequest::new(grant()), spawner(), keeper());
    let _ = lent.usage(AccountUsageQuery::new(grant()), spawner(), keeper());
    let _ = lent.models(AccountModelsQuery::new(grant()), spawner(), keeper());
    let _ = lent.signed_in(SignedInQuery::new());
    let account = ("account".to_owned(), Some("acct-1".to_owned()));
    let host = ("host".to_owned(), None);
    assert_eq!(
        *inner.seen.lock().expect("a lock"),
        [
            ("login", host.clone()),
            ("renew", account.clone()),
            ("watch", account.clone()),
            ("usage", account.clone()),
            ("models", account),
            ("signed_in", host),
        ]
    );
}

#[test]
fn the_slots_that_start_nothing_take_no_reach_and_are_passed_on() {
    let lent = Lent::over(Arc::new(Recording {
        seen: Mutex::new(Vec::new()),
    }));
    assert_eq!(lent.describe().expect("answers").title, "Recording");
    assert!(lent.offers().expect("answers").kinds.is_empty());
}

/// A coqui-acp provider that answers its own description and nothing else.
struct Plain;

impl AccountProvider for Plain {
    fn describe(&self) -> Result<AccountProviderInfo, ProviderError> {
        Ok(AccountProviderInfo::new("Plain"))
    }
    fn offers(&self) -> Result<AccountOffer, ProviderError> {
        Err(refused())
    }
    fn provides(&self, _: AccountRef) -> Result<Vec<String>, ProviderError> {
        Err(refused())
    }
    fn login(
        &self,
        _: LoginRequest,
        _: Object<dyn ProcessSpawner>,
        _: Object<dyn LoginPrompter>,
    ) -> Result<LoginOutcome, ProviderError> {
        Err(refused())
    }
    fn renew(
        &self,
        _: RenewRequest,
        _: Object<dyn ProcessSpawner>,
    ) -> Result<RenewReport, ProviderError> {
        Err(refused())
    }
    fn watch(
        &self,
        _: WatchRequest,
        _: Object<dyn ProcessSpawner>,
        _: Object<dyn AccountKeeper>,
    ) -> Result<Object<dyn AccountWatch>, ProviderError> {
        Err(refused())
    }
    fn usage(
        &self,
        _: AccountUsageQuery,
        _: Object<dyn ProcessSpawner>,
        _: Object<dyn AccountKeeper>,
    ) -> Result<AccountUsage, ProviderError> {
        Err(refused())
    }
    fn models(
        &self,
        _: AccountModelsQuery,
        _: Object<dyn ProcessSpawner>,
        _: Object<dyn AccountKeeper>,
    ) -> Result<ModelListing, ProviderError> {
        Ok(ModelListing::unknown("plain"))
    }
    fn signed_in(&self, _: SignedInQuery) -> Result<SignedInCheck, ProviderError> {
        Err(refused())
    }
}

#[test]
fn a_coqui_acp_provider_is_offered_as_canoas_kind_and_back_to_the_one_interface_with_every_call_passed_on() {
    let adapted = adapt(Arc::new(Plain));
    assert_eq!(adapted.describe().expect("answers").title, "Plain");
    let reach = crate::reach::account("acct-1");
    let listed = adapted
        .models(
            AccountModelsQuery::new(AccountGrant::new("acct-1", "k")),
            spawner(),
            keeper(),
            &reach,
        )
        .expect("answers");
    assert_eq!(listed.unknown_because.as_deref(), Some("plain"));
    // Behind the accounts code's interface again, it answers the same.
    let back = Lent::over(Arc::new(adapted));
    let listed = back
        .models(
            AccountModelsQuery::new(AccountGrant::new("acct-1", "k")),
            spawner(),
            keeper(),
        )
        .expect("answers");
    assert_eq!(listed.unknown_because.as_deref(), Some("plain"));
}
