//! A route a name refers to may be defined by no table of canoa.cfg: a provider may find it on this computer, and when nothing does the
//! error says who named it and the host leaves by no other route.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a test names what it uses from std"
)]

use std::sync::Arc;

use canoa::network_route::{
    Checked, FoundRoute, FoundRoutes, LeaseStatus, NetworkRoute, OpenRequest, Reach, RouteInfo,
    RouteLease,
};
use coqui_acp_api::guatiao::Provider;
use coqui_acp_api::guatiao::library::{Object, ProviderError, Registry};

use super::direct::DirectSettings;
use super::shared::Lease;
use super::*;
use crate::network::tests::Dir;

/// What the stand-in finds: one route of its own, one that a table of canoa.cfg also defines, and two names no route may take.
const FOUND: &str = "lan-proxy";
const FOUND_AND_CONFIGURED: &str = "corp";
/// A value in a found route's settings that no listing may show.
pub(crate) const HIDDEN: &str = "zq9-not-a-real-setting-7f3a";

/// A name no route may have, which holds what no listing may show either.
const ADDRESS: &str = "http://ana:zq9-not-a-real-password@proxy.test:3128";

#[derive(Provider)]
#[provider(NetworkRoute, id = "finder", config = DirectSettings, crate = ::coqui_acp_api::guatiao)]
struct Finder {
    _settings: DirectSettings,
}

impl From<DirectSettings> for Finder {
    fn from(_settings: DirectSettings) -> Self {
        Self { _settings }
    }
}

impl NetworkRoute for Finder {
    fn describe(&self) -> Result<RouteInfo, ProviderError> {
        Ok(RouteInfo::new("Finder"))
    }

    fn check(&self, _request: OpenRequest) -> Result<Checked, ProviderError> {
        Ok(Checked::ok())
    }

    fn open(&self, _request: OpenRequest) -> Result<Object<dyn RouteLease>, ProviderError> {
        Ok(Lease::new(Reach::direct, LeaseStatus::new("found"), ()).into_object())
    }

    fn discover(&self) -> Result<FoundRoutes, ProviderError> {
        let settings = |ca: &str| {
            guatiao_serde::adapt::to_value_in(
                &serde_json::json!({ "ca_file": ca }),
                coqui_acp_api::guatiao::Alloc::rust(),
            )
            .ok()
        };
        let mut lan = FoundRoute::new(FOUND);
        lan.title = Some("Office proxy".to_owned());
        lan.capabilities = vec!["proxy".to_owned()];
        lan.settings = settings(HIDDEN);
        let mut twin = FoundRoute::new(FOUND_AND_CONFIGURED);
        twin.settings = settings(HIDDEN);
        Ok(FoundRoutes::of(vec![
            lan,
            twin,
            FoundRoute::new("system"),
            FoundRoute::new(ADDRESS),
            FoundRoute::new(FOUND),
        ]))
    }
}

coqui_acp_api::guatiao::local_providers!(
    id = "canoa-standin-finder",
    version = "0",
    providers = [Finder]
);

/// The library of the stand-in that finds routes.
fn finder_registry() -> Arc<Registry> {
    let mut registry = Registry::new("canoa", "0");
    let loading = registry
        .register_local("finder", library)
        .expect("registers");
    assert!(loading.loaded().is_some());
    Arc::new(registry)
}

/// The built-in routes and the stand-in that finds some.
pub(crate) fn finder_catalog() -> RouteCatalog {
    RouteCatalog::from_arcs(&[("test".to_owned(), finder_registry())])
}

fn state_with_finder(dir: &Dir, text: &str) -> State {
    let mut state = State::of(&Config::from_str_in(text, &dir.0).expect("parses"));
    state.providers = Providers::Fixed(Arc::new(finder_catalog()));
    state
}

#[test]
fn what_a_provider_finds_is_listed_once_with_the_names_no_route_may_take_left_out() {
    let ids: Vec<String> = finder_catalog()
        .discovered()
        .into_iter()
        .map(|found| found.id)
        .collect();
    assert_eq!(ids, [FOUND, FOUND_AND_CONFIGURED], "{ids:?}");
}

/// A stand-in whose provider cannot say what it finds.
mod mute {
    use canoa::network_route::{
        Checked, FoundRoutes, LeaseStatus, NetworkRoute, OpenRequest, Reach, RouteInfo, RouteLease,
    };
    use coqui_acp_api::guatiao::library::{Object, ProviderError};
    use coqui_acp_api::guatiao::{Provider, Status};

    use super::super::direct::DirectSettings;
    use super::super::shared::Lease;

    #[derive(Provider)]
    #[provider(NetworkRoute, id = "mute", config = DirectSettings, crate = ::coqui_acp_api::guatiao)]
    struct Mute {
        _settings: DirectSettings,
    }

    impl From<DirectSettings> for Mute {
        fn from(_settings: DirectSettings) -> Self {
            Self { _settings }
        }
    }

    impl NetworkRoute for Mute {
        fn describe(&self) -> Result<RouteInfo, ProviderError> {
            Ok(RouteInfo::new("Mute"))
        }

        fn check(&self, _request: OpenRequest) -> Result<Checked, ProviderError> {
            Ok(Checked::ok())
        }

        fn open(&self, _request: OpenRequest) -> Result<Object<dyn RouteLease>, ProviderError> {
            Ok(Lease::new(Reach::direct, LeaseStatus::new("mute"), ()).into_object())
        }

        fn discover(&self) -> Result<FoundRoutes, ProviderError> {
            Err(ProviderError::new(Status::GUATIAO_ERR_GONE, super::ADDRESS))
        }
    }

    coqui_acp_api::guatiao::local_providers!(
        id = "canoa-standin-mute",
        version = "0",
        providers = [Mute]
    );
}

#[test]
fn what_a_provider_says_of_a_failed_discovery_or_a_name_no_route_may_have_is_not_repeated() {
    let mut registry = Registry::new("canoa", "0");
    let loading = registry
        .register_local("mute", mute::library)
        .expect("registers");
    assert!(loading.loaded().is_some());
    let catalog = RouteCatalog::from_arcs(&[
        ("test".to_owned(), Arc::new(registry)),
        ("found".to_owned(), finder_registry()),
    ]);
    let (found, left_out) = catalog.found();
    assert!(found.iter().all(|route| route.provider != "mute"));
    let whys = |provider: &str| -> Vec<(Option<&str>, &str)> {
        left_out
            .iter()
            .filter(|each| each.provider == provider)
            .map(|each| (each.name.as_deref(), each.why.as_str()))
            .collect()
    };
    assert_eq!(whys("mute"), [(None, "it could not say what it finds")]);
    assert!(
        whys("finder")
            .iter()
            .any(|(name, why)| name.is_none() && why.contains("1 to 64 letters")),
        "{left_out:?}"
    );
    let told = serde_json::to_string(&left_out).expect("written");
    assert!(!told.contains("zq9") && !told.contains("ana"), "{told}");
}

#[test]
fn a_route_no_table_defines_is_opened_from_what_a_provider_found_and_a_table_of_the_same_name_wins()
{
    let dir = Dir::new("found-route");
    let text = format!(
        "[host.accounts.work]\nkind = \"k\"\nid = \"id-1\"\nroute = \"{FOUND}\"\n\
         [network.routes.{FOUND_AND_CONFIGURED}]\nprovider = \"direct\"\n"
    );
    let state = state_with_finder(&dir, &text);
    let (provider, _) = definition(&state, FOUND, "host").expect("found");
    assert_eq!(provider, "finder");
    let (provider, _) = definition(&state, FOUND_AND_CONFIGURED, "host").expect("defined");
    assert_eq!(
        provider, "direct",
        "an explicit entry wins over a found one"
    );
    let account = network_of_account(&state, "id-1").expect("opens");
    assert!(account.is_some(), "the account's route is the found one");
}

#[test]
fn a_route_nothing_defines_fails_where_it_is_used_naming_the_route_and_who_named_it_and_no_other_route_stands_in()
 {
    let dir = Dir::new("unresolved-route");
    let state = state_with_finder(
        &dir,
        "[network]\nroute = \"ghost\"\n[host.accounts.work]\nkind = \"k\"\nid = \"id-1\"\nroute = \"phantom\"\n",
    );
    assert_eq!(state.default, "ghost", "the reference is kept as written");
    let account = network_of_account(&state, "id-1")
        .map(|_| ())
        .expect_err("nothing defines it");
    assert_eq!(account.kind, FailureKind::Settings);
    let said = account.to_string();
    assert!(said.contains("phantom"), "{said}");
    assert!(said.contains("the account work"), "{said}");
    let host = held(&state, "ghost", "host")
        .map(|_| ())
        .expect_err("nothing defines it");
    assert!(host.to_string().contains("ghost"), "{host}");
    assert!(host.to_string().contains("the host"), "{host}");
    let session = held(&state, "ghost", "session:3")
        .map(|_| ())
        .expect_err("nothing defines it");
    assert!(session.to_string().contains("session"), "{session}");
    // The system route is still there, and nothing was opened in the place of the missing ones.
    assert!(held(&state, "system", "host").is_ok());
    assert_eq!(
        state.pinned.lock().expect("lock").len(),
        1,
        "only the system route was opened"
    );
}

#[test]
fn a_route_a_provider_an_extension_brings_finds_is_resolved_once_it_is_installed_into_the_running_host()
 {
    let dir = Dir::new("follow-routes");
    let config = Config::from_str_in(
        &format!("[host.accounts.work]\nkind = \"k\"\nid = \"id-1\"\nroute = \"{FOUND}\"\n"),
        &dir.0,
    )
    .expect("parses");
    let generations =
        crate::generation::Generations::over(vec![Arc::new(Registry::new("canoa", "0"))]);
    let following = State::following(&config, Arc::clone(&generations));
    // What a host that listed its providers when it started would hold.
    let fixed = State::over(
        &config,
        RouteCatalog::from_arcs(&[("test".to_owned(), Arc::new(Registry::new("canoa", "0")))]),
    );
    let before = definition(&following, FOUND, "host").expect_err("no provider finds it yet");
    assert!(
        before.to_string().contains("no configuration layer"),
        "{before}"
    );

    assert_eq!(generations.replace(vec![finder_registry()]), 2);
    let (provider, _) =
        definition(&following, FOUND, "host").expect("the route the new provider finds");
    assert_eq!(provider, "finder");
    assert!(
        network_of_account(&following, "id-1").is_ok_and(|network| network.is_some()),
        "an account that names it opens it"
    );
    assert!(
        definition(&fixed, FOUND, "host").is_err(),
        "a state made at start does not find it"
    );
}
