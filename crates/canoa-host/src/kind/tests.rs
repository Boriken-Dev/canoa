//! The account provider a harness is built with: what it offers is what accounts of the provider can be, and its settings are its own.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use alloc::sync::Arc;

use coqui_acp_api::guatiao::library::Registry;
use coqui_acp_api::{HARNESS_LOGIN, standard};
use serde_json::json;

use super::{Harness, registry};
use crate::config::Settings;
use crate::provider::ProviderError;

fn built_in() -> Arc<Registry> {
    registry(None).expect("the built-in providers")
}

fn settings(value: serde_json::Value) -> Settings {
    match value {
        serde_json::Value::Object(map) => Settings::literal(map),
        other => panic!("settings are a table, not {other}"),
    }
}

fn harness(id: &str, harness: &Settings, accounts: &Settings) -> Result<Harness, ProviderError> {
    Harness::new(
        &built_in(),
        id,
        (harness, accounts),
        false,
        Vec::new(),
        Arc::default(),
    )
}

fn ids(harness: &Harness) -> Vec<String> {
    harness
        .listing()
        .kinds
        .iter()
        .map(|kind| kind.id.clone())
        .collect()
}

#[test]
fn claude_lists_the_kinds_and_sign_in_methods_its_account_provider_offers() {
    let claude = harness("claude", &Settings::default(), &Settings::default()).expect("builds");
    let listing = claude.listing();
    let login = listing
        .kind("claude-login")
        .expect("the subscription login");
    assert!(login.renews, "the account provider renews it");
    assert!(
        login
            .provides
            .iter()
            .any(|each| each == standard::CLAUDE_CODE)
    );
    assert!(listing.kind(HARNESS_LOGIN).is_some());
    assert!(
        listing
            .logins
            .iter()
            .any(|method| method.id == "subscription")
    );
    // The harness itself signs no one in and renews nothing.
    let own = claude.catalog().expect("the harness's own catalog");
    assert!(own.logins.is_empty(), "{:?}", own.logins);
    assert!(own.kinds.iter().all(|kind| !kind.renews));
    assert!(claude.account_provider().is_ok());
}

#[test]
fn pi_offers_its_own_login_and_a_provider_key_it_signs_in() {
    let pi = harness("pi", &Settings::default(), &Settings::default()).expect("builds");
    let kinds = ids(&pi);
    assert!(kinds.iter().any(|id| id == "pi-oauth"), "{kinds:?}");
    assert!(
        kinds.iter().any(|id| id == "pi-api-key"),
        "a key whose variable names an API is an account it keeps: {kinds:?}"
    );
    assert!(
        pi.listing()
            .logins
            .iter()
            .any(|method| method.produces == "pi-api-key")
    );
}

#[test]
fn the_renewal_settings_are_the_account_providers_and_not_the_harnesss() {
    let own = settings(json!({"renew_poll_ms": 100}));
    let refused = harness("claude", &own, &Settings::default()).expect_err("not a harness setting");
    assert!(refused.to_string().contains("renew_poll_ms"), "{refused}");
    let codex = settings(json!({"command_timeout_ms": 5000}));
    harness("codex", &codex, &Settings::default())
        .expect("Codex's harness keeps its own command timeout");
    harness("claude", &Settings::default(), &own).expect("the account provider takes it");
}

#[test]
fn an_account_setting_the_provider_does_not_declare_is_refused_naming_the_provider() {
    let unknown = settings(json!({"no_such_setting": 1}));
    let refused =
        harness("claude", &Settings::default(), &unknown).expect_err("an unknown account setting");
    let why = refused.to_string();
    assert!(why.contains("account provider"), "{why}");
    assert!(why.contains("no_such_setting"), "{why}");
}

#[test]
fn a_harness_with_a_login_of_its_own_offers_it_as_the_local_account_and_names_it_by_default() {
    let config = crate::config::Config::from_str_in(
        "[host.agents.Pi]
harness = \"pi\"
",
        std::path::Path::new(""),
    )
    .expect("parses");
    for id in ["claude", "codex", "pi"] {
        let built = harness(id, &Settings::default(), &Settings::default()).expect("builds");
        let (name, account, info) = built.local_account().expect("it offers its own login");
        assert_eq!(name, coqui_acp_api::LOCAL_ACCOUNT, "{id}");
        assert_eq!(account.kind, HARNESS_LOGIN);
        assert_eq!(account.owner.as_deref(), Some(id));
        assert_eq!(info.id, HARNESS_LOGIN);
        // An entry that names no account offers it, and one that names others offers those alone.
        let none = crate::serve::entry_accounts(&config, id, &[], &built)
            .expect("listed")
            .expect("an account");
        assert_eq!(none.len(), 1);
        assert_eq!(none[0].0, coqui_acp_api::LOCAL_ACCOUNT);
        let named = crate::serve::entry_accounts(&config, id, &["local".to_owned()], &built)
            .expect("listed")
            .expect("an account");
        assert_eq!(named[0].0, coqui_acp_api::LOCAL_ACCOUNT);
    }
}

#[test]
fn every_start_of_a_harness_says_it_is_an_agents() {
    let built = harness("claude", &Settings::default(), &Settings::default()).expect("builds");
    let cache = coqui_acp_api::CacheLifetime::Default;
    // A profile's environment that says something else is overridden.
    let mut layered = coqui_acp_api::Environment::new();
    layered.insert(crate::agent_mark::NAME.to_owned(), "no".to_owned());
    for profile in [None, Some((layered, std::path::Path::new("skills")))] {
        let started = built.connection_as(profile, (&[], false), None, cache, None, None);
        assert_eq!(
            started
                .request
                .environment
                .expose()
                .get(crate::agent_mark::NAME),
            Some(crate::agent_mark::VALUE)
        );
    }
}

#[test]
fn a_harness_on_another_computer_is_told_nothing_of_the_agents_mark() {
    let built = harness("claude", &Settings::default(), &Settings::default()).expect("builds");
    let cache = coqui_acp_api::CacheLifetime::Default;
    for profile in [
        None,
        Some((
            coqui_acp_api::Environment::new(),
            std::path::Path::new("skills"),
        )),
    ] {
        let far = super::Placed {
            name: "far",
            program: crate::environments::lookup::Program::Here,
            local: false,
        };
        let started = built.connection_as(profile, (&[], false), None, cache, Some(far), None);
        assert_eq!(
            started
                .request
                .environment
                .expose()
                .get(crate::agent_mark::NAME),
            None
        );
    }
}

#[test]
fn a_connection_in_an_environment_has_an_instance_of_its_own_that_keeps_its_warm_processes_apart() {
    let warmed = harness(
        "claude",
        &settings(json!({"warm_ahead": 1})),
        &Settings::default(),
    )
    .expect("builds");
    let cache = coqui_acp_api::CacheLifetime::Default;
    let of = |built: &Harness, environment: Option<&str>| {
        built
            .connection_as(
                None,
                (&[], false),
                None,
                cache,
                environment.map(super::Placed::named),
                None,
            )
            .harness
    };
    let here = of(&warmed, None);
    assert!(
        Arc::ptr_eq(&here, &warmed.plain),
        "this computer's is the entry's own"
    );
    let far = of(&warmed, Some("far"));
    assert!(!Arc::ptr_eq(&far, &warmed.plain));
    assert!(
        Arc::ptr_eq(&far, &of(&warmed, Some("far"))),
        "one for each environment, built once"
    );
    assert!(!Arc::ptr_eq(&far, &of(&warmed, Some("other"))));
    // With nothing started ahead there is nothing to keep apart.
    let cold = harness("claude", &Settings::default(), &Settings::default()).expect("builds");
    assert!(Arc::ptr_eq(&of(&cold, Some("far")), &cold.plain));
}

#[test]
fn a_connection_that_names_a_model_starts_on_it_through_the_entrys_one_instance() {
    let cache = coqui_acp_api::CacheLifetime::Default;
    let built = harness(
        "claude",
        &settings(json!({"warm_ahead": 1})),
        &Settings::default(),
    )
    .expect("builds");
    let on = |model: Option<&str>, environment: Option<&str>| {
        built.connection_as(
            None,
            (&[], false),
            None,
            cache,
            environment.map(super::Placed::named),
            model,
        )
    };
    let none = on(None, None);
    assert!(Arc::ptr_eq(&none.harness, &built.plain));
    assert_eq!(none.request.model, None);
    for model in ["sonnet", "opus"] {
        let named = on(Some(model), None);
        assert!(
            Arc::ptr_eq(&named.harness, &built.plain),
            "{model}: no instance of its own"
        );
        assert_eq!(named.request.model.as_deref(), Some(model));
    }
    // In an environment the instance is the environment's, whatever the model, and the model still travels on the request.
    let far = on(None, Some("far")).harness;
    let far_sonnet = on(Some("sonnet"), Some("far"));
    assert!(Arc::ptr_eq(&far, &far_sonnet.harness));
    assert_eq!(far_sonnet.request.model.as_deref(), Some("sonnet"));
}

#[test]
fn an_agent_starts_without_its_persons_mcp_servers_by_the_requirement_or_by_its_vendors_word() {
    use canoa::vendor::{OwnMcpRequest, WithoutOwnMcp};
    use coqui_acp_api::NO_PROJECT_MCP;
    let built = |id: &str, own: &Settings| harness(id, own, &Settings::default()).expect("builds");
    let held = built("claude", &Settings::default())
        .holding_own_mcp(&[])
        .expect("Claude Code can be held to it");
    assert_eq!(
        held.iter()
            .map(|each| each.name.as_str())
            .collect::<Vec<_>>(),
        [NO_PROJECT_MCP]
    );
    let without = |id: &str| -> Option<WithoutOwnMcp> {
        assert_eq!(
            built(id, &Settings::default()).holding_own_mcp(&[]),
            None,
            "{id}"
        );
        crate::vendors::behave(id, |vendor| {
            vendor.without_own_mcp(OwnMcpRequest::default())
        })
        .expect("a bundled agent")
        .expect("answers")
    };
    for id in ["antigravity", "opencode"] {
        assert_eq!(
            without(id),
            None,
            "{id} has no way, and starts all the same"
        );
    }
    // What a person who lets a website use the agent is told: Grok's own file, and Codex's on another computer, keep theirs.
    for (id, here, elsewhere) in [
        ("claude", false, false),
        ("codex", false, true),
        ("pi", false, false),
        ("grok", true, true),
        ("antigravity", true, true),
        ("opencode", true, true),
    ] {
        let entry = built(id, &Settings::default());
        assert_eq!(
            (entry.keeps_own_mcp(false), entry.keeps_own_mcp(true)),
            (here, elsewhere),
            "{id}"
        );
    }
    let start = |harness: &Harness| {
        harness.connection_as(
            None,
            (&[], false),
            None,
            coqui_acp_api::CacheLifetime::Default,
            None,
            None,
        )
    };
    // Settings make an instance for the one connection, and the entry's own stays as it is.
    for id in ["codex", "pi"] {
        let entry = built(id, &Settings::default());
        let mut started = start(&entry);
        entry
            .leave_out_own_mcp(&mut started, without(id).expect("a way"), None)
            .expect("applied");
        assert!(!Arc::ptr_eq(&started.harness, &entry.plain), "{id}");
        assert!(Arc::ptr_eq(&start(&entry).harness, &entry.plain), "{id}");
    }
    // Variables go with the program, whose provider stays the entry's.
    let grok = built("grok", &Settings::default());
    let mut started = start(&grok);
    grok.leave_out_own_mcp(&mut started, without("grok").expect("a way"), None)
        .expect("applied");
    assert!(Arc::ptr_eq(&started.harness, &grok.plain));
    assert_eq!(
        started
            .request
            .environment
            .expose()
            .get("GROK_CLAUDE_MCPS_ENABLED"),
        Some("false")
    );
    // Settings that cannot be applied are an error, and the caller starts nothing.
    let mut started = start(&grok);
    let unknown = std::collections::BTreeMap::from([("no_such_setting".to_owned(), true)]);
    let unknown = WithoutOwnMcp::by_settings(&unknown).expect("a value");
    let why = grok
        .leave_out_own_mcp(&mut started, unknown, None)
        .expect_err("the provider does not know the setting");
    assert!(why.contains("no_such_setting"), "{why}");
    let text = WithoutOwnMcp::by_settings(&"text".to_owned()).expect("a value");
    grok.leave_out_own_mcp(&mut started, text, None)
        .expect_err("not an object of settings");
}

#[test]
fn an_environment_that_is_another_computer_has_an_instance_for_the_program_found_there() {
    use crate::environments::lookup::Program;
    let cache = coqui_acp_api::CacheLifetime::Default;
    let of = |built: &Harness, program: Program| {
        built
            .connection_as(
                None,
                (&[], false),
                None,
                cache,
                Some(super::Placed {
                    name: "far",
                    program,
                    local: false,
                }),
                None,
            )
            .harness
    };
    let found = || Program::There(Some("/home/ana/.local/bin/claude".to_owned()));
    let cold = harness("claude", &Settings::default(), &Settings::default()).expect("builds");
    // Its own computer's lookup stands where the environment is this computer, and a file the entry names runs as written.
    assert!(Arc::ptr_eq(&of(&cold, Program::Here), &cold.plain));
    let there = of(&cold, found());
    assert!(!Arc::ptr_eq(&there, &cold.plain));
    assert!(Arc::ptr_eq(&there, &of(&cold, found())));
    assert!(!Arc::ptr_eq(&there, &of(&cold, Program::There(None))));
    let pinned = harness("claude", &Settings::default(), &Settings::default())
        .expect("builds")
        .with_pinned_executable(true);
    assert!(Arc::ptr_eq(&of(&pinned, found()), &pinned.plain));
}

#[test]
fn only_a_kind_the_account_provider_offers_is_accepted_for_an_account() {
    let pi = harness("pi", &Settings::default(), &Settings::default()).expect("builds");
    let config = |kind: &str| {
        crate::config::Config::from_str_in(
            &format!(
                "[host.accounts.p]\nkind = \"{kind}\"\nid = \"id-p\"\n[host.agents.Pi]\nharness = \"pi\"\n"
            ),
            std::path::Path::new(""),
        )
        .expect("parses")
    };
    let names = ["p".to_owned()];
    crate::serve::offered_accounts(&config("pi-oauth"), "pi", &names, &pi).expect("offered");
    crate::serve::offered_accounts(&config("pi-api-key"), "pi", &names, &pi).expect("offered");
    let why = crate::serve::offered_accounts(&config("claude-oauth"), "pi", &names, &pi)
        .expect_err("a Claude kind is not offered by Pi");
    assert!(why.contains("claude-oauth"), "{why}");
}

/// A harness whose account provider's id does not follow `<harness>_accounts`: the host finds it through what the harness
/// declares.
mod declared_link {
    use coqui_acp_api::guatiao::Provider;
    use coqui_acp_api::guatiao::Secret;
    use coqui_acp_api::guatiao::library::{Object, ProviderError};
    use coqui_acp_api::{
        AccountCatalog, AccountKeeper, AccountKindInfo, AccountModelsQuery, AccountOffer,
        AccountProvider, AccountProviderInfo, AccountRef, AccountUsage, AccountUsageQuery,
        AccountWatch, AccountsLink, AcpHarness, Channel, ChannelSink, Environment, ExportPage,
        HarnessInfo, ImportReport, LoginMethodInfo, LoginOutcome, LoginPrompter, LoginRequest,
        ProcessSpawner, RenewReport, RenewRequest, Requirement, SessionExport, SessionImport,
        StartRequest, WatchRequest,
    };

    use super::*;

    fn unsupported() -> ProviderError {
        ProviderError::new(
            coqui_acp_api::guatiao::Status::GUATIAO_ERR_UNSUPPORTED,
            "a stand-in",
        )
    }

    #[derive(Default, Debug, Provider)]
    #[provider(AcpHarness, id = "ember", crate = ::coqui_acp_api::guatiao)]
    struct Ember;

    impl AcpHarness for Ember {
        fn describe(&self) -> Result<HarnessInfo, ProviderError> {
            let mut info = HarnessInfo::new("Ember", vec![1]);
            info.accounts = Some(AccountsLink::new("vault_logins"));
            Ok(info)
        }

        fn accounts(&self) -> Result<AccountCatalog, ProviderError> {
            Ok(AccountCatalog::new())
        }

        fn start(
            &self,
            _: StartRequest,
            _: Object<dyn ProcessSpawner>,
            _: Object<dyn ChannelSink>,
        ) -> Result<Object<dyn Channel>, ProviderError> {
            Err(unsupported())
        }

        fn refusal(
            &self,
            _: Vec<Requirement>,
            _: Secret<Environment>,
            _: Option<AccountRef>,
        ) -> Result<Option<String>, ProviderError> {
            Ok(None)
        }

        fn program(&self) -> Result<Option<String>, ProviderError> {
            Ok(None)
        }

        fn import_session(
            &self,
            _: SessionImport,
            _: Object<dyn ProcessSpawner>,
        ) -> Result<ImportReport, ProviderError> {
            Err(unsupported())
        }

        fn export_session(
            &self,
            _: SessionExport,
            _: Object<dyn ProcessSpawner>,
        ) -> Result<ExportPage, ProviderError> {
            Err(unsupported())
        }
    }

    #[derive(Default, Debug, Provider)]
    #[provider(AccountProvider, id = "vault_logins", crate = ::coqui_acp_api::guatiao)]
    struct Vault;

    impl coqui_acp_api::AccountProviderOffers for Vault {}

    impl AccountProvider for Vault {
        fn describe(&self) -> Result<AccountProviderInfo, ProviderError> {
            Ok(AccountProviderInfo::new("Vault"))
        }

        fn offers(&self) -> Result<AccountOffer, ProviderError> {
            let mut offer = AccountOffer::new();
            offer
                .kinds
                .push(AccountKindInfo::new("vault-key", "Vault key"));
            offer
                .logins
                .push(LoginMethodInfo::new("key", "Paste a key", "vault-key"));
            Ok(offer)
        }

        fn provides(
            &self,
            account: coqui_acp_api::AccountRef,
        ) -> Result<Vec<String>, ProviderError> {
            self.offers()?
                .kind(&account.kind)
                .map(|kind| kind.provides.clone())
                .ok_or_else(|| {
                    ProviderError::new(
                        coqui_acp_api::guatiao::Status::GUATIAO_ERR_BAD_VALUE,
                        "no such kind",
                    )
                })
        }

        fn login(
            &self,
            _: LoginRequest,
            _: Object<dyn ProcessSpawner>,
            _: Object<dyn LoginPrompter>,
        ) -> Result<LoginOutcome, ProviderError> {
            Err(unsupported())
        }

        fn renew(
            &self,
            _: RenewRequest,
            _: Object<dyn ProcessSpawner>,
        ) -> Result<RenewReport, ProviderError> {
            Err(unsupported())
        }

        fn watch(
            &self,
            _: WatchRequest,
            _: Object<dyn ProcessSpawner>,
            _: Object<dyn AccountKeeper>,
        ) -> Result<Object<dyn AccountWatch>, ProviderError> {
            Err(unsupported())
        }

        fn usage(
            &self,
            _: AccountUsageQuery,
            _: Object<dyn ProcessSpawner>,
            _: Object<dyn AccountKeeper>,
        ) -> Result<AccountUsage, ProviderError> {
            Err(unsupported())
        }

        fn signed_in(
            &self,
            _: coqui_acp_api::SignedInQuery,
        ) -> Result<coqui_acp_api::SignedInCheck, ProviderError> {
            Err(unsupported())
        }

        fn models(
            &self,
            _: AccountModelsQuery,
            _: Object<dyn ProcessSpawner>,
            _: Object<dyn AccountKeeper>,
        ) -> Result<coqui_acp_api::ModelListing, ProviderError> {
            Err(unsupported())
        }
    }

    coqui_acp_api::guatiao::local_providers!(
        id = "ember",
        version = "0.0.0",
        providers = [Ember, Vault]
    );

    fn registry_of_ember() -> Registry {
        let mut registry = Registry::new(canoa::brand::PROGRAM, "0.0.0");
        registry
            .register_local("ember", library)
            .expect("registered");
        registry
    }

    #[test]
    fn a_harness_finds_the_account_provider_it_declares_whatever_its_id() {
        let registry = registry_of_ember();
        assert!(
            registry
                .offer::<dyn AccountProvider>("ember_accounts")
                .is_none(),
            "no provider follows the old naming"
        );
        let ember = Harness::new(
            &Arc::new(registry),
            "ember",
            (&Settings::default(), &Settings::default()),
            false,
            Vec::new(),
            Arc::default(),
        )
        .expect("builds");
        assert!(ember.account_provider().is_ok());
        assert!(ember.listing().kind("vault-key").is_some());
        assert!(
            ember
                .listing()
                .logins
                .iter()
                .any(|method| method.id == "key")
        );
    }

    #[test]
    fn an_account_provider_a_harness_declares_is_not_a_maker() {
        assert!(
            crate::makers::makers_in(&registry_of_ember(), &Default::default()).is_empty(),
            "the harness owns the provider it names"
        );
    }
}

/// How each answer of the account provider's `signed_in` is read, and what the row of the account `local` says of it.
mod login {
    use coqui_acp_api::SignedInCheck;
    use coqui_acp_api::guatiao::Status;
    use coqui_acp_api::guatiao::library::ProviderError;

    use super::super::{Login, with_login};
    use super::*;
    use crate::accounts::{ACCOUNT_META, matching::Catalogs};

    #[test]
    fn each_answer_of_the_provider_is_one_login() {
        let signed = Login::of(Ok(SignedInCheck::signed_in()));
        assert_eq!(signed, Login::SignedIn(None));
        assert!(signed.listed() && signed.via().is_none() && signed.note().is_none());

        let keyed = Login::of(Ok(SignedInCheck::by_variable("ANTHROPIC_API_KEY")));
        assert_eq!(
            keyed.via().as_deref(),
            Some("environment key (ANTHROPIC_API_KEY)")
        );
        assert!(keyed.listed() && keyed.note().is_none());

        let out = Login::of(Ok(SignedInCheck::signed_out("no credentials file")));
        assert_eq!(out, Login::SignedOut("no credentials file".to_owned()));
        assert!(!out.listed() && out.via().is_none() && out.note().is_none());

        let unknown = Login::of(Ok(SignedInCheck::unknown("the keyring did not answer")));
        assert!(unknown.listed() && unknown.via().is_none());
        assert_eq!(
            unknown.note().as_deref(),
            Some("the keyring did not answer")
        );

        // A provider that fails to answer is unknown, with its own words, and its account is listed.
        let failed = Login::of(Err(ProviderError::new(
            Status::GUATIAO_ERR_UNSUPPORTED,
            "no local account",
        )));
        assert_eq!(failed, Login::Unknown("no local account".to_owned()));
    }

    fn first(account: Option<&str>) -> Vec<u8> {
        let meta = account.map_or_else(|| json!({}), |name| json!({ ACCOUNT_META: name }));
        serde_json::to_vec(
            &json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"_meta": meta}}),
        )
        .expect("a message")
    }

    #[test]
    fn a_session_on_the_local_account_is_refused_only_when_the_provider_says_signed_out() {
        let claude = harness("claude", &Settings::default(), &Settings::default()).expect("builds");
        let refused = with_login(
            Login::SignedOut("Claude Code's credentials file is not there".into()),
            || claude.choose(&first(None), "holder", false),
        )
        .map(|_| ())
        .expect_err("nobody is signed in");
        assert!(
            refused.contains("nobody is signed in to claude")
                && refused.contains("Claude Code's credentials file is not there")
                && refused.contains("Accounts"),
            "{refused}"
        );
        // Naming `local` is the same; naming another account is not the login's to refuse.
        with_login(Login::SignedOut("none".into()), || {
            claude
                .choose(&first(Some("local")), "holder", false)
                .map(|_| ())
                .expect_err("refused");
            claude
                .choose(&first(Some("work")), "holder", false)
                .expect("not the login's");
        });
        for login in [
            Login::SignedIn(None),
            Login::Unknown("the keyring did not answer".into()),
        ] {
            with_login(login, || claude.choose(&first(None), "holder", false))
                .expect("a login to run on");
        }
    }

    #[test]
    fn the_local_account_is_listed_unless_the_provider_says_signed_out() {
        let config = crate::config::Config::default();
        let listed = |login: Login| {
            with_login(login, || {
                let catalogs = Catalogs::new(&config);
                (
                    catalogs
                        .locals()
                        .iter()
                        .any(|(harness, _)| harness == "claude"),
                    catalogs.login("claude"),
                )
            })
        };
        let (shown, _) = listed(Login::SignedIn(Some("ANTHROPIC_API_KEY".into())));
        assert!(shown);
        let (shown, login) = listed(Login::Unknown("the keyring did not answer".into()));
        assert!(shown, "an account that could not be looked for is listed");
        assert_eq!(
            login.expect("asked").note().as_deref(),
            Some("the keyring did not answer")
        );
        let (shown, login) = listed(Login::SignedOut("none".into()));
        assert!(!shown);
        assert_eq!(login, Some(Login::SignedOut("none".into())));
    }

    #[test]
    fn a_login_that_cannot_be_looked_for_is_not_listed_while_the_program_is_not_installed() {
        let config = crate::config::Config::default();
        let unknown = || Login::Unknown("the folder was assumed".into());
        let shown = |missing: bool| {
            crate::accounts::matching::with_programs_missing(missing, || {
                with_login(unknown(), || {
                    Catalogs::new(&config)
                        .locals()
                        .iter()
                        .any(|(harness, _)| harness == "grok")
                })
            })
        };
        assert!(shown(false), "installed, an unknown login is listed");
        assert!(
            !shown(true),
            "not installed, there is nothing to sign in to"
        );
        let signed_in = crate::accounts::matching::with_programs_missing(true, || {
            with_login(Login::SignedIn(None), || {
                Catalogs::new(&config)
                    .locals()
                    .iter()
                    .any(|(harness, _)| harness == "grok")
            })
        });
        assert!(signed_in, "a login that is there is listed");
    }
}

mod requirements {
    use serde_json::json;

    use super::super::{REQUIRE_META, requirements_of};

    fn first(meta: serde_json::Value) -> Vec<u8> {
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"_meta": meta}})
            .to_string()
            .into_bytes()
    }

    #[test]
    fn a_connection_names_the_requirements_it_is_held_to_and_most_name_none() {
        let held = requirements_of(&first(json!({REQUIRE_META: ["mcp_only"]}))).expect("read");
        assert_eq!(
            held.iter()
                .map(|each| each.name.as_str())
                .collect::<Vec<_>>(),
            ["mcp_only"]
        );
        assert!(requirements_of(&first(json!({}))).expect("read").is_empty());
        assert!(requirements_of(b"not json").expect("read").is_empty());
    }

    #[test]
    fn what_is_not_a_list_of_known_names_without_a_value_is_refused() {
        for bad in [
            json!("mcp_only"),
            json!([1]),
            json!(["no_such_requirement"]),
            json!(["files_under"]),
            json!(["mcp_only", "mcp_only"]),
        ] {
            requirements_of(&first(json!({REQUIRE_META: bad})))
                .expect_err("a list of names the host knows, each once, with no value");
        }
    }
}
