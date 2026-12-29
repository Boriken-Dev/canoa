//! Setup and readiness: what must be in place before something starts, gathered from everyone who can say.
//!
//! The extensions state needs (their own and their daemons': [`crate::contributions::Collected::needs`]), and the host states its
//! own: a locked secret store. Each need is checked against what the host holds (a secret of the store, a key of canoa.cfg, a
//! store's lock, an account's sign-in) every time the state is asked for, never kept across a change, so a need the person met by
//! hand disappears by itself. What a need blocks stays stopped with the need as its reason; nothing unrelated waits.
//!
//! The state is one answer ([`State`]) for the first-start screen, the Setup needed page, `canoa setup` and the portal. Answering
//! a need ([`Setup::submit`]) does what its kind says: a setting is written through canoa.cfg's store (an enforced path is refused
//! by the store, naming its extension), a secret goes into the host's secret store, a locked store is unlocked with the secret
//! given. A secret is never written to a file the person reads, echoed back, logged or put in an error.
//!
//! `[setup] done = true` records that the first start is over; `[setup] skipped` lists the needs the person chose to leave.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "threads, locks and the clock are std's"
)]

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError, Weak};
use std::thread;
use std::time::Duration;

use canoa::setup::{Need, NeedKind};
use serde::Serialize;
use serde_json::{Map, Value as Json};
use sha2::{Digest as _, Sha256};
use zeroize::Zeroizing;

use crate::contributions::Declared;

/// The owner of the needs the host states itself.
pub(crate) const HOST_OWNER: &str = "canoa";

/// A store the secret providers say is locked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Locked {
    /// Its name in `[secrets]`.
    pub(crate) name: String,
    /// Why it is locked, in words that hold no secret.
    pub(crate) why: Option<String>,
}

/// What the person chose: the first start is over, and these needs are left alone.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Marks {
    pub(crate) done: bool,
    pub(crate) skipped: BTreeSet<String>,
}

/// What the host holds, and how it is changed: the one seam between the setup and the host, so the setup is tested on its own.
pub(crate) trait Ground: Send + Sync {
    /// What the extensions state.
    fn declared(&self) -> Vec<Declared>;
    /// Whether the store holds the secret `id`.
    fn secret_held(&self, id: &str) -> bool;
    /// Whether canoa.cfg holds a value at `path` (dotted).
    fn setting_held(&self, path: &str) -> bool;
    /// The secret stores that are locked now.
    fn locked(&self) -> Vec<Locked>;
    /// Whether the store `name` is open.
    fn unlocked(&self, name: &str) -> bool;
    /// Whether the account `id` is signed in.
    fn signed_in(&self, id: &str) -> bool;
    /// Whether the network route `name` is usable: its provider finds nothing wrong with its settings. Judged, never opened.
    fn route_ready(&self, name: &str) -> bool;
    /// The daemons that are not running, as (`daemon:EXTENSION/NAME`, why).
    fn daemons(&self) -> Vec<(String, String)>;
    /// Whether the person has a canoa.cfg of their own.
    fn has_config(&self) -> bool;
    /// What `[setup]` says.
    fn marks(&self) -> Marks;
    /// Writes `[setup]`.
    fn write_marks(&self, marks: &Marks) -> Result<(), String>;
    /// Keeps `value` as the secret `id`.
    fn put_secret(&self, id: &str, value: &str) -> Result<(), String>;
    /// Writes `value` at `path` of canoa.cfg, through its store.
    fn put_setting(&self, path: &str, value: &Json) -> Result<(), String>;
    /// Opens the store `name` with `secret`, or through its own prompt for `None`.
    fn unlock(&self, name: &str, secret: Option<&str>) -> Result<(), String>;

    /// Whether `need` is met.
    fn held(&self, need: &Need) -> bool {
        match need.kind {
            NeedKind::Secret => self.secret_held(&need.target),
            NeedKind::Unlock => self.unlocked(&need.target),
            NeedKind::SignIn => self.signed_in(&need.target),
            NeedKind::Route => self.route_ready(&need.target),
            _ => self.setting_held(&need.target),
        }
    }
}

/// Whether a need is waiting for the person.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum NeedState {
    /// Nothing holds what it asks for, and the person has not left it.
    Unmet,
    /// The person chose to leave it; what it blocks stays stopped.
    Skipped,
    /// It is in place.
    Met,
}

/// Where the host is in its setup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Phase {
    /// A home that never had a canoa.cfg, with needs to answer.
    FirstStart,
    /// Something is unmet.
    Needed,
    /// Nothing waits for the person.
    Ready,
}

impl Phase {
    /// The word the control channel and `canoa setup` say.
    pub(crate) const fn word(self) -> &'static str {
        match self {
            Self::FirstStart => "first_start",
            Self::Needed => "needed",
            Self::Ready => "ready",
        }
    }
}

/// One need as the person is shown it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct Row {
    /// `OWNER.NAME`.
    pub(crate) id: String,
    /// The extension that states it, or `canoa`.
    pub(crate) owner: String,
    /// What a person calls the owner.
    pub(crate) owner_title: String,
    pub(crate) title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) detail: Option<String>,
    /// `setting`, `secret`, `unlock`, `sign_in` or `route`.
    pub(crate) kind: &'static str,
    /// The key, secret id, store name, account id or route name.
    pub(crate) target: String,
    pub(crate) blocks: Vec<String>,
    pub(crate) required: bool,
    pub(crate) state: NeedState,
    /// What the value asks for, as a guatiao schema (JSON), when the need gave one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) schema: Option<Json>,
    /// How it is shown, a guatiao-intake form.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) form: Option<Json>,
}

/// Something kept stopped, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Blocked {
    pub(crate) what: String,
    pub(crate) why: String,
}

/// What `setup/state` answers.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct State {
    pub(crate) phase: Phase,
    pub(crate) needs: Vec<Row>,
    pub(crate) blocked: Vec<Blocked>,
    /// Differs whenever anything above does.
    pub(crate) revision: String,
}

impl State {
    /// The needs waiting for the person.
    pub(crate) fn unmet(&self) -> impl Iterator<Item = &Row> {
        self.needs
            .iter()
            .filter(|row| row.state == NeedState::Unmet)
    }

    /// Whether a need that cannot run without it waits.
    pub(crate) fn required_unmet(&self) -> bool {
        self.unmet().any(|row| row.required)
    }

    /// What a key that may not answer needs is shown: that one exists and what it is called, nothing it asks for.
    pub(crate) fn redacted(&self) -> Json {
        let mut state = serde_json::to_value(self).unwrap_or(Json::Null);
        if let Some(rows) = state.get_mut("needs").and_then(Json::as_array_mut) {
            for row in rows.iter_mut().filter_map(Json::as_object_mut) {
                row.retain(|key, _| {
                    matches!(
                        key.as_str(),
                        "id" | "owner" | "owner_title" | "title" | "state"
                    )
                });
            }
        }
        if let Some(object) = state.as_object_mut() {
            object.insert("blocked".to_owned(), Json::Array(Vec::new()));
        }
        state
    }

    /// The push a window reads (`setup/changed`): the state moved, and where it stands; the window reads `setup/state` for the rest.
    pub(crate) fn push_line(&self) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "jsonrpc": "2.0",
            "method": "setup/changed",
            "params": {
                "phase": self.phase.word(),
                "revision": self.revision,
                "unmet": self.unmet().count(),
            },
        }))
        .unwrap_or_default()
    }

    /// The line `serve` prints: the phase and the ids of what is unmet.
    pub(crate) fn line(&self) -> Json {
        serde_json::json!({
            "setup": {
                "phase": self.phase.word(),
                "unmet": self.unmet().map(|row| row.id.as_str()).collect::<Vec<_>>(),
            }
        })
    }
}

/// Why an answer was not taken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Failure {
    /// No such need now.
    NoNeed(String),
    /// The values do not fit what the need asks for.
    Values(String),
    /// The host would not do it (a wrong secret, an enforced path, a store that cannot be reached).
    Refused(String),
}

/// What an answer did.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Answered {
    /// `stored`, `written`, `unlocked`, `sign_in` (the client starts the account's own sign-in), `route` (the client opens the
    /// route's own settings), `skipped` or `met`.
    pub(crate) result: &'static str,
    /// For `sign_in`: the account.
    pub(crate) account: Option<String>,
    /// For `route`: the route.
    pub(crate) route: Option<String>,
    pub(crate) state: State,
}

/// The setup of one host.
pub(crate) struct Setup {
    ground: Arc<dyn Ground>,
    /// Whether this home had no canoa.cfg of its own when it started.
    fresh: bool,
    /// Serializes answers: two at once would write `[setup]` over each other.
    answering: Mutex<()>,
    /// Whether a failure to record the first start has been said already, so a read-only canoa.cfg is said once.
    said: AtomicBool,
}

impl core::fmt::Debug for Setup {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Setup")
            .field("fresh", &self.fresh)
            .finish_non_exhaustive()
    }
}

fn kind_word(kind: NeedKind) -> &'static str {
    match kind {
        NeedKind::Secret => "secret",
        NeedKind::Unlock => "unlock",
        NeedKind::SignIn => "sign_in",
        NeedKind::Route => "route",
        _ => "setting",
    }
}

fn json_of(value: Option<&coqui_acp_api::guatiao::Value>) -> Option<Json> {
    value.and_then(|value| crate::forms::json_of(value).ok())
}

impl Setup {
    /// The setup of the host `ground` describes. A home with no canoa.cfg of its own is a first start until `[setup] done`.
    pub(crate) fn new(ground: Arc<dyn Ground>) -> Arc<Self> {
        let fresh = !ground.has_config();
        Arc::new(Self {
            ground,
            fresh,
            answering: Mutex::new(()),
            said: AtomicBool::new(false),
        })
    }

    fn rows(&self) -> Vec<Row> {
        let marks = self.ground.marks();
        let mut rows: Vec<Row> = Vec::new();
        let mut add = |owner: &str, owner_title: &str, need: Need| {
            let id = format!("{owner}.{}", need.id);
            let met = self.ground.held(&need);
            let state = if met {
                NeedState::Met
            } else if !need.required && marks.skipped.contains(&id) {
                NeedState::Skipped
            } else {
                NeedState::Unmet
            };
            if let Some(held) = rows.iter_mut().find(|row| row.id == id) {
                for what in need.blocks {
                    if !held.blocks.contains(&what) {
                        held.blocks.push(what);
                    }
                }
                return;
            }
            rows.push(Row {
                id,
                owner: owner.to_owned(),
                owner_title: owner_title.to_owned(),
                title: need.title,
                detail: need.detail,
                kind: kind_word(need.kind),
                target: need.target,
                blocks: need.blocks,
                required: need.required,
                state,
                schema: json_of(need.schema.as_ref()),
                form: json_of(need.form.as_ref()),
            });
        };
        for declared in self.ground.declared() {
            add(&declared.extension, &declared.title, declared.need);
        }
        for store in self.ground.locked() {
            let mut need = Need::unlock(
                format!("unlock.{}", store.name),
                format!("Unlock {}", store.name),
                store.name.clone(),
            )
            .blocking(format!("secrets:{}", store.name));
            need.detail = store.why;
            add(HOST_OWNER, "Canoa", need);
        }
        rows
    }

    /// Everything unmet now, the phase and what is kept stopped.
    pub(crate) fn state(&self) -> State {
        let started = std::time::Instant::now();
        let rows = self.rows();
        tracing::debug!(
            elapsed_ms = started.elapsed().as_millis(),
            "setup rows read"
        );
        let marks = self.ground.marks();
        let waiting = rows.iter().any(|row| row.state == NeedState::Unmet);
        let first = self.fresh && !marks.done;
        let phase = if waiting && first {
            Phase::FirstStart
        } else if waiting {
            Phase::Needed
        } else {
            Phase::Ready
        };
        if first && !waiting && !rows.is_empty() {
            // The needs of a first start are all answered, whether here or by hand: it is over.
            let done = Marks {
                done: true,
                ..marks
            };
            if let Err(why) = self.ground.write_marks(&done)
                && !self.said.swap(true, Ordering::Relaxed)
            {
                tracing::warn!("the first start could not be recorded: {why}");
            }
        }
        let mut blocked: Vec<Blocked> = Vec::new();
        for row in rows.iter().filter(|row| row.state != NeedState::Met) {
            for what in &row.blocks {
                if !blocked.iter().any(|each| &each.what == what) {
                    blocked.push(Blocked {
                        what: what.clone(),
                        why: format!("it needs {}", row.title),
                    });
                }
            }
        }
        for (what, why) in self.ground.daemons() {
            match blocked.iter_mut().find(|each| each.what == what) {
                Some(held) => held.why = why,
                None => blocked.push(Blocked { what, why }),
            }
        }
        let mut hash = Sha256::new();
        hash.update(phase.word().as_bytes());
        for row in &rows {
            hash.update(format!("{}|{:?}|{}|", row.id, row.state, row.title).as_bytes());
        }
        for each in &blocked {
            hash.update(format!("{}|{}|", each.what, each.why).as_bytes());
        }
        let revision = data_encoding::HEXLOWER.encode(&hash.finalize())[..16].to_owned();
        State {
            phase,
            needs: rows,
            blocked,
            revision,
        }
    }

    fn find(&self, id: &str) -> Result<Row, Failure> {
        self.rows()
            .into_iter()
            .find(|row| row.id == id)
            .ok_or_else(|| Failure::NoNeed(format!("there is no need {id}")))
    }

    /// Answers the need `id` with `values`: `{"value": ...}` for one value, or the object a need's schema describes for a table.
    ///
    /// # Errors
    ///
    /// [`Failure`] says why it was not taken; no secret is in it.
    pub(crate) fn submit(&self, id: &str, values: &Json) -> Result<Answered, Failure> {
        let _only = self
            .answering
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let row = self.find(id)?;
        let (kind, schema) = {
            let need = self
                .ground
                .declared()
                .into_iter()
                .find(|declared| format!("{}.{}", declared.extension, declared.need.id) == id)
                .map(|declared| declared.need);
            (row.kind, need.and_then(|need| need.schema))
        };
        let given = values.as_object().cloned().unwrap_or_default();
        let result = match kind {
            "secret" => {
                let value = secret_text(&given)?;
                self.ground
                    .put_secret(&row.target, &value)
                    .map_err(Failure::Refused)?;
                "stored"
            }
            "setting" => {
                let written = match &schema {
                    Some(schema) if json_object_schema(schema) => {
                        crate::forms::check(Some(schema), &given).map_err(Failure::Values)?;
                        Json::Object(given)
                    }
                    _ => scalar_value(&given)?,
                };
                self.ground
                    .put_setting(&row.target, &written)
                    .map_err(Failure::Refused)?;
                "written"
            }
            "unlock" => {
                let secret = given
                    .get("value")
                    .and_then(Json::as_str)
                    .map(|text| Zeroizing::new(text.to_owned()));
                self.ground
                    .unlock(&row.target, secret.as_deref().map(String::as_str))
                    .map_err(Failure::Refused)?;
                "unlocked"
            }
            "route" => {
                return Ok(Answered {
                    result: "route",
                    account: None,
                    route: Some(row.target),
                    state: self.state(),
                });
            }
            _ => {
                return Ok(Answered {
                    result: "sign_in",
                    account: Some(row.target),
                    route: None,
                    state: self.state(),
                });
            }
        };
        changed();
        Ok(Answered {
            result,
            account: None,
            route: None,
            state: self.state(),
        })
    }

    /// Leaves the need `id` alone: what it blocks stays stopped.
    ///
    /// # Errors
    ///
    /// The need is not there, is required, or `[setup]` cannot be written.
    pub(crate) fn skip(&self, id: &str) -> Result<Answered, Failure> {
        let _only = self
            .answering
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let row = self.find(id)?;
        if row.required {
            return Err(Failure::Refused(format!(
                "{} cannot be left: what it blocks cannot run without it",
                row.title
            )));
        }
        let mut marks = self.ground.marks();
        marks.skipped.insert(row.id);
        self.ground.write_marks(&marks).map_err(Failure::Refused)?;
        changed();
        Ok(Answered {
            result: "skipped",
            account: None,
            route: None,
            state: self.state(),
        })
    }

    /// Calls `changed` with the state once when something waits, and again whenever the state differs, until this setup is dropped.
    ///
    /// Nothing is read on a timer: the host says when something moved ([`changed`]: canoa.cfg written, a secret put or forgotten,
    /// an account's state saved, a store unlocked, a daemon's state moved, the extensions' contributions read anew), and the state
    /// is read then. `fallback` is the longest wait with no such word: a hand edit of canoa.cfg, or of a store outside Canoa, says
    /// nothing.
    pub(crate) fn watch(
        self: &Arc<Self>,
        fallback: Duration,
        changed: impl Fn(&State) + Send + 'static,
    ) {
        let weak: Weak<Self> = Arc::downgrade(self);
        let dispatch = tracing::dispatcher::get_default(Clone::clone);
        let spawned = thread::Builder::new()
            .name("canoa-setup".to_owned())
            .spawn(move || {
                tracing::dispatcher::with_default(&dispatch, || {
                    let mut last = String::new();
                    loop {
                        // Taken before the state is read, so a move while it is read is read again.
                        let seen = generation();
                        let Some(setup) = weak.upgrade() else {
                            return;
                        };
                        let state = setup.state();
                        drop(setup);
                        if state.revision != last {
                            if state.unmet().next().is_some() || !last.is_empty() {
                                changed(&state);
                            }
                            last = state.revision;
                        }
                        wait_for_move(seen, fallback);
                    }
                });
            });
        if let Err(error) = spawned {
            tracing::warn!("what setup needs cannot be watched: {error}");
        }
    }
}

/// What the host's parts tell the setup: how many times something it reads moved.
static MOVES: Mutex<u64> = Mutex::new(0);
static MOVED: Condvar = Condvar::new();

/// Says that something the setup reads moved: it is read again at once. Cheap, and safe to say when nothing changed.
pub(crate) fn changed() {
    *MOVES.lock().unwrap_or_else(PoisonError::into_inner) += 1;
    MOVED.notify_all();
}

/// How many times [`changed`] was said.
pub(crate) fn generation() -> u64 {
    *MOVES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Waits until [`generation`] is not `seen`, or `fallback` has passed; a burst of words is read once.
fn wait_for_move(seen: u64, fallback: Duration) {
    let mut moves = MOVES.lock().unwrap_or_else(PoisonError::into_inner);
    let until = std::time::Instant::now() + fallback;
    while *moves == seen {
        let Some(left) = until.checked_duration_since(std::time::Instant::now()) else {
            return;
        };
        moves = MOVED
            .wait_timeout(moves, left)
            .unwrap_or_else(PoisonError::into_inner)
            .0;
    }
    drop(moves);
    // The parts of one change (a secret put, a daemon then starting) say it a moment apart.
    thread::sleep(Duration::from_millis(25));
}

fn json_object_schema(schema: &coqui_acp_api::guatiao::Value) -> bool {
    crate::forms::json_of(schema)
        .ok()
        .is_some_and(|json| json["type"] == "object")
}

/// The one text a secret or unlock answer carries.
fn text_value(given: &Map<String, Json>) -> Result<Zeroizing<String>, Failure> {
    match given.get("value").and_then(Json::as_str) {
        Some(text) if !text.is_empty() => Ok(Zeroizing::new(text.to_owned())),
        _ => Err(Failure::Values("value is missing or empty".to_owned())),
    }
}

/// What a secret answer holds: the one `value`, or `file`, the bytes of a file of the person's own device in base64. A file that is
/// text is kept as that text (a PEM file), and any other as base64 of its bytes (a PKCS#12 file), so the reader of a secret takes
/// the same text whether it was typed, pasted or picked.
fn secret_text(given: &Map<String, Json>) -> Result<Zeroizing<String>, Failure> {
    let Some(file) = given.get("file") else {
        return text_value(given);
    };
    if given.contains_key("value") {
        return Err(Failure::Values(
            "give a value or a file, not both".to_owned(),
        ));
    }
    let Some(encoded) = file.as_str() else {
        return Err(Failure::Values("file is not base64 text".to_owned()));
    };
    let compact: Zeroizing<String> =
        Zeroizing::new(encoded.chars().filter(|c| !c.is_whitespace()).collect());
    let bytes = Zeroizing::new(
        data_encoding::BASE64_NOPAD
            .decode(compact.trim_end_matches('=').as_bytes())
            .map_err(|_| Failure::Values("file is not base64 text".to_owned()))?,
    );
    if bytes.is_empty() {
        return Err(Failure::Values("the file is empty".to_owned()));
    }
    Ok(match core::str::from_utf8(&bytes) {
        Ok(text) if !text.contains('\0') => Zeroizing::new(text.to_owned()),
        _ => Zeroizing::new(data_encoding::BASE64.encode(&bytes)),
    })
}

/// The one value a setting without a schema takes: text, a number or a boolean.
fn scalar_value(given: &Map<String, Json>) -> Result<Json, Failure> {
    match given.get("value") {
        Some(Json::String(text)) if !text.trim().is_empty() => Ok(Json::String(text.clone())),
        Some(value @ (Json::Bool(_) | Json::Number(_))) => Ok(value.clone()),
        _ => Err(Failure::Values(
            "value is missing, empty or not text, a number or a boolean".to_owned(),
        )),
    }
}

mod ground;
pub(crate) use ground::HostGround;

#[cfg(test)]
pub(crate) mod tests;
