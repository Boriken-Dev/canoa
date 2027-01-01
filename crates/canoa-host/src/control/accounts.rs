//! Accounts on the control channel, the owner's alone: `accounts/providers`, `accounts/catalog`, `accounts/list`, `accounts/remove`, and the two
//! sign-ins, `accounts/add` and `accounts/login`, which start a run the host keeps. The form a sign-in asks (a key, a pasted
//! code) is sealed to its owner, as an agent's `secret_request` is, so no typed value crosses a link in the clear.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "threads, channels and the clock are std's"
)]

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Map, Value};

use super::accounts_rows::{
    AddParams, Catalog, CatalogLogin, CatalogParams, EntryPoolRow, EntryRow, KindRow, LoginParams,
    LoginRow, OfferParams, Offered, PoolAccount, ProviderRow, Providers, RemoveParams, Removed,
};
use super::params::{Refusal, read, refusal, reply};
use super::typed_wire::{Settings as Given, Typed};
use super::{BAD_PARAMS, NOT_FOUND, REFUSED};
use crate::accounts::commands::{self, Cfg};
use crate::accounts::matching::{self, Catalogs};
use crate::config::{Config, EntryKind, Layers};
use crate::home::Home;
use crate::secrets::Hub;
use crate::secrets::ask::Asker;
use crate::sources::account_programs;

/// The accounts the host's own configuration names, and what asks the person for a typed value.
pub(crate) struct Accounts {
    layers: Layers,
    home: PathBuf,
    hub: Arc<Hub>,
    /// How long a question put to the person waits for its answer.
    ask_wait: Duration,
    /// Whether this is the host of a portal, whose every socket only the person's own browser reaches.
    portal: bool,
    /// canoa.cfg as a run's serving holds it, read in place of the files: the roles it adds are in no file.
    fixed: Option<Config>,
    /// The entries the host serves, which follow what canoa.cfg has them offer.
    served: BTreeSet<String>,
}

impl core::fmt::Debug for Accounts {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Accounts").finish_non_exhaustive()
    }
}

/// The entries that run a built-in provider: those canoa.cfg has, then the built-in sources it has not named. A built-in source
/// reaches only this computer's own application, except on the host of a portal, whose sockets only the person's browser reaches.
fn entries_of(config: &Config, portal: bool) -> Vec<EntryRow> {
    let catalogs = Catalogs::new(config);
    let row = |name: &str, harness: &str, accounts: &[String], open: bool| EntryRow {
        name: name.to_owned(),
        harness: harness.to_owned(),
        accounts: accounts.to_vec(),
        open,
        accepts: catalogs.accepts(harness),
        usable: matching::usable(config, &catalogs, harness),
        pools: pools_of(config, &catalogs, harness, accounts),
    };
    let mut entries: Vec<EntryRow> = config
        .entries
        .iter()
        .filter_map(|entry| match &entry.kind {
            EntryKind::Harness {
                harness, accounts, ..
            } => Some(row(&entry.name, harness, accounts, entry.peers.is_none())),
            _ => None,
        })
        .collect();
    for (name, harness) in crate::bundled::harness_sources() {
        if config.entries.iter().all(|entry| entry.name != name) {
            entries.push(row(name, harness, &[], portal));
        }
    }
    entries
}

/// The pools an entry of `harness` offers, as `accounts/entries` says them: each with its standard, whether the host made it,
/// whether the entry names it, and its accounts, each saying whether the entry offers it by itself. The host's `any-<standard>`
/// is left out while fewer than two accounts hold it, though a session that names it still resolves it. An entry that names a pool
/// its harness cannot take has none listed here and does not start.
fn pools_of(
    config: &Config,
    catalogs: &Catalogs<'_>,
    harness: &str,
    names: &[String],
) -> Vec<EntryPoolRow> {
    crate::pools::for_entry(config, catalogs, harness, names)
        .unwrap_or_default()
        .iter()
        .filter(|pool| coqui_acp_pool::accounts::worth_listing(pool.automatic, pool.members.len()))
        .map(|pool| EntryPoolRow {
            name: pool.name.clone(),
            standard: pool.standard.clone(),
            automatic: pool.automatic,
            listed: pool.listed,
            accounts: pool
                .members
                .iter()
                .map(|member| PoolAccount {
                    name: member.name.clone(),
                    listed: member.listed,
                })
                .collect(),
        })
        .collect()
}

/// `accounts/providers`: every account provider this host carries, once: each agent's own and each maker. A row says its id, its title
/// and what it is, the agent it belongs to (`harness`, `null` for a maker, which no agent owns), the kinds it makes and its own
/// ways to sign in, and which kinds report usage.
fn providers_of(config: &Config) -> Vec<ProviderRow> {
    crate::accounts::providers::all(config)
        .into_iter()
        .map(|listed| ProviderRow {
            id: listed.id,
            title: listed.title,
            description: listed.description,
            harness: listed.harness,
            kinds: listed
                .offer
                .kinds
                .into_iter()
                .map(|kind| KindRow {
                    id: kind.id,
                    title: kind.title,
                    types: kind.provides,
                })
                .collect(),
            logins: listed
                .offer
                .logins
                .into_iter()
                .map(|login| LoginRow {
                    id: login.id,
                    title: login.title,
                    produces: login.produces,
                })
                .collect(),
            usage: listed.offer.usage,
            local: listed.offer.local,
        })
        .collect()
}

/// The keys an entry made by an offer starts with. A built-in source keeps what it was (its title) and reaches no paired key
/// unless the host is a portal's; any other entry made here is titled by its name and no paired key reaches it.
fn made_keys(entry: &str, built_in: bool, portal: bool) -> Vec<(&'static str, guatiao::Value)> {
    let mut keys = vec![("title", guatiao::Value::from(entry))];
    if !(built_in && portal) {
        keys.push(("peers", guatiao::Value::from(guatiao::List::new())));
    }
    keys
}

fn offer(
    own: &dyn canoa::config_store::ConfigStore,
    config: &Config,
    (portal, served): (bool, &BTreeSet<String>),
    params: &Value,
) -> Result<Value, Refusal> {
    let OfferParams {
        entry,
        accounts: names,
        harness: asked,
    } = read("accounts/offer", params)?;
    let entry = entry.as_str();
    crate::config::check_name(entry).map_err(|error| (BAD_PARAMS, error.to_string()))?;
    let known = entries_of(config, portal);
    let in_file = config.entries.iter().any(|each| each.name == entry);
    let built_in = !in_file && crate::bundled::harness_sources().any(|(name, _)| name == entry);
    let harness = match known.iter().find(|each| each.name == entry) {
        Some(each) => each.harness.clone(),
        None => asked
            .filter(|harness| crate::config::is_built_in_harness(harness))
            .ok_or((
                NOT_FOUND,
                format!("this host has no entry {entry} that runs an account's provider"),
            ))?,
    };
    let harness = harness.as_str();
    let mut catalogs = None;
    for (index, name) in names.iter().enumerate() {
        if crate::pools::is_pool(config, name) {
            if names[..index].contains(name) {
                return Err((BAD_PARAMS, format!("{name} is listed twice")));
            }
            let catalogs = catalogs.get_or_insert_with(|| Catalogs::new(config));
            crate::pools::expand(config, catalogs, harness, core::slice::from_ref(name))
                .map_err(|why| (REFUSED, format!("{entry} runs {harness}: {why}")))?;
            continue;
        }
        let account = config
            .accounts
            .get(name)
            .ok_or((NOT_FOUND, format!("no account called {name}")))?;
        let makers = crate::makers::Makers::of(config);
        let catalogs = catalogs.get_or_insert_with(|| Catalogs::new(config));
        if matching::borrowed(&makers, account, harness, catalogs.of(harness).as_ref()) {
            let fit = match (catalogs.of(harness), catalogs.kind(account)) {
                (Some(catalog), Some(info)) => {
                    matching::fits(&makers, &catalog, harness, account, &info)
                }
                _ => Err(format!(
                    "{harness} does not list what {} provides",
                    account.kind
                )),
            };
            if let Err(why) = fit {
                return Err((
                    REFUSED,
                    format!(
                        "{name} is a {} account, and {entry} runs {harness}: {why}",
                        account.kind
                    ),
                ));
            }
        }
        if names[..index].contains(name) {
            return Err((BAD_PARAMS, format!("{name} is listed twice")));
        }
    }
    let made = made_keys(entry, built_in, portal);
    commands::set_offered(own, entry, harness, &names, &made).map_err(|failed| refusal(&failed))?;
    Ok(reply(&Offered {
        entry,
        accounts: &names,
        restart: !served.contains(entry),
    }))
}

/// What a sign-in's form was given, as the settings the provider reads.
fn inputs_of(
    given: Option<&std::collections::BTreeMap<String, coqui_acp_api::guatiao::Value>>,
) -> Result<Map<String, Value>, Refusal> {
    Given::given(given).map(|settings| settings.0)
}

impl Accounts {
    pub(crate) fn new(
        layers: Layers,
        home: PathBuf,
        hub: Arc<Hub>,
        ask_wait: Duration,
        portal: bool,
    ) -> Self {
        Self {
            layers,
            home,
            hub,
            ask_wait,
            portal,
            fixed: None,
            served: BTreeSet::new(),
        }
    }

    /// These accounts of a host that serves `entries`.
    pub(crate) fn serving(mut self, entries: impl IntoIterator<Item = String>) -> Self {
        self.served = entries.into_iter().collect();
        self
    }

    /// These accounts reading `config` and never the files: a run's, whose canoa.cfg is the one it read when it began.
    pub(crate) fn with_config(mut self, config: Config) -> Self {
        self.fixed = Some(config);
        self
    }

    /// The host's home, where its accounts are kept.
    pub(super) fn home_dir(&self) -> &std::path::Path {
        &self.home
    }

    /// The canoa.cfg files the accounts are listed in.
    pub(super) const fn layers(&self) -> &Layers {
        &self.layers
    }

    /// Whether this is the host of a portal.
    pub(super) fn portal(&self) -> bool {
        self.portal
    }

    /// canoa.cfg as it is on disk now: an app's earlier sign-in wrote to it after this host started.
    pub(super) fn config(&self) -> Result<Config, Refusal> {
        if let Some(fixed) = &self.fixed {
            return Ok(fixed.clone());
        }
        self.load()
    }

    fn load(&self) -> Result<Config, Refusal> {
        match Config::load_layers(&self.layers) {
            Err(crate::ConfigError::Read { source, .. })
                if source.kind() == std::io::ErrorKind::NotFound =>
            {
                let dir = self
                    .layers
                    .own
                    .parent()
                    .unwrap_or_else(|| std::path::Path::new(""));
                Config::from_str_in("", dir).map_err(|error| (REFUSED, error.to_string()))
            }
            loaded => loaded.map_err(|error| (REFUSED, error.to_string())),
        }
    }

    /// `accounts/catalog`, `accounts/list` and `accounts/remove`.
    /// Refuses, for a key that may not read secrets, a method that would name a saved secret anew or change an entry that names
    /// one.
    // typed-boundary: free-form the params are those of the method named, which reads them itself
    pub(crate) fn check_named(&self, method: &str, params: &Value) -> Result<(), Refusal> {
        match method {
            "routes/set" => super::network_routes::check_named(&self.config()?, params),
            "secret_shares/set" => super::secret_shares::check_named(&self.config()?, params),
            _ => Ok(()),
        }
    }

    pub(crate) fn call(&self, method: &str, params: &Value) -> Result<Value, Refusal> {
        let config = self.config()?;
        let home = Home::at(self.home.clone());
        let cfg = Cfg {
            config_path: &self.layers.own,
            config: &config,
            home: &home,
        };
        match method {
            "accounts/providers" => Ok(reply(&Providers {
                providers: providers_of(&config),
            })),
            "accounts/catalog" => {
                let CatalogParams { provider } = read(method, params)?;
                let listed =
                    crate::accounts::providers::find(&config, &provider).map_err(|failed| {
                        if failed.status == 2 {
                            (NOT_FOUND, failed.why)
                        } else {
                            refusal(&failed)
                        }
                    })?;
                let missing = account_programs::missing_program(&config, &listed);
                let logins = listed
                    .offer
                    .logins
                    .iter()
                    .map(|method| {
                        let missing_program =
                            missing.filter(|_| account_programs::requires_program(&listed, method));
                        CatalogLogin {
                            method: Typed(method.clone()),
                            unavailable: missing_program
                                .map(|program| format!("{program} is not installed")),
                            missing_program: missing_program.map(str::to_owned),
                        }
                    })
                    .collect();
                Ok(reply(&Catalog {
                    provider,
                    kinds: listed.offer.kinds.into_iter().map(Typed).collect(),
                    logins,
                }))
            }
            "accounts/list" => {
                let rows = commands::rows(cfg).map_err(|failed| refusal(&failed))?;
                Ok(reply(&super::accounts_rows::Listed {
                    accounts: &rows,
                    vaults: crate::accounts::vaults(&config, &self.home),
                }))
            }
            "accounts/remove" => {
                let RemoveParams { name } = read(method, params)?;
                commands::remove_with(cfg, &name).map_err(|failed| refusal(&failed))?;
                Ok(reply(&Removed { removed: true }))
            }
            "accounts/keep" => super::account_keeping::keep(
                &crate::config_store::LayeredStore::of(&self.layers),
                cfg,
                read(method, params)?,
            )
            .map(|answer| reply(&answer)),
            "accounts/free" => super::account_keeping::free(cfg, &read(method, params)?)
                .map(|answer| reply(&answer)),
            "accounts/entries" => Ok(reply(&super::accounts_rows::Entries {
                entries: entries_of(&config, self.portal),
            })),
            "accounts/offer" => offer(
                &crate::config_store::LayeredStore::of(&self.layers),
                &config,
                (self.portal, &self.served),
                params,
            ),
            "pools/list" => Ok(super::pools::list(&config)),
            "pools/set" => super::pools::set(
                &crate::config_store::LayeredStore::of(&self.layers),
                &config,
                params,
            ),
            "pools/remove" => super::pools::remove(
                &crate::config_store::LayeredStore::of(&self.layers),
                &config,
                params,
            ),
            "pools/turn" => super::pools::turn(self, params),
            "secret_shares/list" => Ok(reply(&super::secret_shares::list(&config))),
            "secret_shares/set" => super::secret_shares::set(
                &crate::config_store::LayeredStore::of(&self.layers),
                read(method, params)?,
            )
            .map(|answer| reply(&answer)),
            "routes/list" => Ok(super::network_routes::list(&config)),
            "routes/offers" => Ok(super::network_routes::offers(&config)),
            "routes/test" => super::network_routes::test(&config, params),
            "routes/set" => super::network_routes::set(
                &crate::config_store::LayeredStore::of(&self.layers),
                &config,
                params,
            ),
            "routes/remove" => super::network_routes::remove(
                &crate::config_store::LayeredStore::of(&self.layers),
                &config,
                params,
            ),
            "routes/default" => super::network_routes::make_default(
                &crate::config_store::LayeredStore::of(&self.layers),
                &config,
                params,
            ),
            "accounts/set_route" => super::network_routes::set_account_route(
                &crate::config_store::LayeredStore::of(&self.layers),
                &config,
                params,
            ),
            _ => Err((super::NO_METHOD, "this host has no such method".to_owned())),
        }
    }

    /// How long a question put to the person waits for its answer.
    pub(crate) fn ask_wait(&self) -> Duration {
        self.ask_wait
    }

    /// The asker that seals a typed answer to `peer`, or to this process when `peer` is none.
    pub(crate) fn asker_for(&self, peer: Option<&str>) -> Option<Asker> {
        self.hub.asker_of(peer)
    }

    /// `accounts/add` or `accounts/login`: starts a sign-in the host keeps, and answers with its row at once.
    /// A bad request is refused before a run starts. A provider that cannot sign in fails the run, whose row says why.
    pub(crate) fn begin(
        &self,
        sign_ins: &super::sign_ins::SignIns,
        caller: &super::Caller,
        method: &str,
        params: &Value,
    ) -> Result<Value, Refusal> {
        let config = self.config()?;
        let (name, provider, method_id, inputs, again) = match method {
            "accounts/add" => {
                let AddParams {
                    name,
                    provider,
                    method,
                    inputs,
                } = read(method, params)?;
                (
                    name,
                    provider,
                    Some(method),
                    inputs_of(inputs.as_ref())?,
                    false,
                )
            }
            "accounts/login" => {
                let LoginParams {
                    name,
                    method,
                    inputs,
                } = read(method, params)?;
                let provider = config
                    .accounts
                    .get(&name)
                    .and_then(|account| {
                        Catalogs::new(&config)
                            .made(&account.kind)
                            .map(|(made, _)| made.provider)
                    })
                    .unwrap_or_default();
                (name, provider, method, inputs_of(inputs.as_ref())?, true)
            }
            _ => {
                return Err((super::NO_METHOD, "this host has no such method".to_owned()));
            }
        };
        let peer = match caller {
            super::Caller::Owner => None,
            super::Caller::Peer { id, .. } => Some(id.as_str()),
        };
        let asker = self.asker_for(peer).ok_or((
            REFUSED,
            "this host has no secret to seal a typed answer with, so it cannot sign in".to_owned(),
        ))?;
        let provider_name = provider.clone();
        let config_path = self.layers.own.clone();
        let home_path = self.home.clone();
        let row = sign_ins.start(
            caller,
            super::sign_ins::New {
                provider,
                name: name.clone(),
                method: method_id.clone(),
                again,
            },
            Some(asker),
            move |front| {
                let home = Home::at(home_path);
                let cfg = Cfg {
                    config_path: &config_path,
                    config: &config,
                    home: &home,
                };
                let mut sign = |accounts: &crate::accounts::Accounts,
                                signing: &commands::Signing<'_>,
                                method: &str| {
                    commands::sign_in_relayed(
                        accounts,
                        signing,
                        method,
                        &inputs,
                        Arc::clone(&front),
                    )
                };
                if again {
                    commands::login_with(cfg, &name, method_id.as_deref(), &inputs, &mut sign)
                } else {
                    commands::add_with(
                        cfg,
                        &name,
                        &provider_name,
                        method_id.as_deref(),
                        &inputs,
                        &mut sign,
                    )
                }
            },
        );
        Ok(reply(&row))
    }
}

#[cfg(test)]
mod offer_tests {
    use super::*;
    use serde_json::json;

    const ACCOUNTS: &str = "[host.accounts.c]\nkind = \"openai-api-key\"\nid = \"id-c\"\n\n[host.accounts.w]\nkind = \"anthropic-api-key\"\nid = \"id-w\"\n";

    fn scratch(name: &str) -> std::path::PathBuf {
        static NEXT: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, core::sync::atomic::Ordering::SeqCst);
        let dir = crate::test_isolation::temp_dir()
            .join(format!("canoa-offer-{name}-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("made");
        dir
    }

    fn offered(portal: bool, params: &Value) -> (Result<Value, Refusal>, String, Config) {
        offered_in(ACCOUNTS, portal, params)
    }

    fn offered_in(
        text: &str,
        portal: bool,
        params: &Value,
    ) -> (Result<Value, Refusal>, String, Config) {
        let dir = scratch(if portal { "portal" } else { "plain" });
        let path = dir.join("canoa.cfg");
        std::fs::write(&path, text).expect("written");
        let config = Config::from_str_in(text, &dir).expect("parses");
        let answer = offer(
            &crate::config_store::FileStore::at(&path),
            &config,
            (portal, &BTreeSet::new()),
            params,
        );
        let written = std::fs::read_to_string(&path).expect("read");
        let after = Config::from_str_in(&written, &dir).expect("the edited file reads");
        std::fs::remove_dir_all(&dir).expect("cleanup");
        (answer, written, after)
    }

    fn entry<'a>(config: &'a Config, name: &str) -> &'a crate::config::Entry {
        config
            .entries
            .iter()
            .find(|each| each.name == name)
            .expect(name)
    }

    #[test]
    fn a_built_in_source_keeps_what_it_was_and_reaches_no_paired_key_until_it_is_the_portals() {
        let params = json!({"entry": "Codex", "accounts": ["c"]});
        let (answer, written, after) = offered(false, &params);
        answer.expect("offered");
        let codex = entry(&after, "Codex");
        assert_eq!(codex.peers.as_ref().map(Vec::len), Some(0), "{written}");
        assert!(!written.contains("own_profile"), "{written}");
        assert!(!written.contains("bypass"), "{written}");
        assert!(written.contains("title = \"Codex\""), "{written}");
        let (answer, written, after) = offered(true, &params);
        answer.expect("offered");
        assert!(entry(&after, "Codex").peers.is_none(), "{written}");
        assert!(!written.contains("own_profile"), "{written}");
    }

    #[test]
    fn an_offer_to_a_provider_with_no_entry_makes_the_agent_itself_not_an_accounts_entry() {
        let params = json!({"entry": "Pi", "harness": "pi", "accounts": []});
        let (answer, written, _) = offered(true, &params);
        answer.expect("offered");
        assert!(!written.contains("accounts\""), "{written}");
        let params = json!({"entry": "Pi", "harness": "pi", "accounts": ["p"]});
        let text = format!(
            "{ACCOUNTS}
[host.accounts.p]
kind = \"pi-oauth\"
id = \"id-p\"
"
        );
        let (answer, written, after) = offered_in(&text, false, &params);
        answer.expect("offered");
        let made = entry(&after, "Pi");
        assert_eq!(made.peers.as_ref().map(Vec::len), Some(0), "{written}");
        assert!(written.contains("title = \"Pi\""), "{written}");
        assert!(!written.contains("Pi accounts"), "{written}");
        let (answer, ..) = offered(false, &json!({"entry": "nowhere", "accounts": []}));
        assert_eq!(answer.expect_err("no such entry").0, NOT_FOUND);
    }

    #[test]
    fn offering_to_claude_edits_claude_and_makes_no_second_entry() {
        let params = json!({"entry": "Claude", "accounts": ["w"]});
        let (answer, written, after) = offered(false, &params);
        answer.expect("offered");
        assert_eq!(after.entries.len(), 1, "{written}");
        assert!(!written.contains("claude-accounts"), "{written}");
        assert!(!written.contains("Claude accounts"), "{written}");
        assert!(written.contains("accounts = [\"w\"]"), "{written}");
    }

    #[test]
    fn a_built_in_source_is_open_only_on_a_portal() {
        let config =
            Config::from_str_in(ACCOUNTS, &crate::test_isolation::temp_dir()).expect("parses");
        for (portal, open) in [(false, false), (true, true)] {
            let entries = entries_of(&config, portal);
            let claude = entries
                .iter()
                .find(|each| each.name == "Claude")
                .expect("Claude");
            assert_eq!(claude.open, open, "portal {portal}");
        }
    }
}
