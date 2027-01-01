//! A provider of Canoa's account kind behind the interface the accounts code calls: the reach each slot is lent says where it is for,
//! and a provider of coqui-acp's kind is offered as Canoa's without being written again.

use std::sync::Mutex;

use alloc::sync::Arc;

use canoa::acp::{CanoaAccountProvider, adapt};
use canoa::reach::{HostReach, HttpReplyExt};
use coqui_acp_api::guatiao::library::Registry;
use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_api::guatiao::{Map, Provider, TryAsRef, Value};
use coqui_acp_api::{
    AccountGrant, AccountKeeper, AccountKindInfo, AccountModelsQuery, AccountOffer,
    AccountProvider, AccountProviderInfo, AccountRef, AccountUsage, AccountUsageQuery,
    AccountWatch, EndpointSlot, LoginAnswer, LoginForm, LoginOutcome, LoginPrompter, LoginRequest,
    ModelListing, OpenUrl, ProcessSpawner, RenewReport, RenewRequest, SignedInCheck, SignedInQuery,
    WatchRequest,
};
use coqui_acp_harness::LocalSpawner;

use super::NoAccounts;
use super::lent::Lent;

/// What a reach said it was for: its scope's kind and name.
type Scope = (String, Option<String>);

/// A provider that records the scope of the reach each slot was lent, and refuses everything else.
#[derive(Default, Debug, Provider)]
#[provider(CanoaAccountProvider, id = "reached_only_accounts", crate = ::coqui_acp_api::guatiao)]
struct Recording {
    seen: Mutex<Vec<(&'static str, Scope)>>,
    http: bool,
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
        let mut offer = AccountOffer::new();
        if self.http {
            let mut kind = AccountKindInfo::new("loopback-gateway", "Linked test");
            kind.endpoints = vec![EndpointSlot::new(coqui_acp_api::MODEL_API).key("base_url")];
            offer.kinds.push(kind);
        }
        Ok(offer)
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
    fn session_copy(
        &self,
        request: coqui_acp_api::SessionCopyRequest,
    ) -> Result<coqui_acp_api::SessionCopy, ProviderError> {
        let credentials = request.account.credentials.expose().clone();
        Ok(coqui_acp_api::SessionCopy::new(credentials))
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
        query: AccountUsageQuery,
        _: Object<dyn ProcessSpawner>,
        _: Object<dyn AccountKeeper>,
        reach: &dyn HostReach,
    ) -> Result<AccountUsage, ProviderError> {
        self.note("usage", reach);
        if self.http {
            let settings = TryAsRef::<Map>::try_as_ref(&query.account.settings).expect("settings");
            let target = settings
                .get("usage_url")
                .and_then(TryAsRef::<str>::try_as_ref)
                .expect("request URL");
            let reply = canoa::reach::ReachClient::new(reach).get(target)?;
            assert_eq!(reach.scope()?.account_http_version, Some(1));
            return Ok(AccountUsage::unsupported(format!(
                "the gateway said {}",
                reply.text()
            )));
        }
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
    let inner = Arc::new(Recording::default());
    let lent = Lent::over(Arc::clone(&inner) as Arc<dyn CanoaAccountProvider>);
    let grant = || AccountGrant::new("acct-1", "k");
    let _ = lent.login(LoginRequest::new("m", "d"), spawner(), Quiet.into_object());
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
    let lent = Lent::over(Arc::new(Recording::default()));
    assert_eq!(lent.describe().expect("answers").title, "Recording");
    assert!(lent.offers().expect("answers").kinds.is_empty());
}

#[test]
fn linked_and_loaded_account_http_use_the_declared_origins_selected_route_and_trust() {
    use std::net::TcpListener;
    use std::path::Path;

    use crate::config::Config;
    use crate::network::routes::account_resolver;
    use crate::network::standins::{Ca, ClientAuth, StandInProxy, TlsServer};
    use crate::network::tests::Dir;

    const USER: &str = "route-user";
    const PASS: &str = env!("CARGO_PKG_NAME");
    let ca = Ca::new("Account route CA");
    let dir = Dir::new("account-http");
    let ca_file = dir.0.join("ca.pem");
    std::fs::write(&ca_file, ca.pem()).expect("route CA file");
    let server = TlsServer::start(
        &ca.issue_server(&["127.0.0.1"]),
        &[],
        ClientAuth::Off,
        Arc::new(|_, _| b"marked".to_vec()),
    );
    let allowed_origin = format!("https://{}", server.addr);
    let other = TcpListener::bind("127.0.0.1:0").expect("another loopback port");
    let other_origin = format!("https://{}", other.local_addr().expect("another origin"));
    let proxy = StandInProxy::start(USER, PASS, Some(server.addr));
    let examples =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/providers/js/account");
    let config = Config::from_str_in(
        &format!(
            "[network.routes.marked]\nprovider = \"manual\"\n\
             settings = {{ all_proxy = \"http://{}\", no_proxy = [\"<-loopback>\"], user = \"{USER}\", password_env = \"CARGO_PKG_NAME\", ca_file = {} }}\n\
             [host.accounts.scoped]\nkind = \"loopback-gateway\"\nid = \"http-scoped-test\"\nroute = \"marked\"\n\
             [host.accounts.missing]\nkind = \"loopback-gateway\"\nid = \"http-missing-test\"\nroute = \"absent-route\"\n\
             [host.extensions.fixture]\nsource = \"bundled:js\"\nprovider = \"loopback_gateway_accounts\"\n\
             source_settings = {{ dirs = [{}] }}\n",
            proxy.addr,
            serde_json::to_string(&ca_file).expect("escaped CA file"),
            serde_json::to_string(&examples).expect("escaped directory"),
        ),
        Path::new(env!("CARGO_MANIFEST_DIR")),
    ).expect("account configuration");
    let registry = crate::kind::registry(Some(&crate::generation::Checked::extension(
        &config.extensions[0],
    )))
    .expect("loaded JavaScript source");
    let loaded = super::offered::offer(&registry, "loopback_gateway_accounts")
        .expect("script provider")
        .expect("account provider kind")
        .shared()
        .expect("shared provider");
    let linked = Lent::over(Arc::new(Recording {
        http: true,
        ..Recording::default()
    }));
    let usage = |provider: &dyn AccountProvider, id, target: &str| {
        let mut settings = Map::new();
        settings.set("base_url", Value::from(allowed_origin.as_str()));
        settings.set("usage_url", Value::from(target));
        let grant = AccountGrant::new(id, "loopback-gateway").settings(Value::from(settings));
        provider.usage(AccountUsageQuery::new(grant), spawner(), keeper())
    };
    let resolve = Arc::new(account_resolver(&config));
    for (idx, inner) in [linked, loaded].into_iter().enumerate() {
        let provider = super::routed::wrap_with(inner, resolve.clone());
        let allowed = usage(
            &*provider,
            "http-scoped-test",
            &format!("{allowed_origin}/usage"),
        )
        .expect("the route and its CA reached the gateway");
        assert_eq!(
            allowed.unsupported_because.as_deref(),
            Some("the gateway said marked")
        );

        let denied =
            usage(&*provider, "http-scoped-test", &other_origin).expect_err("origin refused");
        assert!(
            denied.message().contains(&other_origin)
                && denied.message().contains("http-scoped-test"),
            "{denied}"
        );

        let missing =
            usage(&*provider, "http-missing-test", &allowed_origin).expect_err("route refused");
        assert!(missing.message().contains("absent-route"), "{missing}");
        assert_eq!(proxy.allowed(USER, PASS).len(), idx + 1);
    }
}

/// A coqui-acp provider that answers its own description and nothing else.
#[derive(Default, Debug, Provider)]
#[provider(AccountProvider, id = "legacy_only_accounts", crate = ::coqui_acp_api::guatiao)]
struct Plain;

impl coqui_acp_api::AccountProviderOffers for Plain {}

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
fn a_coqui_acp_provider_is_offered_as_canoas_kind_and_back_to_the_one_interface_with_every_call_passed_on()
 {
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

mod named {
    use super::*;

    coqui_acp_api::guatiao::local_providers!(
        id = "named_lookup",
        version = "0.0.0",
        providers = [Recording, Plain]
    );

    fn registry_of_both() -> Registry {
        let mut registry = Registry::new(canoa::brand::PROGRAM, "0.0.0");
        registry
            .register_local("named_lookup", library)
            .expect("registered");
        registry
    }

    #[test]
    fn a_provider_offering_only_canoas_kind_is_found_by_its_id_with_its_kinds() {
        let registry = registry_of_both();
        let found = crate::accounts::offered::offer(&registry, "reached_only_accounts")
            .expect("the id is known")
            .expect("canoa's kind is offered");
        assert!(matches!(found, crate::accounts::offered::Offered::Canoa(_)));
        let made = crate::kind::account_instance(
            &registry,
            "reached_only_accounts",
            &[],
            &crate::config::Settings::default(),
            &crate::config::Settings::default(),
        )
        .expect("builds")
        .expect("a provider");
        assert_eq!(made.describe().expect("answers").title, "Recording");
    }

    #[test]
    fn a_provider_offering_only_coqui_acps_kind_is_found_by_its_id() {
        let registry = registry_of_both();
        let found = crate::accounts::offered::offer(&registry, "legacy_only_accounts")
            .expect("the id is known")
            .expect("coqui-acp's kind is offered");
        assert!(matches!(found, crate::accounts::offered::Offered::Acp(_)));
    }

    #[test]
    fn an_unknown_id_is_absent_and_a_known_id_without_either_table_is_not_an_offer() {
        let registry = registry_of_both();
        assert!(crate::accounts::offered::offer(&registry, "nobody_accounts").is_none());
        let made = crate::kind::account_instance(
            &registry,
            "nobody_accounts",
            &[],
            &crate::config::Settings::default(),
            &crate::config::Settings::default(),
        )
        .expect("no error for an id nothing answers to");
        assert!(made.is_none());
    }
}

#[test]
fn an_accounts_service_hosts_are_those_its_kind_names_or_not_known() {
    use super::lent::service_hosts;

    let slot = |purpose: &str, address: &str| EndpointSlot::new(purpose).default_url(address);
    let mut login = AccountKindInfo::new("a-login", "A login");
    login.endpoints = vec![
        slot(coqui_acp_api::MODEL_API, "https://api.service.example").key("base_url"),
        slot(coqui_acp_api::AUTH, "https://auth.service.example/oauth"),
    ];
    // A login folder sets no address for its program: the hosts are the ones it has built in.
    assert_eq!(
        service_hosts(
            &login,
            None,
            &[("CONFIG_DIR".to_owned(), "C:/folder".to_owned())]
        ),
        Some(vec![
            "api.service.example".to_owned(),
            "auth.service.example".to_owned()
        ])
    );
    let mut own = Map::new();
    own.set("base_url", Value::from("https://[2001:db8::1]:8443/v1"));
    assert_eq!(
        service_hosts(
            &login,
            Some(&own),
            &[(
                "BASE_URL".to_owned(),
                "http://gateway.example/v1".to_owned()
            )]
        ),
        Some(vec![
            "2001:db8::1".to_owned(),
            "auth.service.example".to_owned(),
            "gateway.example".to_owned()
        ])
    );
    // A kind that names none, or one with no address, says nothing that can be relied on.
    let mut silent = AccountKindInfo::new("silent", "Silent");
    assert_eq!(service_hosts(&silent, None, &[]), None);
    silent.endpoints = vec![
        slot(coqui_acp_api::MODEL_API, "https://api.service.example"),
        EndpointSlot::new(coqui_acp_api::AUTH),
    ];
    assert_eq!(service_hosts(&silent, None, &[]), None);
}

/// Claude Code renews a login itself, at a host that is neither its model API nor the page of the sign-in.
#[test]
fn the_service_hosts_of_a_claude_login_have_the_one_that_renews_it() {
    use super::lent::service_hosts;

    let catalog = coqui_acp_claude::accounts::catalog();
    let login = catalog
        .kind(coqui_acp_claude::accounts::LOGIN)
        .expect("the login");
    let mut own = Map::new();
    own.set("base_url", Value::from("https://gateway.example"));
    for settings in [None, Some(&own)] {
        let hosts = service_hosts(login, settings, &[]).expect("all are known");
        for host in ["platform.claude.com", "api.anthropic.com"] {
            assert!(hosts.iter().any(|each| each == host), "{host}: {hosts:?}");
        }
    }
}
