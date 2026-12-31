//! The program a provider starts for a sign-in leaves by the account's route: it is given the route's proxy as variables, whichever
//! thread starts it, and a sign-in whose route cannot be written that way is refused.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a test names what it uses from std"
)]

use std::sync::Arc;

use coqui_acp_api::guatiao::Value;
use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_api::{
    AccountOffer, AccountProvider, AccountProviderInfo, AccountRef, Credentials, LoginAnswer,
    LoginForm, LoginOutcome, LoginPrompter, LoginRequest, OpenUrl, ProcessSpawner, SpawnSpec,
};

use super::{Interaction, SignInError, logged, sign_in};
use crate::accounts::Accounts;
use crate::accounts::commands::Signing;
use crate::accounts::store::FileStore;
use crate::config::{AccountConfig, Config, Settings};
use crate::makers::Makers;
use crate::network::tests::Dir;

/// A sign-in that never asks.
struct Mute;

impl Interaction for Mute {
    fn say(&self, _text: &str) {}

    fn open_url(&self, _open: &OpenUrl) {}

    fn ask(&self, _form: &LoginForm) -> Result<LoginAnswer, String> {
        Err("nothing to ask".to_owned())
    }

    fn cancelled(&self) -> bool {
        false
    }
}

/// The stand-in program: it prints its environment.
#[cfg(windows)]
fn printer() -> SpawnSpec {
    SpawnSpec::new("cmd").arg("/c").arg("set")
}

#[cfg(not(windows))]
fn printer() -> SpawnSpec {
    SpawnSpec::new("env")
}

/// [`printer`] without the proxy the tests' own process names (`test_isolation`), which would be kept ahead of the host's.
fn unproxied() -> SpawnSpec {
    let mut spec = printer();
    for name in ["http_proxy", "https_proxy", "all_proxy", "no_proxy"] {
        spec.remove_environment.push(name.to_owned());
        spec.remove_environment.push(name.to_ascii_uppercase());
    }
    spec
}

/// A network whose one proxy, for `https` addresses, has no form as a variable.
fn with_no_form() -> Arc<canoa::network::Network> {
    let mut settings = canoa::network::NetworkSettings::default();
    settings.proxy = canoa::network::ProxyChoice::Each {
        http: None,
        https: Some("socks5://socks.test:1080".to_owned()),
        all: None,
    };
    Arc::new(canoa::network::Network::new(&settings).expect("a network"))
}

/// What `spec`'s program prints of its proxy variables, started through `spawner`.
fn proxy_lines(spawner: &dyn ProcessSpawner, spec: SpawnSpec) -> Result<String, ProviderError> {
    let process = spawner.spawn(spec)?;
    let mut out = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        match process.read(&mut chunk, 10_000).expect("reads") {
            0 => break,
            n if n > 0 => out.extend_from_slice(&chunk[..usize::try_from(n).expect("a count")]),
            _ => {}
        }
    }
    let _ = process.wait(10_000);
    Ok(String::from_utf8_lossy(&out)
        .lines()
        .filter(|line| line.to_ascii_lowercase().contains("proxy"))
        .map(|line| line.trim().to_owned())
        .collect::<Vec<_>>()
        .join("\n"))
}

/// An account provider whose sign-in, renewal, model listing and usage reading each start the stand-in program, from another thread,
/// and answer what it printed; with no program it signs in by itself, and answers the proxy variables of the network it is on.
struct Printing(Option<SpawnSpec>);

impl Printing {
    fn printed(&self, spawner: &Object<dyn ProcessSpawner>) -> Result<String, ProviderError> {
        let spec = self.0.clone().expect("a program");
        std::thread::scope(|scope| {
            scope
                .spawn(|| proxy_lines(&**spawner, spec))
                .join()
                .expect("the thread ran")
        })
    }
}

impl coqui_acp_api::AccountProviderOffers for Printing {}

impl AccountProvider for Printing {
    fn describe(&self) -> Result<AccountProviderInfo, ProviderError> {
        Ok(AccountProviderInfo::new("Printing"))
    }

    fn offers(&self) -> Result<AccountOffer, ProviderError> {
        let mut method = coqui_acp_api::LoginMethodInfo::new("browser", "Browser", "stand-in");
        method.steps.push(coqui_acp_api::OPEN_URL.to_owned());
        let mut offer = AccountOffer::new();
        offer.logins.push(method);
        Ok(offer)
    }

    fn provides(&self, _: AccountRef) -> Result<Vec<String>, ProviderError> {
        Ok(Vec::new())
    }

    fn login(
        &self,
        request: LoginRequest,
        spawner: Object<dyn ProcessSpawner>,
        _: Object<dyn LoginPrompter>,
    ) -> Result<LoginOutcome, ProviderError> {
        let printed = if self.0.is_some() {
            self.printed(&spawner)?
        } else {
            format!(
                "{:?}",
                crate::network::program_variables(&canoa::network::Network::current())
            )
        };
        let mut outcome = LoginOutcome::new("stand-in", Credentials::new());
        outcome.label = Some(printed);
        outcome.settings = request.settings;
        Ok(outcome)
    }

    fn renew(
        &self,
        _: coqui_acp_api::RenewRequest,
        spawner: Object<dyn ProcessSpawner>,
    ) -> Result<coqui_acp_api::RenewReport, ProviderError> {
        Ok(coqui_acp_api::RenewReport::unchanged(
            self.printed(&spawner)?,
        ))
    }

    fn watch(
        &self,
        _: coqui_acp_api::WatchRequest,
        _: Object<dyn ProcessSpawner>,
        _: Object<dyn coqui_acp_api::AccountKeeper>,
    ) -> Result<Object<dyn coqui_acp_api::AccountWatch>, ProviderError> {
        Err(canoa::status::unsupported("a stand-in"))
    }

    fn usage(
        &self,
        _: coqui_acp_api::AccountUsageQuery,
        spawner: Object<dyn ProcessSpawner>,
        _: Object<dyn coqui_acp_api::AccountKeeper>,
    ) -> Result<coqui_acp_api::AccountUsage, ProviderError> {
        Ok(coqui_acp_api::AccountUsage::unsupported(
            self.printed(&spawner)?,
        ))
    }

    fn signed_in(
        &self,
        _: coqui_acp_api::SignedInQuery,
    ) -> Result<coqui_acp_api::SignedInCheck, ProviderError> {
        Err(canoa::status::unsupported("a stand-in"))
    }

    fn models(
        &self,
        _: coqui_acp_api::AccountModelsQuery,
        spawner: Object<dyn ProcessSpawner>,
        _: Object<dyn coqui_acp_api::AccountKeeper>,
    ) -> Result<coqui_acp_api::ModelListing, ProviderError> {
        Ok(coqui_acp_api::ModelListing::unknown(
            self.printed(&spawner)?,
        ))
    }
}

#[test]
fn a_sign_in_that_times_out_before_an_address_names_the_program() {
    let provider = Printing(None);
    let makers = Makers::default();
    let signing = Signing {
        provider: &provider,
        makers: &makers,
        account: None,
    };
    let timeout = || {
        Err(SignInError(
            "sign-in timed out".to_owned(),
            "timed out".to_owned(),
        ))
    };
    let error = logged(&signing, "browser", Arc::new(Mute), |_| timeout()).expect_err("no page");
    assert_eq!(error.to_string(), "Printing showed no address to open");
    let error = logged(&signing, "browser", Arc::new(Mute), |interaction| {
        interaction.open_url(&OpenUrl::new("https://example.test"));
        timeout()
    })
    .expect_err("a page was shown");
    assert_eq!(error.to_string(), "sign-in timed out");
}

const ROUTES: &str = "[network.routes.corp]\nprovider = \"manual\"\nsettings = { all_proxy = \"http://corp-proxy.test:3128\" }\n";

fn account(route: Option<&str>) -> AccountConfig {
    AccountConfig {
        owner: None,
        kind: "stand-in".to_owned(),
        id: "id-one".to_owned(),
        settings: None,
        route: route.map(str::to_owned),
    }
}

fn signed_in(
    config: &Config,
    account: &AccountConfig,
    spec: impl Into<Option<SpawnSpec>>,
) -> Result<String, String> {
    let dir = Dir::new("login-route");
    let accounts = Accounts::with_store(
        dir.0.join("accounts"),
        Box::new(FileStore::new(dir.0.join("accounts"))),
    )
    .expect("opens");
    let provider = Printing(spec.into());
    let makers = Makers::default();
    let signing = Signing {
        provider: &provider,
        makers: &makers,
        account: Some((config, account)),
    };
    sign_in(
        &accounts,
        &signing,
        "stand-in",
        &serde_json::Map::new(),
        Arc::new(Mute),
        None,
    )
    .map(|outcome| outcome.label.unwrap_or_default())
    .map_err(|error| error.to_string())
}

#[test]
fn a_sign_in_programs_proxy_is_the_accounts_route_whichever_thread_starts_it() {
    let dir = Dir::new("login-route-config");
    let config = Config::from_str_in(ROUTES, &dir.0).expect("parses");
    let routed = signed_in(&config, &account(Some("corp")), printer()).expect("signs in");
    assert!(routed.contains("corp-proxy.test:3128"), "{routed:?}");
    let plain = signed_in(&config, &account(None), printer()).expect("signs in");
    assert!(
        !plain.contains("corp-proxy.test"),
        "an account with no route left by another account's: {plain:?}"
    );
}

/// The tests' own process names a proxy that refuses everyone (`test_isolation`), which is what a program would inherit.
#[test]
fn a_route_with_no_proxy_takes_the_inherited_one_away_and_says_so() {
    let dir = Dir::new("login-route-direct");
    let config = Config::from_str_in("[network.routes.straight]\nprovider = \"direct\"\n", &dir.0)
        .expect("parses");
    let direct = signed_in(&config, &account(Some("straight")), printer()).expect("signs in");
    let lines: Vec<String> = direct.lines().map(str::to_ascii_lowercase).collect();
    assert!(lines.iter().any(|line| line == "no_proxy=*"), "{direct:?}");
    assert!(
        !lines
            .iter()
            .any(|line| ["http_proxy=", "https_proxy=", "all_proxy="]
                .iter()
                .any(|name| line.starts_with(name))),
        "{direct:?}"
    );
}

#[test]
fn a_proxy_the_programs_own_environment_names_gives_way_to_the_accounts_route_alone() {
    let dir = Dir::new("login-route-own");
    let config = Config::from_str_in(ROUTES, &dir.0).expect("parses");
    let mut environment = coqui_acp_api::Environment::new();
    environment.insert("HTTPS_PROXY", "http://own-proxy.test:1");
    environment.insert("NO_PROXY", "service.test");
    let spec = printer().environment(environment);
    let routed = signed_in(&config, &account(Some("corp")), spec.clone()).expect("signs in");
    assert!(routed.contains("corp-proxy.test"), "{routed:?}");
    assert!(
        !routed.contains("own-proxy.test") && !routed.contains("service.test"),
        "{routed:?}"
    );
    let kept = signed_in(&config, &account(None), spec).expect("signs in");
    assert!(kept.contains("own-proxy.test:1"), "{kept:?}");
}

#[test]
fn a_route_with_a_client_certificate_refuses_the_program_and_not_a_sign_in_without_one() {
    use crate::network::standins::Ca;

    let dir = Dir::new("login-route-certificate");
    let ca = Ca::new("Test CA");
    let client = ca.issue_client("Ana Example");
    let identity = dir.0.join("client.pem");
    std::fs::write(&identity, format!("{}{}", client.chain_pem, client.key_pem)).expect("writes");
    let text = format!(
        "[network.routes.mutual]\nprovider = \"manual\"\nsettings = {{ all_proxy = \"http://corp-proxy.test:3128\", client_certificate = '{}' }}\n",
        identity.display()
    );
    let config = Config::from_str_in(&text, &dir.0).expect("parses");
    let refused =
        signed_in(&config, &account(Some("mutual")), printer()).expect_err("a refused sign-in");
    assert!(
        refused.contains("route mutual") && refused.contains("client certificate"),
        "{refused}"
    );
    signed_in(&config, &account(Some("mutual")), None)
        .expect("a provider that starts no program presents the certificate itself");
}

#[test]
fn a_repeat_sign_in_hands_the_provider_the_accounts_own_settings() {
    let settings = serde_json::json!({ "address": "https://models.example.test" });
    let dir = Dir::new("login-settings");
    let config = Config::from_str_in("", &dir.0).expect("parses");
    let mut stored = account(None);
    stored.settings =
        Some(Settings::from_json(settings.as_object().expect("an object")).expect("settings"));
    let accounts = Accounts::with_store(
        dir.0.join("accounts"),
        Box::new(FileStore::new(dir.0.join("accounts"))),
    )
    .expect("opens");
    let makers = Makers::default();
    let given = |account: Option<(&Config, &AccountConfig)>| {
        sign_in(
            &accounts,
            &Signing {
                provider: &Printing(None),
                makers: &makers,
                account,
            },
            "stand-in",
            &serde_json::Map::new(),
            Arc::new(Mute),
            None,
        )
        .expect("signs in")
        .settings
    };
    let again = given(Some((&config, &stored)));
    let expected = Value::from(stored.settings.as_ref().expect("settings").as_map().clone());
    assert_eq!(again, expected);
    let first = given(None);
    assert_ne!(first, expected, "a first sign-in has no settings yet");
}

#[test]
fn a_sign_in_with_no_host_running_leaves_by_the_default_route_when_the_account_names_none() {
    let dir = Dir::new("login-route-default");
    let config = Config::from_str_in(&format!("[network]\nroute = \"corp\"\n{ROUTES}"), &dir.0)
        .expect("parses");
    let by = signed_in(&config, &account(None), None).expect("signs in");
    assert!(by.contains("corp-proxy.test:3128"), "{by}");
}

/// What the program of a renewal, a model listing and a usage reading of the account `id-one` prints of its proxy, or the refusal
/// of each.
fn started(config: &Config, spec: SpawnSpec) -> Vec<Result<String, String>> {
    use coqui_acp_api::{AccountKeeper as _, AccountModelsQuery, AccountUsageQuery, RenewRequest};
    use coqui_acp_harness::LocalSpawner;

    use crate::accounts::NoAccounts;

    let provider = crate::accounts::routed::wrap_with(
        Arc::new(Printing(Some(spec))),
        Arc::new(crate::network::routes::account_resolver(config)),
    );
    let grant = || coqui_acp_api::AccountGrant::new("id-one", "stand-in");
    let spawner = || LocalSpawner::new().into_object();
    let why = |error: ProviderError| error.message().to_owned();
    vec![
        provider
            .renew(RenewRequest::new(grant()), spawner())
            .map(|report| report.not_renewed_because.unwrap_or_default())
            .map_err(why),
        provider
            .models(
                AccountModelsQuery::new(grant()),
                spawner(),
                NoAccounts.into_object(),
            )
            .map(|listing| listing.unknown_because.unwrap_or_default())
            .map_err(why),
        provider
            .usage(
                AccountUsageQuery::new(grant()),
                spawner(),
                NoAccounts.into_object(),
            )
            .map(|usage| usage.unsupported_because.unwrap_or_default())
            .map_err(why),
    ]
}

/// The tests' own process names a proxy (`test_isolation`), which a program would inherit.
#[test]
fn the_programs_of_a_renewal_a_listing_and_a_usage_reading_leave_by_the_accounts_route() {
    let dir = Dir::new("started-route");
    let config = Config::from_str_in(
        &format!(
            "{ROUTES}[host.accounts.work]\nkind = \"stand-in\"\nid = \"id-one\"\nroute = \"corp\"\n"
        ),
        &dir.0,
    )
    .expect("parses");
    for printed in started(&config, printer()) {
        let printed = printed.expect("it ran");
        let proxies: Vec<&str> = printed
            .lines()
            .filter(|line| !line.to_ascii_lowercase().starts_with("no_proxy="))
            .collect();
        assert!(!proxies.is_empty(), "no proxy: {printed:?}");
        assert!(
            proxies
                .iter()
                .all(|line| line.contains("corp-proxy.test:3128")),
            "another proxy is left to it: {printed:?}"
        );
    }
}

#[test]
fn a_program_that_cannot_be_given_the_accounts_route_is_not_started() {
    use crate::network::standins::Ca;

    let dir = Dir::new("started-certificate");
    let client = Ca::new("Test CA").issue_client("Ana Example");
    let identity = dir.0.join("client.pem");
    std::fs::write(&identity, format!("{}{}", client.chain_pem, client.key_pem)).expect("writes");
    let config = Config::from_str_in(
        &format!(
            "[network.routes.mutual]\nprovider = \"manual\"\nsettings = {{ all_proxy = \"http://corp-proxy.test:3128\", client_certificate = '{}' }}\n\
             [host.accounts.work]\nkind = \"stand-in\"\nid = \"id-one\"\nroute = \"mutual\"\n",
            identity.display()
        ),
        &dir.0,
    )
    .expect("parses");
    for refused in started(&config, printer()) {
        let why = refused.expect_err("refused");
        assert!(why.contains("client certificate"), "{why}");
    }
}

/// Nothing but the wrapping gives it to them where the host starts a provider's programs by no starter of its own.
#[test]
fn the_programs_of_an_account_with_no_route_leave_by_the_hosts_network_in_force() {
    use canoa::network::Network;

    let dir = Dir::new("started-host-network");
    let config = Config::from_str_in("", &dir.0).expect("parses");
    let given = Network::within(crate::network::tests::proxied(&dir.0), || {
        let mut given = started(&config, unproxied());
        given.push(signed_in(&config, &account(None), unproxied()));
        given
    });
    assert_eq!(given.len(), 4);
    for printed in given {
        let printed = printed.expect("it ran");
        // Windows takes both spellings for one variable, so either may be the one the program sees.
        assert!(
            printed
                .to_ascii_lowercase()
                .contains("https_proxy=http://carol:pw@127.0.0.1:9"),
            "{printed:?}"
        );
    }
}

#[test]
fn a_host_proxy_with_no_form_refuses_the_program_when_a_route_is_configured_and_only_then() {
    use canoa::network::Network;

    let dir = Dir::new("started-no-form");
    let corp = "[network]\nroute = \"corp\"\n[network.routes.corp]\nprovider = \"manual\"\n\
                settings = { https_proxy = \"socks5://socks.test:1080\" }\n";
    let named = Config::from_str_in(corp, &dir.0).expect("parses");
    let unnamed = Config::from_str_in("", &dir.0).expect("parses");
    Network::within(with_no_form(), || {
        let mut refused = started(&named, unproxied());
        refused.push(signed_in(&named, &account(None), unproxied()));
        for refused in refused {
            let why = refused.expect_err("refused");
            assert!(why.contains("cannot be written as variables"), "{why}");
        }
        // A proxy the program's own environment names is the one it takes: nothing has to be written.
        let mut own = coqui_acp_api::Environment::new();
        own.insert("HTTPS_PROXY", "http://own-proxy.test:1");
        for printed in started(&named, printer().environment(own)) {
            let printed = printed.expect("it ran");
            assert!(printed.contains("own-proxy.test:1"), "{printed:?}");
        }
        for printed in started(&unnamed, unproxied()) {
            assert_eq!(printed.expect("it ran"), "");
        }
    });
}
