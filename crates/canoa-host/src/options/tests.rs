//! What an entry offers before a session starts, asked as the account provider of an account lists it.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use canoa::reach::HostReach;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use canoa::gateway::{GatewayInfo, GatewayLease, GatewayRequest, ModelGateway};
use canoa_foundry::FoundryAccounts;
use canoa_foundry::account::KIND;
use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_api::{Credentials, ModelInfo, ModelListing, ProcessSpawner};

use super::limits::Endpoints;
use super::{Asking, NotRead, account_listing, account_listings, entry_with, through, unix_now};
use crate::accounts::Accounts;
use crate::config::Config;
use crate::gateways::Offer;

/// A directory of its own that goes with the test.
pub(crate) struct Dir(PathBuf);

impl Dir {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = crate::test_isolation::temp_dir().join(format!(
            "canoa-options-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).expect("a directory");
        Self(dir)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A gateway whose leases list two local models, the first the one the account serves.
struct Stand;

struct Listed;

impl GatewayLease for Listed {
    fn address(&self) -> Result<String, ProviderError> {
        Ok("http://127.0.0.1:1".to_owned())
    }

    fn bearer(&self) -> Result<String, ProviderError> {
        Ok("a-bearer".to_owned())
    }

    fn models(&self) -> Result<ModelListing, ProviderError> {
        let mut small = ModelInfo::new("local-small");
        small.is_default = true;
        Ok(ModelListing::of(vec![small, ModelInfo::new("local-large")]))
    }
}

impl ModelGateway for Stand {
    fn describe(&self) -> Result<GatewayInfo, ProviderError> {
        Ok(GatewayInfo::new(KIND, "stand-in"))
    }

    fn open(
        &self,
        _request: GatewayRequest,
        _spawner: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<Object<dyn GatewayLease>, ProviderError> {
        Ok(Listed.into_object())
    }
}

#[test]
fn an_account_a_gateway_serves_lists_the_models_of_the_gateway_through_the_same_choices() {
    let dir = Dir::new();
    let root = dir.0.join("accounts");
    let store = Accounts::in_files(&root);
    store.gateways().serving(vec![
        Offer::new(
            Arc::new(Stand),
            "foundry_accounts",
            Arc::new(FoundryAccounts),
        )
        .expect("an offer"),
    ]);
    store
        .store_login("id-foundry", &Credentials::new(), None)
        .expect("the account is made, and holds no credential");
    let config = Config::from_str_in(
        "[host.agents.Claude]\nharness = \"claude\"\naccounts = [\"chat\"]\n\
         [host.accounts.chat]\nkind = \"foundry-local\"\nid = \"id-foundry\"\n\
         settings = { model = \"local-small\" }\n",
        std::path::Path::new(""),
    )
    .expect("parses");
    let asking = Asking {
        account: Some(("chat".to_owned(), store)),
        ..Asking::default()
    };
    let choices = entry_with(&config, "Claude", &asking).expect("an entry");
    assert!(choices.known, "{choices:?}");
    let ids: Vec<&str> = choices
        .models
        .iter()
        .map(|model| model.id.as_str())
        .collect();
    assert_eq!(ids, ["local-small", "local-large"]);
    assert!(choices.models[0].is_default && !choices.models[1].is_default);
}

/// A gateway whose lease lists the models its account's id names: `shared` and one of its own for each account.
struct PerAccount;

struct OfItsOwn(String);

impl GatewayLease for OfItsOwn {
    fn address(&self) -> Result<String, ProviderError> {
        Ok("http://127.0.0.1:1".to_owned())
    }

    fn bearer(&self) -> Result<String, ProviderError> {
        Ok("a-bearer".to_owned())
    }

    fn models(&self) -> Result<ModelListing, ProviderError> {
        let mut shared = ModelInfo::new("shared");
        shared.is_default = true;
        shared.efforts = vec!["low".to_owned()];
        Ok(ModelListing::of(vec![
            ModelInfo::new(format!("only-{}", self.0)),
            shared,
        ]))
    }
}

impl ModelGateway for PerAccount {
    fn describe(&self) -> Result<GatewayInfo, ProviderError> {
        Ok(GatewayInfo::new(KIND, "stand-in"))
    }

    fn open(
        &self,
        request: GatewayRequest,
        _spawner: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<Object<dyn GatewayLease>, ProviderError> {
        Ok(OfItsOwn(request.account).into_object())
    }
}

#[test]
fn the_models_of_a_pool_show_each_model_once_with_every_account_that_lists_it() {
    let dir = Dir::new();
    let root = dir.0.join("accounts");
    let store = Accounts::in_files(&root);
    store.gateways().serving(vec![
        Offer::new(
            Arc::new(PerAccount),
            "foundry_accounts",
            Arc::new(FoundryAccounts),
        )
        .expect("an offer"),
    ]);
    for id in ["id-a", "id-b"] {
        store
            .store_login(id, &Credentials::new(), None)
            .expect("an account that holds no credential");
    }
    let config = Config::from_str_in(
        "[host.agents.Claude]\nharness = \"claude\"\naccounts = [\"both\"]\n\
         [host.accounts.a]\nkind = \"foundry-local\"\nid = \"id-a\"\n\
         settings = { model = \"shared\" }\n\
         [host.accounts.b]\nkind = \"foundry-local\"\nid = \"id-b\"\n\
         settings = { model = \"shared\" }\n\
         [host.pools.both]\nstandard = \"anthropic-api\"\naccounts = [\"a\", \"b\"]\n",
        std::path::Path::new(""),
    )
    .expect("parses");
    let asking = |account: &str| Asking {
        account: Some((account.to_owned(), Arc::clone(&store))),
        ..Asking::default()
    };
    let pool = entry_with(&config, "Claude", &asking("both")).expect("an entry");
    assert!(pool.known, "{pool:?}");
    let ids: Vec<&str> = pool.models.iter().map(|model| model.id.as_str()).collect();
    assert_eq!(
        ids,
        ["only-id-a", "shared", "only-id-b"],
        "each model once, in the order first met"
    );
    assert_eq!(
        pool.model_accounts,
        [vec!["a"], vec!["a", "b"], vec!["b"]],
        "{pool:?}"
    );
    let json = pool.to_json();
    assert_eq!(
        json["models"][1]["accounts"],
        serde_json::json!(["a", "b"]),
        "{json}"
    );
    assert_eq!(
        json["models"][1]["efforts"],
        serde_json::json!(["low"]),
        "{json}"
    );
    assert_eq!(
        json["accounts"],
        serde_json::json!([{"name": "a", "listed": true}, {"name": "b", "listed": true}])
    );
    // A model is refused for the pool as it is for an account, naming the pool and listing what its accounts list.
    let why = pool
        .refuses("the pool \"both\"", "nothing")
        .expect("not listed");
    assert!(
        why.contains("\"nothing\"") && why.contains("both") && why.contains("only-id-b"),
        "{why}"
    );
    // One account of it lists its own models only.
    let one = entry_with(&config, "Claude", &asking("a")).expect("an entry");
    assert!(
        one.model_accounts.is_empty() && one.members.is_empty(),
        "{one:?}"
    );
    assert_eq!(one.models.len(), 2);
}

/// A loopback proxy that answers every request `{}` itself, and what it was asked, a tunnel and what came through it each once.
fn answering_proxy() -> (std::net::SocketAddr, Arc<std::sync::Mutex<Vec<String>>>) {
    use std::io::{BufRead as _, BufReader, Write as _};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = listener.local_addr().expect("its address");
    let asked = Arc::<std::sync::Mutex<Vec<String>>>::default();
    let kept = Arc::clone(&asked);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let kept = Arc::clone(&kept);
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream.try_clone().expect("a clone"));
                loop {
                    let mut first = String::new();
                    if reader.read_line(&mut first).unwrap_or(0) == 0 {
                        return;
                    }
                    kept.lock().expect("a lock").push(first.trim().to_owned());
                    let mut line = String::from("-");
                    while !line.trim().is_empty() {
                        line.clear();
                        if reader.read_line(&mut line).unwrap_or(0) == 0 {
                            return;
                        }
                    }
                    let tunnel = first.starts_with("CONNECT ");
                    let answer: &[u8] = if tunnel {
                        b"HTTP/1.1 200 Connection established\r\n\r\n"
                    } else {
                        b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}"
                    };
                    if stream.write_all(answer).is_err() || !tunnel {
                        return;
                    }
                }
            });
        }
    });
    (address, asked)
}

/// The way of the account `id-1` by the route `corp`, with `settings`.
fn way_by(dir: &Dir, settings: &str) -> crate::network::routes::Way {
    let config = Config::from_str_in(
        &format!(
            "[network.routes.corp]\nprovider = \"manual\"\nsettings = {{ {settings} }}\n\
             [host.accounts.work]\nkind = \"k\"\nid = \"id-1\"\nroute = \"corp\"\n"
        ),
        &dir.0,
    )
    .expect("parses");
    crate::network::routes::account_resolver(&config)("id-1").expect("opens")
}

fn agent_account() -> crate::config::AccountConfig {
    let mut account = crate::config::AccountConfig::local("antigravity");
    account.id = "id-1".to_owned();
    account
}

#[test]
fn what_reads_a_stored_login_asks_by_the_accounts_route() {
    crate::network::reader::install();
    let dir = Dir::new();
    let gemini = dir.0.join(".gemini");
    std::fs::create_dir_all(&gemini).expect("a home");
    std::fs::write(
        gemini.join("jetski-standalone-oauth-token"),
        r#"{"token":{"access_token":"fixture","token_type":"Bearer","refresh_token":"fixture","expiry":"2099-01-01T00:00:00Z"},"auth_method":"consumer"}"#,
    )
    .expect("a stored login");
    // Names the proxy alone answers for: asked any other way, nothing is there.
    let own = serde_json::json!({
        "home": dir.0.to_string_lossy(),
        "keyring": false,
        "service": "http://quota.service.test",
        "userinfo_url": "http://quota.service.test/userinfo",
    });
    let (proxy, asked) = answering_proxy();
    let way = way_by(&dir, &format!("all_proxy = \"http://{proxy}\""));
    let registry = Arc::new(crate::kind::registry(None).expect("the bundled providers"));
    super::usage_via_reader(
        &registry,
        "antigravity",
        (
            &crate::config::Settings::default(),
            own.as_object().expect("settings"),
        ),
        &agent_account(),
        &way,
    )
    .expect("the way is known")
    .expect("a reader");
    let asked = asked.lock().expect("a lock").clone();
    assert!(
        asked.iter().any(|line| line.contains("quota.service.test")),
        "{asked:?}"
    );
}

/// A program that writes the environment it was started with to `file` and ends.
fn writes_environment(file: &std::path::Path) -> (std::ffi::OsString, Vec<std::ffi::OsString>) {
    if cfg!(windows) {
        (
            "cmd".into(),
            vec![
                "/d".into(),
                "/c".into(),
                "set".into(),
                ">".into(),
                file.into(),
            ],
        )
    } else {
        (
            "sh".into(),
            vec!["-c".into(), format!("env > '{}'", file.display()).into()],
        )
    }
}

/// The tests' own process names a proxy (`test_isolation`), which a program would inherit.
#[test]
fn the_program_started_to_read_usage_leaves_by_the_accounts_route_or_is_not_started() {
    let dir = Dir::new();
    let reader = crate::usage_splice::Reader::named("antigravity").expect("bundled");
    let read = |file: &std::path::Path, settings: &str| {
        super::usage_from_program(
            &reader,
            "Agent",
            writes_environment(file),
            &agent_account(),
            &way_by(&dir, settings),
        )
    };
    let file = dir.0.join("environment.txt");
    read(&file, "all_proxy = \"http://corp-proxy.test:3128\"").expect("started");
    let printed = std::fs::read_to_string(&file).expect("it ran");
    let proxies: Vec<&str> = printed
        .lines()
        .filter(|line| {
            line.split_once('=').is_some_and(|(name, value)| {
                name.to_ascii_lowercase().ends_with("_proxy")
                    && !name.eq_ignore_ascii_case("no_proxy")
                    && !value.trim().is_empty()
            })
        })
        .collect();
    assert!(!proxies.is_empty(), "{printed}");
    assert!(
        proxies
            .iter()
            .all(|line| line.contains("corp-proxy.test:3128")),
        "{proxies:?}"
    );

    let identity = dir.0.join("client.pem");
    let client = crate::network::standins::Ca::new("Test CA").issue_client("Ana Example");
    std::fs::write(&identity, format!("{}{}", client.chain_pem, client.key_pem)).expect("written");
    let unread = dir.0.join("not-started.txt");
    let why = read(
        &unread,
        &format!(
            "all_proxy = \"http://corp-proxy.test:3128\", client_certificate = '{}'",
            identity.display()
        ),
    )
    .expect_err("refused");
    assert!(why.contains("client certificate"), "{why}");
    assert!(!unread.exists(), "it was started");
}

/// A stand-in third-party account maker whose `models` answer can be scripted per call, to test the host's guard and
/// last-good-with-age fallback for providers not ours.
struct ScriptedModels {
    kind: &'static str,
    answer: Answer,
    behaviour: Arc<Behaviour>,
}

/// What a stand-in maker answers next.
pub(crate) type Answer = Arc<std::sync::Mutex<Result<ModelListing, String>>>;

/// What a stand-in maker does besides answering.
#[derive(Default)]
pub(crate) struct Behaviour {
    /// Its logins are replaced when used.
    rotates: bool,
    /// Its usage is asked of a program, which is given the login as a file and replaces it.
    renews: bool,
    /// While set, it lists by starting a program first, as an agent's own provider does.
    starts: AtomicBool,
    /// How often its list was asked.
    calls: AtomicU64,
    /// While set, its list is answered only after half a minute.
    pub(crate) hangs: AtomicBool,
    /// Pauses a listing after the provider has captured its answer.
    pause: Option<(std::sync::mpsc::SyncSender<()>, Arc<std::sync::Barrier>)>,
}

impl Behaviour {
    fn rotating() -> Arc<Self> {
        Arc::new(Self {
            rotates: true,
            ..Self::default()
        })
    }

    fn calls(&self) -> u64 {
        self.calls.load(Ordering::SeqCst)
    }
}

/// What a stand-in account may carry in canoa.cfg.
#[derive(coqui_acp_api::guatiao::FromValue, coqui_acp_api::guatiao::Schema)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[allow(dead_code, reason = "only its schema is read")]
struct ScriptedSettings {
    address: Option<String>,
}

impl coqui_acp_api::AccountProviderOffers for ScriptedModels {}

impl coqui_acp_api::AccountProvider for ScriptedModels {
    fn describe(&self) -> Result<coqui_acp_api::AccountProviderInfo, ProviderError> {
        Ok(coqui_acp_api::AccountProviderInfo::new("Scripted"))
    }

    fn offers(&self) -> Result<coqui_acp_api::AccountOffer, ProviderError> {
        let mut offer = coqui_acp_api::AccountOffer::new();
        let mut kind = coqui_acp_api::AccountKindInfo::new(self.kind, "Scripted")
            .provides([coqui_acp_api::standard::ANTHROPIC_API]);
        kind.rotates = self.behaviour.rotates;
        kind.state_dir = self.behaviour.renews;
        kind.settings = <ScriptedSettings as coqui_acp_api::guatiao::Schema>::schema()
            .expect("a derived schema builds");
        offer.kinds = vec![kind];
        Ok(offer)
    }

    fn provides(&self, account: coqui_acp_api::AccountRef) -> Result<Vec<String>, ProviderError> {
        if account.kind == self.kind {
            Ok(vec![coqui_acp_api::standard::ANTHROPIC_API.to_owned()])
        } else {
            Err(ProviderError::bad_value("unknown kind"))
        }
    }

    fn login(
        &self,
        _: coqui_acp_api::LoginRequest,
        _: Object<dyn ProcessSpawner>,
        _: Object<dyn coqui_acp_api::LoginPrompter>,
    ) -> Result<coqui_acp_api::LoginOutcome, ProviderError> {
        Err(ProviderError::new(
            coqui_acp_api::guatiao::Status::GUATIAO_ERR_UNSUPPORTED,
            "stand-in",
        ))
    }

    fn renew(
        &self,
        _: coqui_acp_api::RenewRequest,
        _: Object<dyn ProcessSpawner>,
    ) -> Result<coqui_acp_api::RenewReport, ProviderError> {
        Err(ProviderError::new(
            coqui_acp_api::guatiao::Status::GUATIAO_ERR_UNSUPPORTED,
            "stand-in",
        ))
    }

    fn watch(
        &self,
        _: coqui_acp_api::WatchRequest,
        _: Object<dyn ProcessSpawner>,
        _: Object<dyn coqui_acp_api::AccountKeeper>,
    ) -> Result<Object<dyn coqui_acp_api::AccountWatch>, ProviderError> {
        Err(ProviderError::new(
            coqui_acp_api::guatiao::Status::GUATIAO_ERR_UNSUPPORTED,
            "stand-in",
        ))
    }

    fn usage(
        &self,
        query: coqui_acp_api::AccountUsageQuery,
        spawner: Object<dyn ProcessSpawner>,
        keeper: Object<dyn coqui_acp_api::AccountKeeper>,
    ) -> Result<coqui_acp_api::AccountUsage, ProviderError> {
        if !self.behaviour.renews {
            return Ok(coqui_acp_api::AccountUsage::unsupported("stand-in"));
        }
        let login =
            coqui_acp_api::guatiao::Secret::new(coqui_acp_api::SecretBytes::new(b"login".to_vec()));
        spawner.write_file("login.json", login, true)?;
        self.behaviour.calls.fetch_add(1, Ordering::SeqCst);
        keeper.renewed(coqui_acp_api::AccountRenewal::new(
            query.account.id.clone(),
            query.account.revision,
            1,
            Credentials::from_iter([("api_key", "k-renewed")]),
        ))?;
        Ok(coqui_acp_api::AccountUsage::new())
    }

    fn signed_in(
        &self,
        _: coqui_acp_api::SignedInQuery,
    ) -> Result<coqui_acp_api::SignedInCheck, ProviderError> {
        Err(ProviderError::new(
            coqui_acp_api::guatiao::Status::GUATIAO_ERR_UNSUPPORTED,
            "stand-in",
        ))
    }

    fn models(
        &self,
        _: coqui_acp_api::AccountModelsQuery,
        spawner: Object<dyn ProcessSpawner>,
        _: Object<dyn coqui_acp_api::AccountKeeper>,
    ) -> Result<ModelListing, ProviderError> {
        self.behaviour.calls.fetch_add(1, Ordering::SeqCst);
        if self.behaviour.starts.load(Ordering::SeqCst) {
            spawner.spawn(coqui_acp_api::SpawnSpec::new("canoa-no-such-program"))?;
        }
        let until = Instant::now() + Duration::from_secs(30);
        while self.behaviour.hangs.load(Ordering::SeqCst) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        let answer = self.answer.lock().expect("lock").clone();
        if let Some((began, resume)) = &self.behaviour.pause
            && began.send(()).is_ok()
        {
            resume.wait();
        }
        match answer {
            Ok(listing) => Ok(listing),
            Err(why) => Err(ProviderError::new(
                coqui_acp_api::guatiao::Status::GUATIAO_ERR_GONE,
                &why,
            )),
        }
    }
}

/// A scripted maker's host: its folder, canoa.cfg, the accounts, what `models` answers next, and the maker's registration.
type Scripted = (
    Dir,
    Config,
    Arc<Accounts>,
    Arc<std::sync::Mutex<Result<ModelListing, String>>>,
    crate::makers::stand_ins::Guard,
);

fn scripted_setup(
    kind: &'static str,
    account_id: &str,
    first: Result<ModelListing, String>,
) -> Scripted {
    scripted_with(kind, account_id, first, Arc::default())
}

/// Serves a stand-in maker of accounts of `kind` to this thread until the guard drops.
pub(crate) fn scripted_maker(
    kind: &'static str,
    answer: Answer,
    behaviour: Arc<Behaviour>,
) -> crate::makers::stand_ins::Guard {
    let provider: Arc<dyn coqui_acp_api::AccountProvider> = Arc::new(ScriptedModels {
        kind,
        answer,
        behaviour,
    });
    let offers = provider.offers().expect("offers");
    crate::makers::stand_ins::serving(vec![crate::makers::Maker::new(
        "scripted_accounts",
        offers,
        provider,
    )])
}

fn scripted_with(
    kind: &'static str,
    account_id: &str,
    first: Result<ModelListing, String>,
    behaviour: Arc<Behaviour>,
) -> Scripted {
    let dir = Dir::new();
    let root = dir.0.join("accounts");
    let store = Accounts::in_files(&root);
    store
        .store_login(
            account_id,
            &Credentials::from_iter([("api_key", "k-test")]),
            None,
        )
        .expect("stored");
    let answer = Arc::new(std::sync::Mutex::new(first));
    let guard = scripted_maker(kind, Arc::clone(&answer), behaviour);
    let config = Config::from_str_in(
        &format!(
            "[host.agents.Claude]\nharness = \"claude\"\naccounts = [\"gw\"]\n\
             [host.accounts.gw]\nkind = \"{kind}\"\nid = \"{account_id}\"\n"
        ),
        &dir.0,
    )
    .expect("parses");
    (dir, config, store, answer, guard)
}

#[test]
fn a_providers_empty_or_idless_list_is_a_named_failure_even_when_marked_known() {
    let (_dir, config, store, answer, _guard) = scripted_setup(
        "scripted-empty",
        "id-scripted-empty",
        Ok(ModelListing::of(Vec::new())),
    );
    let ask = |now: i64| {
        entry_with(
            &config,
            "Claude",
            &Asking {
                account: Some(("gw".to_owned(), Arc::clone(&store))),
                now: Some(now),
                ..Asking::default()
            },
        )
        .expect("an entry")
    };
    let empty = ask(1_700_000_000);
    assert!(!empty.known, "{empty:?}");
    assert_eq!(empty.unknown_kind, Some("failed"));
    assert!(
        empty
            .unknown_because
            .as_deref()
            .is_some_and(|why| why.contains("empty")),
        "{empty:?}"
    );

    *answer.lock().expect("lock") = Ok(ModelListing::of(vec![
        ModelInfo::new(""),
        ModelInfo::new("   "),
    ]));
    let idless = ask(1_700_000_001);
    assert!(!idless.known, "{idless:?}");
    assert_eq!(idless.unknown_kind, Some("failed"));
    assert!(
        idless
            .unknown_because
            .as_deref()
            .is_some_and(|why| why.contains("no entry") && why.contains("2 read")),
        "{idless:?}"
    );
}

#[test]
fn a_good_model_list_stays_with_its_age_and_reason_after_empty_idless_or_error() {
    let (_dir, config, store, answer, _guard) = scripted_setup(
        "scripted-keep",
        "id-scripted-keep",
        Ok(ModelListing::of(vec![
            ModelInfo::new("model-alpha"),
            ModelInfo::new("model-beta"),
        ])),
    );
    let ask = |now: i64| {
        entry_with(
            &config,
            "Claude",
            &Asking {
                account: Some(("gw".to_owned(), Arc::clone(&store))),
                now: Some(now),
                ..Asking::default()
            },
        )
        .expect("an entry")
    };

    let t0 = 1_700_000_000;
    let good = ask(t0);
    assert!(good.known && good.stale_because.is_none() && good.age_seconds.is_none());
    assert_eq!(good.listed_at, Some(t0));
    assert_eq!(
        good.models
            .iter()
            .map(|m| m.id.as_str())
            .collect::<Vec<_>>(),
        ["model-alpha", "model-beta"]
    );

    // After the 10-minute fresh window, an empty list, an id-less list, and a 500 error each serve the last good list
    // with its age and the reason of the failure.
    for (offset, next, expected_word) in [
        (700_i64, Ok(ModelListing::of(Vec::new())), "empty"),
        (
            850_i64,
            Ok(ModelListing::of(vec![ModelInfo::new("  ")])),
            "no entry",
        ),
        (
            1_000_i64,
            Err("gateway returned HTTP 500".to_owned()),
            "500",
        ),
    ] {
        *answer.lock().expect("lock") = next;
        let kept = ask(t0 + offset);
        assert!(kept.known, "{kept:?}");
        assert_eq!(
            kept.models
                .iter()
                .map(|m| m.id.as_str())
                .collect::<Vec<_>>(),
            ["model-alpha", "model-beta"],
            "{kept:?}"
        );
        assert_eq!(kept.age_seconds, Some(offset as u64), "{kept:?}");
        assert_eq!(kept.listed_at, Some(t0), "{kept:?}");
        assert!(
            kept.stale_because
                .as_deref()
                .is_some_and(|why| why.contains(expected_word)),
            "expected {expected_word:?} in {:?}",
            kept.stale_because
        );
        let wire = kept.to_json();
        assert_eq!(wire["known"], serde_json::json!(true));
        assert_eq!(wire["age_seconds"], serde_json::json!(offset));
        assert_eq!(wire["listed_at"], serde_json::json!(t0));
        assert!(
            wire["stale_because"]
                .as_str()
                .is_some_and(|why| why.contains(expected_word)),
            "{wire}"
        );
    }

    // A renewal is the same login: the list is asked for afresh and kept when the provider fails.
    store.renewed(
        1,
        "id-scripted-keep",
        &coqui_acp_api::AccountRenewal::new(
            "id-scripted-keep",
            1,
            1,
            Credentials::from_iter([("api_key", "k-renewed")]),
        ),
    );
    assert_eq!(
        store
            .load("id-scripted-keep")
            .expect("read")
            .expect("kept")
            .revision,
        "2"
    );
    let renewed = ask(t0 + 1_100);
    assert!(renewed.known, "{renewed:?}");
    assert_eq!(renewed.age_seconds, Some(1_100), "{renewed:?}");
    // An old list cannot show that a model is absent.
    assert!(good.refuses("gw", "model-zeta").is_some());
    assert!(renewed.refuses("gw", "model-zeta").is_none(), "{renewed:?}");

    // A sign-in may be another person's: the former login's list is forgotten.
    store
        .store_login(
            "id-scripted-keep",
            &Credentials::from_iter([("api_key", "k-other")]),
            None,
        )
        .expect("stored");
    let signed = ask(t0 + 1_150);
    assert!(
        !signed.known && signed.stale_because.is_none(),
        "{signed:?}"
    );

    // A fresh good answer replaces the stale list and clears the stale fields.
    *answer.lock().expect("lock") = Ok(ModelListing::of(vec![ModelInfo::new("model-gamma")]));
    let recovered = ask(t0 + 1_200);
    assert!(
        recovered.known && recovered.stale_because.is_none() && recovered.age_seconds.is_none()
    );
    assert_eq!(recovered.listed_at, Some(t0 + 1_200));
    assert_eq!(
        recovered
            .models
            .iter()
            .map(|m| m.id.as_str())
            .collect::<Vec<_>>(),
        ["model-gamma"]
    );
}

#[test]
fn a_list_is_not_kept_for_an_account_whose_settings_name_another_server() {
    let (dir, _, store, answer, _guard) = scripted_setup(
        "scripted-moved",
        "id-scripted-moved",
        Ok(ModelListing::of(vec![ModelInfo::new("model-alpha")])),
    );
    let at = |address: &str| {
        Config::from_str_in(
            &format!(
                "[host.agents.Claude]\nharness = \"claude\"\naccounts = [\"gw\"]\n\
                 [host.accounts.gw]\nkind = \"scripted-moved\"\nid = \"id-scripted-moved\"\n\
                 settings = {{ address = \"{address}\" }}\n"
            ),
            &dir.0,
        )
        .expect("parses")
    };
    let ask = |config: &Config, now: i64| {
        entry_with(
            config,
            "Claude",
            &Asking {
                account: Some(("gw".to_owned(), Arc::clone(&store))),
                now: Some(now),
                ..Asking::default()
            },
        )
        .expect("an entry")
    };
    let t0 = 1_700_000_000;
    let first = at("https://one.example");
    let good = ask(&first, t0);
    assert!(good.known, "{good:?}");
    *answer.lock().expect("lock") = Err("gateway returned HTTP 500".to_owned());
    assert!(ask(&first, t0 + 700).stale_because.is_some());
    let moved = ask(&at("https://two.example"), t0 + 800);
    assert!(!moved.known && moved.stale_because.is_none(), "{moved:?}");
}

/// Holds the account `gw` of `config` as a chat on it does.
fn held_by_a_chat(config: &Config, store: &Arc<Accounts>) -> crate::accounts::Lease {
    let held = store.lease_alone(&config.accounts["gw"], "a chat");
    held.expect("held")
}

/// What the composer is answered for the account `gw` at `now`, as a chat about to open on it asks.
fn composed(config: &Config, store: &Arc<Accounts>, now: i64) -> super::Choices {
    let asking = Asking {
        account: Some(("gw".to_owned(), Arc::clone(store))),
        now: Some(now),
        ..Asking::default()
    };
    entry_with(config, "Claude", &asking).expect("an entry")
}

#[test]
fn a_listing_never_takes_a_login_that_rotates() {
    let behaviour = Behaviour::rotating();
    let id = "id-scripted-rotating";
    let (_dir, config, store, _answer, _guard) = scripted_with(
        "scripted-rotating",
        id,
        Ok(ModelListing::of(vec![ModelInfo::new("model-alpha")])),
        Arc::clone(&behaviour),
    );
    let account = config.accounts["gw"].clone();
    let list = |now| account_listing(&config, ("gw", &account), &store, now, |_| ());
    let t0 = 1_700_000_000;

    let never = list(t0);
    assert_eq!(behaviour.calls(), 0, "the login is not started");
    assert!(
        store.holders(id).expect("asked").is_empty(),
        "no hold is taken"
    );
    assert_eq!(never.not_read, Some(NotRead::UntilChat));
    assert_eq!(
        never.listing.unknown_because.as_deref(),
        Some("its models are listed once a chat has opened on it")
    );
    let lease = held_by_a_chat(&config, &store);
    let held = list(t0 + 1);
    assert_eq!(held.not_read, Some(NotRead::InUse));
    assert_eq!(
        held.listing.unknown_because.as_deref(),
        Some("in use by a chat")
    );
    assert_eq!(behaviour.calls(), 0);
    drop(lease);

    // What a chat on it listed is kept: as it is for ten minutes, held or not.
    assert!(composed(&config, &store, t0 + 10).known);
    let lease = held_by_a_chat(&config, &store);
    let fresh = list(t0 + 60);
    assert!(
        fresh.listing.known && fresh.stale_because.is_none() && fresh.not_read.is_none(),
        "{:?}",
        fresh.stale_because
    );
    let old = list(t0 + 710);
    assert!(old.listing.known);
    assert_eq!(old.stale_because.as_deref(), Some("in use by a chat"));
    assert_eq!(old.age_seconds, Some(700));
    assert_eq!(old.not_read, Some(NotRead::InUse));
    // A session on it is scoped by no old list.
    assert!(matches!(
        crate::model_scope::Catalog::looked_up("gw".to_owned(), &old, None),
        crate::model_scope::Asked::Unread { why, .. } if why.contains("is not applied")
    ));
    drop(lease);
    assert_eq!(
        list(t0 + 710).stale_because.as_deref(),
        Some("its models are read again once a chat opens on it")
    );
    assert_eq!(behaviour.calls(), 1, "no listing started the login");
}

#[test]
fn a_held_accounts_list_of_another_server_is_not_shown() {
    let id = "id-scripted-held";
    let (dir, _, store, _answer, _guard) = scripted_with(
        "scripted-held",
        id,
        Ok(ModelListing::of(vec![ModelInfo::new("model-alpha")])),
        Behaviour::rotating(),
    );
    let at = |address: &str| {
        Config::from_str_in(
            &format!(
                "[host.agents.Claude]\nharness = \"claude\"\naccounts = [\"gw\"]\n\
                 [host.accounts.gw]\nkind = \"scripted-held\"\nid = \"{id}\"\n\
                 settings = {{ address = \"{address}\" }}\n"
            ),
            &dir.0,
        )
        .expect("parses")
    };
    let t0 = 1_700_000_000;
    assert!(composed(&at("https://one.example"), &store, t0).known);
    let moved = at("https://two.example");
    let _lease = held_by_a_chat(&moved, &store);
    let account = moved.accounts["gw"].clone();
    let listed = account_listing(&moved, ("gw", &account), &store, t0 + 700, |_| ());
    assert!(
        !listed.listing.known && listed.stale_because.is_none(),
        "{:?}",
        listed.listing.models
    );
}

#[test]
fn a_model_list_read_during_sign_in_is_not_kept() {
    let (began, waiting) = std::sync::mpsc::sync_channel(1);
    let resume = Arc::new(std::sync::Barrier::new(2));
    let id = "id-scripted-sign-in";
    let (_dir, config, store, answer, _guard) = scripted_with(
        "scripted-sign-in",
        id,
        Ok(ModelListing::of(vec![ModelInfo::new("old-model")])),
        Arc::new(Behaviour {
            pause: Some((began, Arc::clone(&resume))),
            ..Behaviour::default()
        }),
    );
    let t0 = 1_700_000_000;
    std::thread::scope(|scope| {
        let change_login = scope.spawn(|| {
            waiting
                .recv_timeout(Duration::from_secs(5))
                .expect("provider started");
            super::forget_listed(None, id);
            *answer.lock().expect("lock") = Ok(ModelListing::of(vec![ModelInfo::new("new-model")]));
            drop(waiting);
            resume.wait();
        });
        assert!(composed(&config, &store, t0).known);
        change_login.join().expect("login changed");
    });
    let listed = account_listing(
        &config,
        ("gw", &config.accounts["gw"]),
        &store,
        t0 + 1,
        |_| (),
    );
    assert_eq!(listed.listing.models[0].id, "new-model");
}

#[test]
fn the_usage_page_asks_a_service_once_in_ten_minutes_and_a_failing_one_once_a_minute() {
    let behaviour = Arc::new(Behaviour::default());
    let id = "id-scripted-page";
    let (_dir, config, store, answer, _guard) = scripted_with(
        "scripted-page",
        id,
        Ok(ModelListing::of(vec![ModelInfo::new("model-alpha")])),
        Arc::clone(&behaviour),
    );
    let account = config.accounts["gw"].clone();
    let list = |now| account_listing(&config, ("gw", &account), &store, now, |_| ());
    let t0 = 1_700_000_000;
    assert!(list(t0).listing.known);
    // A change of the host or a renewal is no reason to ask a service again.
    crate::setup::changed();
    assert!(list(t0 + 599).stale_because.is_none());
    assert_eq!(behaviour.calls(), 1);
    assert!(list(t0 + 600).listing.known);
    assert_eq!(behaviour.calls(), 2);

    *answer.lock().expect("lock") = Err("gateway returned HTTP 500".to_owned());
    assert!(list(t0 + 1_300).stale_because.is_some());
    assert!(list(t0 + 1_359).stale_because.is_some());
    assert_eq!(behaviour.calls(), 3);
    assert!(list(t0 + 1_360).stale_because.is_some());
    assert_eq!(behaviour.calls(), 4);
}

#[test]
fn the_machines_own_login_is_not_started_again_for_a_list_just_read() {
    let behaviour = Arc::new(Behaviour::default());
    let dir = Dir::new();
    let root = dir.0.join("accounts");
    let store = Accounts::in_files(&root);
    let answer = Arc::new(std::sync::Mutex::new(Ok(ModelListing::of(vec![
        ModelInfo::new("model-alpha"),
    ]))));
    let _guard = scripted_maker(coqui_acp_api::HARNESS_LOGIN, answer, Arc::clone(&behaviour));
    let config = Config::from_str_in("[host.agents.Claude]\nharness = \"claude\"\n", &dir.0)
        .expect("parses");
    let account = crate::config::AccountConfig::local("claude");
    let list = |now| account_listing(&config, ("local", &account), &store, now, |_| ());
    let t0 = 1_700_000_000;
    let first = list(t0);
    assert!(first.listing.known, "{:?}", first.listing.unknown_because);
    // Something else of the host changes, which is no reason to start the program again.
    crate::setup::changed();
    assert!(list(t0 + 100).listing.known);
    assert_eq!(behaviour.calls(), 1);
}

#[test]
fn a_usage_reading_that_runs_a_program_holds_the_account_and_keeps_the_login_it_renews() {
    let behaviour = Arc::new(Behaviour {
        rotates: true,
        renews: true,
        ..Behaviour::default()
    });
    let id = "id-scripted-renews";
    let (_dir, config, store, _answer, _guard) = scripted_with(
        "scripted-renews",
        id,
        Ok(ModelListing::of(vec![ModelInfo::new("model-alpha")])),
        Arc::clone(&behaviour),
    );
    let read = || super::usage_at(&config, "gw", &store, &Endpoints::default());
    let key = || {
        let record = store.load(id).expect("read").expect("a login");
        record
            .parts
            .get("api_key")
            .map(|part| part.expose().clone())
    };

    // Another short use of the account keeps the reading out: its end takes the login's file away.
    let chat = held_by_a_chat(&config, &store);
    let refused = read().expect_err("in use");
    assert!(refused.contains("in use"), "{refused}");
    assert_eq!(behaviour.calls(), 0);
    drop(chat);

    let report = read().expect("a report");
    assert_eq!(report["supported"], serde_json::json!(true), "{report}");
    assert_eq!(behaviour.calls(), 1);
    assert_eq!(key().as_deref(), Some("k-renewed"));
    // Nothing holds it afterwards.
    drop(held_by_a_chat(&config, &store));
}

#[test]
fn the_usage_page_starts_no_program_for_a_list() {
    let behaviour = Arc::new(Behaviour::default());
    behaviour.starts.store(true, Ordering::SeqCst);
    let (_dir, config, store, _answer, _guard) = scripted_with(
        "scripted-program",
        "id-scripted-program",
        Ok(ModelListing::of(vec![ModelInfo::new("model-alpha")])),
        Arc::clone(&behaviour),
    );
    let account = config.accounts["gw"].clone();
    let list = |now| account_listing(&config, ("gw", &account), &store, now, |_| ());
    let t0 = 1_700_000_000;
    let never = list(t0);
    assert_eq!(behaviour.calls(), 1);
    assert_eq!(never.not_read, Some(NotRead::UntilChat));
    assert_eq!(
        never.listing.unknown_because.as_deref(),
        Some("its models are listed once a chat has opened on it")
    );

    // What a session's own reading listed is shown, and said to be old once it is.
    behaviour.starts.store(false, Ordering::SeqCst);
    assert!(composed(&config, &store, t0 + 10).known);
    behaviour.starts.store(true, Ordering::SeqCst);
    let old = list(t0 + 710);
    assert!(old.listing.known);
    assert_eq!(old.not_read, Some(NotRead::UntilChat));
    assert_eq!(old.age_seconds, Some(700));
}

#[test]
fn a_listing_of_accounts_waits_ten_seconds_for_their_models_and_no_more() {
    let behaviour = Arc::new(Behaviour::default());
    behaviour.hangs.store(true, Ordering::SeqCst);
    let (_dir, config, store, _answer, _guard) = scripted_with(
        "scripted-hung",
        "id-scripted-hung",
        Ok(ModelListing::of(vec![ModelInfo::new("model-alpha")])),
        Arc::clone(&behaviour),
    );
    let wanted = [("gw".to_owned(), config.accounts["gw"].clone())];
    let began = Instant::now();
    let listed = account_listings(&config, &store, &wanted);
    let waited = began.elapsed();
    behaviour.hangs.store(false, Ordering::SeqCst);
    assert!(waited < Duration::from_secs(25), "{waited:?}");
    assert_eq!(
        listed[0].listing.unknown_because.as_deref(),
        Some("its provider had not listed its models in time")
    );
}

#[test]
fn a_pool_asks_again_for_a_list_that_was_an_old_one() {
    let (_dir, config, store, answer, _guard) = scripted_setup(
        "scripted-pooled",
        "id-scripted-pooled",
        Ok(ModelListing::of(vec![ModelInfo::new("model-alpha")])),
    );
    assert!(composed(&config, &store, unix_now() - 700).known);
    let account = config.accounts["gw"].clone();
    let built = through(
        &config,
        ("gw", &account),
        &store,
        &Endpoints::default(),
        None,
    )
    .expect("built")
    .built;
    let ask = || crate::pools::gather::listed(&config, &built, "gw", &account, true);
    *answer.lock().expect("lock") = Err("gateway returned HTTP 500".to_owned());
    let old = ask();
    assert!(old.stale_because.is_some(), "{old:?}");
    *answer.lock().expect("lock") = Ok(ModelListing::of(vec![ModelInfo::new("model-beta")]));
    let again = ask();
    assert_eq!(again.models[0].id, "model-beta", "{again:?}");
}

#[test]
fn an_accounts_models_are_listed_for_its_usage_with_no_session() {
    let (_dir, config, store, answer, _guard) = scripted_setup(
        "scripted-usage",
        "id-scripted-usage",
        Ok(ModelListing::of(vec![
            ModelInfo::new("claude-opus-4-1"),
            ModelInfo::new("claude-sonnet-4-5"),
        ])),
    );
    let account = config.accounts["gw"].clone();
    let listed = account_listing(&config, ("gw", &account), &store, unix_now(), |_| ());
    let models = crate::model_families::of(&listed, None, 0);
    assert_eq!(
        models
            .families
            .iter()
            .map(|each| each.name.as_str())
            .collect::<Vec<_>>(),
        ["claude-opus", "claude-sonnet"],
        "{models:?}"
    );

    // An account the provider cannot list, with nothing kept for it, says why.
    store
        .store_login(
            "id-scripted-other",
            &Credentials::from_iter([("api_key", "k-test")]),
            None,
        )
        .expect("stored");
    *answer.lock().expect("lock") = Err("gateway returned HTTP 500".to_owned());
    let other = Config::from_str_in(
        "[host.agents.Claude]\nharness = \"claude\"\naccounts = [\"other\"]\n\
         [host.accounts.other]\nkind = \"scripted-usage\"\nid = \"id-scripted-other\"\n",
        &_dir.0,
    )
    .expect("parses");
    let account = other.accounts["other"].clone();
    let listed = account_listing(&other, ("other", &account), &store, unix_now(), |_| ());
    let models = crate::model_families::of(&listed, None, 0);
    assert!(
        models.families.is_empty()
            && models
                .unknown_because
                .as_deref()
                .is_some_and(|why| why.contains("500")),
        "{models:?}"
    );
}

#[test]
fn a_list_is_not_kept_past_an_answer_that_says_nobody_is_signed_in() {
    let (_dir, config, store, answer, _guard) = scripted_setup(
        "scripted-out",
        "id-scripted-out",
        Ok(ModelListing::of(vec![ModelInfo::new("model-alpha")])),
    );
    let ask = |now: i64| {
        entry_with(
            &config,
            "Claude",
            &Asking {
                account: Some(("gw".to_owned(), Arc::clone(&store))),
                now: Some(now),
                ..Asking::default()
            },
        )
        .expect("an entry")
    };
    let t0 = 1_700_000_000;
    assert!(ask(t0).known);
    *answer.lock().expect("lock") =
        Ok(ModelListing::of(vec![ModelInfo::new("model-alpha")]).signed_out());
    assert!(ask(t0 + 700).signed_out);
    *answer.lock().expect("lock") = Err("gateway returned HTTP 500".to_owned());
    let failed = ask(t0 + 800);
    assert!(
        !failed.known && failed.stale_because.is_none(),
        "{failed:?}"
    );
}
