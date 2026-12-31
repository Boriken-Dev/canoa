//! The Store's jobs: an install, update or removal the host carries out on its own thread, kept in a list that lasts as long as the
//! host and not as long as the link that asked for it. One runs at a time (the shelf takes one apply at a time), the others wait in
//! the order they came; each says where it is, to the link that started it and to every link that watches. `store/queue`,
//! `store/jobs` and `store/job_cancel` are the methods; `store/apply` is a job started and followed on its own link.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "threads, channels and the clock are std's"
)]

use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use coqui_acp_api::jsonrpc::Notification;
use coqui_acp_api::{LoginAnswer, LoginForm};
use serde_json::Value;

use super::accounts::{form_params, open_answer};
use super::store_rows::{Applied, JobError, JobProgress, JobQuestion, JobRow, JobState, JobView};
use super::{BAD_PARAMS, NOT_FOUND, REFUSED};
use crate::secrets::ask::{ASK_WAIT, Asked, Asker};
use crate::store::programs::{Event, Sink};

type Failed = (i32, String);

/// Counts the rows made, so that a client that hears one twice, or out of order, keeps the later.
/// Process-wide on purpose: a sequence shared by every home in the process still only grows, so the later-wins rule holds
/// for a client of any one home.
static REVISIONS: AtomicU64 = AtomicU64::new(0);

/// How many ended jobs the list keeps, the oldest going first.
pub(super) const KEPT_ENDED: usize = 50;

/// How many lines of what an install said a job keeps.
const KEPT_LINES: usize = 200;

/// What a job carries out: given where it says things and the flag that asks it to stop, the answer `store/apply` gives.
pub(crate) type Run =
    Box<dyn FnOnce(Arc<dyn Sink>, Arc<AtomicBool>) -> Result<Applied, Failed> + Send>;

/// Where an answer to a question goes.
type Reply = mpsc::Sender<Result<LoginAnswer, String>>;

/// Makes the asker of one question from the context the host names for it.
type SealerFn = Arc<dyn Fn(&str) -> Option<Asker> + Send + Sync>;

/// What a job tells the link that started it.
pub(crate) enum Tell {
    Event(Event),
    /// Its row, whenever its state or its question changes.
    Row(Box<JobView>),
    Done(Result<Applied, Failed>),
}

/// What a job is, as its list row says.
#[derive(Clone, Debug)]
pub(crate) struct Spec {
    /// Who asked for it: the key its questions are sealed to.
    pub(crate) owner: String,
    pub(crate) provider: String,
    pub(crate) program: String,
    pub(crate) title: String,
    pub(crate) action: String,
    pub(crate) version: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Queued,
    Running,
    /// Stopped at a question, which its row holds, until `store/job_answer` or a cancel.
    Waiting,
    Done,
    Failed,
    Cancelled,
}

impl Phase {
    const fn state(self) -> JobState {
        match self {
            Self::Queued => JobState::Queued,
            Self::Running => JobState::Running,
            Self::Waiting => JobState::Waiting,
            Self::Done => JobState::Done,
            Self::Failed => JobState::Failed,
            Self::Cancelled => JobState::Cancelled,
        }
    }

    fn ended(self) -> bool {
        !matches!(self, Self::Queued | Self::Running | Self::Waiting)
    }
}

struct Job {
    id: String,
    spec: Spec,
    phase: Phase,
    waiting_for: Option<String>,
    progress: Option<(String, Option<f64>)>,
    lines: Vec<String>,
    result: Option<Applied>,
    error: Option<Failed>,
    answered_secret: bool,
    created: u128,
    started: Option<u128>,
    ended: Option<u128>,
    run: Option<Run>,
    cancel: Arc<AtomicBool>,
    /// What it asks while it waits, and where the answer goes.
    question: Option<JobQuestion>,
    answer: Option<Reply>,
    /// The form it asks, and what seals the answer to it: the asker, and the question's own key, whose private half stays here.
    form: Option<LoginForm>,
    sealing: Option<(Asker, Asked)>,
    /// The link that started the job and follows it, until it ends or goes.
    attached: Option<mpsc::Sender<Tell>>,
}

impl Job {
    fn row(&self) -> JobView {
        JobView {
            id: self.id.clone(),
            revision: REVISIONS.fetch_add(1, Ordering::SeqCst) + 1,
            provider: self.spec.provider.clone(),
            program: self.spec.program.clone(),
            title: self.spec.title.clone(),
            action: self.spec.action.clone(),
            version: self.spec.version.clone(),
            state: self.phase.state(),
            waiting_for: self.waiting_for.clone(),
            progress: self.progress.as_ref().map(|(text, fraction)| JobProgress {
                text: text.clone(),
                fraction: *fraction,
            }),
            lines: self.lines.clone(),
            result: self.result.clone(),
            question: self.question.clone(),
            error: self.error.as_ref().map(|(code, message)| JobError {
                code: *code,
                message: message.clone(),
            }),
            created: self.created,
            started: self.started,
            ended: self.ended,
        }
    }

    fn tell(&mut self, what: Tell) {
        if let Some(link) = &self.attached
            && link.send(what).is_err()
        {
            self.attached = None;
        }
    }

    fn log_end(&self) {
        let version = self
            .result
            .as_ref()
            .and_then(|result| result.version.as_deref())
            .or(self.spec.version.as_deref());
        let reason = match &self.error {
            Some((_, _)) if self.answered_secret => {
                "the job failed after receiving a secret answer"
            }
            Some((_, message)) => message,
            None => "the job completed",
        };
        tracing::info!(
            action = %self.spec.action,
            program = %self.spec.program,
            version = ?version,
            state = ?self.phase.state(),
            reason,
            "Store job ended"
        );
    }
}

#[derive(Default)]
struct List {
    next: u64,
    jobs: Vec<Job>,
    worker: bool,
}

impl List {
    /// Tells the next queued job what it waits for when the job ahead of it has ended.
    fn advance_after(&mut self, ended: usize) -> Option<JobView> {
        let (before, after) = self.jobs.split_at_mut(ended + 1);
        let next = after.iter_mut().find(|job| !job.phase.ended())?;
        next.waiting_for = before
            .iter()
            .rfind(|job| !job.phase.ended())
            .map(|job| job.spec.title.clone());
        let row = next.row();
        next.tell(Tell::Row(Box::new(row.clone())));
        Some(row)
    }
}

/// The jobs of a host.
#[derive(Default)]
pub(crate) struct Jobs {
    list: Mutex<List>,
    watchers: Mutex<Vec<mpsc::Sender<JobView>>>,
    failed: OnceLock<Arc<dyn Fn() + Send + Sync>>,
    /// What seals a question to the key of the person it is for, by the job's owner; none where the host has no secret to bind with.
    sealer: OnceLock<SealerFn>,
}

/// How long a question's key lasts before the host makes the question a new one: the request is bound for [`ASK_WAIT`], and the
/// person may be away for longer.
const RENEW: Duration = Duration::from_secs(ASK_WAIT.as_secs().saturating_sub(30));

/// Whether a form has a field the person types a secret into.
fn has_secret(schema: &crate::forms::Doc) -> bool {
    !schema.secrets().is_empty()
}

/// Puts the question's key and form in `job`'s row: a new key bound to the form, the old one gone.
fn seal(job: &mut Job, asker: Asker) -> Result<(), String> {
    let form = job
        .form
        .clone()
        .ok_or_else(|| "the job asks nothing".to_owned())?;
    let session = format!("store:{}", job.spec.provider);
    let renewed = form_params(&asker, &form, &session, ASK_WAIT);
    // The key goes whether or not a new one is made.
    job.sealing = None;
    let (params, asked) = renewed?;
    if let Some(question) = job.question.as_mut() {
        question.sealing = Some(params);
    }
    job.sealing = Some((asker, asked));
    Ok(())
}

fn now() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis())
}

fn locked<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Jobs {
    /// What seals a question to its owner's key, told once and kept.
    pub(crate) fn seal_with(
        &self,
        make: impl FnOnce() -> Arc<dyn Fn(&str) -> Option<Asker> + Send + Sync>,
    ) {
        self.sealer.get_or_init(make);
    }

    /// What happens when a job fails (not when it is cancelled), told once and kept.
    pub(crate) fn tell_failures(&self, make: impl FnOnce() -> Arc<dyn Fn() + Send + Sync>) {
        self.failed.get_or_init(make);
    }

    /// Adds a job to the end of the queue; `attach` hears what it says and how it ends. The answer is its row.
    pub(crate) fn submit(
        self: &Arc<Self>,
        spec: Spec,
        run: Run,
        attach: Option<mpsc::Sender<Tell>>,
    ) -> JobView {
        let row = {
            let mut list = locked(&self.list);
            list.next += 1;
            let job = Job {
                id: format!("job-{}", list.next),
                spec,
                phase: Phase::Queued,
                waiting_for: list
                    .jobs
                    .iter()
                    .rfind(|job| !job.phase.ended())
                    .map(|job| job.spec.title.clone()),
                progress: None,
                lines: Vec::new(),
                result: None,
                error: None,
                answered_secret: false,
                created: now(),
                started: None,
                ended: None,
                run: Some(run),
                cancel: Arc::new(AtomicBool::new(false)),
                question: None,
                answer: None,
                form: None,
                sealing: None,
                attached: attach,
            };
            let row = job.row();
            list.jobs.push(job);
            if !list.worker {
                list.worker = true;
                let jobs = Arc::clone(self);
                thread::spawn(move || jobs.work());
            }
            row
        };
        self.broadcast(&row);
        row
    }

    /// The jobs, oldest first.
    pub(crate) fn rows(&self) -> Vec<JobView> {
        locked(&self.list).jobs.iter().map(Job::row).collect()
    }

    /// A channel that gets the row of each job whenever it changes.
    pub(crate) fn watch(&self) -> mpsc::Receiver<JobView> {
        let (sender, receiver) = mpsc::channel();
        locked(&self.watchers).push(sender);
        receiver
    }

    /// Stops the job `id`: a queued one is dropped, a running one is asked to stop and ends as soon as its install does.
    pub(crate) fn cancel(&self, id: &str) -> Result<JobView, Failed> {
        let (row, next) = {
            let mut list = locked(&self.list);
            let index = list
                .jobs
                .iter()
                .position(|job| job.id == id)
                .ok_or((NOT_FOUND, format!("there is no job {id}")))?;
            let job = &mut list.jobs[index];
            match job.phase {
                Phase::Queued => {
                    job.phase = Phase::Cancelled;
                    job.waiting_for = None;
                    job.run = None;
                    job.ended = Some(now());
                    let error = (REFUSED, "cancelled before it started".to_owned());
                    job.error = Some(error.clone());
                    job.log_end();
                    job.tell(Tell::Done(Err(error)));
                    job.attached = None;
                }
                Phase::Running | Phase::Waiting => {
                    job.cancel.store(true, Ordering::SeqCst);
                    // A question nobody will answer now ends the install the way a declined form does, and its key ends with it.
                    job.sealing = None;
                    job.question = None;
                    if let Some(answer) = job.answer.take() {
                        let _ = answer.send(Err("cancelled".to_owned()));
                    }
                }
                _ => {
                    return Err((REFUSED, format!("{id} has ended already")));
                }
            }
            let row = job.row();
            let next = (job.phase == Phase::Cancelled)
                .then(|| list.advance_after(index))
                .flatten();
            (row, next)
        };
        self.broadcast(&row);
        if let Some(next) = next {
            self.broadcast(&next);
        }
        Ok(row)
    }

    /// Gives the job `id` the answer to the question it waits at: `{sealed}`, the application's reply to the question's own key, which
    /// holds the typed values and the secrets sealed; or, for a question with no key (no secret field in it), `{values}`. A secret
    /// is never accepted as text: a `secrets` member is refused. The job goes on.
    pub(crate) fn answer(&self, id: &str, given: &Value) -> Result<JobView, Failed> {
        if given.get("secrets").is_some() {
            return Err((
                BAD_PARAMS,
                "a secret is not sent as text: seal it to the question's key and send `sealed`"
                    .to_owned(),
            ));
        }
        let row = {
            let mut list = locked(&self.list);
            let job = list
                .jobs
                .iter_mut()
                .find(|job| job.id == id)
                .ok_or((NOT_FOUND, format!("there is no job {id}")))?;
            if job.phase != Phase::Waiting || job.answer.is_none() {
                return Err((REFUSED, format!("{id} asks nothing now")));
            }
            let answer = if job.sealing.is_some() {
                let sealed = given
                    .get("sealed")
                    .filter(|_| given.get("values").is_none())
                    .ok_or((
                        BAD_PARAMS,
                        "this question is sealed: answer with `sealed` alone".to_owned(),
                    ))?;
                let (asker, asked) = job
                    .sealing
                    .take()
                    .ok_or((REFUSED, "the question has no key".to_owned()))?;
                match open_answer(&asker, asked, sealed) {
                    Ok(answer) => answer,
                    Err(why) => {
                        // The key was used up by the try: the question is asked again under a new one.
                        let _ = seal(job, asker);
                        let row = job.row();
                        job.tell(Tell::Row(Box::new(row.clone())));
                        drop(list);
                        self.broadcast(&row);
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
                    .ok_or((BAD_PARAMS, "values is not an object".to_owned()))?;
                let values = guatiao_serde::adapt::to_value_in(
                    &Value::Object(plain),
                    coqui_acp_api::guatiao::Alloc::rust(),
                )
                .map_err(|_| (BAD_PARAMS, "values cannot be read".to_owned()))?;
                LoginAnswer::new(values, coqui_acp_api::Credentials::new())
            };
            let reply = job
                .answer
                .take()
                .ok_or((REFUSED, format!("{id} asks nothing now")))?;
            job.answered_secret |= !answer.secrets.expose().is_empty();
            job.phase = Phase::Running;
            job.question = None;
            job.form = None;
            let row = job.row();
            job.tell(Tell::Row(Box::new(row.clone())));
            // The answer is never kept in the row.
            let _ = reply.send(Ok(answer));
            row
        };
        self.broadcast(&row);
        Ok(row)
    }

    /// Takes the link that follows `id` away: what the job says is no longer sent and a question is no longer asked.
    pub(crate) fn detach(&self, id: &str) {
        if let Some(job) = locked(&self.list).jobs.iter_mut().find(|job| job.id == id) {
            job.attached = None;
        }
    }

    fn broadcast(&self, row: &JobView) {
        locked(&self.watchers).retain(|watcher| watcher.send(row.clone()).is_ok());
    }

    fn work(self: Arc<Self>) {
        loop {
            let started = {
                let mut list = locked(&self.list);
                let Some(job) = list.jobs.iter_mut().find(|job| job.phase == Phase::Queued) else {
                    list.worker = false;
                    return;
                };
                job.phase = Phase::Running;
                job.waiting_for = None;
                job.started = Some(now());
                let run = job.run.take();
                let row = job.row();
                job.tell(Tell::Row(Box::new(row.clone())));
                (job.id.clone(), Arc::clone(&job.cancel), run, row)
            };
            let (id, cancel, run, row) = started;
            self.broadcast(&row);
            let sink: Arc<dyn Sink> = Arc::new(JobSink {
                jobs: Arc::clone(&self),
                id: id.clone(),
            });
            let outcome = match run {
                Some(run) => {
                    let stop = Arc::clone(&cancel);
                    std::panic::catch_unwind(AssertUnwindSafe(move || run(sink, stop))).unwrap_or(
                        Err((REFUSED, "the install stopped without an answer".to_owned())),
                    )
                }
                None => Err((REFUSED, "the job has nothing to run".to_owned())),
            };
            let stopped = cancel.load(Ordering::SeqCst);
            let failed = outcome.is_err() && !stopped;
            let (row, next) = {
                let mut list = locked(&self.list);
                let Some(index) = list.jobs.iter().position(|job| job.id == id) else {
                    continue;
                };
                let job = &mut list.jobs[index];
                job.ended = Some(now());
                job.phase = match (&outcome, stopped) {
                    (Ok(_), _) => Phase::Done,
                    (Err(_), true) => Phase::Cancelled,
                    (Err(_), false) => Phase::Failed,
                };
                match &outcome {
                    Ok(result) => job.result = Some(result.clone()),
                    Err(error) => job.error = Some(error.clone()),
                }
                job.progress = None;
                job.question = None;
                job.sealing = None;
                job.form = None;
                job.log_end();
                job.tell(Tell::Done(outcome));
                job.attached = None;
                let row = job.row();
                let next = list.advance_after(index);
                prune(&mut list.jobs);
                (row, next)
            };
            self.broadcast(&row);
            if let Some(next) = next {
                self.broadcast(&next);
            }
            if failed && let Some(told) = self.failed.get() {
                told();
            }
        }
    }
}

/// Drops the oldest ended jobs past what the list keeps.
fn prune(jobs: &mut Vec<Job>) {
    let ended = jobs.iter().filter(|job| job.phase.ended()).count();
    let mut drop = ended.saturating_sub(KEPT_ENDED);
    jobs.retain(|job| {
        if drop > 0 && job.phase.ended() {
            drop -= 1;
            false
        } else {
            true
        }
    });
}

#[cfg(test)]
mod queue_tests {
    use super::{Applied, Arc, Duration, Jobs, Spec, Tell, mpsc};

    #[test]
    fn a_queued_store_job_names_the_job_ahead_even_after_a_cancellation() {
        let jobs = Arc::new(Jobs::default());
        let spec = |title: &str| Spec {
            owner: "test".to_owned(),
            provider: "test".to_owned(),
            program: title.to_owned(),
            title: title.to_owned(),
            action: "install".to_owned(),
            version: None,
        };
        let (release, held) = mpsc::channel();
        let (ended, outcome) = mpsc::channel();
        jobs.submit(
            spec("First"),
            Box::new(move |_, _| {
                let _ = held.recv();
                Ok(Applied {
                    applied: true,
                    version: None,
                    dir: None,
                    lines: None,
                    job: None,
                })
            }),
            Some(ended),
        );
        let second = jobs.submit(spec("Second"), Box::new(|_, _| unreachable!()), None);
        let (updates, rows) = mpsc::channel();
        let third = jobs.submit(
            spec("Third"),
            Box::new(|_, _| unreachable!()),
            Some(updates),
        );
        let initial = serde_json::to_value(&third).expect("a row");
        jobs.cancel(&second.id).expect("cancels second");
        let updated = rows.recv_timeout(Duration::from_secs(1));
        jobs.cancel(&third.id).expect("cancels third");
        release.send(()).expect("lets the first finish");
        while !matches!(
            outcome
                .recv_timeout(Duration::from_secs(5))
                .expect("the worker reported its result"),
            Tell::Done(_)
        ) {}
        assert_eq!(initial["waiting_for"], "Second");
        let Ok(Tell::Row(updated)) = updated else {
            panic!("the queued job was not updated")
        };
        let updated = serde_json::to_value(&*updated).expect("an updated row");
        assert_eq!(updated["waiting_for"], "First");
    }
}

/// Where a running job says things and asks its questions.
struct JobSink {
    jobs: Arc<Jobs>,
    id: String,
}

impl Sink for JobSink {
    fn event(&self, event: Event) {
        let row = {
            let mut list = locked(&self.jobs.list);
            let Some(job) = list.jobs.iter_mut().find(|job| job.id == self.id) else {
                return;
            };
            match &event {
                Event::Say(line) => {
                    job.lines.push(line.clone());
                    if job.lines.len() > KEPT_LINES {
                        job.lines.remove(0);
                    }
                }
                Event::Progress(progress) => {
                    let fraction = progress.total.filter(|total| *total > 0).map(|total| {
                        #[allow(clippy::cast_precision_loss, reason = "a fraction for a bar")]
                        let fraction = progress.done as f64 / total as f64;
                        fraction.clamp(0.0, 1.0)
                    });
                    job.progress = Some((progress.label.clone(), fraction));
                }
            }
            job.tell(Tell::Event(event));
            job.row()
        };
        self.jobs.broadcast(&row);
    }

    fn ask(&self, form: LoginForm) -> Result<LoginAnswer, String> {
        let schema = crate::forms::Doc::new(form.schema.clone());
        let (reply, answer) = mpsc::channel();
        let row = {
            let mut list = locked(&self.jobs.list);
            let job = list
                .jobs
                .iter_mut()
                .find(|job| job.id == self.id)
                .ok_or_else(|| "the job is gone".to_owned())?;
            if job.cancel.load(Ordering::SeqCst) {
                return Err("cancelled".to_owned());
            }
            let asker = self
                .jobs
                .sealer
                .get()
                .and_then(|make| make(&job.spec.owner));
            if asker.is_none() && has_secret(&schema) {
                return Err(
                    "this host has no secret to seal a typed answer with, so it cannot ask"
                        .to_owned(),
                );
            }
            job.question = Some(JobQuestion {
                title: form.title.clone(),
                schema,
                sealing: None,
            });
            job.form = Some(form);
            if let Some(asker) = asker {
                // The key is made as the job starts to wait and ends with the answer, a cancel or the job.
                if let Err(why) = seal(job, asker) {
                    job.question = None;
                    job.form = None;
                    return Err(why);
                }
            }
            job.phase = Phase::Waiting;
            job.answer = Some(reply);
            let row = job.row();
            job.tell(Tell::Row(Box::new(row.clone())));
            row
        };
        self.jobs.broadcast(&row);
        // No time limit on the person: a key that ran out is replaced by a new one in the same question.
        loop {
            match answer.recv_timeout(RENEW) {
                Ok(Ok(answer)) => return Ok(answer),
                Ok(Err(why)) => return Err(why),
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err("the person gave no answer".to_owned());
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    let row = {
                        let mut list = locked(&self.jobs.list);
                        let Some(job) = list.jobs.iter_mut().find(|job| job.id == self.id) else {
                            return Err("the job is gone".to_owned());
                        };
                        if job.phase != Phase::Waiting {
                            continue;
                        }
                        let Some((asker, _)) = job.sealing.take() else {
                            continue;
                        };
                        let _ = seal(job, asker);
                        let row = job.row();
                        job.tell(Tell::Row(Box::new(row.clone())));
                        row
                    };
                    self.jobs.broadcast(&row);
                }
            }
        }
    }
}

/// What a link that watches the jobs has been sent and not yet written.
#[derive(Default)]
pub(crate) struct Watch {
    changes: Mutex<Option<mpsc::Receiver<JobView>>>,
}

impl Watch {
    /// Begins to hear of every change.
    pub(crate) fn start(&self, jobs: &Jobs) {
        let mut changes = locked(&self.changes);
        if changes.is_none() {
            *changes = Some(jobs.watch());
        }
    }

    /// The `store/job` notifications waiting to be written, the latest row of each job once.
    pub(crate) fn pending(&self) -> Vec<Vec<u8>> {
        let changes = locked(&self.changes);
        let Some(changes) = changes.as_ref() else {
            return Vec::new();
        };
        let mut latest: Vec<JobView> = Vec::new();
        while let Ok(row) = changes.try_recv() {
            match latest.iter().position(|seen| seen.id == row.id) {
                Some(at) => latest[at] = row,
                None => latest.push(row),
            }
        }
        latest
            .into_iter()
            .filter_map(|job| {
                serde_json::to_vec(&Notification::new("store/job", JobRow { job })).ok()
            })
            .collect()
    }
}
