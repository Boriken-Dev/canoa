//! `speech/voices`, `speech/say`, `speech/audio`, `speech/stop` and `speech/say_configure`: text to speech, the other direction of
//! `speech/*`. A provider is a `[say.NAME]` table of canoa.cfg naming one of the kinds this host has (`provider = "speech_say_command"`,
//! `"speech_say_endpoint"` or `"speech_say_system"`, or a provider a library this build carries offers) and its settings, checked
//! against that kind's schema; the host also offers `system` (the operating system's voices) with no table, and each Store type
//! whose installed program reads text aloud (the type's library names the provider and says its settings), until a table of that name
//! says otherwise.
//!
//! An utterance is `speech/say`, then `speech/audio` as often as the client wants the next piece of audio (it answers as soon as
//! there is some, or empty after `wait_ms`), then it is over (`done`) or `speech/stop` ends it. The client pulls, so a client that
//! plays slowly holds the provider back at the provider's own buffer and nothing grows here.
//!
//! The tables are read when a method is called. They are written under the `voice.setup` grant and no read ever answers a key.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "clocks and locks are std's"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use canoa::speech::builtin::{
    CommandSay, CommandSaySettings, EndpointSay, EndpointSaySettings, SystemSettings, SystemSpeech,
};
use canoa::speech::output::{
    READ_TIMED_OUT, SayRequest, SpeechOutput, SpeechUtterance, VoiceList, VoiceQuery,
};
use coqui_acp_api::ProcessSpawner as _;
use coqui_acp_api::guatiao::library::{Object, Registry};
use coqui_acp_api::guatiao::{Alloc, FromValue};
use serde_json::{Map, Value};

use super::files::Files;
use super::params::{read, reply};
use super::say_rows::{
    AudioParams, Chunk, ConfigureParams, Enabled, Removed, Saved, SayEntry, SayParams, SayType,
    Spoken, StopParams, Stopped, VoicesAnswer, VoicesParams,
};
use super::speech::{Doc, Form, form_of, schema_of, shown, table_settings, valid_name, written};
use super::speech_offers::Lend;
use super::speech_rows::ProviderTable;
use super::typed_wire::{Settings, Typed};
use super::{Caller, Grant, NOT_FOUND, REFUSED, Stores, allow, bad, speech_route};
use crate::speech_scripts::{self, ORIGIN_KEYS};

/// Host-managed keys on synthesized account voice entries that are stripped from provider settings.
const ACCOUNT_KEYS: [&str; 4] = ["account", "offer", "credential", "title"];

/// The keys of `table` that the host wrote: those of [`ACCOUNT_KEYS`] when it is an account offer (it names an `account`), none
/// for a table the person wrote, whose `title` or `credential` is theirs.
pub(super) fn host_keys(table: &Value) -> &'static [&'static str] {
    if table.get("account").is_some() {
        &ACCOUNT_KEYS
    } else {
        &[]
    }
}

type Outcome = Result<Value, (i32, String)>;

/// The table of canoa.cfg the providers are in.
const SECTION: &str = "say";

/// The most audio one `speech/audio` carries, in bytes before base64, when the call names no bound.
pub const DEFAULT_CHUNK: usize = 32 * 1024;
/// The most audio one `speech/audio` may be asked for.
pub const MAX_CHUNK: usize = 256 * 1024;
/// How long `speech/audio` waits for audio when the call names no time, in milliseconds.
pub const DEFAULT_WAIT_MS: u64 = 500;
/// The longest `speech/audio` waits, in milliseconds: a stop is a request of its own, so this bounds one wait, not the stop.
pub const MAX_WAIT_MS: u64 = 2000;
/// The utterances one key may have open at once.
pub const MAX_PER_KEY: usize = 4;
/// The utterances open at once, whoever opened them.
pub const MAX_OPEN: usize = 16;
/// How long an utterance may go with no call before the host ends it, so a page that closed leaves no program running.
pub const IDLE: Duration = Duration::from_secs(120);
/// How long a list of voices is kept before the provider is asked again, when it reads no document.
const VOICES_KEPT: Duration = Duration::from_secs(30);
/// How long the models an account's key lists are kept: `[host.store] models_ttl`'s default.
const MODELS_KEPT: Duration = Duration::from_secs(300);
/// The most text one `speech/say` carries, in bytes.
pub const MAX_TEXT: usize = 256 * 1024;

/// The name of the provider the operating system's voices are offered as.
pub const SYSTEM: &str = "system";
type Provider = Arc<dyn SpeechOutput>;

/// An utterance's id and the object it runs on.
type Found = (String, Arc<Object<dyn SpeechUtterance>>);

/// One kind of provider this host has.
struct Kind {
    id: &'static str,
    title: &'static str,
    description: &'static str,
    build: fn(&Value) -> Result<Provider, String>,
    schema: fn() -> Result<Doc, String>,
    form: fn() -> Result<Form, String>,
}

fn kind_of<S, P>(settings: &Value) -> Result<Provider, String>
where
    S: FromValue,
    P: SpeechOutput + From<S> + 'static,
{
    let value = guatiao_serde::adapt::to_value_in(settings, Alloc::rust())
        .map_err(|_| "the settings cannot be read".to_owned())?;
    let settings = S::from_value(&value).map_err(|error| error.to_string())?;
    Ok(Arc::new(P::from(settings)))
}

const KINDS: [Kind; 3] = [
    Kind {
        id: "speech_say_system",
        title: "System voices",
        description: "The voices of the computer this host runs on",
        build: kind_of::<SystemSettings, SystemSpeech>,
        schema: schema_of::<SystemSettings>,
        form: form_of::<SystemSettings>,
    },
    Kind {
        id: "speech_say_endpoint",
        title: "Endpoint",
        description: "Sends the text to a text-to-speech address and model you name",
        build: kind_of::<EndpointSaySettings, EndpointSay>,
        schema: schema_of::<EndpointSaySettings>,
        form: form_of::<EndpointSaySettings>,
    },
    Kind {
        id: "speech_say_command",
        title: "Command",
        description: "Runs a program that reads text and writes audio",
        build: kind_of::<CommandSaySettings, CommandSay>,
        schema: schema_of::<CommandSaySettings>,
        form: form_of::<CommandSaySettings>,
    },
];

fn kind(id: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|kind| kind.id == id)
}

/// The libraries this build carries, as one registry: the providers of the speech-output kind they offer are kinds a table may name.
static CARRIED: Mutex<Option<Arc<Registry>>> = Mutex::new(None);

pub(super) fn carried() -> Option<Arc<Registry>> {
    let mut held = CARRIED.lock().unwrap_or_else(PoisonError::into_inner);
    if held.is_none() {
        let mut registry = Registry::new(canoa::brand::PROGRAM, env!("CARGO_PKG_VERSION"));
        match crate::bundled::register_included(&mut registry) {
            Ok(()) => *held = Some(Arc::new(registry)),
            Err(why) => {
                tracing::warn!("the libraries this build carries are not read for voices: {why}");
            }
        }
    }
    held.clone()
}

/// The kinds of provider the carried libraries offer.
fn carried_kinds() -> Vec<Resolved> {
    carried().map_or_else(Vec::new, |registry| Resolved::scripted(&registry))
}

/// One kind of provider a table may name, wherever its code is: the host's own, or a registry the table's `library` or `source`
/// names.
#[derive(Clone)]
struct Resolved {
    id: String,
    title: String,
    description: String,
    schema: Doc,
    form: Form,
    how: How,
}

#[derive(Clone)]
enum How {
    Native(&'static Kind),
    Script {
        registry: Arc<Registry>,
        key: String,
    },
}

impl Resolved {
    fn native(kind: &'static Kind) -> Result<Self, String> {
        Ok(Self {
            id: kind.id.to_owned(),
            title: kind.title.to_owned(),
            description: kind.description.to_owned(),
            schema: (kind.schema)()?,
            form: (kind.form)()?,
            how: How::Native(kind),
        })
    }

    fn scripted(registry: &Arc<Registry>) -> Vec<Self> {
        speech_scripts::described::<dyn SpeechOutput>(registry)
            .into_iter()
            .map(|each| Self {
                id: each.id,
                title: each.title,
                description: each.description,
                schema: each.schema,
                form: each.form,
                how: How::Script {
                    registry: Arc::clone(registry),
                    key: each.key,
                },
            })
            .collect()
    }

    /// A provider of this kind with `settings`, and the registry that has to stay loaded while it or what it opens is used.
    fn build(&self, settings: &Value) -> Result<(Provider, Option<Arc<Registry>>), String> {
        match &self.how {
            How::Native(kind) => Ok(((kind.build)(settings)?, None)),
            How::Script { registry, key } => {
                let offer = registry
                    .offer::<dyn SpeechOutput>(key)
                    .ok_or_else(|| format!("the provider {} is gone", self.id))?
                    .map_err(|_| format!("{} is not a speech output provider", self.id))?;
                let provider: Provider = if offer.builds_instances() {
                    let value = speech_scripts::to_guatiao(settings)?;
                    Arc::new(
                        offer
                            .instantiate(&value)
                            .map_err(|error| error.to_string())?,
                    )
                } else if settings.as_object().is_none_or(Map::is_empty) {
                    offer
                        .shared()
                        .ok_or_else(|| format!("{} needs settings", self.id))?
                } else {
                    return Err(format!("{} takes no settings", self.id));
                };
                Ok((provider, Some(Arc::clone(registry))))
            }
        }
    }
}

/// Where canoa.cfg's relative paths are taken from.
fn base_of(files: &Files) -> &std::path::Path {
    files
        .config_file()
        .and_then(std::path::Path::parent)
        .unwrap_or_else(|| std::path::Path::new("."))
}

/// The kind of provider `id` is for a table that names `origin` (the registry its `library` or `source` loads): the registry's own,
/// else one the host carries.
fn resolve(id: &str, origin: Option<&Arc<Registry>>) -> Result<Resolved, String> {
    if let Some(registry) = origin {
        return Resolved::scripted(registry)
            .into_iter()
            .find(|each| each.id == id)
            .ok_or_else(|| format!("the library or source it names has no provider {id}"));
    }
    if let Some(kind) = kind(id) {
        return Resolved::native(kind);
    }
    carried_kinds()
        .into_iter()
        .find(|each| each.id == id)
        .ok_or_else(|| format!("this host has no provider {id}"))
}

/// The kind of provider a table names, its origin loaded.
fn resolve_table(
    files: &Files,
    table: &Value,
) -> Result<(Resolved, Option<Arc<Registry>>), String> {
    let id = table
        .get("provider")
        .and_then(Value::as_str)
        .ok_or("it names no provider")?;
    let origin = speech_scripts::registry_of(table, base_of(files), files.config_store())?;
    resolve(id, origin.as_ref()).map(|resolved| (resolved, origin))
}

// typed-boundary: free-form a provider's table is its own settings, which its kind's schema reads
/// A provider made from a table the way `speech/say` makes one: the account it names lends its key. What the `assist` service builds
/// a voice from; `base` is the folder the table's relative paths are taken from.
///
/// # Errors
///
/// Why the table cannot make one, in words for the person.
pub(super) fn lent(
    base: &std::path::Path,
    table: &Value,
    lend: &Lend<'_>,
) -> Result<(Provider, Option<Arc<Registry>>), String> {
    let id = table
        .get("provider")
        .and_then(Value::as_str)
        .ok_or("it names no provider")?;
    let store = lend.config_store();
    let store = store
        .as_ref()
        .map(|store| store as &dyn canoa::config_store::ConfigStore);
    let origin = speech_scripts::registry_of(table, base, store)?;
    let resolved = resolve(id, origin.as_ref())?;
    let settings = settings_of(table, lend, true)?;
    let (provider, code) = resolved.build(&settings)?;
    let provider = speech_route::voice(provider, lend.keyed_account(table)?);
    Ok((provider, code.or(origin)))
}

// typed-boundary: free-form a provider's table is its own settings, which its kind's schema reads
/// `table` as its provider's settings: the host's keys taken out and, when `with_key` is set and the table names an `account`, that
/// account's key put in without being written to `canoa.cfg`.
fn settings_of(table: &Value, lend: &Lend<'_>, with_key: bool) -> Result<Value, String> {
    let mut settings = table.clone();
    if let Some(map) = settings.as_object_mut() {
        map.remove("provider");
        for key in ORIGIN_KEYS {
            map.remove(key);
        }
        for key in host_keys(table) {
            map.remove(*key);
        }
        if with_key && let Some(account) = table.get("account").and_then(Value::as_str) {
            let service = table
                .get("offer")
                .and_then(Value::as_str)
                .and_then(|offer| offer.split_once(':'))
                .map(|(service, _)| service);
            let credential = table
                .get("credential")
                .and_then(Value::as_str)
                .unwrap_or("api_key");
            map.insert(
                "api_key".to_owned(),
                Value::String(lend.output_key(account, service, credential)?),
            );
        }
    }
    Ok(settings)
}

/// A provider made from a table.
struct Built {
    provider: Provider,
    /// What keeps its code loaded: dropped after the provider.
    code: Option<Arc<Registry>>,
}

/// One utterance a client has open.
struct Open {
    owner: String,
    utterance: Arc<Object<dyn SpeechUtterance>>,
    last: Instant,
    /// The code the utterance runs in, kept loaded until it ends: dropped after the utterance.
    _code: Option<Arc<Registry>>,
}

/// A list of voices, kept for a while.
struct Kept {
    at: Instant,
    table: Value,
    answer: VoiceList,
}

/// The models an account's key lists for speech, or why it could not be asked, kept for a while.
struct ModelsKept {
    at: Instant,
    answer: Result<Vec<String>, String>,
}

/// The tables the host offers for the Store types whose installed program reads text aloud: each named for its type, with the provider
/// and the settings its library says.
type Offered = Box<dyn Fn(Option<&Stores>) -> Vec<(String, Value)> + Send + Sync>;

pub(super) fn from_stores(stores: Option<&Stores>) -> Vec<(String, Value)> {
    let Some(stores) = stores else {
        return Vec::new();
    };
    stores
        .voice_services()
        .into_iter()
        .filter_map(|(name, provider)| {
            let table = store_table(stores, &name, provider)?;
            Some((name, Value::Object(table.into_map())))
        })
        .collect()
}

/// The table of the Store type `name`'s voice, made of the copy installed now; none when there is none.
pub(super) fn store_table(stores: &Stores, name: &str, provider: String) -> Option<ProviderTable> {
    let settings = stores.voice_settings(name)?;
    Some(ProviderTable {
        provider: Some(provider),
        settings,
        ..ProviderTable::default()
    })
}

/// The utterances the host has open for clients, and the voices it has listed lately.
pub(crate) struct Say {
    open: Mutex<BTreeMap<String, Open>>,
    next: AtomicU64,
    kept: Mutex<BTreeMap<String, Kept>>,
    models: Mutex<BTreeMap<String, ModelsKept>>,
    offered: Offered,
    #[cfg(test)]
    output_services: Mutex<Option<super::speech_accounts::OutputServices>>,
}

impl Default for Say {
    fn default() -> Self {
        Self {
            open: Mutex::default(),
            next: AtomicU64::new(0),
            kept: Mutex::default(),
            models: Mutex::default(),
            offered: Box::new(from_stores),
            #[cfg(test)]
            output_services: Mutex::new(None),
        }
    }
}

impl core::fmt::Debug for Say {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Say").finish_non_exhaustive()
    }
}

/// The providers canoa.cfg defines in any of its layers, as name to its table.
fn tables(files: &Files) -> Result<Map<String, Value>, (i32, String)> {
    Ok(files
        .layered_tables(SECTION)?
        .into_iter()
        .map(|each| (each.name, each.table))
        .collect())
}

impl Say {
    /// The tables offered for Store types, as a test says them.
    #[cfg(test)]
    pub(crate) fn offering(mut self, tables: Vec<(String, Value)>) -> Self {
        self.offered = Box::new(move |_| tables.clone());
        self
    }

    /// Replaces the account speech-output descriptions with `services` for tests.
    #[cfg(test)]
    pub(crate) fn with_output_services(&self, services: super::speech_accounts::OutputServices) {
        *self
            .output_services
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(services);
    }

    /// Holds `models` as what the key of `offer` (`SERVICE:ACCOUNT`) lists, so a test asks no vendor's server.
    #[cfg(test)]
    pub(crate) fn with_account_models(&self, offer: &str, models: &[&str]) {
        self.models
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(
                offer.to_owned(),
                ModelsKept {
                    at: Instant::now(),
                    answer: Ok(models.iter().map(|model| (*model).to_owned()).collect()),
                },
            );
    }

    pub(crate) fn call(
        &self,
        caller: &Caller,
        files: &Files,
        lend: &Lend<'_>,
        stores: Option<&Stores>,
        method: &str,
        params: &Value,
    ) -> Outcome {
        #[cfg(test)]
        if let Some(services) = self
            .output_services
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
        {
            lend.with_output_services(services);
        }
        match method {
            "speech/voices" => allow(caller, Grant::Voice).and_then(|()| {
                let asked: VoicesParams = read(method, params)?;
                self.voices(files, lend, stores, &asked)
            }),
            "speech/say_configure" => allow(caller, Grant::VoiceSetup).and_then(|()| {
                let asked: ConfigureParams = read(method, params)?;
                self.configure(caller, files, lend, &asked)
            }),
            "speech/say" => allow(caller, Grant::Voice).and_then(|()| {
                let asked: SayParams = read(method, params)?;
                self.say(caller, files, lend, stores, &asked)
            }),
            "speech/audio" => allow(caller, Grant::Voice).and_then(|()| {
                let asked: AudioParams = read(method, params)?;
                self.audio(caller, &asked)
            }),
            "speech/stop" => allow(caller, Grant::Voice).and_then(|()| {
                let asked: StopParams = read(method, params)?;
                self.stop(caller, &asked)
            }),
            _ => Err((super::NO_METHOD, "this host has no such method".to_owned())),
        }
    }

    /// Makes every open utterance look `by` older, so a test need not wait out [`IDLE`].
    #[cfg(test)]
    pub(crate) fn age(&self, by: Duration) {
        for open in self.held().values_mut() {
            open.last = open.last.checked_sub(by).unwrap_or(open.last);
        }
    }

    fn held(&self) -> MutexGuard<'_, BTreeMap<String, Open>> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The providers this call may use: the file's tables, and the ones the host offers by itself that the file does not name.
    fn all_tables(
        &self,
        files: &Files,
        lend: &Lend<'_>,
        stores: Option<&Stores>,
    ) -> Result<Map<String, Value>, (i32, String)> {
        let mut all = tables(files)?;
        if !all.contains_key(SYSTEM) && cfg!(any(windows, unix)) {
            let system = ProviderTable {
                provider: Some("speech_say_system".to_owned()),
                ..ProviderTable::default()
            };
            all.insert(SYSTEM.to_owned(), Value::Object(system.into_map()));
        }
        for (name, table) in (self.offered)(stores) {
            all.entry(name).or_insert(table);
        }
        for (name, table) in lend.account_output_tables() {
            all.entry(name).or_insert(table);
        }
        // A table the person turned off is not a provider to choose, whatever the host offers by the same name.
        for each in files.layered_tables_all(SECTION)? {
            if each.off {
                all.remove(&each.name);
            }
        }
        Ok(all)
    }

    /// What one table says, built: its kind and the provider, or why it cannot be. When `with_key` is set and the table names an
    /// `account`, the credential is read from the account's store without writing it to `canoa.cfg`.
    fn built(
        &self,
        files: &Files,
        lend: &Lend<'_>,
        table: &Value,
        with_key: bool,
    ) -> Result<(Resolved, Built), String> {
        let (resolved, origin) = resolve_table(files, table)?;
        let mut settings = settings_of(table, lend, with_key)?;
        if let Some(map) = settings.as_object_mut()
            && !map.contains_key("models")
            && resolved.schema.members().contains("models")
            && let Some(Ok(models)) = self.account_models(lend, table)
            && !models.is_empty()
        {
            map.insert("models".to_owned(), Value::from(models));
        }
        let (mut provider, code) = resolved.build(&settings)?;
        if with_key {
            provider = speech_route::voice(provider, lend.keyed_account(table)?);
        }
        let built = Built {
            provider,
            code: code.or(origin),
        };
        Ok((resolved, built))
    }

    /// The models the account `table` names lists for speech, kept for a while; none for a table that names no account.
    fn account_models(
        &self,
        lend: &Lend<'_>,
        table: &Value,
    ) -> Option<Result<Vec<String>, String>> {
        let account = table.get("account").and_then(Value::as_str)?;
        let (service, _) = table
            .get("offer")
            .and_then(Value::as_str)
            .and_then(|offer| offer.split_once(':'))?;
        let key = format!("{service}:{account}");
        {
            let kept = self.models.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(kept) = kept.get(&key)
                && kept.at.elapsed() < MODELS_KEPT
            {
                return Some(kept.answer.clone());
            }
        }
        let answer = lend.account_speech_models(account, service);
        self.models
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(
                key,
                ModelsKept {
                    at: Instant::now(),
                    answer: answer.clone(),
                },
            );
        Some(answer)
    }

    fn spawner() -> Object<dyn coqui_acp_api::ProcessSpawner> {
        // The host's own spawner starts any program, as it does for every program it runs for the person.
        coqui_acp_harness::LocalSpawner::new().into_object()
    }

    /// `speech/voices`: the kinds this host has, each with the schema and the form its settings are drawn with, and the providers it
    /// offers, each with what it says of itself, where the text goes and the voices it has. A setting that is a secret is never
    /// answered, only that it is set. `provider` asks for one provider, `language` for the voices that speak it.
    fn voices(
        &self,
        files: &Files,
        lend: &Lend<'_>,
        stores: Option<&Stores>,
        params: &VoicesParams,
    ) -> Outcome {
        let only = params.provider.as_deref();
        let language = params.language.as_deref();
        let all = self.all_tables(files, lend, stores)?;
        let turned_off = files.layered_tables_all(SECTION)?;
        if let Some(only) = only
            && !all.contains_key(only)
            && !turned_off.iter().any(|each| each.off && each.name == only)
        {
            return Err((NOT_FOUND, format!("this host has no voice provider {only}")));
        }
        let mut kinds = Vec::new();
        for kind in &KINDS {
            kinds.push(Resolved::native(kind).map_err(|why| (REFUSED, why))?);
        }
        kinds.extend(carried_kinds());
        let in_file = files.layered_tables(SECTION)?;
        let mut listed = Vec::new();
        let off: Vec<_> = turned_off
            .into_iter()
            .filter(|each| each.off)
            .filter(|each| only.is_none_or(|only| only == each.name))
            .collect();
        for (name, table) in &all {
            if only.is_some_and(|only| only != name) {
                continue;
            }
            let held = in_file.iter().find(|each| each.name == *name);
            let mut entry = self.entry(
                files,
                (lend, stores),
                (name, table, held.is_some()),
                language,
                &mut kinds,
            )?;
            entry.layer = held.and_then(|each| each.layer.clone());
            listed.push(entry);
        }
        for each in off {
            // Nothing of a table that is off is built, asked or reached: its row is there to turn it on.
            let mut entry = SayEntry::named(&each.name, each.provider(), false, None);
            entry.layer = each.layer;
            entry.enabled = Some(false);
            listed.push(entry);
        }
        let mut seen = BTreeSet::new();
        let types: Vec<SayType> = kinds
            .iter()
            .filter(|kind| seen.insert(kind.id.clone()))
            .map(|kind| SayType {
                id: kind.id.clone(),
                title: kind.title.clone(),
                description: kind.description.clone(),
                schema: kind.schema.clone(),
                form: kind.form.clone(),
            })
            .collect();
        Ok(reply(&VoicesAnswer {
            types,
            providers: listed,
        }))
    }

    fn entry(
        &self,
        files: &Files,
        (lend, stores): (&Lend<'_>, Option<&Stores>),
        (name, table, written): (&str, &Value, bool),
        language: Option<&str>,
        kinds: &mut Vec<Resolved>,
    ) -> Result<SayEntry, (i32, String)> {
        let mut entry = SayEntry::named(
            name,
            table.get("provider").and_then(Value::as_str),
            !written,
            table.get("account").and_then(Value::as_str),
        );
        let found = resolve_table(files, table);
        if let Ok((resolved, _)) = &found
            && matches!(resolved.how, How::Script { .. })
        {
            // A kind a table's own library or source adds is listed with the host's, so a settings screen can draw it.
            kinds.push(resolved.clone());
        }
        let host = host_keys(table);
        entry.settings = shown(
            found.as_ref().ok().map(|(resolved, _)| &resolved.schema),
            &table_settings(
                &Settings(table.as_object().cloned().unwrap_or_default()),
                |key| ORIGIN_KEYS.contains(&key) || host.contains(&key),
            ),
        );
        let made = match self.built(files, lend, table, false) {
            Ok((_, made)) => made,
            Err(why) => {
                entry.problem = Some(why);
                return Ok(entry);
            }
        };
        let provider = &made.provider;
        let mut endpoints = Vec::new();
        match provider.describe() {
            Ok(info) => {
                endpoints.clone_from(&info.endpoints);
                entry.info = Some(Typed(info));
            }
            Err(error) => {
                entry.problem = Some(error.to_string());
                return Ok(entry);
            }
        }
        if let Some(title) = table.get("title").and_then(Value::as_str)
            && let Some(info) = entry.info.as_mut()
        {
            info.0.title = title.to_owned();
        }
        if let Ok((resolved, _)) = &found
            && resolved.schema.members().contains("models")
            && let Some(Err(why)) = self.account_models(lend, table)
        {
            entry.models_problem = Some(why);
        }
        match self.voices_of(name, table, provider, language, (&endpoints, stores)) {
            Ok(answer) => {
                entry.voices = Some(Typed(answer.voices));
                if !answer.models.is_empty()
                    && let Some(info) = entry.info.as_mut()
                {
                    info.0.models = answer.models;
                }
            }
            Err(why) => {
                entry.voices = Some(Typed(Vec::new()));
                entry.voices_problem = Some(why);
            }
        }
        Ok(entry)
    }

    /// What `provider` has now, `{voices, models}`, from what was listed lately when the table is the same. A provider that declares
    /// `endpoints` reads documents through the host's content registry, and its answer is kept as long as a catalog read through a source is
    /// (`[host.content] ttl`); the others are asked again after a short while.
    fn voices_of(
        &self,
        name: &str,
        table: &Value,
        provider: &Provider,
        language: Option<&str>,
        (endpoints, stores): (&[String], Option<&Stores>),
    ) -> Result<VoiceList, String> {
        let key = format!("{name}\u{0}{}", language.unwrap_or(""));
        let (fetch, kept_for) = match stores {
            Some(stores) => stores.content_host_of(endpoints),
            None => {
                let mut sources = crate::store::sources::Sources::default();
                if let Some(registry) = carried() {
                    let _ = sources.add(None, registry);
                }
                (
                    sources.host_of(endpoints),
                    crate::store::catalog_run::DEFAULT_SOURCE_TTL,
                )
            }
        };
        let kept_for = if endpoints.is_empty() {
            VOICES_KEPT
        } else {
            kept_for
        };
        {
            let kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(kept) = kept.get(&key)
                && kept.table == *table
                && kept.at.elapsed() < kept_for
            {
                return Ok(kept.answer.clone());
            }
        }
        let mut query = VoiceQuery::default();
        query.language = language.map(str::to_owned);
        let list = provider
            .voices(query, Self::spawner(), fetch, &crate::reach::host())
            .map_err(|error| error.to_string())?;
        let answer = list;
        self.kept
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(
                key,
                Kept {
                    at: Instant::now(),
                    table: table.clone(),
                    answer: answer.clone(),
                },
            );
        Ok(answer)
    }

    fn say(
        &self,
        caller: &Caller,
        files: &Files,
        lend: &Lend<'_>,
        stores: Option<&Stores>,
        params: &SayParams,
    ) -> Outcome {
        let name = params.provider.as_str();
        let text = params.text.as_str();
        if text.len() > MAX_TEXT {
            return Err((
                REFUSED,
                format!("a text is at most {MAX_TEXT} bytes; send it in parts"),
            ));
        }
        let all = self.all_tables(files, lend, stores)?;
        let table = all
            .get(name)
            .ok_or_else(|| (NOT_FOUND, format!("this host has no voice provider {name}")))?;
        let (_, made) = self
            .built(files, lend, table, true)
            .map_err(|why| (REFUSED, format!("{name}: {why}")))?;
        let (provider, code) = (&made.provider, made.code.clone());
        let mut request = SayRequest::new(text);
        request.voice.clone_from(&params.voice);
        request.model.clone_from(&params.model);
        request.style.clone_from(&params.style);
        request.language.clone_from(&params.language);
        request.speed = match params.speed {
            None => None,
            Some(speed) if speed.is_finite() && speed > 0.0 => Some(speed),
            Some(_) => return Err(bad("speed is a number above 0, 1 being normal")),
        };
        let owner = caller.owner().to_owned();
        let stale = {
            let mut held = self.held();
            let stale = Self::reap(&mut held);
            if held.len() >= MAX_OPEN
                || held.values().filter(|open| open.owner == owner).count() >= MAX_PER_KEY
            {
                drop(held);
                end_all(stale);
                return Err((REFUSED, "too many utterances are open; stop one".to_owned()));
            }
            stale
        };
        end_all(stale);
        let utterance = provider
            .say(request, Self::spawner(), &crate::reach::host())
            .map_err(|error| (REFUSED, error.to_string()))?;
        let format = utterance
            .format()
            .map_err(|error| (REFUSED, error.to_string()))?;
        let id = format!("say-{}", self.next.fetch_add(1, Ordering::Relaxed) + 1);
        self.held().insert(
            id.clone(),
            Open {
                owner,
                utterance: Arc::new(utterance),
                last: Instant::now(),
                _code: code,
            },
        );
        Ok(reply(&Spoken {
            utterance: id,
            encoding: format.encoding,
            rate: format.rate,
            channels: format.channels,
        }))
    }

    /// Takes the utterances nobody has called for in [`IDLE`] out of `held`.
    fn reap(held: &mut BTreeMap<String, Open>) -> Vec<Open> {
        let stale: Vec<String> = held
            .iter()
            .filter(|(_, open)| open.last.elapsed() > IDLE)
            .map(|(id, _)| id.clone())
            .collect();
        stale.iter().filter_map(|id| held.remove(id)).collect()
    }

    /// The utterance `id` of this caller, its idle clock restarted.
    fn find(&self, caller: &Caller, utterance: &str) -> Result<Found, (i32, String)> {
        let id = utterance;
        let mut held = self.held();
        match held.get_mut(id) {
            Some(open) if caller.reaches(&open.owner) => {
                open.last = Instant::now();
                Ok((id.to_owned(), Arc::clone(&open.utterance)))
            }
            _ => Err((NOT_FOUND, "this host has no such utterance".to_owned())),
        }
    }

    /// `speech/audio`: the next audio of the utterance, base64, waiting up to `wait_ms` for some; `done` once it is over, and
    /// `error` when it ended in a failure, after the audio it made.
    fn audio(&self, caller: &Caller, params: &AudioParams) -> Outcome {
        let (id, utterance) = self.find(caller, &params.utterance)?;
        let wait = params.wait_ms.unwrap_or(DEFAULT_WAIT_MS).min(MAX_WAIT_MS);
        let limit = usize::try_from(
            params
                .max_bytes
                .unwrap_or(DEFAULT_CHUNK as u64)
                .min(MAX_CHUNK as u64),
        )
        .unwrap_or(DEFAULT_CHUNK)
        .max(1);
        let mut audio = Vec::new();
        let mut chunk = vec![0_u8; limit.min(16 * 1024)];
        let (mut done, mut failure) = (false, None);
        let mut waiting = wait;
        while audio.len() < limit {
            let room = chunk.len().min(limit - audio.len());
            match utterance.read(&mut chunk[..room], waiting) {
                Ok(0) => {
                    done = true;
                    break;
                }
                Ok(READ_TIMED_OUT) => break,
                Ok(count) => {
                    let count = usize::try_from(count).unwrap_or(0).min(room);
                    audio.extend_from_slice(&chunk[..count]);
                    // What is there already is taken; what is not is not waited for again.
                    waiting = 0;
                }
                Err(error) => {
                    done = true;
                    failure = Some(error.to_string());
                    break;
                }
            }
        }
        if done {
            self.held().remove(&id);
            let _ = utterance.stop();
        }
        Ok(reply(&Chunk {
            audio: data_encoding::BASE64.encode(&audio),
            done,
            error: failure,
        }))
    }

    fn stop(&self, caller: &Caller, params: &StopParams) -> Outcome {
        let (id, utterance) = self.find(caller, &params.utterance)?;
        self.held().remove(&id);
        let _ = utterance.stop();
        Ok(reply(&Stopped {}))
    }

    /// `speech/say_configure`: writes (or, with `remove`, takes out) the `[say.NAME]` table. Settings the kind's schema does not name
    /// are refused. A secret sent as the placeholder keeps what the table had, text replaces it, and one left out or empty is taken out.
    fn configure(
        &self,
        caller: &Caller,
        files: &Files,
        lend: &Lend<'_>,
        params: &ConfigureParams,
    ) -> Outcome {
        let name = params.name.as_str();
        if !valid_name(name) {
            return Err(bad(
                "a name is letters, digits, - and _, at most 40 characters",
            ));
        }
        if params.enabled == Some(true) {
            files.turn_on_table(SECTION, name)?;
            self.kept
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clear();
            return Ok(reply(&Enabled {
                name: name.to_owned(),
                enabled: true,
            }));
        }
        if params.remove == Some(true) {
            files.remove_table(SECTION, name)?;
            self.kept
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clear();
            return Ok(reply(&Removed {
                name: name.to_owned(),
                removed: true,
            }));
        }
        let id = params
            .provider
            .as_deref()
            .ok_or_else(|| bad("provider is needed"))?;
        // A provider of a table that names a library or a source of its own is found in that registry, so editing its settings keeps it.
        let existing = tables(files)?
            .get(name)
            .filter(|table| table.get("provider").and_then(Value::as_str) == Some(id))
            .cloned()
            .unwrap_or(Value::Null);
        let origin = speech_scripts::registry_of(&existing, base_of(files), files.config_store())
            .map_err(|why| (REFUSED, why))?;
        let kind = resolve(id, origin.as_ref()).map_err(|why| (NOT_FOUND, why))?;
        let settings = Settings::given(params.settings.as_ref())?;
        let members = kind.schema.members();
        if let Some(unknown) = settings.keys().find(|key| !members.contains(*key)) {
            return Err(bad(&format!("{unknown} is not a setting of {id}")));
        }
        // A form the settings cannot be read from is a bad parameter, which the update's own refusals are not.
        let mut unreadable = None;
        let updated = files.hidden_update(SECTION, |current| {
            let mut map = current.as_object().cloned().unwrap_or_default();
            let before = map.get(name).cloned().unwrap_or(Value::Null);
            let same = before.get("provider").and_then(Value::as_str) == Some(id);
            if !same
                && !before.is_null()
                && let Some(member) = settings.iter().find_map(|(member, value)| {
                    (value == canoa::settings_section::SECRET_PLACEHOLDER).then_some(member)
                })
            {
                let why = canoa::destination::refusal(member, "provider").wire();
                unreadable = Some(why.clone());
                return Err(why);
            }
            let stored = if same {
                table_settings(
                    &Settings(before.as_object().cloned().unwrap_or_default()),
                    |key| ORIGIN_KEYS.contains(&key) || host_keys(&before).contains(&key),
                )
            } else {
                Settings::default()
            };
            let mut table = ProviderTable {
                provider: Some(id.to_owned()),
                ..ProviderTable::default()
            }
            .into_map();
            match written(caller.keep_rule(), &kind.schema, &settings, &stored) {
                Ok(kept) => table.extend(kept.0),
                Err(why) => {
                    unreadable = Some(why.clone());
                    return Err(why);
                }
            }
            if same {
                // Where its code comes from stays when its settings are edited.
                for key in ORIGIN_KEYS {
                    if let Some(kept) = before.get(key) {
                        table.insert(key.to_owned(), kept.clone());
                    }
                }
            }
            let table = Value::Object(table);
            if caller.keep_rule() == canoa::destination::Keep::Settings
                && let Err(why) = canoa::destination::check_named(&before, &table)
            {
                unreadable = Some(why.wire());
                return Err(why.wire());
            }
            self.built(files, lend, &table, false)
                .map_err(|why| format!("those settings cannot be used: {why}"))?;
            map.insert(name.to_owned(), table);
            Ok(Value::Object(map))
        });
        if let Some(why) = unreadable {
            return Err(bad(&why));
        }
        updated?;
        self.kept
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
        Ok(reply(&Saved {
            name: name.to_owned(),
            provider: id.to_owned(),
            saved: true,
        }))
    }
}

fn end_all(stale: Vec<Open>) {
    for open in stale {
        let _ = open.utterance.stop();
    }
}
