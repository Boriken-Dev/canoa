//! An account provider whose calls for an account leave by that account's network route.
//!
//! A provider reaches the network through [`canoa::network::current`]; it never names a route and never sees one. The host runs each call
//! that names an account with that account's network as this thread's own ([`canoa::network::within`]), so what the provider asks of the
//! service leaves by the route the person attached to the account, and by the host's when it has none. The programs the provider
//! starts, from any thread, are given that route too. A route that does not open refuses the call with the route's words: the
//! account's traffic never leaves by a path the person did not name.

use alloc::sync::Arc;

use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_api::{
    AccountKeeper, AccountModelsQuery, AccountOffer, AccountProvider, AccountProviderInfo,
    AccountRef, AccountUsage, AccountUsageQuery, AccountWatch, LoginOutcome, LoginPrompter,
    LoginRequest, ModelListing, ProcessSpawner, RenewReport, RenewRequest, SessionCopy,
    SessionCopyRequest, SignedInCheck, SignedInQuery, WatchRequest,
};

use crate::network::routes::{RouteFailure, Way, account_way};

/// `inner`, with the calls that name an account run on that account's route.
pub(crate) fn wrap(inner: Arc<dyn AccountProvider>) -> Arc<dyn AccountProvider> {
    wrap_with(inner, Arc::new(account_way))
}

/// What says which way an account's calls leave.
type Resolve = Arc<dyn Fn(&str) -> Result<Way, RouteFailure> + Send + Sync>;

/// [`wrap`] over `resolve`, which a test makes its own.
pub(super) fn wrap_with(
    inner: Arc<dyn AccountProvider>,
    resolve: Resolve,
) -> Arc<dyn AccountProvider> {
    Arc::new(Routed { inner, resolve })
}

struct Routed {
    inner: Arc<dyn AccountProvider>,
    resolve: Resolve,
}

/// Runs `call` as the account `id` leaves the host, with `spawner` starting its programs the same way.
fn on_route<T>(
    resolve: &Resolve,
    id: &str,
    spawner: Object<dyn ProcessSpawner>,
    call: impl FnOnce(Object<dyn ProcessSpawner>) -> Result<T, ProviderError>,
) -> Result<T, ProviderError> {
    let way = resolve(id).map_err(|failure| canoa::status::unavailable(failure.to_string()))?;
    way.run(id, || call(way.spawner(spawner)))
}

impl coqui_acp_api::AccountProviderWrapper for Routed {
    const KNOWS: u32 = 0;

    fn inner(&self) -> &dyn AccountProvider {
        &*self.inner
    }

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
        self.inner.login(request, spawner, prompter)
    }

    // It reads what it is given and reaches nothing.
    fn session_copy(&self, request: SessionCopyRequest) -> Result<SessionCopy, ProviderError> {
        self.inner.session_copy(request)
    }

    fn renew(
        &self,
        request: RenewRequest,
        spawner: Object<dyn ProcessSpawner>,
    ) -> Result<RenewReport, ProviderError> {
        let id = request.account.id.clone();
        on_route(&self.resolve, &id, spawner, |spawner| {
            self.inner.renew(request, spawner)
        })
    }

    fn watch(
        &self,
        request: WatchRequest,
        spawner: Object<dyn ProcessSpawner>,
        keeper: Object<dyn AccountKeeper>,
    ) -> Result<Object<dyn AccountWatch>, ProviderError> {
        let id = request.account.id.clone();
        on_route(&self.resolve, &id, spawner, |spawner| {
            self.inner.watch(request, spawner, keeper)
        })
    }

    fn usage(
        &self,
        query: AccountUsageQuery,
        spawner: Object<dyn ProcessSpawner>,
        keeper: Object<dyn AccountKeeper>,
    ) -> Result<AccountUsage, ProviderError> {
        let id = query.account.id.clone();
        on_route(&self.resolve, &id, spawner, |spawner| {
            self.inner.usage(query, spawner, keeper)
        })
    }

    fn models(
        &self,
        query: AccountModelsQuery,
        spawner: Object<dyn ProcessSpawner>,
        keeper: Object<dyn AccountKeeper>,
    ) -> Result<ModelListing, ProviderError> {
        let id = query.account.id.clone();
        on_route(&self.resolve, &id, spawner, |spawner| {
            self.inner.models(query, spawner, keeper)
        })
    }

    fn signed_in(&self, query: SignedInQuery) -> Result<SignedInCheck, ProviderError> {
        self.inner.signed_in(query)
    }
}
#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use coqui_acp_api::AccountGrant;
    use coqui_acp_api::guatiao::library::Object;
    use coqui_acp_harness::LocalSpawner;

    use super::*;
    use crate::accounts::NoAccounts;
    use crate::network::routes::{FailureKind, RouteFailure};

    /// A provider that says which network it was asked on: the address of the one `canoa::network::current()` answered when it listed models.
    struct Asking {
        seen: Mutex<Vec<usize>>,
    }

    fn refused() -> ProviderError {
        canoa::status::unsupported("a stand-in")
    }

    impl coqui_acp_api::AccountProviderOffers for Asking {}

    impl AccountProvider for Asking {
        fn describe(&self) -> Result<AccountProviderInfo, ProviderError> {
            Err(refused())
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
            self.seen
                .lock()
                .expect("a lock")
                .push(Arc::as_ptr(&canoa::network::current()) as usize);
            Ok(ModelListing::unknown("a stand-in"))
        }
        fn signed_in(&self, _: SignedInQuery) -> Result<SignedInCheck, ProviderError> {
            Err(refused())
        }
    }

    fn models(
        provider: &Arc<dyn AccountProvider>,
        id: &str,
    ) -> Result<ModelListing, ProviderError> {
        provider.models(
            AccountModelsQuery::new(AccountGrant::new(id, "k")),
            LocalSpawner::new().into_object(),
            NoAccounts.into_object(),
        )
    }

    #[test]
    fn an_accounts_calls_run_on_its_route_and_another_accounts_on_the_hosts() {
        let route = Arc::new(canoa::network::system());
        let held = Arc::clone(&route);
        let inner = Arc::new(Asking {
            seen: Mutex::new(Vec::new()),
        });
        let routed = wrap_with(
            Arc::clone(&inner) as Arc<dyn AccountProvider>,
            Arc::new(move |id| {
                Ok(if id == "with-route" {
                    Way::through(Arc::clone(&held))
                } else {
                    Way::default()
                })
            }),
        );
        models(&routed, "with-route").expect("answers");
        models(&routed, "without").expect("answers");
        let seen = inner.seen.lock().expect("a lock").clone();
        assert_eq!(seen[0], Arc::as_ptr(&route) as usize, "the account's route");
        assert_eq!(
            seen[1],
            Arc::as_ptr(&canoa::network::current()) as usize,
            "the host's route"
        );
        assert_ne!(seen[0], seen[1]);
    }

    #[test]
    fn a_route_that_does_not_open_refuses_the_call_with_its_words_and_runs_nothing() {
        let inner = Arc::new(Asking {
            seen: Mutex::new(Vec::new()),
        });
        let routed = wrap_with(
            Arc::clone(&inner) as Arc<dyn AccountProvider>,
            Arc::new(|_| {
                Err(RouteFailure {
                    route: "corp".to_owned(),
                    kind: FailureKind::Unreachable,
                    why: "its program did not start".to_owned(),
                })
            }),
        );
        let error = models(&routed, "any").expect_err("refused");
        assert!(
            error.message().contains("corp") && error.message().contains("did not start"),
            "{}",
            error.message()
        );
        assert!(inner.seen.lock().expect("a lock").is_empty());
    }

    #[test]
    fn within_makes_a_network_this_threads_own_and_gives_it_back() {
        let other = Arc::new(canoa::network::system());
        let before = canoa::network::current();
        let seen = canoa::network::within(Arc::clone(&other), || {
            Arc::as_ptr(&canoa::network::current())
        });
        assert_eq!(seen, Arc::as_ptr(&other));
        assert!(Arc::ptr_eq(&canoa::network::current(), &before));
        // A thread the call starts has the process's network.
        let from_thread = canoa::network::within(Arc::clone(&other), || {
            std::thread::spawn(|| Arc::as_ptr(&canoa::network::current()) as usize)
                .join()
                .expect("a thread")
        });
        assert_eq!(from_thread, Arc::as_ptr(&before) as usize);
    }
}
