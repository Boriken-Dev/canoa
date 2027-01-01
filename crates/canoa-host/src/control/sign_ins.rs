//! A sign-in the host owns: its own id, its own thread, a row that outlives the link that started it.
//! The list sits beside the Store's jobs and is not that queue, so a sign-in never waits behind an install.
//! The question sealed to its owner, the answer opened, and the watch are [`super::sealed`].
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "threads, channels and the clock are std's"
)]

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use coqui_acp_api::guatiao::FromValue;
use coqui_acp_api::jsonrpc::Notification;
use coqui_acp_api::{LoginAnswer, LoginForm, OpenUrl};
use serde::Serialize;
use serde_json::Value;

use super::sealed::{self, Fanout, Inbox};
use super::{Caller, NOT_FOUND, POLL, REFUSED};
use crate::accounts::commands::Added;
use crate::accounts::login::Interaction;
use crate::cli::Failed;
use crate::secrets::ask::{ASK_WAIT, Asked, Asker};

type FailedPair = (i32, String);
type Reply = mpsc::Sender<Result<LoginAnswer, String>>;

/// Counts the rows made, so that a client that hears one twice, or out of order, keeps the later.
/// Process-wide on purpose: a sequence shared by every home in the process still only grows.
static REVISIONS: AtomicU64 = AtomicU64::new(0);

/// How long a sign-in nobody is watching keeps going. A phone left for another tab drops the page's
/// connection, and the sign-in waits this long for a link to come back before it is cancelled the way a lost link was.
const UNWATCHED: Duration = Duration::from_secs(5 * 60);

/// How long an ended sign-in keeps its outcome. Long enough to reopen the app and read how it ended, and no longer.
const KEPT: Duration = Duration::from_secs(10 * 60);

/// How many lines of what a sign-in said a row keeps. The same bound the app's sign-in keeps.
const KEPT_LINES: usize = 200;

/// How long each wait lasts. A test shortens them; a host uses the constants.
#[derive(Clone, Copy)]
struct Times {
    /// See [`UNWATCHED`].
    unwatched: Duration,
    /// How long a question waits for an answer: the host's ask wait, four minutes unless a test shortens it.
    ask: Duration,
    /// See [`KEPT`].
    kept: Duration,
}

impl Default for Times {
    fn default() -> Self {
        Self {
            unwatched: UNWATCHED,
            ask: ASK_WAIT,
            kept: KEPT,
        }
    }
}

/// Where a sign-in is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum State {
    Running,
    Waiting,
    Done,
    Failed,
    Cancelled,
}

impl State {
    fn ended(self) -> bool {
        matches!(self, Self::Done | Self::Failed | Self::Cancelled)
    }
}

/// The page a sign-in asks the person to open. Its end is an absolute time, so a later link does not extend it.
#[derive(Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Page {
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_code: Option<String>,
    /// When the page and its code stop working, in milliseconds since the epoch, when the provider said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ends: Option<u64>,
}

impl core::fmt::Debug for Page {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Page")
            .field("ends", &self.ends)
            .finish_non_exhaustive()
    }
}

/// What a sign-in asks while it waits. `sealing` is the secret-request params, absent when the form has no secret.
#[derive(Clone, Serialize)]
pub(crate) struct Question {
    pub title: String,
    pub schema: crate::forms::Doc,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sealing: Option<Value>,
}

impl core::fmt::Debug for Question {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Question")
            .field("title", &self.title)
            .finish_non_exhaustive()
    }
}

/// Why a sign-in ended as it did, when it did not make an account.
#[derive(Clone, PartialEq, Eq, Serialize)]
pub(crate) struct SignError {
    pub code: i32,
    pub message: String,
}

impl core::fmt::Debug for SignError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("SignError")
            .field("code", &self.code)
            .finish_non_exhaustive()
    }
}

/// The account a sign-in made, or why it ended without one.
#[derive(Clone, Serialize)]
pub(crate) struct Outcome {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<Added>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<SignError>,
}

impl core::fmt::Debug for Outcome {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Outcome")
            .field("made", &self.account.is_some())
            .field("failed", &self.error.is_some())
            .finish()
    }
}

/// One sign-in, as `accounts/add`, `accounts/login`, `accounts/sign_ins` and `accounts/sign_in` carry it.
#[derive(Clone, Serialize)]
pub(crate) struct Row {
    /// Who started it, which decides the links it is sent on. Never on the wire.
    #[serde(skip)]
    starter: String,
    pub id: String,
    /// Counts the rows made, so that of two rows of a sign-in the larger is the later.
    pub revision: u64,
    pub provider: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    pub again: bool,
    pub state: State,
    pub lines: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<Page>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub question: Option<Question>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outcome: Option<Outcome>,
}

impl core::fmt::Debug for Row {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Row")
            .field("id", &self.id)
            .field("revision", &self.revision)
            .field("provider", &self.provider)
            .field("name", &self.name)
            .field("again", &self.again)
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

/// What `accounts/sign_ins` takes.
#[derive(FromValue, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct ListParams {
    /// When true, the link is told of each later change. A request that cannot carry that is refused.
    pub watch: Option<bool>,
}

/// What `accounts/sign_in_answer` takes.
#[derive(FromValue, Debug, Clone, PartialEq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct AnswerParams {
    /// The sign-in that asked.
    pub id: String,
    /// `{sealed}` or, for a question with no secret, `{values}`.
    pub answer: std::collections::BTreeMap<String, coqui_acp_api::guatiao::Value>,
}

/// What `accounts/sign_in_cancel` takes.
#[derive(FromValue, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct CancelParams {
    /// The sign-in to stop.
    pub id: String,
}

/// What `accounts/sign_ins` answers.
#[derive(Serialize)]
pub(crate) struct Listed {
    pub sign_ins: Vec<Row>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub watching: bool,
}

/// What `accounts/sign_in` carries.
#[derive(Serialize)]
struct Note<'a> {
    sign_in: &'a Row,
}

/// What a start asks for, besides who asked.
pub(crate) struct New {
    pub provider: String,
    pub name: String,
    pub method: Option<String>,
    pub again: bool,
}

struct Run {
    id: String,
    /// Who started it: `local` for this process, otherwise the peer id. A question is sealed to that peer's key.
    starter: String,
    provider: String,
    name: String,
    method: Option<String>,
    again: bool,
    state: State,
    lines: Vec<String>,
    page: Option<Page>,
    question: Option<Question>,
    outcome: Option<Outcome>,
    revision: u64,
    cancel: Arc<AtomicBool>,
    answer: Option<Reply>,
    form: Option<LoginForm>,
    asker: Option<Asker>,
    sealing: Option<Asked>,
    ended_at: Option<Instant>,
    unwatched_since: Option<Instant>,
}

impl Run {
    fn touch(&mut self) {
        self.revision = REVISIONS.fetch_add(1, Ordering::SeqCst) + 1;
    }

    fn row(&self) -> Row {
        Row {
            starter: self.starter.clone(),
            id: self.id.clone(),
            revision: self.revision,
            provider: self.provider.clone(),
            name: self.name.clone(),
            method: self.method.clone(),
            again: self.again,
            state: self.state,
            lines: self.lines.clone(),
            page: self.page.clone(),
            question: self.question.clone(),
            outcome: self.outcome.clone(),
        }
    }
}

/// A link that is watching. Dropping it, which is the link ending, is what starts the unwatched wait.
struct Eye {
    alive: Arc<AtomicBool>,
    /// The person, this process or a key paired as their own device, watches every sign-in.
    person: bool,
    starter: String,
}

struct List {
    next: u64,
    runs: Vec<Run>,
}

struct Inner {
    list: Mutex<List>,
    fanout: Fanout<Row>,
    eyes: Mutex<Vec<Eye>>,
    times: Mutex<Times>,
    stopping: AtomicBool,
    /// The host's stop flag, once the host has one. Raised, it ends the runs the way stopping does.
    stop: Mutex<Option<Arc<AtomicBool>>>,
}

fn locked<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}

fn sees(caller: &Caller, starter: &str) -> bool {
    caller.is_owner() || caller.owner() == starter
}

/// The sign-ins of a host. Dropping it cancels every run and waits until each has ended, which is what the host
/// stopping does: the provider is told, and the sign-in's directory is removed as the run returns.
pub(crate) struct SignIns {
    inner: Arc<Inner>,
    threads: Mutex<Vec<JoinHandle<()>>>,
}

impl Default for SignIns {
    fn default() -> Self {
        Self::new()
    }
}

impl core::fmt::Debug for SignIns {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let runs = locked(&self.inner.list).runs.len();
        f.debug_struct("SignIns").field("runs", &runs).finish()
    }
}

impl SignIns {
    pub(crate) fn new() -> Self {
        Self {
            inner: Arc::new(Inner {
                list: Mutex::new(List {
                    next: 1,
                    runs: Vec::new(),
                }),
                fanout: Fanout::default(),
                eyes: Mutex::new(Vec::new()),
                times: Mutex::new(Times::default()),
                stopping: AtomicBool::new(false),
                stop: Mutex::new(None),
            }),
            threads: Mutex::new(Vec::new()),
        }
    }

    /// The host's ask wait, in place of the four minutes. The unwatched and kept waits stay as they are.
    pub(crate) fn set_ask(&self, ask: Duration) {
        locked(&self.inner.times).ask = ask;
    }

    /// Follows the host's stop flag: once it is raised, a run ends as a cancel does.
    pub(crate) fn follow_stop(&self, stop: Arc<AtomicBool>) {
        *locked(&self.inner.stop) = Some(stop);
    }

    /// Starts `new` for `caller`, or returns the row of the sign-in that caller already has running for that account name.
    /// `work` runs on the sign-in's own thread and is not called when the running one is returned.
    pub(crate) fn start<F>(&self, caller: &Caller, new: New, asker: Option<Asker>, work: F) -> Row
    where
        F: FnOnce(Arc<dyn Interaction>) -> Result<Added, Failed> + Send + 'static,
    {
        let starter = caller.owner().to_owned();
        let watched_now = self.inner.watched(&starter);
        let (row, spawned) =
            {
                let mut list = locked(&self.inner.list);
                self.sweep(&mut list);
                if let Some(run) = list.runs.iter().find(|run| {
                    !run.state.ended() && run.starter == starter && run.name == new.name
                }) {
                    (run.row(), false)
                } else {
                    let id = format!("sign-in-{}", list.next);
                    list.next += 1;
                    let mut run = Run {
                        id,
                        starter,
                        provider: new.provider,
                        name: new.name,
                        method: new.method,
                        again: new.again,
                        state: State::Running,
                        lines: Vec::new(),
                        page: None,
                        question: None,
                        outcome: None,
                        revision: 0,
                        cancel: Arc::new(AtomicBool::new(false)),
                        answer: None,
                        form: None,
                        asker,
                        sealing: None,
                        ended_at: None,
                        unwatched_since: (!watched_now).then(Instant::now),
                    };
                    run.touch();
                    let row = run.row();
                    list.runs.push(run);
                    (row, true)
                }
            };
        if spawned {
            let id = row.id.clone();
            let inner = Arc::clone(&self.inner);
            let handle = std::thread::Builder::new()
                .name(id.clone())
                .spawn(move || run_work(inner, id, work))
                .expect("a sign-in thread");
            let mut threads = locked(&self.threads);
            threads.retain(|thread| !thread.is_finished());
            threads.push(handle);
            self.inner.fanout.send(&row);
        }
        row
    }

    /// The sign-ins `caller` may see. An ended one its starter is shown while nobody watches leaves the list.
    pub(crate) fn list(&self, caller: &Caller, watching: bool) -> Vec<Row> {
        let mut list = locked(&self.inner.list);
        self.sweep(&mut list);
        let mut rows = Vec::new();
        let mut drop_ids = Vec::new();
        for run in &mut list.runs {
            if !sees(caller, &run.starter) {
                continue;
            }
            if run.state.ended()
                && caller.owner() == run.starter
                && !watching
                && !self.inner.watched(&run.starter)
            {
                drop_ids.push(run.id.clone());
            }
            rows.push(run.row());
        }
        if !drop_ids.is_empty() {
            list.runs
                .retain(|run| !drop_ids.iter().any(|id| id == &run.id));
        }
        rows
    }

    /// Gives `id` the answer `given`: `{sealed}` or, for a question with no secret, `{values}`. A secret sent as text is refused.
    // typed-boundary: free-form the values are those the provider's own form asks for
    pub(crate) fn answer(
        &self,
        caller: &Caller,
        id: &str,
        given: &Value,
    ) -> Result<Row, FailedPair> {
        if given.get("secrets").is_some() {
            return Err((
                super::BAD_PARAMS,
                "a secret is not sent as text: seal it to the question's key and send `sealed`"
                    .to_owned(),
            ));
        }
        let mut list = locked(&self.inner.list);
        let Some(run) = list.runs.iter_mut().find(|run| run.id == id) else {
            return Err((NOT_FOUND, format!("there is no sign-in {id}")));
        };
        if !sees(caller, &run.starter) {
            return Err((NOT_FOUND, format!("there is no sign-in {id}")));
        }
        if run.state != State::Waiting || run.answer.is_none() {
            return Err((REFUSED, format!("{id} asks nothing now")));
        }
        let opened = if run.sealing.is_some() {
            let sealed = given
                .get("sealed")
                .filter(|_| given.get("values").is_none())
                .ok_or((
                    super::BAD_PARAMS,
                    "this question is sealed: answer with `sealed` alone".to_owned(),
                ))?;
            let asker = run
                .asker
                .as_ref()
                .ok_or((REFUSED, "the question has no key".to_owned()))?;
            let asked = run
                .sealing
                .take()
                .ok_or((REFUSED, "the question has no key".to_owned()))?;
            match sealed::open_answer(asker, asked, sealed) {
                Ok(answer) => answer,
                Err(why) => {
                    if let Some(reply) = run.answer.take() {
                        let _ = reply.send(Err(why.clone()));
                    }
                    return Err((REFUSED, why));
                }
            }
        } else {
            let plain = given
                .get("values")
                .map_or_else(
                    || Some(serde_json::Map::new()),
                    |each| each.as_object().cloned(),
                )
                .ok_or((super::BAD_PARAMS, "values is not an object".to_owned()))?;
            let values = guatiao_serde::adapt::to_value_in(
                &Value::Object(plain),
                coqui_acp_api::guatiao::Alloc::rust(),
            )
            .map_err(|_| (super::BAD_PARAMS, "values cannot be read".to_owned()))?;
            LoginAnswer::new(values, coqui_acp_api::Credentials::new())
        };
        let reply = run
            .answer
            .take()
            .ok_or((REFUSED, format!("{id} asks nothing now")))?;
        run.state = State::Running;
        run.question = None;
        run.form = None;
        run.sealing = None;
        run.touch();
        let row = run.row();
        drop(list);
        let _ = reply.send(Ok(opened));
        self.inner.fanout.send(&row);
        Ok(row)
    }

    /// Asks `id` to stop. The row stays until the provider has been told and the run has ended.
    pub(crate) fn cancel(&self, caller: &Caller, id: &str) -> Result<Row, FailedPair> {
        let mut list = locked(&self.inner.list);
        let Some(run) = list.runs.iter_mut().find(|run| run.id == id) else {
            return Err((NOT_FOUND, format!("there is no sign-in {id}")));
        };
        if !sees(caller, &run.starter) {
            return Err((NOT_FOUND, format!("there is no sign-in {id}")));
        }
        if run.state.ended() {
            return Err((REFUSED, format!("{id} has ended already")));
        }
        run.cancel.store(true, Ordering::SeqCst);
        run.sealing = None;
        if let Some(reply) = run.answer.take() {
            let _ = reply.send(Err("login cancelled".to_owned()));
        }
        let row = run.row();
        drop(list);
        self.inner.fanout.send(&row);
        Ok(row)
    }

    fn sweep(&self, list: &mut List) {
        let kept = locked(&self.inner.times).kept;
        list.runs.retain(|run| match run.ended_at {
            Some(at) if run.state.ended() => at.elapsed() < kept,
            _ => true,
        });
    }
}

impl Drop for SignIns {
    fn drop(&mut self) {
        self.inner.stopping.store(true, Ordering::SeqCst);
        let replies = {
            let mut list = locked(&self.inner.list);
            let mut replies = Vec::new();
            for run in &mut list.runs {
                run.cancel.store(true, Ordering::SeqCst);
                if let Some(reply) = run.answer.take() {
                    replies.push(reply);
                }
            }
            replies
        };
        for reply in replies {
            let _ = reply.send(Err("login cancelled".to_owned()));
        }
        let threads = std::mem::take(&mut *locked(&self.threads));
        for thread in threads {
            let _ = thread.join();
        }
    }
}

impl Inner {
    fn watched(&self, starter: &str) -> bool {
        let mut eyes = locked(&self.eyes);
        eyes.retain(|eye| eye.alive.load(Ordering::SeqCst));
        eyes.iter().any(|eye| eye.person || eye.starter == starter)
    }

    fn stopping(&self) -> bool {
        self.stopping.load(Ordering::SeqCst)
            || locked(&self.stop)
                .as_ref()
                .is_some_and(|stop| stop.load(Ordering::SeqCst))
    }

    /// Whether the run should stop: it was cancelled, the host is stopping, or nobody has watched it for its wait.
    fn cancelled(&self, id: &str) -> bool {
        let mut list = locked(&self.list);
        let Some(run) = list.runs.iter_mut().find(|run| run.id == id) else {
            return true;
        };
        if run.cancel.load(Ordering::SeqCst) || self.stopping() {
            run.cancel.store(true, Ordering::SeqCst);
            return true;
        }
        let watched = self.watched(&run.starter);
        if watched {
            run.unwatched_since = None;
            return false;
        }
        let since = *run.unwatched_since.get_or_insert_with(Instant::now);
        let unwatched = locked(&self.times).unwatched;
        if since.elapsed() >= unwatched {
            run.cancel.store(true, Ordering::SeqCst);
            true
        } else {
            false
        }
    }

    fn publish(&self, id: &str, change: impl FnOnce(&mut Run)) -> Option<Row> {
        let mut list = locked(&self.list);
        let run = list.runs.iter_mut().find(|run| run.id == id)?;
        change(run);
        run.touch();
        let row = run.row();
        drop(list);
        self.fanout.send(&row);
        Some(row)
    }

    fn finish(&self, id: &str, outcome: Result<Added, Failed>) {
        let mut list = locked(&self.list);
        let Some(run) = list.runs.iter_mut().find(|run| run.id == id) else {
            return;
        };
        if run.state.ended() {
            return;
        }
        let stopped = run.cancel.load(Ordering::SeqCst) || self.stopping();
        match outcome {
            Ok(added) => {
                run.state = State::Done;
                run.outcome = Some(Outcome {
                    account: Some(added),
                    error: None,
                });
            }
            Err(failed) => {
                let (code, message) = super::params::refusal(&failed);
                run.state = if stopped {
                    State::Cancelled
                } else {
                    State::Failed
                };
                run.outcome = Some(Outcome {
                    account: None,
                    error: Some(SignError { code, message }),
                });
            }
        }
        run.question = None;
        run.form = None;
        run.sealing = None;
        run.answer = None;
        run.ended_at = Some(Instant::now());
        run.touch();
        let row = run.row();
        // The id, the name, the provider and the state. Not a line, a page, a code or the reason, which can echo what was typed.
        tracing::info!(
            id = %row.id,
            name = %row.name,
            provider = %row.provider,
            state = ?row.state,
            "sign-in ended"
        );
        drop(list);
        self.fanout.send(&row);
    }
}

fn run_work<F>(inner: Arc<Inner>, id: String, work: F)
where
    F: FnOnce(Arc<dyn Interaction>) -> Result<Added, Failed>,
{
    let front: Arc<dyn Interaction> = Arc::new(Front {
        inner: Arc::clone(&inner),
        id: id.clone(),
    });
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(front)))
        .unwrap_or_else(|_| Err(Failed::run("the sign-in stopped without an answer")));
    inner.finish(&id, outcome);
}

/// The sign-in's side of the conversation, on its own thread.
struct Front {
    inner: Arc<Inner>,
    id: String,
}

impl Interaction for Front {
    fn say(&self, text: &str) {
        self.inner.publish(&self.id, |run| {
            if run.state.ended() {
                return;
            }
            run.lines.push(text.to_owned());
            if run.lines.len() > KEPT_LINES {
                run.lines.remove(0);
            }
        });
    }

    fn open_url(&self, open: &OpenUrl) {
        let ends = open.expires_ms.map(|lasts| now_ms().saturating_add(lasts));
        self.inner.publish(&self.id, |run| {
            if run.state.ended() {
                return;
            }
            run.page = Some(Page {
                url: open.url.clone(),
                user_code: open.user_code.clone(),
                ends,
            });
        });
    }

    fn ask(&self, form: &LoginForm) -> Result<LoginAnswer, String> {
        let (reply_tx, answer) = mpsc::channel();
        {
            let mut list = locked(&self.inner.list);
            let run = list
                .runs
                .iter_mut()
                .find(|run| run.id == self.id)
                .ok_or_else(|| "the sign-in is over".to_owned())?;
            if run.cancel.load(Ordering::SeqCst) || self.inner.stopping() {
                return Err("login cancelled".to_owned());
            }
            let schema = crate::forms::Doc::new(form.schema.clone());
            let secret = !schema.secrets().is_empty();
            if secret && run.asker.is_none() {
                return Err(
                    "this host has no secret to seal a typed answer with, so it cannot ask"
                        .to_owned(),
                );
            }
            let mut question = Question {
                title: form.title.clone(),
                schema,
                sealing: None,
            };
            if secret {
                let asker = run
                    .asker
                    .as_ref()
                    .ok_or_else(|| "the question has no key".to_owned())?;
                let wait = locked(&self.inner.times).ask;
                let (params, asked) = sealed::form_params(asker, form, "accounts", wait)?;
                question.sealing = Some(params);
                run.sealing = Some(asked);
            }
            run.form = Some(form.clone());
            run.question = Some(question);
            run.state = State::Waiting;
            run.answer = Some(reply_tx);
            run.touch();
            let row = run.row();
            drop(list);
            self.inner.fanout.send(&row);
        }
        let deadline = Instant::now() + locked(&self.inner.times).ask;
        loop {
            if self.inner.cancelled(&self.id) {
                return Err("login cancelled".to_owned());
            }
            match answer.recv_timeout(POLL) {
                Ok(answer) => return answer,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err("login cancelled".to_owned());
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if Instant::now() >= deadline {
                        let mut list = locked(&self.inner.list);
                        if let Some(run) = list.runs.iter_mut().find(|run| run.id == self.id) {
                            run.cancel.store(true, Ordering::SeqCst);
                        }
                        return Err("the person gave no answer".to_owned());
                    }
                }
            }
        }
    }

    fn cancelled(&self) -> bool {
        self.inner.cancelled(&self.id)
    }
}

/// What a link that watches the sign-ins has not yet written. Dropping it is the link ending.
#[derive(Default)]
pub(crate) struct Watch {
    inbox: Inbox<Row>,
    eye: Mutex<Option<Arc<AtomicBool>>>,
    /// Who is watching: a row they could not list is not sent to them.
    caller: Mutex<Option<Caller>>,
    sign_ins: Mutex<Option<Arc<Inner>>>,
}

impl Watch {
    /// Begins to hear of every change `caller` may see. Called before the list is read, so a change between the two is heard twice and never missed.
    pub(crate) fn start(&self, sign_ins: &SignIns, caller: &Caller) {
        self.inbox.follow(&sign_ins.inner.fanout);
        {
            let mut eye = locked(&self.eye);
            if eye.is_none() {
                let alive = Arc::new(AtomicBool::new(true));
                locked(&sign_ins.inner.eyes).push(Eye {
                    alive: Arc::clone(&alive),
                    person: caller.is_owner(),
                    starter: caller.owner().to_owned(),
                });
                *eye = Some(alive);
                *locked(&self.caller) = Some(caller.clone());
                *locked(&self.sign_ins) = Some(Arc::clone(&sign_ins.inner));
            }
        }
        // A link that is here is not an unwatched wait, even one that began before it subscribed.
        let mut list = locked(&sign_ins.inner.list);
        for run in &mut list.runs {
            if sees(caller, &run.starter) {
                run.unwatched_since = None;
            }
        }
    }

    /// The `accounts/sign_in` notifications waiting to be written, the latest row of each sign-in once.
    pub(crate) fn pending(&self) -> Vec<Vec<u8>> {
        let Some(caller) = locked(&self.caller).clone() else {
            return Vec::new();
        };
        self.inbox
            .drain(|row| row.id.clone())
            .into_iter()
            .filter(|row| sees(&caller, &row.starter))
            .filter_map(|sign_in| {
                serde_json::to_vec(&Notification::new(
                    "accounts/sign_in",
                    Note { sign_in: &sign_in },
                ))
                .ok()
            })
            .collect()
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        if let Some(eye) = locked(&self.eye).as_ref() {
            eye.store(false, Ordering::SeqCst);
        }
        // The five minutes start when the last watcher of a run leaves, not when the run began.
        let Some(inner) = locked(&self.sign_ins).clone() else {
            return;
        };
        let mut list = locked(&inner.list);
        for run in &mut list.runs {
            if !run.state.ended() && !inner.watched(&run.starter) {
                run.unwatched_since = Some(Instant::now());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use coqui_acp_api::{LoginForm, OpenUrl};
    use serde_json::{Value, json};

    use super::super::Caller;
    use super::{New, SignIns, State, Watch};

    fn owner() -> Caller {
        Caller::Owner
    }

    fn peer(id: &str) -> Caller {
        Caller::Peer {
            id: id.to_owned(),
            grants: std::collections::BTreeSet::new(),
            own: false,
        }
    }

    fn added(name: &str) -> crate::accounts::commands::Added {
        crate::accounts::commands::Added {
            name: name.to_owned(),
            provider: "test".to_owned(),
            kind: "test-kind".to_owned(),
            id: "account-id".to_owned(),
            label: None,
            checked: true,
        }
    }

    fn plain_form() -> LoginForm {
        let schema = guatiao_serde::adapt::to_value_in(
            &json!({"type": "object", "properties": {"user": {"type": "string"}}}),
            coqui_acp_api::guatiao::Alloc::rust(),
        )
        .expect("a schema");
        LoginForm::new("Code", schema)
    }

    fn page() -> OpenUrl {
        let mut open = OpenUrl::new("https://example.test/device");
        open.user_code = Some("CODE".to_owned());
        open.expires_ms = Some(60_000);
        open
    }

    fn wire(row: &super::Row) -> Value {
        serde_json::to_value(row).expect("a row")
    }

    fn until(sign_ins: &SignIns, id: &str, state: State) {
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        loop {
            let rows = sign_ins.list(&owner(), true);
            if rows.iter().any(|row| row.id == id && row.state == state) {
                return;
            }
            assert!(std::time::Instant::now() < deadline, "still {rows:?}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn short() -> SignIns {
        let sign_ins = SignIns::new();
        *locked_times(&sign_ins) = super::Times {
            unwatched: Duration::from_millis(80),
            ask: Duration::from_secs(30),
            kept: Duration::from_millis(80),
        };
        sign_ins
    }

    fn locked_times(sign_ins: &SignIns) -> std::sync::MutexGuard<'_, super::Times> {
        super::locked(&sign_ins.inner.times)
    }

    #[test]
    fn a_sign_in_goes_on_when_its_link_ends_and_a_second_link_gets_its_page_and_answers_its_question()
     {
        let sign_ins = SignIns::new();
        let first = Watch::default();
        first.start(&sign_ins, &owner());
        let (gate, hold) = mpsc::channel::<()>();
        let seen = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        let saw = std::sync::Arc::clone(&seen);
        let row = sign_ins.start(
            &owner(),
            New {
                provider: "test".to_owned(),
                name: "work".to_owned(),
                method: Some("device".to_owned()),
                again: false,
            },
            None,
            move |front| {
                front.open_url(&page());
                let _ = gate.send(());
                let answer = front.ask(&plain_form()).map_err(crate::cli::Failed::run)?;
                let values =
                    serde_json::to_value(guatiao_serde::Serializable::from(&answer.values))
                        .unwrap_or_default();
                *saw.lock().expect("seen") = values["user"].as_str().unwrap_or("").to_owned();
                Ok(added("work"))
            },
        );
        hold.recv_timeout(Duration::from_secs(20))
            .expect("the page is up");
        let told = {
            let deadline = std::time::Instant::now() + Duration::from_secs(20);
            loop {
                let shown = first.pending();
                if let Some(line) = shown.into_iter().find(|line| {
                    serde_json::from_slice::<Value>(line)
                        .ok()
                        .is_some_and(|told| {
                            let sign_in = &told["params"]["sign_in"];
                            sign_in["page"]["url"].as_str().is_some()
                                && sign_in["state"] == "waiting"
                        })
                }) {
                    break serde_json::from_slice::<Value>(&line).expect("json");
                }
                assert!(
                    std::time::Instant::now() < deadline,
                    "the first link is told"
                );
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        assert_eq!(
            told["params"]["sign_in"]["page"]["url"],
            "https://example.test/device"
        );
        assert_eq!(told["params"]["sign_in"]["state"], "waiting");
        drop(first);
        let second = Watch::default();
        second.start(&sign_ins, &owner());
        let again = sign_ins.list(&owner(), true);
        let current = again
            .iter()
            .find(|each| each.id == row.id)
            .expect("still there");
        let current = wire(current);
        assert_eq!(current["page"]["url"], "https://example.test/device");
        assert_eq!(current["page"]["user_code"], "CODE");
        assert!(current["page"]["ends"].as_u64().is_some());
        sign_ins
            .answer(&owner(), &row.id, &json!({"values": {"user": "ada"}}))
            .expect("answered");
        until(&sign_ins, &row.id, State::Done);
        assert_eq!(seen.lock().expect("seen").as_str(), "ada");
        let done = sign_ins.list(&owner(), true);
        let done = wire(
            done.iter()
                .find(|each| each.id == row.id)
                .expect("kept while watched"),
        );
        assert_eq!(done["outcome"]["account"]["name"], "work");
    }

    #[test]
    fn another_peer_cannot_see_answer_or_cancel_a_sign_in() {
        let sign_ins = SignIns::new();
        let (gate, hold) = mpsc::channel::<()>();
        let row = sign_ins.start(
            &peer("sha256:one"),
            New {
                provider: "test".to_owned(),
                name: "work".to_owned(),
                method: None,
                again: false,
            },
            None,
            move |front| {
                front.say("working");
                let _ = gate.send(());
                front.ask(&plain_form()).map_err(crate::cli::Failed::run)?;
                Ok(added("work"))
            },
        );
        hold.recv_timeout(Duration::from_secs(20)).expect("waiting");
        let other = peer("sha256:two");
        assert!(sign_ins.list(&other, false).is_empty());
        assert_eq!(
            sign_ins
                .answer(&other, &row.id, &json!({"values": {"user": "ada"}}))
                .expect_err("hidden")
                .0,
            super::NOT_FOUND
        );
        assert_eq!(
            sign_ins.cancel(&other, &row.id).expect_err("hidden").0,
            super::NOT_FOUND
        );
        let own = sign_ins.list(&peer("sha256:one"), false);
        assert_eq!(own.len(), 1);
        assert_eq!(own[0].id, row.id);
        // The person sees it, and can stop it.
        assert_eq!(sign_ins.list(&owner(), false)[0].id, row.id);
        sign_ins
            .cancel(&owner(), &row.id)
            .expect("the person cancels");
        until(&sign_ins, &row.id, State::Cancelled);
    }

    #[test]
    fn a_sign_in_nobody_watches_is_cancelled_after_its_time() {
        let sign_ins = short();
        let row = sign_ins.start(
            &owner(),
            New {
                provider: "test".to_owned(),
                name: "work".to_owned(),
                method: None,
                again: false,
            },
            None,
            |front| {
                let _ = front.ask(&plain_form());
                Err(crate::cli::Failed::run("should have been cancelled"))
            },
        );
        let watch = Watch::default();
        watch.start(&sign_ins, &owner());
        drop(watch);
        until(&sign_ins, &row.id, State::Cancelled);
    }

    #[test]
    fn a_watch_is_sent_only_the_sign_ins_its_caller_may_list() {
        let sign_ins = SignIns::new();
        let watches = [owner(), peer("first"), peer("second")].map(|caller| {
            let watch = Watch::default();
            watch.start(&sign_ins, &caller);
            watch
        });
        let row = sign_ins.start(
            &peer("first"),
            New {
                provider: "test".to_owned(),
                name: "work".to_owned(),
                method: None,
                again: false,
            },
            None,
            |_| Ok(added("work")),
        );
        until(&sign_ins, &row.id, State::Done);
        let [person, starter, other] = watches.map(|watch| watch.pending().len());
        assert_eq!((person, starter, other), (1, 1, 0));
    }

    #[test]
    fn an_ended_sign_in_is_read_after_a_reconnect() {
        // The real kept wait: the short one would drop the outcome before a reconnect reads it.
        // What this checks is that reading it, then not watching, is what removes it.
        let sign_ins = SignIns::new();
        let (release, held) = mpsc::channel::<()>();
        let row = sign_ins.start(
            &owner(),
            New {
                provider: "test".to_owned(),
                name: "work".to_owned(),
                method: None,
                again: true,
            },
            None,
            move |front| {
                front.say("once");
                let _ = held.recv();
                Ok(added("work"))
            },
        );
        let watch = Watch::default();
        watch.start(&sign_ins, &owner());
        drop(watch);
        release.send(()).expect("let it end");
        until(&sign_ins, &row.id, State::Done);
        let read = sign_ins.list(&owner(), false);
        assert_eq!(read.len(), 1, "a reconnect reads the outcome");
        assert_eq!(wire(&read[0])["outcome"]["account"]["name"], "work");
        assert!(
            sign_ins.list(&owner(), false).is_empty(),
            "read, and not watched, so it goes"
        );
    }

    #[test]
    fn a_second_start_for_the_same_account_gives_the_first_row() {
        let sign_ins = SignIns::new();
        let (release, held) = mpsc::channel::<()>();
        let first = sign_ins.start(
            &peer("sha256:one"),
            New {
                provider: "test".to_owned(),
                name: "work".to_owned(),
                method: Some("device".to_owned()),
                again: false,
            },
            None,
            move |_| {
                let _ = held.recv();
                Ok(added("work"))
            },
        );
        let second = sign_ins.start(
            &peer("sha256:one"),
            New {
                provider: "other".to_owned(),
                name: "work".to_owned(),
                method: Some("other".to_owned()),
                again: false,
            },
            None,
            |_| unreachable!("a second sign-in is not started"),
        );
        assert_eq!(second.id, first.id);
        assert_eq!(second.provider, "test");
        let other_peer = sign_ins.start(
            &peer("sha256:two"),
            New {
                provider: "test".to_owned(),
                name: "work".to_owned(),
                method: None,
                again: false,
            },
            None,
            |_| Ok(added("work")),
        );
        assert_ne!(other_peer.id, first.id);
        release.send(()).expect("end the first");
        until(&sign_ins, &first.id, State::Done);
        let again = sign_ins.start(
            &peer("sha256:one"),
            New {
                provider: "test".to_owned(),
                name: "work".to_owned(),
                method: None,
                again: false,
            },
            None,
            |_| Ok(added("work")),
        );
        assert_ne!(
            again.id, first.id,
            "an ended sign-in does not take the place of a new one"
        );
    }

    #[test]
    fn cancelling_a_sign_in_ends_it() {
        let sign_ins = SignIns::new();
        let (gate, hold) = mpsc::channel::<()>();
        let row = sign_ins.start(
            &owner(),
            New {
                provider: "test".to_owned(),
                name: "work".to_owned(),
                method: None,
                again: false,
            },
            None,
            move |front| {
                let _ = gate.send(());
                front.ask(&plain_form()).map_err(crate::cli::Failed::run)?;
                Err(crate::cli::Failed::run("the question was answered"))
            },
        );
        hold.recv_timeout(Duration::from_secs(20))
            .expect("the sign-in is up");
        until(&sign_ins, &row.id, State::Waiting);
        let cancelled = sign_ins.cancel(&owner(), &row.id).expect("cancels");
        assert_eq!(cancelled.state, State::Waiting);
        until(&sign_ins, &row.id, State::Cancelled);
        let done = sign_ins.list(&owner(), true);
        let done = wire(done.iter().find(|each| each.id == row.id).expect("kept"));
        assert!(done["outcome"]["error"]["message"].is_string());
        assert_eq!(
            sign_ins.cancel(&owner(), &row.id).expect_err("already").0,
            super::REFUSED
        );
    }
}
