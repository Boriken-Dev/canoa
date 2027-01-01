//! What the requests made in an account's name leave by, for every caller that asks: the host's own requests, what a provider asks
//! of the service, and the programs started for the account. It is resolved once for each piece of work, by the account's id.

use std::cell::RefCell;
use std::ffi::OsString;
use std::sync::Arc;

use batey_net::network::Network;
use batey_net::settings::{ClientCertificate, NetworkError};
use canoa::network::GitTls;
use coqui_acp_api::ProcessSpawner;
use coqui_acp_api::guatiao::library::Object;

use super::{FailureKind, Held, RouteFailure, State, account_route_id, failure, follow, held};
use crate::config::{AccountConfig, Config, SYSTEM_ROUTE};

/// What an account's requests leave by.
#[derive(Clone, Default)]
pub(crate) struct Way {
    /// None is this process's own network.
    network: Option<Arc<Network>>,
    git_tls: GitTls,
    /// The lease that network is of, open for as long as this is held.
    _held: Option<Arc<Held>>,
    /// The route the account names; none for one that leaves by the host's.
    route: Option<String>,
    /// What of that route a program cannot be given, in words for the person.
    unwritable: Option<String>,
    /// Whether canoa.cfg names the route, the account's or the host's: a program it cannot be written for is then refused.
    configured: bool,
    mark: String,
}

impl Way {
    /// The way `state` gives the account `id`.
    pub(super) fn of(state: &State, id: &str) -> Result<Self, RouteFailure> {
        if let Some(route) = state.accounts.get(id) {
            return Self::by(state, route, id);
        }
        let mark = |made: &str| format!("{} {made}", state.default);
        let configured = state.default != SYSTEM_ROUTE;
        if state.standalone && configured {
            let held = held(state, &state.default, "host")?;
            return Ok(Self {
                network: Some(Arc::clone(&held.network)),
                git_tls: held.git_tls,
                mark: mark(&held.definition),
                _held: Some(held),
                configured,
                ..Self::default()
            });
        }
        Ok(Self {
            mark: mark(state.host.get().map_or("", |host| host.definition.as_str())),
            configured,
            ..Self::default()
        })
    }

    /// The way of the account `id` by the route `route` of `state`, which it names.
    fn by(state: &State, route: &str, id: &str) -> Result<Self, RouteFailure> {
        let held = held(state, route, &format!("account:{id}"))?;
        Ok(Self {
            network: Some(Arc::clone(&held.network)),
            git_tls: held.git_tls,
            route: Some(route.to_owned()),
            unwritable: matches!(
                held.settings.client_certificate,
                ClientCertificate::File(_)
            )
            .then(|| {
                format!(
                    "route {route} presents a client certificate, which a program started for the account cannot be given"
                )
            }),
            configured: true,
            mark: format!("{route} {}", held.definition),
            _held: Some(held),
        })
    }

    /// The way by `network`, as the route `corp` the account names, for a test with no route to open.
    #[cfg(test)]
    pub(crate) fn through(network: Arc<Network>) -> Self {
        Self {
            network: Some(network),
            route: Some("corp".to_owned()),
            configured: true,
            ..Self::default()
        }
    }

    /// The network, when it is not this process's own.
    pub(crate) const fn network(&self) -> Option<&Arc<Network>> {
        self.network.as_ref()
    }

    /// The route the account names, when it names one.
    pub(crate) fn route(&self) -> Option<&str> {
        self.route.as_deref()
    }

    /// The way and what it is made of, for a cache of what was read by it.
    pub(crate) fn mark(&self) -> &str {
        &self.mark
    }

    /// The proxy variables of a program started for the account by the route it names.
    ///
    /// # Errors
    ///
    /// Variables cannot say what the route needs: a program started without it would leave by another way.
    pub(crate) fn variables(&self) -> Result<Vec<(String, String)>, String> {
        if let Some(why) = &self.unwritable {
            return Err(why.clone());
        }
        crate::network::route_variables(&self.leaves_by()).map_err(|error| unwritten(&error))
    }

    /// What a program started for an account that names no route is given beside `env` (set `Some`, removed `None`), by the
    /// rules of the host's own starter: a proxy it or this process's environment names is kept, and so is `NO_PROXY=*`.
    ///
    /// # Errors
    ///
    /// The route canoa.cfg names for the host has a proxy that cannot be written as variables. With none named the program is
    /// started all the same, as any other the host starts, and the log says it.
    pub(crate) fn additions(
        &self,
        env: &[(OsString, Option<OsString>)],
        clear_env: bool,
    ) -> Result<Vec<(OsString, Option<OsString>)>, String> {
        let network = self.leaves_by();
        crate::spawn::Command::proxy_additions(env, clear_env, || {
            let endpoints = crate::network::program_endpoints();
            network.try_child_variables(&endpoints).or_else(|error| {
                if self.configured {
                    return Err(unwritten(&error));
                }
                tracing::warn!("{}", unwritten(&error));
                Ok(network.child_variables(&endpoints))
            })
        })
    }

    /// The network this way is: the account's route's, else the one in force on this thread.
    fn leaves_by(&self) -> Arc<Network> {
        self.network.clone().unwrap_or_else(canoa::network::current)
    }

    /// `inner`, whose processes leave this way whichever thread starts them.
    pub(crate) fn spawner(&self, inner: Object<dyn ProcessSpawner>) -> Object<dyn ProcessSpawner> {
        let way = Self {
            network: Some(self.leaves_by()),
            ..self.clone()
        };
        crate::accounts::spawner::Routed::new(inner, way).into_object()
    }

    /// Runs `call`, work done for the account `id`, this way: what it asks of the network on this thread, and every way of that
    /// account it looks up there.
    pub(crate) fn run<T>(&self, id: &str, call: impl FnOnce() -> T) -> T {
        let _restore = Restore(UNDER.replace(Some((id.to_owned(), self.clone()))));
        match &self.network {
            Some(network) => canoa::network::within_route(Arc::clone(network), self.git_tls, call),
            None => call(),
        }
    }
}

fn unwritten(error: &NetworkError) -> String {
    format!(
        "the proxy the account leaves by cannot be written as variables for the program started for it: {error}"
    )
}

thread_local! {
    /// The account this thread works for and its way: one piece of work keeps the way it began with while canoa.cfg changes.
    static UNDER: RefCell<Option<(String, Way)>> = const { RefCell::new(None) };
}

struct Restore(Option<(String, Way)>);

impl Drop for Restore {
    fn drop(&mut self) {
        UNDER.replace(self.0.take());
    }
}

/// The way of the work this thread is doing for the account `id`.
pub(crate) fn under(id: &str) -> Option<Way> {
    UNDER.with_borrow(|under| {
        under
            .as_ref()
            .filter(|(of, _)| of == id)
            .map(|(_, way)| way.clone())
    })
}

/// The way of the account whose id is `id`: the route it names, else the host's (in a command that runs no host, `[network]
/// route`).
///
/// # Errors
///
/// The route is not one the host has, or does not open, or canoa.cfg has changed and cannot be read.
pub(crate) fn account_way(id: &str) -> Result<Way, RouteFailure> {
    if let Some(way) = under(id) {
        return Ok(way);
    }
    follow::latest()
        .map_err(|why| failure(&account_route_id(id), FailureKind::Settings, why))?
        .map_or_else(|| Ok(Way::default()), |state| Way::of(&state, id))
}

/// Runs `call` as the account `id` leaves the host; see [`Way::run`].
///
/// # Errors
///
/// As [`account_way`]; `call` is then not run.
pub(crate) fn on_account<T>(id: &str, call: impl FnOnce(&Way) -> T) -> Result<T, RouteFailure> {
    let way = account_way(id)?;
    Ok(way.run(id, || call(&way)))
}

/// The way of one sign-in: the account's when it is to one that is there, by its id, and the host's for a new one. `account` comes
/// with the configuration it was read from, which says what its route is for an account this process's routes do not know.
///
/// # Errors
///
/// As [`account_way`].
pub(crate) fn sign_in_way(account: Option<(&Config, &AccountConfig)>) -> Result<Way, RouteFailure> {
    crate::network::reader::install();
    let id = account.map_or("", |(_, account)| account.id.as_str());
    let named = account.and_then(|(_, account)| account.route.as_deref());
    let latest = follow::latest().map_err(|why| {
        failure(
            named.unwrap_or(&super::host_route_name()),
            FailureKind::Settings,
            why,
        )
    })?;
    match (latest, account) {
        (Some(state), _) => match named {
            Some(route) if !state.names_of_ids.contains_key(id) => Way::by(&state, route, id),
            _ => Way::of(&state, id),
        },
        (None, Some((config, _))) => {
            let mut state = State::of(config);
            state.standalone = true;
            named.map_or_else(|| Way::of(&state, id), |route| Way::by(&state, route, id))
        }
        (None, None) => Ok(Way::default()),
    }
}

/// How `config`'s accounts leave, for a test that installs no routes.
#[cfg(test)]
pub(crate) fn account_resolver(
    config: &Config,
) -> impl Fn(&str) -> Result<Way, RouteFailure> + use<> {
    let state = State::of(config);
    move |id| Way::of(&state, id)
}

/// The network of the account `id`'s way, when it is not this process's own.
#[cfg(test)]
pub(super) fn network_of_account(
    state: &State,
    id: &str,
) -> Result<Option<Arc<Network>>, RouteFailure> {
    Way::of(state, id).map(|way| way.network().cloned())
}

#[cfg(test)]
#[path = "way_tests.rs"]
mod way_tests;
