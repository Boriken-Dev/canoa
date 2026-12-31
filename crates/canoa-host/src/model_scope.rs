//! Keeps the model a session offers, and the model a client sets, within what the account the connection runs on lists.
//!
//! A harness advertises the models it knows by its own names (aliases such as `sonnet`), and an account routes only what its
//! provider lists. This layer keeps the model choices of the session's `configOptions` (in a session's answer and in an update)
//! to what the account lists, with the listing's labels, and answers a request that sets a model the account does not list with a
//! refusal before any prompt is sent.
//!
//! A choice of the agent is kept when it stands for a listed model, and its value is never changed: the agent is sent what it
//! offered. Its value or resolved id can match the listed id or the id the listing says that one resolves to, including when
//! the two are the same once a trailing `[...]` (a context size) and a trailing `-` and eight digits (a date) are left off each.
//! An agent that lists a model once for each effort (`name-low`, `name-high`) and offers it once, with the effort an option of its
//! own, says so through its vendor's reading of an id: `name` stands for each of them.
//! A session that names no model starts on the agent's own choice of one; when the listing says which model such a session runs
//! as, that choice stands for it and stays in the option for the life of the connection. No model is named here.
//!
//! The model in use is never taken from under a session: when the agent starts on one that is not listed it stays in the option,
//! marked as one the account does not list. An account whose listing cannot be read, is empty or is not offered scopes nothing and
//! refuses nothing; the first option the session shows says so.
//!
//! The listing is asked when the first request that opens a session goes to the agent, beside the agent's own work, and the first
//! option the agent shows waits for it no longer than [`ANSWER_WAIT`]. A connection that opens no session asks nothing. What the
//! account lists is kept by whoever asks (`options.rs`), so the next connection on it is answered without asking.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a channel's timeout is a std duration"
)]

use core::sync::atomic::{AtomicBool, Ordering};
use core::time::Duration;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, OnceLock, PoisonError, mpsc};
use std::thread::Scope;

use coqui_transport::{Channel, Failure};
use serde::{Deserialize, Serialize};

/// JSON-RPC's "invalid params".
const INVALID_PARAMS: i64 = -32602;

/// ACP option metadata for the model id an agent's alias resolves to.
#[cfg(test)]
const RESOLVED_MODEL_META_KEY: &str = "dev.boriken.coqui.acp/resolved_model";

/// The longest the first model option of a session waits for the account's listing once the agent's own answer is there: the
/// listing was asked when the session was requested, so this is what is left of it after the agent's own start.
pub(crate) const ANSWER_WAIT: Duration = Duration::from_secs(3);

/// One model an account lists.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Listed {
    /// Whether the listing says it is the one a session that names none runs as.
    default: bool,
    /// The id the listing gives it, which is the agent's own name for it where the account's provider lists the agent's names.
    id: String,
    /// The id the listing says `id` resolves to, when it says.
    resolved: Option<String>,
    /// The listing's label for it.
    label: Option<String>,
    /// The model `id` names without its effort, when the agent's vendor reads one in it.
    without_effort: Option<String>,
}

/// `value` without one trailing `[...]` and then one trailing `-` and eight digits.
fn stem(value: &str) -> &str {
    let value = value
        .strip_suffix(']')
        .and_then(|inner| inner.rsplit_once('['))
        .map_or(value, |(head, _)| head);
    match value.rsplit_once('-') {
        Some((head, date)) if date.len() == 8 && date.bytes().all(|byte| byte.is_ascii_digit()) => {
            head
        }
        _ => value,
    }
}

impl Listed {
    /// Whether the agent's `value` is this model: its id, its resolution, or either without a context size and a date, or its id
    /// without the effort.
    fn is(&self, value: &str) -> bool {
        let wanted = stem(value);
        [
            Some(self.id.as_str()),
            self.resolved.as_deref(),
            self.without_effort.as_deref(),
        ]
        .into_iter()
        .flatten()
        .any(|each| each == value || stem(each) == wanted)
    }
}

/// What an account's catalog lets a session use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Catalog {
    /// The models the account lists for chat, in the listing's order.
    models: Vec<Listed>,
    /// How the account is named in a refusal.
    who: String,
}

/// What asking an account for its catalog came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Asked {
    /// There is no account to ask: the session's own options stand, and nothing is said.
    Unscoped,
    /// The account's provider could not list its models, lists none or does not list them before a session; the person is told
    /// why once, and the session's own options stand.
    Unread { who: String, why: String },
    /// The models the account lists.
    Listed(Catalog),
}

impl Catalog {
    /// What a lookup of the account `who` comes to: [`Catalog::of`] its listing, but for an old list, which cannot show that a model
    /// is absent and so scopes and refuses nothing.
    pub(crate) fn looked_up(
        who: String,
        looked: &crate::options::LookedUp,
        agent: Option<&str>,
    ) -> Asked {
        match &looked.stale_because {
            Some(why) => Asked::Unread {
                who,
                why: format!(
                    "{why}; the list read {} min ago is not applied",
                    looked.age_seconds.unwrap_or_default() / 60
                ),
            },
            None => Self::of(who, &looked.listing, agent),
        }
    }

    /// What `listing` offers of the account `who` (named in a refusal and in what is said): the models it lists for chat, or why
    /// it scopes nothing. `agent` is the registry id of the agent whose vendor reads the ids.
    pub(crate) fn of(
        who: String,
        listing: &coqui_acp_api::ModelListing,
        agent: Option<&str>,
    ) -> Asked {
        if !listing.known {
            let why = listing
                .unknown_because
                .clone()
                .unwrap_or_else(|| "its provider lists no models before a session".to_owned());
            return Asked::Unread { who, why };
        }
        let models: Vec<Listed> = listing
            .models
            .iter()
            .filter(|model| {
                model.capabilities.is_empty()
                    || model.capabilities.iter().any(|each| each == "chat")
            })
            .map(|model| Listed {
                default: model.is_default,
                id: model.id.clone(),
                resolved: model.resolved.clone().filter(|text| !text.is_empty()),
                label: model.name.clone().filter(|text| !text.is_empty()),
                without_effort: crate::vendors::model_effort(agent, &model.id)
                    .map(|(model, _)| model),
            })
            .collect();
        if models.is_empty() {
            return Asked::Unread {
                who,
                why: "it lists no model for chat".to_owned(),
            };
        }
        Asked::Listed(Self { models, who })
    }

    /// Whether the listing says which model a session that names none runs as.
    fn names_a_default(&self) -> bool {
        self.models.iter().any(|model| model.default)
    }

    fn find(&self, value: &str) -> Option<&Listed> {
        self.models
            .iter()
            .find(|model| model.id == value)
            .or_else(|| self.models.iter().find(|model| model.is(value)))
    }

    fn refusal(&self, model: &str) -> String {
        let ids: Vec<&str> = self.models.iter().map(|each| each.id.as_str()).collect();
        format!(
            "model {model:?} is not one {} lists (it lists: {})",
            self.who,
            ids.join(", ")
        )
    }
}

/// Where the account's listing comes from.
pub(crate) trait Source: Sync {
    /// Begins asking for the listing, beside the agent's own work; asking again changes nothing.
    fn start(&self) {}

    /// The listing: what the ask begun by [`Source::start`] comes to, or, when none was begun, what asking now comes to.
    fn answer(&self) -> Asked;
}

/// A listing at hand, asked whenever [`Source::answer`] is.
impl<F: Fn() -> Asked + Send + Sync> Source for F {
    fn answer(&self) -> Asked {
        self()
    }
}

/// How far the ask of a [`Listing`] has come.
enum Progress {
    Idle,
    Asking(mpsc::Receiver<Asked>),
    Taken,
}

/// `list`, asked on a thread of `threads` from [`Source::start`], and waited for up to `wait` by [`Source::answer`]: an account
/// whose provider is slow is taken as one whose listing could not be read, and its answer, when it comes, is not used here. The
/// scope that made `threads` ends when `list` does, so a connection that ends while it is asked for waits for it.
pub(crate) struct Listing<'scope, 'env: 'scope> {
    threads: &'scope Scope<'scope, 'env>,
    list: &'env (dyn Fn() -> Asked + Send + Sync),
    who: String,
    wait: Duration,
    progress: Mutex<Progress>,
}

impl<'scope, 'env: 'scope> Listing<'scope, 'env> {
    /// A listing of the account `who` (named when it is not read) that `list` asks for, waited for [`ANSWER_WAIT`].
    pub(crate) fn new(
        threads: &'scope Scope<'scope, 'env>,
        list: &'env (dyn Fn() -> Asked + Send + Sync),
        who: String,
    ) -> Self {
        Self {
            threads,
            list,
            who,
            wait: ANSWER_WAIT,
            progress: Mutex::new(Progress::Idle),
        }
    }

    /// As [`Listing::new`], waiting `wait` for the answer.
    #[cfg(test)]
    fn waiting(mut self, wait: Duration) -> Self {
        self.wait = wait;
        self
    }

    fn unread(&self, why: &str) -> Asked {
        Asked::Unread {
            who: self.who.clone(),
            why: why.to_owned(),
        }
    }
}

impl Source for Listing<'_, '_> {
    fn start(&self) {
        let mut progress = self.progress.lock().unwrap_or_else(PoisonError::into_inner);
        if matches!(*progress, Progress::Idle) {
            let (send, receive) = mpsc::channel();
            let list = self.list;
            self.threads.spawn(move || {
                let _ = send.send(list());
            });
            *progress = Progress::Asking(receive);
        }
    }

    fn answer(&self) -> Asked {
        self.start();
        let taken = std::mem::replace(
            &mut *self.progress.lock().unwrap_or_else(PoisonError::into_inner),
            Progress::Taken,
        );
        let Progress::Asking(receive) = taken else {
            return self.unread("its provider was not asked");
        };
        match receive.recv_timeout(self.wait) {
            Ok(asked) => asked,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                self.unread("its provider did not answer in time")
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                self.unread("its provider failed before it answered")
            }
        }
    }
}

/// The fields of a message that are not read here, kept as they came.
type Rest = serde_json::Map<String, serde_json::Value>;

/// One choice of a select option: a value, or a group of choices.
#[derive(Deserialize, Serialize)]
#[serde(untagged)]
enum Choice {
    Group {
        options: Vec<Choice>,
        #[serde(flatten)]
        rest: Rest,
    },
    Value {
        value: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<Words>,
        #[serde(flatten)]
        rest: Rest,
    },
}

/// A field that is read here when it is text, and passed on as it came when it is anything else.
#[derive(Deserialize, Serialize)]
#[serde(untagged)]
enum Words {
    Text(String),
    Other(serde_json::Value),
}

impl Words {
    fn text(words: &Option<Self>) -> Option<&str> {
        match words {
            Some(Self::Text(text)) => Some(text),
            _ => None,
        }
    }
}

/// One option of a session's `configOptions`: its id, its category and, for a select, its choices.
#[derive(Deserialize, Serialize)]
struct ConfigOption {
    id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    category: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    description: Option<Words>,
    #[serde(
        default,
        rename = "currentValue",
        skip_serializing_if = "Option::is_none"
    )]
    current_value: Option<Words>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    options: Option<Vec<Choice>>,
    #[serde(flatten)]
    rest: Rest,
}

/// The part of a message that holds a session's options: an answer's `result` or an update's `params.update`.
#[derive(Deserialize, Serialize)]
struct Options {
    #[serde(
        default,
        rename = "configOptions",
        skip_serializing_if = "Option::is_none"
    )]
    config_options: Option<Vec<ConfigOption>>,
    #[serde(default, rename = "sessionId", skip_serializing_if = "Option::is_none")]
    session_id: Option<String>,
    #[serde(flatten)]
    rest: Rest,
}

#[derive(Deserialize, Serialize)]
struct Params {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    update: Option<Options>,
    #[serde(default, rename = "sessionId", skip_serializing_if = "Option::is_none")]
    session_id: Option<String>,
    #[serde(flatten)]
    rest: Rest,
}

/// An agent's message, as far as its options are read.
#[derive(Deserialize, Serialize)]
struct FromAgent {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<Words>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    result: Option<Options>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    params: Option<Params>,
    #[serde(flatten)]
    rest: Rest,
}

/// A JSON-RPC request id: a number or a string.
#[derive(Deserialize, Serialize)]
#[serde(untagged)]
enum RequestId {
    Number(i64),
    Text(String),
}

/// A value a request sets: text, or anything else, which is no model.
#[derive(Deserialize)]
#[serde(untagged)]
enum Setting {
    Text(String),
    Other(serde::de::IgnoredAny),
}

/// What a client's request sets of a session.
#[derive(Deserialize, Default)]
struct Sets {
    #[serde(default, rename = "sessionId")]
    session_id: Option<String>,
    #[serde(default, rename = "configId")]
    config_id: Option<String>,
    #[serde(default)]
    value: Option<Setting>,
    #[serde(default, rename = "modelId")]
    model_id: Option<String>,
}

#[derive(Deserialize)]
struct Request {
    method: String,
    id: Option<RequestId>,
    #[serde(default)]
    params: Sets,
}

/// What tells an agent's answer from its own request.
#[derive(Deserialize)]
struct Answered {
    method: Option<String>,
    id: Option<RequestId>,
}

/// The answer that refuses a request.
#[derive(Serialize)]
struct Refusal<'a> {
    jsonrpc: &'static str,
    id: &'a RequestId,
    error: RefusalError,
}

#[derive(Serialize)]
struct RefusalError {
    code: i64,
    message: String,
}

/// The requests that open a session.
const OPENING: [&str; 3] = ["session/new", "session/load", "session/resume"];

/// What each session of a connection shows of its model option, by the session and the option's id.
type Held = BTreeMap<(String, String), BTreeSet<String>>;

/// A channel that keeps the model choices of a session within an account's catalog and refuses a model outside it.
///
/// The catalog is asked for when the first request that opens a session goes to the agent, and the first model choice that passes
/// waits for it: a connection that never opens a session asks nothing.
pub(crate) struct ModelScope<'a, C: Channel + ?Sized> {
    inner: &'a C,
    catalog: &'a dyn Source,
    asked: OnceLock<Asked>,
    /// Whether the person has been told that the account's list could not be read.
    said: AtomicBool,
    /// The offered values kept for each session's model option, including aliases and the model in use.
    options: Mutex<Held>,
    /// By session: the agent's choices that stand for the model the account's listing says a session that names none runs as.
    standing: Mutex<BTreeMap<String, BTreeSet<String>>>,
    /// By the id of a request that opens a session of a known id: that id, which its answer does not carry.
    opening: Mutex<BTreeMap<String, String>>,
    /// Whether the connection's start named a model, so that no session of it starts on the agent's own choice.
    named: bool,
    /// Told when the client signs the agent in or out, after which another person's login may answer.
    signed: Option<&'a (dyn Fn() + Sync)>,
    /// The ids of the sign-in and sign-out requests the agent has not answered.
    signing_in: Mutex<BTreeSet<String>>,
}

impl<'a, C: Channel + ?Sized> ModelScope<'a, C> {
    /// `inner`, with the models of its sessions kept to what `catalog` returns when first asked.
    pub(crate) fn new(inner: &'a C, catalog: &'a dyn Source) -> Self {
        Self {
            inner,
            catalog,
            asked: OnceLock::new(),
            said: AtomicBool::new(false),
            options: Mutex::new(BTreeMap::new()),
            standing: Mutex::new(BTreeMap::new()),
            opening: Mutex::new(BTreeMap::new()),
            named: false,
            signed: None,
            signing_in: Mutex::new(BTreeSet::new()),
        }
    }

    /// As [`ModelScope::new`], telling `signed` when a request signs the agent in or out, and again when it is answered.
    #[must_use]
    pub(crate) const fn signing(mut self, signed: &'a (dyn Fn() + Sync)) -> Self {
        self.signed = Some(signed);
        self
    }

    /// Tells [`ModelScope::signing`]'s listener of an `authenticate` or `logout` request.
    fn signs(&self, message: &[u8]) {
        let Some(signed) = self.signed else {
            return;
        };
        if !(contains(message, b"\"authenticate\"") || contains(message, b"\"logout\"")) {
            return;
        }
        let Ok(request) = serde_json::from_slice::<Request>(message) else {
            return;
        };
        if !matches!(request.method.as_str(), "authenticate" | "logout") {
            return;
        }
        if let Some(id) = &request.id {
            self.signing_in
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(key_of(id));
        }
        signed();
    }

    /// Tells it again when `message` answers such a request: a list read while the sign-in went on is of the former login.
    fn signed_by(&self, message: &[u8]) {
        let Some(signed) = self.signed else {
            return;
        };
        let mut waiting = self
            .signing_in
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if waiting.is_empty() {
            return;
        }
        let answered = serde_json::from_slice::<Answered>(message).is_ok_and(|answer| {
            answer.method.is_none() && answer.id.is_some_and(|id| waiting.remove(&key_of(&id)))
        });
        drop(waiting);
        if answered {
            signed();
        }
    }

    /// As [`ModelScope::new`], for a connection whose start `named` a model or did not.
    #[must_use]
    pub(crate) const fn named(mut self, named: bool) -> Self {
        self.named = named;
        self
    }

    fn asked(&self) -> &Asked {
        self.asked.get_or_init(|| self.catalog.answer())
    }

    /// Starts asking for the catalog when `message` is a request that opens a session, and notes the session of one that names it.
    fn opens(&self, message: &[u8]) {
        if !contains(message, b"\"session/") {
            return;
        }
        let Ok(request) = serde_json::from_slice::<Request>(message) else {
            return;
        };
        if !OPENING.contains(&request.method.as_str()) {
            return;
        }
        self.catalog.start();
        if let (Some(id), Some(session)) = (&request.id, request.params.session_id) {
            self.opening
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(key_of(id), session);
        }
    }

    /// The session an agent's message is of: the one it names, or the one the request it answers named.
    fn session_of(&self, sent: &FromAgent) -> String {
        sent.result
            .as_ref()
            .and_then(|result| result.session_id.clone())
            .or_else(|| {
                sent.params
                    .as_ref()
                    .and_then(|params| params.session_id.clone())
            })
            .or_else(|| {
                let id = key_of(sent.id.as_ref()?);
                self.opening
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .remove(&id)
            })
            .unwrap_or_default()
    }

    /// The first model option the session shows, told that the account's list could not be read.
    fn say_unread(&self, option: &mut ConfigOption, (who, why): (&str, &str)) -> bool {
        if self.said.swap(true, Ordering::SeqCst) {
            return false;
        }
        tracing::info!("the models {who} lists could not be read: {why}");
        let text = format!(
            "Could not read the models {who} lists ({why}); the agent's own choices are shown and none is refused."
        );
        let description = match Words::text(&option.description) {
            Some(old) if !old.is_empty() => format!("{old}\n{text}"),
            _ => text,
        };
        option.description = Some(Words::Text(description));
        true
    }

    /// `message` with the model choices of every `configOptions` list in it kept to the catalog; `None` when nothing changed.
    fn scoped(&self, message: &[u8]) -> Option<Vec<u8>> {
        if !contains(message, b"configOptions") {
            return None;
        }
        let mut sent = serde_json::from_slice::<FromAgent>(message).ok()?;
        let session = self.session_of(&sent);
        let catalog = match self.asked() {
            Asked::Unscoped => return None,
            Asked::Unread { who, why } => Err((who.as_str(), why.as_str())),
            Asked::Listed(catalog) => Ok(catalog),
        };
        let lists = sent
            .result
            .as_mut()
            .and_then(|options| options.config_options.as_mut())
            .into_iter()
            .chain(
                sent.params
                    .as_mut()
                    .and_then(|params| params.update.as_mut())
                    .and_then(|options| options.config_options.as_mut()),
            );
        let mut changed = false;
        for option in lists.flatten() {
            if option.category.as_deref() != Some("model") {
                continue;
            }
            let catalog = match catalog {
                Ok(catalog) => catalog,
                Err(unread) => {
                    changed |= self.say_unread(option, unread);
                    continue;
                }
            };
            let mut allowed = BTreeSet::new();
            if let Some(choices) = &option.options {
                listed_values(choices, catalog, &mut allowed);
            }
            let current = Words::text(&option.current_value)
                .filter(|current| !allowed.contains(*current) && catalog.find(current).is_none())
                .map(str::to_owned);
            let mut held = self.options.lock().unwrap_or_else(PoisonError::into_inner);
            let mut every = self.standing.lock().unwrap_or_else(PoisonError::into_inner);
            let standing = every.entry(session.clone()).or_default();
            // A session that named no model starts on the agent's own choice of one, which stands for the model the account's
            // listing says such a session runs as.
            let key = (session.clone(), option.id.clone());
            if let Some(current) = &current
                && !held.contains_key(&key)
                && !self.named
                && catalog.names_a_default()
            {
                standing.insert(current.clone());
            }
            // The model the agent is on stays in the option when the account does not list it.
            let unlisted = current.filter(|current| !standing.contains(current));
            allowed.extend(unlisted.iter().cloned());
            held.insert(key, allowed);
            if let Some(choices) = &mut option.options {
                changed |= keep_listed(choices, (catalog, &*standing), unlisted.as_deref());
            }
        }
        if changed {
            serde_json::to_vec(&sent).ok()
        } else {
            None
        }
    }

    /// The refusal of `message` when it sets a model the catalog does not list.
    fn refusal(&self, message: &[u8]) -> Option<Vec<u8>> {
        if !(contains(message, b"session/set_config_option")
            || contains(message, b"session/set_model"))
        {
            return None;
        }
        let request = serde_json::from_slice::<Request>(message).ok()?;
        let session = request.params.session_id.clone().unwrap_or_default();
        let model = match request.method.as_str() {
            "session/set_model" => request.params.model_id?,
            "session/set_config_option" => {
                let id = request.params.config_id?;
                if !self
                    .options
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .contains_key(&(session.clone(), id))
                {
                    return None;
                }
                match request.params.value? {
                    Setting::Text(model) => model,
                    Setting::Other(_) => return None,
                }
            }
            _ => return None,
        };
        let Asked::Listed(catalog) = self.asked() else {
            return None;
        };
        let in_use = self
            .options
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter(|((of, _), _)| *of == session)
            .any(|(_, allowed)| allowed.contains(&model))
            || self
                .standing
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(&session)
                .is_some_and(|standing| standing.contains(&model));
        if in_use || catalog.find(&model).is_some() {
            return None;
        }
        serde_json::to_vec(&Refusal {
            jsonrpc: "2.0",
            id: request.id.as_ref()?,
            error: RefusalError {
                code: INVALID_PARAMS,
                message: catalog.refusal(&model),
            },
        })
        .ok()
    }
}

/// What a request's id is told by, whatever its type.
fn key_of(id: &impl Serialize) -> String {
    serde_json::to_string(id).unwrap_or_default()
}

fn contains(message: &[u8], needle: &[u8]) -> bool {
    message.windows(needle.len()).any(|each| each == needle)
}

/// A choice of a select option, or a group of them, as far as finding a model by its resolved id needs it.
#[derive(Deserialize)]
struct Aliased {
    value: Option<String>,
    #[serde(rename = "_meta")]
    meta: Option<Alias>,
    #[serde(default)]
    options: Vec<Aliased>,
}

/// What a choice's `_meta` says of the model its alias stands for.
#[derive(Deserialize)]
struct Alias {
    #[serde(rename = "dev.boriken.coqui.acp/resolved_model")]
    resolved_model: Option<String>,
}

impl Aliased {
    fn resolved(&self) -> Option<&str> {
        self.meta.as_ref()?.resolved_model.as_deref()
    }

    fn value_resolving_to(&self, wanted: &str) -> Option<&str> {
        if self.resolved() == Some(wanted) {
            return self.value.as_deref();
        }
        self.options
            .iter()
            .find_map(|each| each.value_resolving_to(wanted))
    }
}

/// The value of the select option `option` whose alias resolves to the id `wanted`, grouped choices included.
pub(crate) fn value_resolving_to(option: &serde_json::Value, wanted: &str) -> Option<String> {
    let option = Aliased::deserialize(option).ok()?;
    option.value_resolving_to(wanted).map(str::to_owned)
}

/// The listed model a choice stands for: by its value, else by the id its alias resolves to.
fn listed_choice<'a>(catalog: &'a Catalog, value: &str, rest: &Rest) -> Option<&'a Listed> {
    catalog
        .find(value)
        .or_else(|| catalog.find(Aliased::deserialize(rest).ok()?.resolved()?))
}

/// Adds to `allowed` the values of `choices` that stand for a listed model, grouped ones included.
fn listed_values(choices: &[Choice], catalog: &Catalog, allowed: &mut BTreeSet<String>) {
    for choice in choices {
        match choice {
            Choice::Group { options, .. } => listed_values(options, catalog, allowed),
            Choice::Value { value, rest, .. } => {
                if listed_choice(catalog, value, rest).is_some() {
                    allowed.insert(value.clone());
                }
            }
        }
    }
}

/// Keeps only the choices of `choices` that stand for a model `catalog` lists, and the one in use (`current`) even when it is not
/// listed, marked as such; a choice the listing names by its id takes the listing's label. True when anything was dropped or
/// reworded. A group left with no choice goes too.
fn keep_listed(
    choices: &mut Vec<Choice>,
    (catalog, standing): (&Catalog, &BTreeSet<String>),
    current: Option<&str>,
) -> bool {
    let mut changed = false;
    for choice in choices.iter_mut() {
        if let Choice::Group { options, .. } = choice {
            changed |= keep_listed(options, (catalog, standing), current);
        }
    }
    let before = choices.len();
    choices.retain_mut(|choice| match choice {
        Choice::Group { options, .. } => !options.is_empty(),
        Choice::Value { value, name, rest } => {
            if let Some(model) = listed_choice(catalog, value, rest) {
                if *value == model.id
                    && let Some(label) = &model.label
                    && Words::text(name) != Some(label.as_str())
                {
                    *name = Some(Words::Text(label.clone()));
                    changed = true;
                }
                true
            } else if standing.contains(value.as_str()) {
                true
            } else if current == Some(value.as_str()) {
                let shown = Words::text(name).unwrap_or(value.as_str());
                *name = Some(Words::Text(format!(
                    "{shown} (not one {} lists)",
                    catalog.who
                )));
                changed = true;
                true
            } else {
                false
            }
        }
    });
    changed || before != choices.len()
}

impl<C: Channel + ?Sized> Channel for ModelScope<'_, C> {
    fn send(&self, message: &[u8]) -> Result<(), Failure> {
        self.signed_by(message);
        match self.scoped(message) {
            Some(scoped) => self.inner.send(&scoped),
            None => self.inner.send(message),
        }
    }

    /// A refused request reads as a timeout, after which the channel is still usable.
    fn receive(&self, timeout: Option<Duration>) -> Result<Option<Vec<u8>>, Failure> {
        let received = self.inner.receive(timeout)?;
        if let Some(message) = &received {
            self.signs(message);
            self.opens(message);
            if let Some(refusal) = self.refusal(message) {
                self.inner.send(&refusal)?;
                return Err(Failure::Timeout);
            }
        }
        Ok(received)
    }

    fn close(&self) {
        self.inner.close();
    }

    fn set_max_message(&self, bytes: usize) {
        self.inner.set_max_message(bytes);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use serde_json::{Value, json};

    use super::*;

    /// A channel that hands out the client's requests it was given and keeps what is sent to the client.
    #[derive(Default)]
    struct Client {
        requests: Mutex<VecDeque<Vec<u8>>>,
        answered: Mutex<Vec<Value>>,
    }

    impl Channel for Client {
        // typed-boundary: free-form a test reads whatever the layer sent, by key
        fn send(&self, message: &[u8]) -> Result<(), Failure> {
            self.answered
                .lock()
                .expect("a lock")
                .push(serde_json::from_slice(message).expect("JSON"));
            Ok(())
        }
        fn receive(&self, _: Option<Duration>) -> Result<Option<Vec<u8>>, Failure> {
            Ok(self.requests.lock().expect("a lock").pop_front())
        }
        fn close(&self) {}
        fn set_max_message(&self, _: usize) {}
    }

    fn model(id: &str, resolved: Option<&str>, label: Option<&str>) -> Listed {
        Listed {
            default: false,
            id: id.to_owned(),
            resolved: resolved.map(str::to_owned),
            label: label.map(str::to_owned),
            without_effort: None,
        }
    }

    fn listing(models: Vec<Listed>) -> Asked {
        Asked::Listed(Catalog {
            models,
            who: "account \"work\"".to_owned(),
        })
    }

    fn catalog() -> Asked {
        listing(vec![
            model("acme/large", None, None),
            model("acme/small", None, None),
        ])
    }

    fn unread() -> Asked {
        Asked::Unread {
            who: "account \"work\"".to_owned(),
            why: "its provider answered 503".to_owned(),
        }
    }

    fn bytes(value: &Value) -> Vec<u8> {
        serde_json::to_vec(value).expect("JSON")
    }

    fn offered() -> Value {
        json!({"jsonrpc": "2.0", "id": 1, "result": {"sessionId": "s", "configOptions": [
            {"id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": "sonnet",
             "options": [
                {"value": "sonnet", "name": "Sonnet"},
                {"value": "acme/large", "name": "sonnet"},
                {"value": "acme/small", "name": "Small"}]},
            {"id": "mode", "name": "Mode", "category": "mode", "type": "select", "currentValue": "default",
             "options": [{"value": "default", "name": "Default"}]}]}})
    }

    fn values(option: &Value) -> Vec<&str> {
        option["options"]
            .as_array()
            .expect("choices")
            .iter()
            .filter_map(|each| each["value"].as_str())
            .collect()
    }

    fn set(id: i64, config: &str, value: &Value) -> Vec<u8> {
        bytes(
            &json!({"jsonrpc": "2.0", "id": id, "method": "session/set_config_option",
            "params": {"sessionId": "s", "configId": config, "value": value}}),
        )
    }

    /// The answer of `offered()` with the model in use set to `current`.
    fn offered_on(current: &str) -> Value {
        let mut answer = offered();
        answer["result"]["configOptions"][0]["currentValue"] = json!(current);
        answer
    }

    #[test]
    fn a_sign_in_or_out_is_told_when_it_is_asked_and_when_it_is_answered() {
        let client = Client::default();
        let told = std::sync::atomic::AtomicUsize::new(0);
        let count = || {
            told.fetch_add(1, Ordering::SeqCst);
        };
        let scope = ModelScope::new(&client, &catalog).signing(&count);
        for (id, method) in [(7, "authenticate"), (8, "logout")] {
            client.requests.lock().expect("a lock").push_back(bytes(
                &json!({"jsonrpc": "2.0", "id": id, "method": method, "params": {}}),
            ));
            let before = told.load(Ordering::SeqCst);
            assert!(scope.receive(None).expect("received").is_some());
            assert_eq!(told.load(Ordering::SeqCst), before + 1, "{method}");
            // What else the agent says meanwhile answers nothing.
            scope
                .send(&bytes(
                    &json!({"jsonrpc": "2.0", "id": id, "method": "session/update"}),
                ))
                .expect("sent");
            assert_eq!(told.load(Ordering::SeqCst), before + 1, "{method}");
            scope
                .send(&bytes(&json!({"jsonrpc": "2.0", "id": id, "result": {}})))
                .expect("sent");
            assert_eq!(told.load(Ordering::SeqCst), before + 2, "{method}");
        }
    }

    #[test]
    fn the_model_choices_of_a_session_are_the_catalogs_ids_whatever_their_labels_say() {
        let client = Client::default();
        let scope = ModelScope::new(&client, &catalog);
        scope.send(&bytes(&offered_on("acme/small"))).expect("sent");
        let answered = client.answered.lock().expect("a lock");
        let options = &answered[0]["result"]["configOptions"];
        assert_eq!(values(&options[0]), ["acme/large", "acme/small"]);
        assert_eq!(
            options[0]["options"][0]["name"], "sonnet",
            "a label the listing does not give is the agent's wording and is not the id"
        );
        assert_eq!(options[0]["currentValue"], "acme/small");
        assert_eq!(values(&options[1]), ["default"], "only the model is scoped");
        assert_eq!(answered[0]["result"]["sessionId"], "s");
    }

    /// The answer of a session whose agent offers its own `default` beside two models and a third the account does not list.
    fn offered_with_default(current: &str) -> Value {
        json!({"jsonrpc": "2.0", "id": 1, "result": {"sessionId": "s", "configOptions": [
            {"id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": current,
             "options": [
                {"value": "default", "name": "Default"},
                {"value": "acme/large", "name": "Large"},
                {"value": "acme/small", "name": "Small"},
                {"value": "acme/other", "name": "Other"}]}]}})
    }

    fn with_a_default() -> Asked {
        let mut small = model("acme/small", None, None);
        small.default = true;
        listing(vec![model("acme/large", None, None), small])
    }

    #[test]
    fn a_session_that_names_no_model_keeps_the_agents_own_choice_for_the_listed_default() {
        let client = Client::default();
        let scope = ModelScope::new(&client, &with_a_default);
        scope
            .send(&bytes(&offered_with_default("default")))
            .expect("sent");
        // The person moves to a listed model, and the agent says so in an update.
        let update = json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s",
            "update": {"sessionUpdate": "config_option_update",
            "configOptions": offered_with_default("acme/large")["result"]["configOptions"]}}});
        scope.send(&bytes(&update)).expect("sent");
        let answered = client.answered.lock().expect("a lock");
        let first = &answered[0]["result"]["configOptions"][0];
        assert_eq!(values(first), ["default", "acme/large", "acme/small"]);
        assert_eq!(first["options"][0]["name"], "Default", "it is not marked");
        let later = &answered[1]["params"]["update"]["configOptions"][0];
        assert_eq!(
            values(later),
            ["default", "acme/large", "acme/small"],
            "and the person can go back to it"
        );
        drop(answered);
        client.requests.lock().expect("a lock").extend([
            set(5, "model", &json!("default")),
            set(6, "model", &json!("acme/other")),
        ]);
        assert!(scope.receive(None).expect("received").is_some());
        assert!(matches!(scope.receive(None), Err(Failure::Timeout)));
    }

    #[test]
    fn a_session_that_named_a_model_has_no_choice_standing_for_the_default() {
        let client = Client::default();
        let scope = ModelScope::new(&client, &with_a_default).named(true);
        scope
            .send(&bytes(&offered_with_default("acme/large")))
            .expect("sent");
        let answered = client.answered.lock().expect("a lock");
        assert_eq!(
            values(&answered[0]["result"]["configOptions"][0]),
            ["acme/large", "acme/small"]
        );
    }

    #[test]
    fn the_agents_own_choice_is_shown_as_unlisted_when_the_listing_says_no_default() {
        let client = Client::default();
        let scope = ModelScope::new(&client, &catalog);
        scope
            .send(&bytes(&offered_with_default("default")))
            .expect("sent");
        let answered = client.answered.lock().expect("a lock");
        let option = &answered[0]["result"]["configOptions"][0];
        assert_eq!(values(option), ["default", "acme/large", "acme/small"]);
        assert!(
            option["options"][0]["name"]
                .as_str()
                .is_some_and(|name| name.contains("not one account \"work\" lists")),
            "{option}"
        );
    }

    #[test]
    fn the_model_the_agent_starts_on_stays_when_it_is_not_listed_and_says_so() {
        let client = Client::default();
        let scope = ModelScope::new(&client, &catalog);
        scope.send(&bytes(&offered())).expect("sent");
        let answered = client.answered.lock().expect("a lock");
        let option = &answered[0]["result"]["configOptions"][0];
        assert_eq!(values(option), ["sonnet", "acme/large", "acme/small"]);
        assert_eq!(option["currentValue"], "sonnet");
        let label = option["options"][0]["name"].as_str().expect("a label");
        assert!(
            label.starts_with("Sonnet") && label.contains("not one account \"work\" lists"),
            "{label}"
        );
        assert_eq!(
            option["options"][1]["name"], "sonnet",
            "a listed choice is not marked"
        );
    }

    #[test]
    fn the_model_in_use_may_be_set_again_and_no_other_unlisted_one_may() {
        let client = Client::default();
        let scope = ModelScope::new(&client, &catalog);
        scope.send(&bytes(&offered())).expect("sent");
        client.requests.lock().expect("a lock").extend([
            set(1, "model", &json!("sonnet")),
            set(2, "model", &json!("opus")),
        ]);
        assert!(scope.receive(None).expect("received").is_some());
        assert!(matches!(scope.receive(None), Err(Failure::Timeout)));
        let answered = client.answered.lock().expect("a lock");
        assert_eq!(answered.last().expect("a refusal")["id"], 2);
    }

    #[test]
    fn a_choice_keeps_the_agents_value_and_takes_the_listings_label() {
        let client = Client::default();
        let scope_catalog = || {
            listing(vec![
                model("acme/large", None, Some("Large 2")),
                model("acme/small", None, None),
            ])
        };
        let scope = ModelScope::new(&client, &scope_catalog);
        scope.send(&bytes(&offered_on("acme/large"))).expect("sent");
        let answered = client.answered.lock().expect("a lock");
        let option = &answered[0]["result"]["configOptions"][0];
        assert_eq!(values(option), ["acme/large", "acme/small"]);
        assert_eq!(option["options"][0]["name"], "Large 2");
        assert_eq!(option["options"][1]["name"], "Small");
    }

    #[test]
    fn a_model_listed_once_for_each_effort_stands_for_the_one_the_session_offers() {
        let ids = ["neon-high", "neon-low", "argon-low", "conductor"];
        let read = coqui_acp_api::ModelListing::of(
            ids.into_iter().map(coqui_acp_api::ModelInfo::new).collect(),
        );
        let client = Client::default();
        let by_effort = || Catalog::of("account".to_owned(), &read, Some("antigravity"));
        let scope = ModelScope::new(&client, &by_effort);
        let session = json!({"jsonrpc": "2.0", "id": 1, "result": {"sessionId": "s1", "configOptions": [
            {"id": "model", "category": "model", "currentValue": "neon", "options": [
                {"value": "neon", "name": "Neon"}, {"value": "argon", "name": "Argon"},
                {"value": "conductor", "name": "Conductor"}, {"value": "xenon", "name": "Xenon"}]}]}});
        scope.send(&bytes(&session)).expect("sent");
        let answered = client.answered.lock().expect("a lock");
        assert_eq!(
            values(&answered[0]["result"]["configOptions"][0]),
            ["neon", "argon", "conductor"]
        );
    }

    #[test]
    fn an_alias_a_dated_id_and_a_context_size_stand_for_the_listed_model_they_name() {
        let client = Client::default();
        let named = || {
            listing(vec![model(
                "big",
                Some("acme-big-4-20250101"),
                Some("Big 4"),
            )])
        };
        let scope = ModelScope::new(&client, &named);
        let answer = json!({"jsonrpc": "2.0", "id": 1, "result": {"configOptions": [
            {"id": "model", "category": "model", "currentValue": "big", "options": [
                {"value": "big", "name": "Big"},
                {"value": "acme-big-4-20250101", "name": "Big, dated"},
                {"value": "acme-big-4", "name": "Big, undated"},
                {"value": "big[1m]", "name": "Big, 1M"},
                {"value": "small", "name": "Small"},
                {"value": "acme-big-5", "name": "Big 5"}]}]}});
        scope.send(&bytes(&answer)).expect("sent");
        let answered = client.answered.lock().expect("a lock");
        let option = &answered[0]["result"]["configOptions"][0];
        assert_eq!(
            values(option),
            ["big", "acme-big-4-20250101", "acme-big-4", "big[1m]"]
        );
        assert_eq!(option["options"][0]["name"], "Big 4");
        assert_eq!(
            option["options"][1]["name"], "Big, dated",
            "only a choice with the listed id takes the listing's label"
        );
        assert_eq!(option["options"][3]["name"], "Big, 1M");
    }

    #[test]
    fn choosing_by_resolved_id_finds_the_value_the_agent_offered() {
        let option = json!({"options": [{"options": [
            {"value": "fast", "_meta": {(RESOLVED_MODEL_META_KEY): "acme-fast"}},
            {"value": "large"}
        ]}]});
        assert_eq!(
            super::value_resolving_to(&option, "acme-fast").as_deref(),
            Some("fast")
        );
        assert_eq!(super::value_resolving_to(&option, "unknown"), None);
    }

    #[test]
    fn an_alias_whose_resolved_id_is_listed_is_kept_and_can_be_set() {
        let client = Client::default();
        let catalog = || listing(vec![model("acme-fast-20251231", None, None)]);
        let scope = ModelScope::new(&client, &catalog);
        let answer = json!({"jsonrpc": "2.0", "id": 1, "result": {"configOptions": [
            {"id": "model", "category": "model", "currentValue": "fast", "options": [
                {"value": "fast", "name": "Fast", "_meta": {(RESOLVED_MODEL_META_KEY): "acme-fast[1m]"}},
                {"value": "large", "name": "Large"}]}]}});
        scope.send(&bytes(&answer)).expect("sent");
        let answered = client.answered.lock().expect("lock");
        let option = &answered[0]["result"]["configOptions"][0];
        assert_eq!(values(option), ["fast"]);
        assert_eq!(option["options"][0]["name"], "Fast");
        drop(answered);
        client
            .requests
            .lock()
            .expect("lock")
            .push_back(set(2, "model", &json!("fast")));
        assert!(scope.receive(None).expect("accepted").is_some());
    }

    #[test]
    fn what_a_name_stands_for_is_read_the_same_whichever_side_carries_the_suffix() {
        assert_eq!(stem("acme-big-4-20250101"), "acme-big-4");
        assert_eq!(stem("big[1m]"), "big");
        assert_eq!(stem("acme-big-4-20250101[1m]"), "acme-big-4");
        assert_eq!(stem("acme-big-4-2025"), "acme-big-4-2025");
        assert_eq!(stem("big"), "big");
        let listed = model("big[1m]", None, None);
        assert!(listed.is("big") && listed.is("big[200k]") && !listed.is("bigger"));
    }

    #[test]
    fn a_list_that_could_not_be_read_changes_no_choice_says_so_once_and_refuses_nothing() {
        let client = Client::default();
        let scope = ModelScope::new(&client, &unread);
        scope.send(&bytes(&offered())).expect("sent");
        scope.send(&bytes(&offered())).expect("sent");
        let answered = client.answered.lock().expect("a lock");
        let first = &answered[0]["result"]["configOptions"][0];
        assert_eq!(values(first).len(), 3, "every choice stands");
        let said = first["description"].as_str().expect("a description");
        assert!(
            said.contains("account \"work\"") && said.contains("its provider answered 503"),
            "{said}"
        );
        assert!(
            answered[0]["result"]["configOptions"][1]
                .get("description")
                .is_none(),
            "only the model option says it"
        );
        assert!(
            answered[1]["result"]["configOptions"][0]
                .get("description")
                .is_none(),
            "and only the first time"
        );
        drop(answered);
        client
            .requests
            .lock()
            .expect("a lock")
            .push_back(set(4, "model", &json!("anything")));
        assert!(scope.receive(None).expect("received").is_some());
    }

    #[test]
    fn what_the_agent_said_of_the_option_is_kept_when_the_list_could_not_be_read() {
        let client = Client::default();
        let scope = ModelScope::new(&client, &unread);
        let mut answer = offered();
        answer["result"]["configOptions"][0]["description"] = json!("The agent's words");
        scope.send(&bytes(&answer)).expect("sent");
        let answered = client.answered.lock().expect("a lock");
        let said = answered[0]["result"]["configOptions"][0]["description"]
            .as_str()
            .expect("a description");
        assert!(
            said.starts_with("The agent's words\n") && said.contains("Could not read"),
            "{said}"
        );
    }

    #[test]
    fn an_account_nothing_is_asked_of_is_neither_scoped_nor_spoken_of() {
        let client = Client::default();
        let none = || Asked::Unscoped;
        let scope = ModelScope::new(&client, &none);
        scope.send(&bytes(&offered())).expect("sent");
        let answered = client.answered.lock().expect("a lock");
        let option = &answered[0]["result"]["configOptions"][0];
        assert_eq!(values(option).len(), 3);
        assert!(option.get("description").is_none());
    }

    /// The request of a client that opens a session.
    fn opens_session(id: i64, method: &str, session: Option<&str>) -> Vec<u8> {
        let mut params = json!({"cwd": "/work", "mcpServers": []});
        if let Some(session) = session {
            params["sessionId"] = json!(session);
        }
        bytes(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))
    }

    fn who() -> String {
        "account \"work\"".to_owned()
    }

    #[test]
    fn a_listing_that_does_not_come_in_time_is_a_list_that_could_not_be_read() {
        let (release, held) = mpsc::channel::<()>();
        let held = Mutex::new(held);
        // The listing waits until the test lets it go, so it cannot be ready when the wait is over.
        let slow = move || {
            let _ = held.lock().unwrap_or_else(PoisonError::into_inner).recv();
            catalog()
        };
        let waited = std::thread::scope(|threads| {
            let ask = Listing::new(threads, &slow, who()).waiting(Duration::from_millis(20));
            let waited = ask.answer();
            let _ = release.send(());
            waited
        });
        assert!(
            matches!(&waited, Asked::Unread { who, why }
                if who == "account \"work\"" && why.contains("in time")),
            "{waited:?}"
        );
    }

    #[test]
    fn a_listing_that_comes_in_time_is_the_answer() {
        let quick = || catalog();
        let answered = std::thread::scope(|threads| {
            Listing::new(threads, &quick, who())
                .waiting(Duration::from_secs(60))
                .answer()
        });
        assert_eq!(answered, catalog());
    }

    #[test]
    fn the_listing_is_asked_when_a_session_is_requested_and_not_when_its_answer_comes() {
        let asked = AtomicBool::new(false);
        let ask = || {
            asked.store(true, Ordering::SeqCst);
            catalog()
        };
        let client = Client::default();
        std::thread::scope(|threads| {
            let listing = Listing::new(threads, &ask, who());
            let scope = ModelScope::new(&client, &listing);
            client
                .requests
                .lock()
                .expect("a lock")
                .push_back(set(1, "mode", &json!("plan")));
            scope.receive(None).expect("received");
            assert!(
                !asked.load(Ordering::SeqCst),
                "a request that opens no session asks nothing"
            );
            client
                .requests
                .lock()
                .expect("a lock")
                .push_back(opens_session(2, "session/new", None));
            scope.receive(None).expect("received");
            // The ask runs on a thread of its own, beside the agent: wait for it to have run.
            let until = std::time::Instant::now() + Duration::from_secs(30);
            while !asked.load(Ordering::SeqCst) {
                assert!(std::time::Instant::now() < until, "it was never asked");
                std::thread::yield_now();
            }
            // The answer that comes later finds it there.
            scope.send(&bytes(&offered_on("acme/small"))).expect("sent");
        });
        let answered = client.answered.lock().expect("a lock");
        assert_eq!(
            values(&answered[0]["result"]["configOptions"][0]),
            ["acme/large", "acme/small"]
        );
    }

    #[test]
    fn a_connection_that_opens_no_session_asks_nothing() {
        let asked = AtomicBool::new(false);
        let ask = || {
            asked.store(true, Ordering::SeqCst);
            catalog()
        };
        let client = Client::default();
        std::thread::scope(|threads| {
            let listing = Listing::new(threads, &ask, who());
            let scope = ModelScope::new(&client, &listing);
            client.requests.lock().expect("a lock").extend([
                bytes(&json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}})),
                bytes(&json!({"jsonrpc": "2.0", "id": 2, "method": "session/prompt", "params": {"sessionId": "s"}})),
            ]);
            scope.receive(None).expect("received");
            scope.receive(None).expect("received");
        });
        assert!(!asked.load(Ordering::SeqCst));
    }

    #[test]
    fn the_session_that_resumes_names_its_options_by_the_session_its_request_named() {
        let client = Client::default();
        let scope = ModelScope::new(&client, &catalog);
        client
            .requests
            .lock()
            .expect("a lock")
            .push_back(opens_session(7, "session/resume", Some("old")));
        scope.receive(None).expect("received");
        // The answer to a resume carries no session id, only the id of the request.
        let mut answer = offered();
        answer["id"] = json!(7);
        answer["result"]
            .as_object_mut()
            .expect("a result")
            .remove("sessionId");
        scope.send(&bytes(&answer)).expect("sent");
        client.requests.lock().expect("a lock").push_back(set_in(
            "old",
            8,
            "model",
            &json!("opus"),
        ));
        assert!(matches!(scope.receive(None), Err(Failure::Timeout)));
        client.requests.lock().expect("a lock").push_back(set_in(
            "old",
            9,
            "model",
            &json!("sonnet"),
        ));
        assert!(
            scope.receive(None).expect("received").is_some(),
            "the model it started on is still its own"
        );
    }

    /// A request that sets `config` of the session `session`.
    fn set_in(session: &str, id: i64, config: &str, value: &Value) -> Vec<u8> {
        bytes(
            &json!({"jsonrpc": "2.0", "id": id, "method": "session/set_config_option",
            "params": {"sessionId": session, "configId": config, "value": value}}),
        )
    }

    /// The answer of a session `session` that offers the model options of `offered_on(current)`.
    fn offered_for(session: &str, current: &str) -> Value {
        let mut answer = offered_on(current);
        answer["result"]["sessionId"] = json!(session);
        answer
    }

    #[test]
    fn two_sessions_of_a_connection_each_keep_the_model_they_started_on() {
        let client = Client::default();
        let scope = ModelScope::new(&client, &catalog);
        // The first session starts on a model the account does not list, the second on one it does.
        scope
            .send(&bytes(&offered_for("one", "sonnet")))
            .expect("sent");
        scope
            .send(&bytes(&offered_for("two", "acme/large")))
            .expect("sent");
        client.requests.lock().expect("a lock").extend([
            set_in("one", 1, "model", &json!("sonnet")),
            set_in("two", 2, "model", &json!("sonnet")),
        ]);
        assert!(
            scope.receive(None).expect("received").is_some(),
            "the first session may set again the model it is on"
        );
        assert!(
            matches!(scope.receive(None), Err(Failure::Timeout)),
            "the second may not take a model the account does not list"
        );
        let answered = client.answered.lock().expect("a lock");
        assert_eq!(answered.last().expect("a refusal")["id"], 2);
    }

    #[test]
    fn an_update_of_the_options_is_scoped_the_same_way() {
        let client = Client::default();
        let scope = ModelScope::new(&client, &catalog);
        let update = json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s",
            "update": {"sessionUpdate": "config_option_update", "configOptions": offered_on("acme/small")["result"]["configOptions"]}}});
        scope.send(&bytes(&update)).expect("sent");
        let answered = client.answered.lock().expect("a lock");
        let options = &answered[0]["params"]["update"]["configOptions"];
        assert_eq!(values(&options[0]), ["acme/large", "acme/small"]);
        assert_eq!(
            answered[0]["params"]["update"]["sessionUpdate"],
            "config_option_update"
        );
    }

    #[test]
    fn a_group_of_choices_keeps_only_what_the_catalog_lists_and_goes_when_none_is() {
        let client = Client::default();
        let scope = ModelScope::new(&client, &catalog);
        let grouped = json!({"jsonrpc": "2.0", "id": 2, "result": {"configOptions": [
            {"id": "model", "category": "model", "options": [
                {"group": "A", "options": [{"value": "acme/large", "name": "Large"}, {"value": "sonnet", "name": "S"}]},
                {"group": "B", "options": [{"value": "opus", "name": "O"}]}]}]}});
        scope.send(&bytes(&grouped)).expect("sent");
        let answered = client.answered.lock().expect("a lock");
        let groups = answered[0]["result"]["configOptions"][0]["options"]
            .as_array()
            .expect("groups");
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0]["group"], "A");
        assert_eq!(values(&groups[0]), ["acme/large"]);
    }

    #[test]
    fn a_model_outside_the_catalog_is_refused_before_it_reaches_the_agent_and_a_listed_one_is_not()
    {
        let client = Client::default();
        let scope = ModelScope::new(&client, &catalog);
        scope.send(&bytes(&offered_on("acme/large"))).expect("sent");
        client.requests.lock().expect("a lock").extend([
            set(7, "model", &json!("sonnet")),
            set(8, "model", &json!("acme/small")),
        ]);
        assert!(matches!(scope.receive(None), Err(Failure::Timeout)));
        let refusal = client
            .answered
            .lock()
            .expect("a lock")
            .pop()
            .expect("answered");
        assert_eq!(refusal["id"], 7);
        assert_eq!(refusal["error"]["code"], INVALID_PARAMS);
        let why = refusal["error"]["message"].as_str().expect("a reason");
        assert!(
            why.contains("\"sonnet\"") && why.contains("acme/large") && why.contains("\"work\""),
            "{why}"
        );
        let passed = scope.receive(None).expect("received").expect("a request");
        assert!(String::from_utf8_lossy(&passed).contains("acme/small"));
    }

    #[test]
    fn a_model_set_by_the_older_request_is_judged_too() {
        let client = Client::default();
        let scope = ModelScope::new(&client, &catalog);
        client
            .requests
            .lock()
            .expect("a lock")
            .push_back(bytes(&json!({"jsonrpc": "2.0", "id": 3,
            "method": "session/set_model", "params": {"sessionId": "s", "modelId": "sonnet"}})));
        assert!(matches!(scope.receive(None), Err(Failure::Timeout)));
        assert_eq!(client.answered.lock().expect("a lock")[0]["id"], 3);
    }

    #[test]
    fn an_option_that_is_not_the_model_is_never_judged_by_the_catalog() {
        let client = Client::default();
        let scope = ModelScope::new(&client, &catalog);
        scope.send(&bytes(&offered())).expect("sent");
        client.requests.lock().expect("a lock").extend([
            set(8, "mode", &json!("plan")),
            set(9, "model", &json!(true)),
        ]);
        assert!(scope.receive(None).expect("received").is_some());
        assert!(scope.receive(None).expect("received").is_some());
        assert_eq!(client.answered.lock().expect("a lock").len(), 1);
    }

    #[test]
    fn an_account_that_lists_nothing_scopes_nothing() {
        let client = Client::default();
        let none = || Asked::Unscoped;
        let scope = ModelScope::new(&client, &none);
        scope.send(&bytes(&offered())).expect("sent");
        let answered = client.answered.lock().expect("a lock");
        assert_eq!(values(&answered[0]["result"]["configOptions"][0]).len(), 3);
        client
            .requests
            .lock()
            .expect("a lock")
            .push_back(set(4, "model", &json!("anything")));
        assert!(scope.receive(None).expect("received").is_some());
    }
}
