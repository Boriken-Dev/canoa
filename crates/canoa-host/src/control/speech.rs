//! `speech/*`: speech providers the host runs for a client that captures audio but cannot recognize it, which is every page and
//! every platform without a service of its own. A provider is a `[speech.NAME]` table of canoa.cfg, naming one of the kinds this
//! host has (`provider = "speech_endpoint"`, or `"speech_command"`, which ships in the host as a script) and its settings, checked
//! against that kind's schema. A table that names a `library` or a `source` takes its provider from that registry instead.
//!
//! The tables are read when a method is called, so a change in the file takes effect at once. They are not a section `config/set`
//! edits: a table names a program to run or an address audio goes to, and may hold a key, so `speech/configure` writes them under
//! its own grant and no read ever answers a key.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "clocks and locks are std's"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use canoa::speech::builtin::{EndpointSettings, EndpointSpeech};
use canoa::speech::{
    AudioFormat, OpenRequest, PCM_S16LE, SpeechInfo, SpeechProvider, SpeechSession, VoiceProfile,
};
use coqui_acp_api::ProcessSpawner as _;
use coqui_acp_api::guatiao::library::{Object, Registry};
use coqui_acp_api::guatiao::{Alloc, FromValue, Value as Given};
use serde::Serialize;
use serde_json::{Map, Value};

use super::files::Files;
use super::params::{read, reply};
use super::speech_accounts::SpeechModel;
use super::speech_offers::{self, HOST_KEYS, Lend};
use super::typed_wire::{Settings, Typed};
use super::{Caller, Grant, NOT_FOUND, REFUSED, allow, bad, speech_route};
use crate::speech_scripts;

type Outcome = Result<Value, (i32, String)>;

/// A recording's id and the session it runs.
type Found = (String, Arc<Object<dyn SpeechSession>>);

/// The table of canoa.cfg the providers are in.
const SECTION: &str = "speech";

/// The most audio one `speech/push` carries, in bytes before base64: about half a minute of 16 kHz mono, far more than a page
/// sends at once.
pub const MAX_CHUNK: usize = 1024 * 1024;
/// The recordings one key may have open at once.
pub const MAX_PER_KEY: usize = 4;
/// The recordings open at once, whoever opened them.
pub const MAX_OPEN: usize = 16;
/// How long a recording may go with no call before the host ends it, so a page that closed leaves no program running.
pub const IDLE: Duration = Duration::from_secs(120);
/// The longest name of a provider.
const MAX_NAME: usize = 40;

/// What `speech/open` takes.
#[derive(FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct OpenParams {
    /// The provider, a `[speech.NAME]` table.
    provider: String,
    /// The model to run, for a provider that has a `model` setting.
    model: Option<String>,
    /// The audio's encoding; 16-bit little-endian PCM when absent.
    encoding: Option<String>,
    /// Samples a second, 16000 when absent.
    rate: Option<u32>,
    /// How many channels, 1 when absent.
    channels: Option<u8>,
    /// The language spoken, as a BCP 47 tag.
    language: Option<String>,
    /// Words and names likely to be said.
    vocabulary: Option<Vec<String>>,
    /// What the person says of their own voice.
    profile: Option<VoiceProfile>,
}

/// What `speech/push` takes.
#[derive(FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct PushParams {
    /// A chunk of the audio, base64.
    audio: String,
}

/// What `speech/finish` and `speech/cancel` take.
#[derive(FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct SessionParams {
    /// The recording `speech/open` answered.
    session: String,
}

/// What `speech/configure` takes.
#[derive(FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct ConfigureParams {
    /// The name of the `[speech.NAME]` table.
    name: String,
    /// Takes the table out.
    remove: Option<bool>,
    /// `true` turns on a table the person's file turned off: its `enabled = false` is taken out and nothing else is written.
    enabled: Option<bool>,
    /// The kind of provider the table is for.
    provider: Option<String>,
    /// The provider's own settings, which its schema names.
    settings: Option<BTreeMap<String, Given>>,
}

/// One kind of provider of `speech/providers`, with the schema and form its settings are drawn with: the kind's own description,
/// which the settings screen draws.
#[derive(Debug, Serialize)]
struct KindRow {
    id: String,
    title: String,
    description: String,
    schema: Doc,
    form: Form,
}

/// One provider of `speech/providers`: the table that names it and what the provider says of itself.
#[derive(Debug, Serialize)]
struct ProviderRow {
    name: String,
    provider: Option<String>,
    models: Vec<SpeechModel>,
    offer: Option<String>,
    account: Option<String>,
    account_kind: Option<String>,
    /// The table's settings, a secret that is set answered as the placeholder.
    settings: Settings,
    /// What the provider describes itself with; absent while it cannot be asked.
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    info: Option<Typed<SpeechInfo>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    problem: Option<String>,
    /// What the layer that gives the table is called, when it is not the person's own canoa.cfg: a save writes a table of the same
    /// name to the person's own, which replaces it, and a removal turns it off there.
    #[serde(skip_serializing_if = "Option::is_none")]
    layer: Option<String>,
    /// `false` when the person's own file turns the table of another layer off: the row is listed so it can be turned on, and
    /// nothing of it is started or reached.
    #[serde(skip_serializing_if = "Option::is_none")]
    enabled: Option<bool>,
}

/// `speech/providers`.
#[derive(Debug, Serialize)]
struct ProvidersAnswer {
    types: Vec<KindRow>,
    providers: Vec<ProviderRow>,
}

/// `speech/open`.
#[derive(Debug, Serialize)]
struct Opened {
    session: String,
    partials: bool,
}

/// `speech/push`.
#[derive(Debug, Serialize)]
struct Heard {
    partial: Option<String>,
}

/// `speech/finish`.
#[derive(Debug, Serialize)]
struct Finished {
    text: String,
    /// What else the provider knows, a map of text keys to values it chooses.
    front_matter: Typed<Given>,
}

/// `speech/cancel`.
#[derive(Debug, Serialize)]
struct Cancelled {}

/// `speech/configure` that took a table out.
#[derive(Debug, Serialize)]
struct Removed {
    name: String,
    removed: bool,
}

/// `speech/configure` that turned a table on.
#[derive(Debug, Serialize)]
struct Enabled {
    name: String,
    enabled: bool,
}

/// `speech/configure` that wrote a table.
#[derive(Debug, Serialize)]
struct Saved {
    name: String,
    provider: String,
    saved: bool,
}

/// One kind of provider this host has.
struct Kind {
    id: &'static str,
    title: &'static str,
    description: &'static str,
    /// Builds one from its settings, as canoa.cfg holds them.
    build: fn(&Value) -> Result<Arc<dyn SpeechProvider>, String>,
    schema: fn() -> Result<Doc, String>,
    form: fn() -> Result<Form, String>,
}

fn kind_of<S, P>(settings: &Value) -> Result<Arc<dyn SpeechProvider>, String>
where
    S: FromValue,
    P: SpeechProvider + From<S> + 'static,
{
    let value = guatiao_serde::adapt::to_value_in(settings, Alloc::rust())
        .map_err(|_| "the settings cannot be read".to_owned())?;
    let settings = S::from_value(&value).map_err(|error| error.to_string())?;
    Ok(Arc::new(P::from(settings)))
}

pub(super) use crate::forms::{Doc, Form, form_of, schema_of};

const KINDS: [Kind; 1] = [Kind {
    id: "speech_endpoint",
    title: "Endpoint",
    description: "Sends the audio to a speech-to-text address and model you name",
    build: kind_of::<EndpointSettings, EndpointSpeech>,
    schema: schema_of::<EndpointSettings>,
    form: form_of::<EndpointSettings>,
}];

fn kind(id: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|kind| kind.id == id)
}

/// One kind of provider a table may name, wherever its code is: the host's own, a script that ships in it, or a registry the table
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

/// A provider built, and the registry that has to stay loaded while it or what it opens is used.
type Made = (Arc<dyn SpeechProvider>, Option<Arc<Registry>>);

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
        speech_scripts::described::<dyn SpeechProvider>(registry)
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
    fn build(&self, settings: &Value) -> Result<Made, String> {
        match &self.how {
            How::Native(kind) => Ok(((kind.build)(settings)?, None)),
            How::Script { registry, key } => {
                let offer = registry
                    .offer::<dyn SpeechProvider>(key)
                    .ok_or_else(|| format!("the provider {} is gone", self.id))?
                    .map_err(|_| format!("{} is not a speech provider", self.id))?;
                let provider: Arc<dyn SpeechProvider> = if offer.builds_instances() {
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
/// else one the host carries, else one of the scripts that ship in it.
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
    speech_scripts::bundled()
        .map(|registry| Resolved::scripted(&registry))
        .unwrap_or_default()
        .into_iter()
        .chain(carried_kinds())
        .find(|each| each.id == id)
        .ok_or_else(|| format!("this host has no provider {id}"))
}

/// The kinds of speech-to-text provider the libraries this build carries offer (whisper.cpp's, which runs inside the host).
fn carried_kinds() -> Vec<Resolved> {
    super::say::carried().map_or_else(Vec::new, |registry| Resolved::scripted(&registry))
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
/// A provider made from a table the way `speech/open` makes one: the account it names lends its key, the Store service it names
/// its address, and `base` is the folder its relative paths are taken from. What the `assist` service builds a recognizer from.
///
/// # Errors
///
/// Why the table cannot make one, in words for the person.
pub(super) fn lent(base: &std::path::Path, table: &Value, lend: &Lend<'_>) -> Result<Made, String> {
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
    let made = make(resolved, origin, table, lend, true)?;
    Ok((made.provider, made.code))
}

/// One recording a client has open.
struct Open {
    owner: String,
    session: Arc<Object<dyn SpeechSession>>,
    last: Instant,
    /// The code the session runs in, kept loaded until it ends: dropped after the session.
    _code: Option<Arc<Registry>>,
}

/// The recordings the host has open for clients.
#[derive(Default)]
pub(crate) struct Speech {
    open: Mutex<BTreeMap<String, Open>>,
    next: AtomicU64,
}

impl core::fmt::Debug for Speech {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Speech").finish_non_exhaustive()
    }
}

pub(super) fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// The settings of a table: its members that are neither the kind's name nor one of the host's `own` keys.
pub(super) fn table_settings(table: &Settings, own: impl Fn(&str) -> bool) -> Settings {
    Settings(
        table
            .iter()
            .filter(|(key, _)| *key != "provider" && !own(key))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
    )
}

/// `settings` as an answer holds them: each secret the kind's schema marks is the placeholder. A table whose kind cannot be found
/// has no schema to say which are secrets, so none of its settings is answered.
pub(super) fn shown(schema: Option<&Doc>, settings: &Settings) -> Settings {
    schema
        .and_then(|schema| schema.redact(settings).ok())
        .unwrap_or_default()
        .into()
}

/// The settings a save writes: `submitted` with each placeholder replaced by what `stored` holds, and a secret that is null or
/// empty left out.
pub(super) fn written(
    rule: canoa::destination::Keep,
    schema: &Doc,
    submitted: &Settings,
    stored: &Settings,
) -> Result<Settings, String> {
    schema
        .check_kept(rule, submitted, stored)
        .map_err(|why| why.wire())?;
    let mut kept = schema.unredact(submitted, stored)?;
    let secrets = schema.secrets();
    kept.retain(|key, value| {
        !(secrets.contains(key) && (value.is_null() || value.as_str().is_some_and(str::is_empty)))
    });
    Ok(Settings(kept))
}

/// The providers canoa.cfg defines in any of its layers, as name to its table.
fn tables(files: &Files) -> Result<Map<String, Value>, (i32, String)> {
    Ok(files
        .layered_tables(SECTION)?
        .into_iter()
        .map(|each| (each.name, each.table))
        .collect())
}

/// What one table says, built: its kind and the provider, or why it cannot be. With `with_key`, the key of the account the table
/// names is read and given to the provider; without it the account is only checked, which is all a listing needs.
fn built(files: &Files, table: &Value, lend: &Lend<'_>, with_key: bool) -> Result<Built, String> {
    let (resolved, origin) = resolve_table(files, table)?;
    make(resolved, origin, table, lend, with_key)
}

/// `built`, for a kind already resolved.
fn make(
    resolved: Resolved,
    origin: Option<Arc<Registry>>,
    table: &Value,
    lend: &Lend<'_>,
    with_key: bool,
) -> Result<Built, String> {
    let settings = lend.settings(table, with_key)?;
    let (mut provider, code) = resolved.build(&settings)?;
    if with_key {
        provider = speech_route::recognizer(provider, lend.keyed_account(table)?);
    }
    Ok(Built {
        provider,
        code: code.or(origin),
    })
}

/// A provider made from a table.
struct Built {
    provider: Arc<dyn SpeechProvider>,
    /// What keeps its code loaded: dropped after the provider.
    code: Option<Arc<Registry>>,
}

impl Speech {
    pub(crate) fn call(
        &self,
        caller: &Caller,
        files: &Files,
        lend: &Lend<'_>,
        method: &str,
        params: &Value,
    ) -> Outcome {
        match method {
            "speech/providers" => allow(caller, Grant::Voice).and_then(|()| providers(files, lend)),
            "speech/configure" => allow(caller, Grant::VoiceSetup)
                .and_then(|()| configure(caller, files, lend, params)),
            "speech/open" => {
                allow(caller, Grant::Voice).and_then(|()| self.open(caller, files, lend, params))
            }
            "speech/push" => allow(caller, Grant::Voice).and_then(|()| self.push(caller, params)),
            "speech/finish" => {
                allow(caller, Grant::Voice).and_then(|()| self.finish(caller, params))
            }
            "speech/cancel" => {
                allow(caller, Grant::Voice).and_then(|()| self.cancel(caller, params))
            }
            _ => Err((super::NO_METHOD, "this host has no such method".to_owned())),
        }
    }

    /// Makes every open recording look `by` older, so a test need not wait out [`IDLE`].
    #[cfg(test)]
    pub(crate) fn age(&self, by: Duration) {
        for open in self.held().values_mut() {
            open.last = open.last.checked_sub(by).unwrap_or(open.last);
        }
    }

    fn held(&self) -> MutexGuard<'_, BTreeMap<String, Open>> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Ends the recordings nobody has called for in [`IDLE`], and answers the rest, so a closed page leaves nothing running.
    fn reap(held: &mut BTreeMap<String, Open>) -> Vec<Open> {
        let stale: Vec<String> = held
            .iter()
            .filter(|(_, open)| open.last.elapsed() > IDLE)
            .map(|(id, _)| id.clone())
            .collect();
        stale.iter().filter_map(|id| held.remove(id)).collect()
    }

    fn open(&self, caller: &Caller, files: &Files, lend: &Lend<'_>, params: &Value) -> Outcome {
        let asked: OpenParams = read("speech/open", params)?;
        let name = asked.provider.as_str();
        let tables = tables(files)?;
        let table = tables.get(name).ok_or_else(|| {
            let off = files
                .layered_tables_all(SECTION)
                .is_ok_and(|all| all.iter().any(|each| each.name == name && each.off));
            (
                NOT_FOUND,
                if off {
                    format!("the speech provider {name} is turned off")
                } else {
                    format!("this host has no speech provider {name}")
                },
            )
        })?;
        let table = &speech_offers::with_model(table, asked.model.as_deref())?;
        let made =
            built(files, table, lend, true).map_err(|why| (REFUSED, format!("{name}: {why}")))?;
        let (provider, code) = (&made.provider, made.code.clone());
        let request = request_of(&asked)?;
        let owner = caller.owner().to_owned();
        let stale = {
            let mut held = self.held();
            let stale = Self::reap(&mut held);
            if held.len() >= MAX_OPEN
                || held.values().filter(|open| open.owner == owner).count() >= MAX_PER_KEY
            {
                drop(held);
                end_all(stale);
                return Err((
                    REFUSED,
                    "too many recordings are open; finish one".to_owned(),
                ));
            }
            stale
        };
        end_all(stale);
        let info = provider
            .describe()
            .map_err(|error| (REFUSED, error.to_string()))?;
        // The host's own spawner starts any program, as it does for every program it runs for the person.
        let spawner = coqui_acp_harness::LocalSpawner::new().into_object();
        let session = provider
            .open(request, spawner, &crate::reach::host())
            .map_err(|error| (REFUSED, error.to_string()))?;
        let id = format!("sp-{}", self.next.fetch_add(1, Ordering::Relaxed) + 1);
        self.held().insert(
            id.clone(),
            Open {
                owner,
                session: Arc::new(session),
                last: Instant::now(),
                _code: code,
            },
        );
        Ok(reply(&Opened {
            session: id,
            partials: info.partials,
        }))
    }

    /// The recording `id` of this caller, its idle clock restarted.
    fn find(&self, caller: &Caller, params: &Value) -> Result<Found, (i32, String)> {
        let asked: SessionParams = read("speech/*", params)?;
        let id = asked.session.as_str();
        let mut held = self.held();
        match held.get_mut(id) {
            Some(open) if caller.reaches(&open.owner) => {
                open.last = Instant::now();
                Ok((id.to_owned(), Arc::clone(&open.session)))
            }
            _ => Err((NOT_FOUND, "this host has no such recording".to_owned())),
        }
    }

    fn push(&self, caller: &Caller, params: &Value) -> Outcome {
        let asked: PushParams = read("speech/push", params)?;
        let (id, session) = self.find(caller, params)?;
        let audio = data_encoding::BASE64
            .decode(asked.audio.as_bytes())
            .map_err(|_| bad("audio is base64"))?;
        if audio.len() > MAX_CHUNK {
            return Err((
                REFUSED,
                format!("a chunk of audio is at most {MAX_CHUNK} bytes; send it in parts"),
            ));
        }
        // The call returns when the provider has taken the chunk; no lock is held meanwhile.
        match session.push(&audio) {
            Ok(heard) => Ok(reply(&Heard {
                partial: heard.partial,
            })),
            Err(error) => {
                // A recording that failed is over: nothing more is started or kept for it.
                self.held().remove(&id);
                let _ = session.cancel();
                Err((REFUSED, error.to_string()))
            }
        }
    }

    fn finish(&self, caller: &Caller, params: &Value) -> Outcome {
        let (id, session) = self.find(caller, params)?;
        self.held().remove(&id);
        let transcript = session
            .finish()
            .map_err(|error| (REFUSED, error.to_string()))?;
        Ok(reply(&Finished {
            text: transcript.text,
            front_matter: Typed(transcript.front_matter),
        }))
    }

    fn cancel(&self, caller: &Caller, params: &Value) -> Outcome {
        let (id, session) = self.find(caller, params)?;
        self.held().remove(&id);
        let _ = session.cancel();
        Ok(reply(&Cancelled {}))
    }
}

fn end_all(stale: Vec<Open>) {
    for open in stale {
        let _ = open.session.cancel();
    }
}

/// What a recording opens with, from `speech/open`'s parameters: the audio's format, then the person's own hints.
fn request_of(asked: &OpenParams) -> Result<OpenRequest, (i32, String)> {
    let rate = match asked.rate {
        None => 16_000,
        Some(rate) if rate > 0 => rate,
        Some(_) => return Err(bad("rate is samples a second")),
    };
    let channels = match asked.channels {
        None => 1,
        Some(channels) if channels > 0 => channels,
        Some(_) => return Err(bad("channels is a number from 1")),
    };
    let mut format = AudioFormat::new(asked.encoding.as_deref().unwrap_or(PCM_S16LE), rate);
    format.channels = channels;
    let mut request = OpenRequest::new(format);
    request.hints.language.clone_from(&asked.language);
    request.hints.vocabulary = asked.vocabulary.clone().unwrap_or_default();
    request.hints.profile.clone_from(&asked.profile);
    Ok(request)
}

/// `speech/providers`: the kinds this host has, each with the schema and the form its settings are drawn with, and the providers
/// canoa.cfg defines, each with what it says of itself. A setting that is a secret is never answered, only that it is set.
fn providers(files: &Files, lend: &Lend<'_>) -> Outcome {
    let mut kinds: Vec<Resolved> = match speech_scripts::bundled() {
        Ok(registry) => Resolved::scripted(&registry),
        Err(why) => {
            tracing::warn!(
                "the speech providers that ship in the host as scripts are not offered: {why}"
            );
            Vec::new()
        }
    };
    for kind in &KINDS {
        kinds.push(Resolved::native(kind).map_err(|why| (REFUSED, why))?);
    }
    kinds.extend(carried_kinds());
    let mut listed = Vec::new();
    for crate::assist::voice_tables::Merged {
        name,
        table,
        layer,
        off,
    } in files.layered_tables_all(SECTION)?
    {
        let mut entry = ProviderRow {
            layer,
            enabled: off.then_some(false),
            provider: table
                .get("provider")
                .and_then(Value::as_str)
                .map(str::to_owned),
            name,
            models: Vec::new(),
            offer: None,
            account: None,
            account_kind: None,
            settings: Settings::default(),
            info: None,
            problem: None,
        };
        if off {
            // Nothing of a table that is off is built, asked or reached: its row is there to turn it on.
            listed.push(entry);
            continue;
        }
        let found = resolve_table(files, &table);
        let settings = table_settings(
            &Settings(table.as_object().cloned().unwrap_or_default()),
            |key| HOST_KEYS.contains(&key),
        );
        entry.models = lend.models_at(
            &settings,
            table
                .get(speech_offers::ACCOUNT_KEY)
                .and_then(Value::as_str),
        );
        let text_of = |key: &str| table.get(key).and_then(Value::as_str).map(str::to_owned);
        entry.offer = text_of(speech_offers::OFFER_KEY);
        entry.account = text_of(speech_offers::ACCOUNT_KEY);
        entry.account_kind = table
            .get(speech_offers::ACCOUNT_KEY)
            .and_then(Value::as_str)
            .and_then(|account| lend.account_kind(account));
        entry.settings = shown(
            found.as_ref().ok().map(|(resolved, _)| &resolved.schema),
            &settings,
        );
        let made = found.and_then(|(resolved, origin)| {
            // A kind a table's own library or source adds is listed with the host's, so a settings screen can draw it.
            if table.get("library").is_some() || table.get("source").is_some() {
                kinds.push(resolved.clone());
            }
            make(resolved, origin, &table, lend, false)
        });
        match made.map(|built| built.provider) {
            Ok(provider) => match provider.describe() {
                Ok(info) => {
                    entry.info = Some(Typed(info));
                    entry.problem = lend.missing(&table);
                }
                Err(error) => entry.problem = Some(error.to_string()),
            },
            Err(why) => entry.problem = Some(why),
        }
        listed.push(entry);
    }
    let mut seen = BTreeSet::new();
    let types: Vec<KindRow> = kinds
        .iter()
        .filter(|kind| seen.insert(kind.id.clone()))
        .map(|kind| KindRow {
            id: kind.id.clone(),
            title: kind.title.clone(),
            description: kind.description.clone(),
            schema: kind.schema.clone(),
            form: kind.form.clone(),
        })
        .collect();
    Ok(reply(&ProvidersAnswer {
        types,
        providers: listed,
    }))
}

/// `speech/configure`: writes (or, with `remove`, takes out) the `[speech.NAME]` table. Settings the kind's schema does not name
/// are refused. A secret sent as the placeholder keeps what the table had, text replaces it, and one left out or empty is taken out.
fn configure(caller: &Caller, files: &Files, lend: &Lend<'_>, params: &Value) -> Outcome {
    let asked: ConfigureParams = read("speech/configure", params)?;
    let name = asked.name.as_str();
    if !valid_name(name) {
        return Err(bad(
            "a name is letters, digits, - and _, at most 40 characters",
        ));
    }
    if asked.enabled == Some(true) {
        files.turn_on_table(SECTION, name)?;
        return Ok(reply(&Enabled {
            name: name.to_owned(),
            enabled: true,
        }));
    }
    if asked.remove == Some(true) {
        files.remove_table(SECTION, name)?;
        return Ok(reply(&Removed {
            name: name.to_owned(),
            removed: true,
        }));
    }
    let id = asked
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
    let settings = Settings::given(asked.settings.as_ref())?;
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
                |key| HOST_KEYS.contains(&key),
            )
        } else {
            Settings::default()
        };
        let mut table = Map::new();
        table.insert("provider".to_owned(), Value::from(id));
        match written(caller.keep_rule(), &kind.schema, &settings, &stored) {
            Ok(kept) => table.extend(kept.0),
            Err(why) => {
                unreadable = Some(why.clone());
                return Err(why);
            }
        }
        if same {
            // A provider made from an offer stays that offer's when its settings are edited, with the account or service it calls.
            for key in HOST_KEYS {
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
        built(files, &table, lend, false)
            .map_err(|why| format!("those settings cannot be used: {why}"))?;
        map.insert(name.to_owned(), table);
        Ok(Value::Object(map))
    });
    if let Some(why) = unreadable {
        return Err(bad(&why));
    }
    updated?;
    Ok(reply(&Saved {
        name: name.to_owned(),
        provider: id.to_owned(),
        saved: true,
    }))
}
