//! `speech/offers` and `speech/enable`: the speech-to-text providers Canoa offers out of the box. An offer is not a provider until the
//! person adds it: a program a Store type's library runs is installed through the Store (`store/apply`) and then enabled here, and
//! the type's library says how to run the copy; a named service is added through `speech/configure` with the settings the offer
//! carries, and a key of the person's.
//!
//! The same file applies the model a recording asks for in place of the one the provider's table names.
//!
//! Two kinds of offer make tables that are not complete in canoa.cfg, and [`Lend`] completes them each time a provider is built:
//! a service a library describes for the accounts the person has in Canoa (`account`: the key is read from the account's store when a
//! recording opens and is never written to canoa.cfg; what the service is and how it is called is the library's, through
//! `account_speech`) and the service a Store type's models run in on this computer (`service`, the type's id; its address changes with
//! each start and its library says where it is, through the type's `model_store`).
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "paths are std's"
)]

use std::collections::HashMap;
use std::path::Path;
use std::sync::{LazyLock, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use canoa::speech::account::{AccountSpeechModel, AccountSpeechService};
use canoa::store::models::{ServiceReport, SpeechRun, SpeechService};
use serde_json::{Map, Value};

use super::accounts::Accounts as HostAccounts;
use super::files::Files;
use super::params::{read, reply};
use super::speech_accounts::{OutputServices, Services};
use super::speech_rows::{ModelChoice, Offer, Offers, ProviderTable, Saved};
use super::{Caller, Grant, NOT_FOUND, REFUSED, Stores, allow, bad};
use crate::accounts::matching::Catalogs;
use crate::config::{Config, Layers};
use coqui_acp_api::guatiao::FromValue;

type Outcome = Result<Value, (i32, String)>;

/// The table of canoa.cfg the providers are in.
const SECTION: &str = "speech";

/// The key a provider's table keeps the offer it was made from under.
pub(super) const OFFER_KEY: &str = "offer";

/// The key of a table that names the account whose API key the provider uses.
pub(super) const ACCOUNT_KEY: &str = "account";

/// The key of a table that names the Store type whose service on this computer the provider calls, and the one that overrides its
/// address.
pub(super) const SERVICE_KEY: &str = "service";
pub(super) const ADDRESS_KEY: &str = "service_address";

/// Every key of a provider's table that is the host's and not a setting of its kind.
pub(super) const HOST_KEYS: [&str; 8] = [
    OFFER_KEY,
    ACCOUNT_KEY,
    SERVICE_KEY,
    ADDRESS_KEY,
    "library",
    "source",
    "source_settings",
    "import_search",
];

/// The most a model's name may be.
const MAX_MODEL: usize = 100;

/// How long the models an account's key lists for dictation are kept, and how long the reason they could not be listed is.
const MODELS_KEPT: Duration = Duration::from_secs(300);
const MODELS_FAILED_KEPT: Duration = Duration::from_secs(30);

/// What each account's key listed for dictation, by home, service and account.
type Kept = Mutex<HashMap<String, (Instant, Result<Vec<AccountSpeechModel>, String>)>>;
static KEPT: LazyLock<Kept> = LazyLock::new(Mutex::default);

/// The model ids an account's key lists at a service's model API, as a test names them in place of the network.
#[cfg(test)]
pub(super) type Listing =
    std::sync::Arc<dyn Fn(&str, &str) -> Result<Vec<String>, String> + Send + Sync>;

/// `speech/offers` and `speech/enable`.
pub(super) fn call(
    caller: &Caller,
    files: &Files,
    lend: &Lend<'_>,
    method: &str,
    params: &Value,
) -> Outcome {
    match method {
        "speech/offers" => allow(caller, Grant::Voice).and_then(|()| offers(files, lend)),
        "speech/enable" => allow(caller, Grant::VoiceSetup).and_then(|()| {
            let asked: EnableParams = read(method, params)?;
            enable(files, lend, &asked)
        }),
        _ => Err((super::NO_METHOD, "this host has no such method".to_owned())),
    }
}

/// `table` with the model a recording asks for, when it asks for one and the provider takes a model setting.
pub(super) fn with_model(table: &Value, model: Option<&str>) -> Result<Value, (i32, String)> {
    let Some(model) = model.filter(|model| !model.is_empty()) else {
        return Ok(table.clone());
    };
    if model.len() > 100 || model.chars().any(char::is_control) {
        return Err(bad("model is a model's name"));
    }
    let mut changed = table.clone();
    // A provider that has a `model` setting takes the one asked for; a program's model is in its arguments.
    if table.get("model").is_some()
        && let Some(map) = changed.as_object_mut()
    {
        map.insert("model".to_owned(), Value::from(model));
    }
    Ok(changed)
}

/// What an account's key lists at its model API.
enum Listed {
    /// The models, with what each reports it can do.
    Models(Vec<coqui_acp_api::ModelInfo>),
    /// The ids alone, as a test names them.
    #[cfg(test)]
    Ids(Vec<String>),
}

impl Listed {
    /// Every id listed.
    fn ids(&self) -> Vec<String> {
        match self {
            Self::Models(models) => models.iter().map(|model| model.id.clone()).collect(),
            #[cfg(test)]
            Self::Ids(ids) => ids.clone(),
        }
    }

    /// The ids of the models that report `capability`.
    fn offered(&self, capability: &str) -> Vec<String> {
        match self {
            Self::Models(models) => canoa::sdk::models_for(models, capability)
                .offered
                .into_iter()
                .map(|model| model.id)
                .collect(),
            #[cfg(test)]
            Self::Ids(ids) => ids.clone(),
        }
    }
}

/// What a provider's table is completed from: the accounts the host keeps, the services the libraries describe for them, and the Store
/// types whose services it calls.
pub(super) struct Lend<'a> {
    /// The canoa.cfg files accounts are listed in, and the home their credentials rest in.
    accounts: Option<(&'a Layers, &'a Path)>,
    /// The stores, which say where a type's service is and what it serves.
    stores: Option<&'a Stores>,
    /// The loaded configuration for this lending, read at most once.
    loaded: OnceLock<Result<Config, String>>,
    /// The speech services the libraries describe for accounts, read when first needed.
    services: OnceLock<Services>,
    /// The text-to-speech services the libraries describe for accounts, read when first needed.
    output_services: OnceLock<OutputServices>,
    /// What lists an account's models, when a test stands in for the network.
    #[cfg(test)]
    listing: Option<Listing>,
}

impl<'a> Lend<'a> {
    pub(super) fn config_store(&self) -> Option<crate::config_store::FileStore> {
        self.accounts
            .map(|(layers, _)| crate::config_store::FileStore::of(layers))
    }

    /// What this host has: `accounts` is the host's accounts, when it keeps any, and `stores` its Store.
    pub(super) fn new(accounts: Option<&'a HostAccounts>, stores: Option<&'a Stores>) -> Self {
        Self {
            accounts: accounts.map(|each| (each.layers(), each.home_dir())),
            stores,
            loaded: OnceLock::new(),
            services: OnceLock::new(),
            output_services: OnceLock::new(),
            #[cfg(test)]
            listing: None,
        }
    }

    /// As [`Lend::new`], with the accounts from `layers` and `home`.
    pub(super) fn from(layers: &'a Layers, home: &'a Path, stores: Option<&'a Stores>) -> Lend<'a> {
        Lend {
            accounts: Some((layers, home)),
            stores,
            loaded: OnceLock::new(),
            services: OnceLock::new(),
            output_services: OnceLock::new(),
            #[cfg(test)]
            listing: None,
        }
    }

    /// The same, with the models an account's key lists named by `listing` in place of the network.
    #[cfg(test)]
    pub(super) fn with_listing(mut self, listing: Listing) -> Self {
        self.listing = Some(listing);
        self
    }

    /// The same, with the services a test names in place of the libraries this build carries.
    #[cfg(test)]
    pub(super) fn with_services(self, services: Services) -> Self {
        let _ = self.services.set(services);
        self
    }

    /// The same, with the speech-output services a test names in place of the libraries this build carries.
    #[cfg(test)]
    pub(super) fn with_output_services(&self, services: OutputServices) {
        let _ = self.output_services.set(services);
    }

    /// The accounts canoa.cfg lists now, loaded at most once for this lending.
    fn config(&self) -> Result<&Config, String> {
        self.loaded
            .get_or_init(|| {
                let (layers, _) = self.accounts.ok_or("this host keeps no accounts")?;
                Config::load_layers(layers).map_err(|error| error.to_string())
            })
            .as_ref()
            .map_err(Clone::clone)
    }

    /// The services the libraries describe: those this build carries and, when the host has a canoa.cfg, the ones its entries and
    /// extensions load.
    pub(super) fn services(&self) -> &Services {
        self.services
            .get_or_init(|| Services::of(self.config().ok()))
    }

    /// The text-to-speech services the libraries describe: those this build carries and canoa.cfg's extensions.
    fn output_services(&self) -> &OutputServices {
        self.output_services
            .get_or_init(|| OutputServices::of(self.config().ok()))
    }

    /// The built-in `[say]` tables made of the person's matching accounts (`SERVICE:NAME`), holding no key.
    pub(super) fn account_output_tables(&self) -> Vec<(String, Value)> {
        let Ok(config) = self.config() else {
            return Vec::new();
        };
        self.account_output_tables_of(config, None)
    }

    /// As [`account_output_tables`](Self::account_output_tables), built from an already-loaded `config` (and its
    /// `registries` when already collected) so startup does not reload canoa.cfg or re-hash extension libraries.
    pub(super) fn account_output_tables_of(
        &self,
        config: &Config,
        registries: Option<&[std::sync::Arc<coqui_acp_api::guatiao::library::Registry>]>,
    ) -> Vec<(String, Value)> {
        let kinds = Catalogs::new(config);
        let output_services = match registries {
            Some(registries) => self
                .output_services
                .get_or_init(|| OutputServices::from_registries(registries)),
            None => self
                .output_services
                .get_or_init(|| OutputServices::of(Some(config))),
        };
        let mut tables = Vec::new();
        for (name, account) in &config.accounts {
            for (service, verdict) in output_services.offered(&kinds, account) {
                if verdict.is_err() {
                    continue;
                }
                let offer = format!("{}:{name}", service.id);
                let mut settings = Map::new();
                settings.insert(
                    "credential".to_owned(),
                    Value::from(service.credential.clone()),
                );
                settings.insert(
                    "title".to_owned(),
                    Value::from(format!("{}, account {name}", service.title)),
                );
                if service.endpoint {
                    settings.insert("url".to_owned(), Value::from(service.url.clone()));
                    for (key, list) in [
                        ("models", &service.models),
                        ("voices", &service.voices),
                        ("styles", &service.styles),
                    ] {
                        if !list.is_empty() {
                            settings.insert(key.to_owned(), Value::from(list.clone()));
                        }
                    }
                }
                let table = ProviderTable {
                    account: Some(name.clone()),
                    ..ProviderTable::made(&service.provider, &offer, settings)
                };
                tables.push((offer, Value::Object(table.into_map())));
            }
        }
        tables
    }

    /// Reads the key of `account` for speech output from the credential store, checking the account still matches when `service` is
    /// named.
    pub(super) fn output_key(
        &self,
        account_name: &str,
        wanted_service: Option<&str>,
        fallback_credential: &str,
    ) -> Result<String, String> {
        let config = self.config()?;
        let account = config
            .accounts
            .get(account_name)
            .ok_or_else(|| format!("the account {account_name} is gone: add it again"))?;
        let credential = if let Some(id) = wanted_service
            && let Some(service) = self.output_services().find(id)
        {
            let kinds = Catalogs::new(config);
            match self
                .output_services()
                .offered(&kinds, account)
                .into_iter()
                .find(|(each, _)| each.id == service.id)
            {
                Some((_, Ok(()))) => service.credential.clone(),
                Some((_, Err(why))) => return Err(why),
                None => {
                    return Err(format!(
                        "an account of kind {} does not offer {} for text-to-speech",
                        account.kind, service.title
                    ));
                }
            }
        } else {
            fallback_credential.to_owned()
        };
        let (_, home) = self.accounts.ok_or("this host keeps no accounts")?;
        super::speech_accounts::read_credential(config, home, account_name, &credential)
    }

    /// The models the account `account` lists that can turn text into speech, from the `sdk_provider` that serves the service
    /// `service`: what the account's key lists, not a list of the host's.
    pub(super) fn account_speech_models(
        &self,
        account: &str,
        service: &str,
    ) -> Result<Vec<String>, String> {
        Ok(self
            .account_listing(account, service)?
            .offered(canoa::sdk::capability::TEXT_TO_SPEECH))
    }

    /// Every model the account `account` lists at its model API, by the `sdk_provider` that serves the service `service`.
    fn account_listing(&self, account: &str, service: &str) -> Result<Listed, String> {
        #[cfg(test)]
        if let Some(listing) = &self.listing {
            return listing(account, service).map(Listed::Ids);
        }
        let config = self.config()?;
        let assist = crate::assist::Assist::of(config, self.accounts);
        let id = format!("{service}:{account}");
        let backend = assist
            .backends()
            .iter()
            .find(|backend| backend.id() == id)
            .ok_or_else(|| {
                format!("no library lists the models of the account {account} for {service}")
            })?;
        let listing = backend
            .models(&canoa::network::Network::current())
            .map_err(|failure| failure.why)?;
        Ok(Listed::Models(listing.models))
    }

    /// The documents a library reads, through the host's content registry and from `endpoints` alone.
    fn content_of(
        &self,
        endpoints: &[String],
    ) -> coqui_acp_api::guatiao::library::Object<dyn canoa::content::ContentHost> {
        if let Some(stores) = self.stores {
            return stores.content_host_of(endpoints).0;
        }
        let mut sources = crate::store::sources::Sources::default();
        if let Some(registry) = super::say::carried() {
            let _ = sources.add(None, registry);
        }
        sources.host_of(endpoints)
    }

    /// The models of `service` the key of the account `account` can transcribe with, as the service's library says them: its own
    /// list when it holds one, else what the key lists, read through the library (which keeps the ones that transcribe and says when
    /// each ends). The reason when they are not known, which is never a list of this host's.
    pub(super) fn dictation_models(
        &self,
        service: &AccountSpeechService,
        account: &str,
    ) -> Result<Vec<AccountSpeechModel>, String> {
        if !service.models.is_empty() {
            return Ok(service.models.clone());
        }
        let key = format!(
            "{}\u{0}{}\u{0}{account}",
            self.accounts
                .map(|(_, home)| home.display().to_string())
                .unwrap_or_default(),
            service.id
        );
        #[cfg(test)]
        let cached = self.listing.is_none();
        #[cfg(not(test))]
        let cached = true;
        if cached
            && let Some((at, answer)) = KEPT
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(&key)
            && at.elapsed()
                < if answer.is_ok() {
                    MODELS_KEPT
                } else {
                    MODELS_FAILED_KEPT
                }
        {
            return answer.clone();
        }
        let answer = self
            .account_listing(account, &service.id)
            .map_err(|why| format!("the models of the account {account} cannot be listed: {why}"))
            .and_then(|listed| {
                let content = self.content_of(&service.endpoints);
                match self
                    .services()
                    .ask_models(&service.id, listed.ids(), content)?
                {
                    Some(models) => Ok(models),
                    None => Ok(service.models.clone()),
                }
            });
        if cached {
            KEPT.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(key, (Instant::now(), answer.clone()));
        }
        answer
    }

    /// The models of the service a recording is posted to at the address in `settings`: none for an address no library describes, and
    /// for the account `account` the ones its key can use.
    pub(super) fn models_at(
        &self,
        settings: &Map<String, Value>,
        account: Option<&str>,
    ) -> Vec<super::speech_accounts::SpeechModel> {
        let Some(url) = settings.get("url").and_then(Value::as_str) else {
            return Vec::new();
        };
        let Some(account) = account else {
            return self.services().models_at(url);
        };
        let Some(service) = self.services().service_at(url) else {
            return Vec::new();
        };
        self.dictation_models(service, account)
            .unwrap_or_default()
            .into_iter()
            .map(|model| super::speech_accounts::SpeechModel::transcribing(model.id, model.label))
            .collect()
    }

    /// What the kind of the account `name` is called, for the provider made of it: none when the account is gone.
    pub(super) fn account_kind(&self, name: &str) -> Option<String> {
        let config = self.config().ok()?;
        let account = config.accounts.get(name)?;
        let kinds = Catalogs::new(config);
        Some(
            kinds
                .made(&account.kind)
                .map(|(_, kind)| kind.title)
                .unwrap_or_else(|| account.kind.clone()),
        )
    }

    /// The service the account `name` can call, as a library describes it: the one `wanted` names, else the first its kind is a key for.
    /// The reason when it is none.
    fn service_for(
        &self,
        config: &Config,
        name: &str,
        wanted: Option<&str>,
    ) -> Result<AccountSpeechService, String> {
        let account = config
            .accounts
            .get(name)
            .ok_or_else(|| format!("the account {name} is gone: add the provider again"))?;
        let mut reason = None;
        for (service, verdict) in self
            .services()
            .offered(&Catalogs::new(config), account)
            .into_iter()
            .filter(|(service, _)| wanted.is_none_or(|id| id == service.id))
        {
            match verdict {
                Ok(()) => return Ok(service.clone()),
                Err(why) => reason = reason.or(Some(why)),
            }
        }
        Err(reason.unwrap_or_else(|| {
            format!(
                "no library describes a speech-to-text service for an account of kind {}",
                account.kind
            )
        }))
    }

    /// The API key of the account `name`, from the store its credentials rest in, for the service `wanted` names or else the one its
    /// kind is a key for.
    fn key_of(&self, name: &str, wanted: Option<&str>) -> Result<String, String> {
        let config = self.config()?;
        let service = self.service_for(config, name, wanted)?;
        let (_, home) = self.accounts.ok_or("this host keeps no accounts")?;
        super::speech_accounts::read_credential(config, home, name, &service.credential)
    }

    /// The id of the account whose key the provider of `table` is given, which is whose route its calls leave by; none for a
    /// table that names no account.
    pub(super) fn keyed_account(&self, table: &Value) -> Result<Option<String>, String> {
        let Some(name) = table.get(ACCOUNT_KEY).and_then(Value::as_str) else {
            return Ok(None);
        };
        self.config()?
            .accounts
            .get(name)
            .map(|account| Some(account.id.clone()))
            .ok_or_else(|| format!("the account {name} is gone: add it again"))
    }

    /// Where the service of the Store type `service` is now, as its library says, with the models that can transcribe when asked
    /// for: the reason when it cannot be asked.
    fn report(&self, service: &str, models: bool) -> Result<ServiceReport, String> {
        self.stores
            .ok_or_else(|| "this host keeps no Store".to_owned())?
            .speech_report(service, models)
    }

    /// The address of the service a table calls: the one it names, else the running service's; the reason when there is none.
    fn service_base(&self, table: &Value, service: &str) -> Result<String, String> {
        if let Some(address) = table.get(ADDRESS_KEY).and_then(Value::as_str) {
            return Ok(address.trim_end_matches('/').to_owned());
        }
        let report = self.report(service, false)?;
        report.address.ok_or_else(|| {
            report
                .unavailable
                .unwrap_or_else(|| format!("the service of {service} is not running"))
        })
    }

    /// Why a provider cannot take a recording now for want of a service, when it cannot.
    pub(super) fn missing(&self, table: &Value) -> Option<String> {
        let service = table.get(SERVICE_KEY).and_then(Value::as_str)?;
        self.service_base(table, service).err()
    }

    /// `table` as the settings of its kind: the host's own keys taken out, the address of the service it calls found and, with
    /// `with_key`, the key of the account it names read. Without it the account is only checked, so listing providers reads no
    /// credential.
    pub(super) fn settings(&self, table: &Value, with_key: bool) -> Result<Value, String> {
        let mut settings = table.clone();
        let map = settings
            .as_object_mut()
            .ok_or("it is not a table of settings")?;
        map.remove("provider");
        for key in HOST_KEYS {
            map.remove(key);
        }
        if let Some(account) = table.get(ACCOUNT_KEY).and_then(Value::as_str) {
            let wanted = table
                .get(OFFER_KEY)
                .and_then(Value::as_str)
                .and_then(|offer| offer.split_once(':'))
                .map(|(service, _)| service);
            if with_key {
                map.insert(
                    "api_key".to_owned(),
                    Value::String(self.key_of(account, wanted)?),
                );
            } else {
                self.service_for(self.config()?, account, wanted)?;
            }
        }
        if let Some(service) = table.get(SERVICE_KEY).and_then(Value::as_str) {
            let how = self
                .stores
                .and_then(|stores| {
                    stores
                        .speech_services()
                        .into_iter()
                        .find(|(id, _)| id == service)
                })
                .map(|(_, how)| how)
                .ok_or_else(|| format!("this host has no service {service}"))?;
            // Saving or listing a provider needs no service: only a recording does, and the listing says so with `problem`.
            let base = match self.service_base(table, service) {
                Ok(base) => base,
                Err(why) if with_key => return Err(why),
                Err(_) => "http://127.0.0.1".to_owned(),
            };
            map.insert(
                "url".to_owned(),
                Value::String(format!("{base}{}", how.route)),
            );
            if how.local_file {
                map.insert("request".to_owned(), Value::String("local_file".to_owned()));
            }
        }
        Ok(settings)
    }
}

/// The offers made of the person's accounts: one for each service a library describes that an account of a provider that signs in to
/// it can call.
fn account_offers(files: &Files, lend: &Lend<'_>) -> Result<Vec<Offer>, (i32, String)> {
    let Ok(config) = lend.config() else {
        return Ok(Vec::new());
    };
    let kinds = Catalogs::new(config);
    let mut rows = Vec::new();
    for (name, account) in &config.accounts {
        for (service, verdict) in lend.services().offered(&kinds, account) {
            let id = format!("{}:{name}", service.id);
            // The models are asked of the account's key only for an account that may be offered at all.
            let (listed, why) = match &verdict {
                Ok(()) => match lend.dictation_models(service, name) {
                    Ok(models) => (models, None),
                    Err(why) => (Vec::new(), Some(why)),
                },
                Err(_) => (service.models.clone(), None),
            };
            let models: Vec<ModelChoice> = listed
                .iter()
                .map(|model| ModelChoice::transcribing(&model.id, &model.label))
                .collect();
            let (provider, off) = made_of(files, &id)?;
            rows.push(Offer {
                title: format!("{}, account {name}", service.title),
                summary: format!("{} Under the API key of your account {name}.", service.summary)
                    .trim()
                    .to_owned(),
                license: None,
                local: false,
                location: format!("{} It is sent under the API key of your account {name} in Canoa, which Canoa reads when you dictate and never shows or copies.", service.location)
                    .trim()
                    .to_owned(),
                store: None,
                service: None,
                account: Some(name.clone()),
                default_model: models.first().map(|model| model.id.clone()),
                models,
                installed: None,
                version: None,
                unavailable: verdict.err().or(why),
                provider,
                enabled: off.then_some(false),
                id,
            });
        }
    }
    Ok(rows)
}

/// The offers of what the Store types' libraries run on this computer, the programs before the services. A program is installed
/// through its type's first store, with the model chosen as the channel, and is ready when the host has a copy the library can run;
/// a service is ready when it is running and lists a model that transcribes. Each says what is missing in the library's words.
fn store_offers(files: &Files, lend: &Lend<'_>) -> Result<Vec<Offer>, (i32, String)> {
    let Some(stores) = lend.stores else {
        return Ok(Vec::new());
    };
    let mut rows = Vec::new();
    let (programs, services): (Vec<_>, Vec<_>) = stores
        .speech_services()
        .into_iter()
        .partition(|(_, how)| how.command);
    for (id, how) in programs {
        rows.push(program_offer(files, stores, &id, &how)?);
    }
    for (id, how) in services {
        rows.push(service_offer(files, stores, &id, &how)?);
    }
    Ok(rows)
}

fn model_choices(report: &Result<ServiceReport, String>) -> Vec<ModelChoice> {
    report
        .as_ref()
        .map(|report| {
            report
                .models
                .iter()
                .map(|model| ModelChoice::transcribing(&model.id, &model.label))
                .collect()
        })
        .unwrap_or_default()
}

/// The offer of a program the type's library runs: not installed until the Store has a copy, and then ready or saying why not.
fn program_offer(
    files: &Files,
    stores: &Stores,
    id: &str,
    how: &SpeechService,
) -> Result<Offer, (i32, String)> {
    let store = stores.speech_store(id);
    let installed = store
        .as_deref()
        .and_then(|store| stores.managed_version(store).ok().flatten());
    let report = stores.speech_report(id, true);
    let models = model_choices(&report);
    let unavailable = match (&installed, &report) {
        (None, _) => None,
        (Some(_), Ok(report)) => report.unavailable.clone(),
        (Some(_), Err(why)) => Some(why.clone()),
    };
    let (provider, off) = made_of(files, id)?;
    Ok(Offer {
        id: id.to_owned(),
        title: how.title.clone(),
        summary: how.summary.clone(),
        license: Some(how.license.clone()),
        local: true,
        location: how.location.clone(),
        store: Some(store),
        service: None,
        account: None,
        default_model: models.first().map(|model| model.id.clone()),
        models,
        installed: Some(installed.is_some()),
        version: Some(installed),
        unavailable,
        provider,
        enabled: off.then_some(false),
    })
}

/// The offer of the service a type's library runs models in: ready when the service is running and lists a model that transcribes.
fn service_offer(
    files: &Files,
    stores: &Stores,
    id: &str,
    how: &SpeechService,
) -> Result<Offer, (i32, String)> {
    let report = stores.speech_report(id, true);
    let unavailable = match &report {
        Ok(report) => report.unavailable.clone(),
        Err(why) => Some(why.clone()),
    };
    let models = model_choices(&report);
    let (provider, off) = made_of(files, id)?;
    Ok(Offer {
        id: id.to_owned(),
        title: how.title.clone(),
        summary: how.summary.clone(),
        license: Some(how.license.clone()),
        local: true,
        location: how.location.clone(),
        store: None,
        service: Some(id.to_owned()),
        account: None,
        default_model: models.first().map(|model| model.id.clone()),
        models,
        installed: Some(unavailable.is_none()),
        version: None,
        unavailable,
        provider,
        enabled: off.then_some(false),
    })
}

/// The name of the provider canoa.cfg has that was made from the offer `id`, if any, and whether the person's file turns it off.
fn made_of(files: &Files, id: &str) -> Result<(Option<String>, bool), (i32, String)> {
    Ok(files
        .layered_tables_all(SECTION)?
        .into_iter()
        .find(|each| each.table.get(OFFER_KEY).and_then(Value::as_str) == Some(id))
        .map_or((None, false), |each| (Some(each.name), each.off)))
}

fn offers(files: &Files, lend: &Lend<'_>) -> Outcome {
    let mut offers = store_offers(files, lend)?;
    offers.extend(account_offers(files, lend)?);
    Ok(reply(&Offers { offers }))
}

/// The table of a program's provider, from how its library says to run the copy.
fn program_table(run: &SpeechRun, offer: &str) -> ProviderTable {
    let mut settings = Map::new();
    settings.insert("program".to_owned(), Value::from(run.program.clone()));
    settings.insert("args".to_owned(), Value::from(run.args.clone()));
    settings.insert("input".to_owned(), Value::from(run.input.clone()));
    ProviderTable::made("speech_command", offer, settings)
}

/// Writes the provider `name` as `table`, in place of one of that name.
fn write_table(files: &Files, name: &str, table: ProviderTable) -> Result<(), (i32, String)> {
    files.hidden_update(SECTION, |current| {
        let mut map = current.as_object().cloned().unwrap_or_default();
        map.insert(name.to_owned(), Value::Object(table.clone().into_map()));
        Ok(Value::Object(map))
    })
}

/// The model a request names, or `fallback`; refused when it is not a model's name.
fn model_of(asked: &EnableParams, fallback: Option<&str>) -> Result<String, (i32, String)> {
    let model = asked
        .model
        .as_deref()
        .filter(|model| !model.is_empty())
        .or(fallback)
        .ok_or_else(|| bad("model is needed"))?;
    if model.len() > MAX_MODEL || model.chars().any(char::is_control) {
        return Err(bad("model is a model's name"));
    }
    Ok(model.to_owned())
}

/// The name a request gives the provider, or `fallback`.
fn name_of<'a>(asked: &'a EnableParams, fallback: &'a str) -> Result<&'a str, (i32, String)> {
    let name = asked.name.as_deref().unwrap_or(fallback);
    if super::speech::valid_name(name) {
        Ok(name)
    } else {
        Err(bad(
            "a name is letters, digits, - and _, at most 40 characters",
        ))
    }
}

/// What `speech/enable` takes.
#[derive(FromValue, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(super) struct EnableParams {
    /// The offer to turn on: a Store type's id, or `SERVICE:NAME` for an account.
    pub offer: String,
    /// What the provider is called; the offer's own name when absent.
    pub name: Option<String>,
    /// The model to use.
    pub model: Option<String>,
}

/// `speech/enable` `{offer, name?, model?}`: makes (or remakes) the provider of an offer that needs no form. The id of a Store type
/// whose library runs a program is made from the copy the Store has installed, with the model `model` when it is installed and
/// else the first the library finds (another is installed from the Models page, and this is called again). The id of a type whose models run in a service takes the model `model`
/// of that service, which the person loads, and `SERVICE:NAME` the API key of the account `NAME` for the service a library describes.
fn enable(files: &Files, lend: &Lend<'_>, params: &EnableParams) -> Outcome {
    let offer = params.offer.as_str();
    if let Some(stores) = lend.stores
        && let Some((_, how)) = stores
            .speech_services()
            .into_iter()
            .find(|(id, _)| id == offer)
    {
        return if how.command {
            enable_program(files, stores, offer, params)
        } else if let Some(provider) = &how.provider {
            enable_in_process(files, stores, offer, provider, params)
        } else {
            enable_service(files, offer, params)
        };
    }
    if let Some((service, account)) = offer.split_once(':')
        && let Some(service) = lend.services().find(service)
    {
        return enable_account(files, lend, service, account, params);
    }
    Err((
        NOT_FOUND,
        format!("{offer} is added with speech/configure, not enabled"),
    ))
}

/// The provider that runs the copy of the program of the Store type `service` the host has installed, as its library says.
fn enable_program(files: &Files, stores: &Stores, service: &str, params: &EnableParams) -> Outcome {
    let name = name_of(params, service)?;
    let asked = params.model.as_deref().filter(|model| !model.is_empty());
    let report = stores
        .speech_report_of(service, false, asked)
        .map_err(|why| (REFUSED, why))?;
    let run = report.command.ok_or_else(|| {
        (
            REFUSED,
            report
                .unavailable
                .unwrap_or_else(|| format!("{service} has no copy that can be run")),
        )
    })?;
    write_table(files, name, program_table(&run, service))?;
    Ok(reply(&Saved {
        name: name.to_owned(),
        provider: "speech_command".to_owned(),
        model: Some(Some(run.model)),
        account: None,
        saved: true,
    }))
}

/// The provider of the library that runs inside this host, made from the settings its library reports for the model asked for when it
/// is installed and else the first that is.
fn enable_in_process(
    files: &Files,
    stores: &Stores,
    offer: &str,
    provider: &str,
    params: &EnableParams,
) -> Outcome {
    let name = name_of(params, offer)?;
    let asked = params.model.as_deref().filter(|model| !model.is_empty());
    let report = stores
        .speech_report_of(offer, false, asked)
        .map_err(|why| (REFUSED, why))?;
    let settings = report
        .settings
        .as_ref()
        .and_then(|settings| crate::forms::object_of(settings).ok());
    let Some(settings) = settings else {
        return Err((
            REFUSED,
            report
                .unavailable
                .unwrap_or_else(|| format!("{offer} has no model that can be run")),
        ));
    };
    let model = settings
        .get("model")
        .and_then(Value::as_str)
        .map(str::to_owned);
    // A service several engines run a model on names the engine that runs this one.
    let provider = report.provider.as_deref().unwrap_or(provider);
    write_table(files, name, ProviderTable::made(provider, offer, settings))?;
    Ok(reply(&Saved {
        name: name.to_owned(),
        provider: provider.to_owned(),
        model: Some(model),
        account: None,
        saved: true,
    }))
}

/// The provider that calls the model `model` of the service of the Store type `service`. The model is not loaded, checked or looked
/// for here: loading one is the person's choice, and a provider whose service is not running says so when it is listed.
fn enable_service(files: &Files, service: &str, params: &EnableParams) -> Outcome {
    let name = name_of(params, service)?;
    let model = model_of(params, None)?;
    let mut settings = Map::new();
    settings.insert("model".to_owned(), Value::from(model.clone()));
    let table = ProviderTable {
        service: Some(service.to_owned()),
        ..ProviderTable::made("speech_endpoint", service, settings)
    };
    write_table(files, name, table)?;
    Ok(reply(&Saved {
        name: name.to_owned(),
        provider: "speech_endpoint".to_owned(),
        model: Some(Some(model)),
        account: None,
        saved: true,
    }))
}

/// The provider that sends audio to `service` under the API key of the account `account`. The key is not copied: the table names the
/// account, and the key is read from its store whenever a recording opens.
fn enable_account(
    files: &Files,
    lend: &Lend<'_>,
    service: &AccountSpeechService,
    account: &str,
    params: &EnableParams,
) -> Outcome {
    let fallback: String = format!("{}-{account}", service.id)
        .chars()
        .take(40)
        .collect();
    let name = name_of(params, &fallback)?;
    // The key is read once so a missing one is said now and not at the first dictation, and dropped at once.
    drop(
        lend.key_of(account, Some(&service.id))
            .map_err(|why| (REFUSED, format!("{account}: {why}")))?,
    );
    let model = match params.model.as_deref().filter(|model| !model.is_empty()) {
        Some(_) => model_of(params, None)?,
        None => {
            let models = lend
                .dictation_models(service, account)
                .map_err(|why| (REFUSED, why))?;
            model_of(params, models.first().map(|model| model.id.as_str()))?
        }
    };
    let mut settings = Map::new();
    settings.insert("url".to_owned(), Value::from(service.url.clone()));
    settings.insert("model".to_owned(), Value::from(model.clone()));
    let table = ProviderTable {
        account: Some(account.to_owned()),
        ..ProviderTable::made(
            "speech_endpoint",
            &format!("{}:{account}", service.id),
            settings,
        )
    };
    write_table(files, name, table)?;
    Ok(reply(&Saved {
        name: name.to_owned(),
        provider: "speech_endpoint".to_owned(),
        model: Some(Some(model)),
        account: Some(account.to_owned()),
        saved: true,
    }))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_provider_of_a_program_runs_it_as_its_library_says_and_names_its_offer() {
        let run = SpeechRun::new(
            "/programs/stt",
            ["-m", "/models/m.bin", "-f", "-"],
            "wav",
            "m",
        );
        let table = program_table(&run, "talk").into_map();
        assert_eq!(table["provider"], "speech_command");
        assert_eq!(table["program"], "/programs/stt");
        assert_eq!(table["args"], json!(["-m", "/models/m.bin", "-f", "-"]));
        assert_eq!(table["input"], "wav");
        assert_eq!(table[OFFER_KEY], "talk");
        assert!(
            !table.contains_key("model"),
            "the model is in the arguments, not a setting of the kind"
        );
    }

    #[test]
    fn a_model_is_applied_to_an_endpoint_and_to_nothing_else() {
        let endpoint = json!({"provider": "speech_endpoint", "url": "https://stt.example/v1/audio/transcriptions", "model": "model-a"});
        let asked = Some("model-b");
        assert_eq!(
            with_model(&endpoint, asked).expect("applied")["model"],
            "model-b"
        );
        assert_eq!(
            with_model(&endpoint, None).expect("kept")["model"],
            "model-a"
        );
        let command = json!({"provider": "speech_command", "program": "x"});
        assert_eq!(with_model(&command, asked).expect("kept"), command);
        assert!(with_model(&endpoint, Some("bad\nname")).is_err());
    }
}
