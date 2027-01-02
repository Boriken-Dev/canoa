//! The seats of a home: each run on a login holds a seat in `HOME/runs/runs.sqlite3` (coqui-acp-seats' tables beside the runs'), so
//! every process that opens the home counts the same runs, and a role member's `max_concurrent` binds across them. A pick and the
//! seat it takes are one write; a seat lasts [`TTL`] unless its holder renews it every [`RENEW`]; a process that ended has its
//! seats taken away by the next take on this machine, and a seat whose holder stopped renewing lapses by the database's clock.
//!
//! What holds a seat: a task a role gave (a run's, or one a host's session handed out), from its pick to its end; and a session the
//! person started, from when its agent's program starts to when it ends, kept over the cap if need be, since nobody's own session
//! is refused for a count. A turn takes none of its own.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "paths, locks and the clock are std's"
)]

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use coqui_acp_seats::{Error as SeatError, Holder, Lifetime, Room, Seat, Seats, TakeError, Taken};

use super::records::{self, Runs};

/// How long a seat lasts unless renewed.
pub(crate) const TTL: Duration = Duration::from_secs(60);
/// How often its holder renews it.
pub(crate) const RENEW: Duration = Duration::from_secs(20);

/// The prefix of the account of an agent entry that is no harness: no sign-in is known of it, so its runs count under its name.
const AGENT: &str = "agent:";

/// The login a run on `agent` with `account` (a name of canoa.cfg, or none for the entry's first) uses, as seats, readings and a
/// run's row name it: an account of `[host.accounts]` by its name; the program's own login as `local:<harness>`, or
/// `local:<harness>:<folder>` for an entry's `login_dir`; a pool by the first of its accounts; an agent entry that is no harness
/// as `agent:<entry>`. `None` for an entry canoa.cfg does not have.
pub(crate) fn login_of(
    config: &crate::config::Config,
    agent: &str,
    account: Option<&str>,
) -> Option<String> {
    use crate::config::{AccountConfig, EntryKind};
    let entry = config.entries.iter().find(|entry| entry.name == agent)?;
    let EntryKind::Harness {
        harness,
        options,
        accounts,
        ..
    } = &entry.kind
    else {
        return Some(account.map_or_else(|| agent_login(agent), str::to_owned));
    };
    let mut name = account.or_else(|| accounts.first().map(String::as_str));
    // A pool's runs count on the account it would take first.
    if let Some(pool) = name.and_then(|name| config.pools.get(name)) {
        name = pool.accounts.first().map(String::as_str);
    }
    match name {
        Some(name) if name != coqui_acp_api::LOCAL_ACCOUNT => Some(name.to_owned()),
        _ => {
            let mut local = AccountConfig::local(harness);
            if let Some(folder) = &options.login_dir {
                local.id = crate::kind::login_dir::usage_id(folder, harness);
            }
            Some(account_login(coqui_acp_api::LOCAL_ACCOUNT, &local))
        }
    }
}

/// The login of the account `name` of canoa.cfg, as [`login_of`] names it: the program's own login by its usage id, any other
/// account by its name.
pub(crate) fn account_login(name: &str, account: &crate::config::AccountConfig) -> String {
    login_named(name, || account.usage_id())
}

/// The login of an account the host holds under `name`, whose usage id `usage_id` gives: its name, or its usage id for the
/// program's own login, which every harness has under one name.
pub(crate) fn login_named(name: &str, usage_id: impl FnOnce() -> String) -> String {
    if name == coqui_acp_api::LOCAL_ACCOUNT {
        usage_id()
    } else {
        name.to_owned()
    }
}

/// `login` as a person is shown it: a login folder in it by its plain path. What is kept names the folder as the file system
/// does, which on Windows begins `\\?\`, and stays so, since readings and seats are kept under it.
pub(crate) fn shown_login(login: &str) -> std::borrow::Cow<'_, str> {
    let Some(at) = login.find(r"\\?\") else {
        return login.into();
    };
    let (named, folder) = login.split_at(at);
    let folder = crate::share::plain(std::path::Path::new(folder));
    format!("{named}{}", folder.display()).into()
}

/// The login of the agent entry `agent` that is no harness: no sign-in is known of it, so its runs count under its name.
pub(crate) fn agent_login(agent: &str) -> String {
    format!("{AGENT}{agent}")
}

/// What one of this process's seats is held for.
#[derive(Clone, Debug)]
struct Kept {
    account: String,
    project: Option<String>,
}

/// The seats this process holds in one home, and the write that takes, keeps, renews and gives them back.
pub(crate) struct SeatBook {
    runs: Runs,
    seats: Seats,
    readings: super::readings::Readings,
    reading_locks: std::path::PathBuf,
    holder: Holder,
    lifetime: Lifetime,
    held: Mutex<BTreeMap<String, Kept>>,
    renewed: Mutex<Instant>,
    /// What every seat this process takes works on, when the caller said: a runner's `--project`.
    project: Option<String>,
}

impl core::fmt::Debug for SeatBook {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter
            .debug_struct("SeatBook")
            .field("holder", &self.holder.id)
            .finish_non_exhaustive()
    }
}

/// Why a seat could not be had.
#[derive(Debug)]
pub(crate) enum Refused<R> {
    /// The decision found no member with room.
    Choice(R),
    /// The database refused.
    Failed(String),
}

/// Whether the process `pid`, recorded as started at `started`, still runs: a process the table cannot place counts as running, and
/// one that started at another time took a dead one's id.
pub(crate) fn alive(pid: u32, started: i64) -> bool {
    use crate::usage_splice::{Started, started as started_at};
    match started_at(pid) {
        Started::Gone => false,
        Started::At(at) => started == 0 || i64::try_from(at).ok() == Some(started),
        Started::Unknown => true,
    }
}

/// This machine, as the seats name the host of a holder.
fn this_machine() -> String {
    crate::native::computer_name()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| "this-computer".to_owned())
}

impl SeatBook {
    /// The seats of the home whose runs are kept under `dir` (`HOME/runs`), held by this process under a name `kind` begins
    /// (`host`, `runner`).
    ///
    /// # Errors
    ///
    /// The runs' database could not be opened.
    pub(crate) fn open(
        dir: &Path,
        kind: &str,
        project: Option<&str>,
    ) -> Result<Arc<Self>, records::Error> {
        let runs = Runs::open(dir)?;
        let pid = std::process::id();
        let holder = Holder::new(
            format!("{kind}:{pid}:{}", super::new_id()),
            this_machine(),
            pid,
            super::own_start().unwrap_or(0),
        );
        let lifetime =
            Lifetime::new(TTL, RENEW).map_err(|error| records::Error::Seats(error.to_string()))?;
        Ok(Arc::new(Self {
            runs,
            seats: Seats::new(),
            readings: super::readings::Readings::new().map_err(records::Error::Db)?,
            reading_locks: dir.join("reading-locks"),
            holder,
            lifetime,
            held: Mutex::new(BTreeMap::new()),
            renewed: Mutex::new(Instant::now()),
            project: project.map(str::to_owned),
        }))
    }

    fn held(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, Kept>> {
        self.held
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Places `run` on one of `candidates` (logins, one per member in the pool's order) in one write: the seats of this machine's
    /// ended processes are taken away first, then `choose` is handed the live counts and the database's time and answers the
    /// candidate. `choose` may run more than once and must act on nothing outside.
    ///
    /// # Errors
    ///
    /// `choose`'s refusal, or the database's.
    pub(crate) fn take<R>(
        &self,
        run: &str,
        project: Option<&str>,
        candidates: &[String],
        mut choose: impl FnMut(&Room) -> Result<usize, R>,
    ) -> Result<Taken, Refused<R>> {
        let project = project.or(self.project.as_deref());
        let host = self.holder.host.clone();
        let taken = self.runs.store().write(|tx| {
            let mut held = self.seats.hold(tx, &[])?;
            held.drop_dead(&host, alive)?;
            held.take(
                run,
                &self.holder,
                project,
                self.lifetime,
                candidates,
                &mut choose,
            )
        });
        match taken {
            Ok(taken) => {
                self.held().insert(
                    run.to_owned(),
                    Kept {
                        account: taken.seat.account.clone(),
                        project: project.map(str::to_owned),
                    },
                );
                Ok(taken)
            }
            Err(TakeError::Refused(why)) => Err(Refused::Choice(why)),
            Err(TakeError::Seats(error)) => Err(Refused::Failed(error.to_string())),
            Err(_) => Err(Refused::Failed("the seat could not be taken".to_owned())),
        }
    }

    /// Puts `run` on `account` whatever its count: a session the person started, which is never refused for a full account, and a
    /// run that goes on after its seat lapsed.
    ///
    /// # Errors
    ///
    /// The database refused.
    pub(crate) fn keep(
        &self,
        run: &str,
        project: Option<&str>,
        account: &str,
    ) -> Result<Seat, String> {
        let project = project.or(self.project.as_deref());
        let kept = self.write_kept(run, project, account)?;
        self.held().insert(
            run.to_owned(),
            Kept {
                account: account.to_owned(),
                project: project.map(str::to_owned),
            },
        );
        Ok(kept)
    }

    fn write_kept(&self, run: &str, project: Option<&str>, account: &str) -> Result<Seat, String> {
        self.runs
            .store()
            .write(|tx| -> Result<Seat, SeatError> {
                self.seats
                    .hold(tx, &[])?
                    .keep(run, &self.holder, project, account, self.lifetime)
            })
            .map_err(|error| error.to_string())
    }

    /// Writes the lapsed seat of `run` again. A run that ended while it was written gave its seat back before this one was there,
    /// so nothing else would take it away: it is given back here.
    fn keep_lapsed(&self, run: &str, kept: &Kept) -> Result<(), String> {
        self.write_kept(run, kept.project.as_deref(), &kept.account)?;
        if !self.held().contains_key(run) {
            self.give_back(run);
        }
        Ok(())
    }

    /// Puts what is never refused for a count (a session the person started, a task given to an agent by its name) on `login`
    /// until the ticket is dropped, over the cap if need be, the run's id beginning with `kind`; `None`, logged, when the
    /// database refused: it runs uncounted.
    pub(crate) fn keep_over(self: &Arc<Self>, kind: &str, login: String) -> Option<Ticket> {
        let run = format!("{kind}-{}", super::new_id());
        match self.keep(&run, None, &login) {
            Ok(_) => Some(Ticket::new(Arc::clone(self), run)),
            Err(why) => {
                tracing::warn!("a {kind}'s run is not counted on its login: {why}");
                None
            }
        }
    }

    /// The last usage reading of `login`, of any age; `None` when it was never read or the database refused (logged).
    pub(crate) fn reading(&self, login: &str) -> Option<super::readings::Last> {
        self.readings
            .last(&self.runs, login)
            .inspect_err(|error| tracing::warn!("a usage reading could not be looked up: {error}"))
            .ok()
            .flatten()
    }

    /// Makes an allowance reading in the home's shared cache.
    pub(crate) fn ask_usage(
        &self,
        login: &str,
        refresh: bool,
        ask: impl FnOnce() -> Result<crate::options::UsageRead, String>,
    ) -> Result<crate::options::UsageRead, String> {
        self.readings
            .ask_usage(&self.runs, &self.reading_locks, login, refresh, ask)
    }

    /// Seeds the home's readings for a test.
    #[cfg(test)]
    pub(crate) fn record_reading(
        &self,
        login: &str,
        read: Result<&coqui_acp_api::UsageReport, &str>,
    ) {
        if let Err(error) = self.readings.seed(&self.runs, login, read) {
            tracing::warn!("a usage reading was not kept: {error}");
        }
    }

    /// Keeps that a turn of `login` on `model` ran into a limit that lapses at `until`, for every process of the home; `false`,
    /// logged, when the database refused. One that said no time holds longer each time it comes back.
    pub(crate) fn note_limit(&self, login: &str, model: Option<&str>, until: Option<i64>) -> bool {
        self.readings
            .note_limit(
                &self.runs,
                (login, model),
                until,
                super::readings::LimitNote::default(),
            )
            .inspect_err(|error| tracing::warn!("a login's limit was not kept: {error}"))
            .is_ok()
    }

    /// As [`Self::note_limit`], carrying the kind and cleaned service words of `hit`. A credit refusal applies to the whole
    /// login regardless of `model`.
    pub(crate) fn note_limit_hit(
        &self,
        login: &str,
        model: Option<&str>,
        hit: &coqui_acp_api::LimitHit,
    ) -> bool {
        let until = crate::usage_splice::lapses_at(hit);
        let note = super::readings::LimitNote::from_hit(hit);
        self.readings
            .note_limit(&self.runs, (login, model), until, note)
            .inspect_err(|error| tracing::warn!("a login's limit was not kept: {error}"))
            .is_ok()
    }

    /// A turn of `login` on `model` ended well with allowance left: the limit kept for the two, if one is, is over, and so is
    /// any credit refusal on `login` (since a good turn proves the account has credit again) and any lapsed limit that named no
    /// model.
    pub(crate) fn lift_limit(&self, login: &str, model: Option<&str>) {
        let now = crate::usage_splice::unix_now();
        // Turns end far more often than limits are kept: most need no write.
        let lifted = self.readings.limits(&self.runs, login).and_then(|limits| {
            limits
                .iter()
                .filter(|limit| {
                    limit.named() == model
                        || limit.is_credit()
                        || (limit.named().is_none() && limit.until <= now)
                })
                .try_for_each(|limit| self.readings.lift_limit(&self.runs, (login, limit.named())))
        });
        if let Err(error) = lifted {
            tracing::warn!("a login's limit was not lifted: {error}");
        }
    }

    /// Until when a limit holds `login` out of a turn on `model` at `now`: none once it lapsed, or once a reading made after it
    /// shows room for that model. A limit of another model does not hold it.
    pub(crate) fn limited_until(&self, login: &str, model: Option<&str>, now: i64) -> Option<i64> {
        self.latest_limit(login, now, |_| model.map(str::to_owned))
    }

    /// Until when a limit holds `login` out of a turn on one of its models at least, whichever.
    pub(crate) fn limited_for_some_model(&self, login: &str, now: i64) -> Option<i64> {
        self.latest_limit(login, now, |limit| limit.named().map(str::to_owned))
    }

    /// The end of the last limit of `login` that holds a turn on the model `asked` gives for it.
    fn latest_limit(
        &self,
        login: &str,
        now: i64,
        asked: impl Fn(&super::readings::Limit) -> Option<String>,
    ) -> Option<i64> {
        let limits = self
            .readings
            .limits(&self.runs, login)
            .inspect_err(|error| tracing::warn!("a login's limit could not be looked up: {error}"))
            .unwrap_or_default();
        if limits.is_empty() {
            return None;
        }
        let last = self.reading(login);
        limits
            .iter()
            .filter(|limit| limit.holds(asked(limit).as_deref(), last.as_ref(), now))
            .map(|limit| limit.until)
            .max()
    }

    /// The last refusal of `login` on `model` while nothing since says that it has room: when it was noted, its kind and the
    /// service's own words.
    pub(crate) fn last_refusal(
        &self,
        login: &str,
        model: Option<&str>,
        now: i64,
    ) -> Option<super::readings::Refusal> {
        let limits = self.readings.limits(&self.runs, login).unwrap_or_default();
        let last = self.reading(login);
        limits
            .into_iter()
            .filter(|limit| limit.unanswered(model, last.as_ref(), now))
            .max_by_key(|limit| limit.noted_at)
            .map(|limit| super::readings::Refusal {
                at: limit.noted_at.seconds(),
                kind: limit.kind,
                said: limit.said,
            })
    }

    /// When `login` was last refused a turn on `model`, while nothing since says that it has room: no reading, and no turn
    /// that ended well.
    #[cfg(test)]
    pub(crate) fn refused_at(&self, login: &str, model: Option<&str>, now: i64) -> Option<i64> {
        self.last_refusal(login, model, now)
            .map(|refusal| refusal.at)
    }

    /// Gives back the seat of `run`, if this process holds one.
    pub(crate) fn release(&self, run: &str) {
        if self.held().remove(run).is_some() {
            self.give_back(run);
        }
    }

    fn give_back(&self, run: &str) {
        let released = self.runs.store().write(|tx| -> Result<u64, SeatError> {
            self.seats.hold(tx, &[])?.release(&self.holder.id, &[run])
        });
        if let Err(error) = released {
            tracing::warn!(
                run,
                "a seat was not given back, and lapses by itself: {error}"
            );
        }
    }

    /// Renews every seat this process holds when [`RENEW`] has passed since the last time; a seat that lapsed meanwhile (the
    /// computer slept, the clock moved, the process stalled) is kept on the login its run uses, since the run goes on.
    pub(crate) fn renew_due(&self) {
        {
            let mut renewed = self
                .renewed
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if renewed.elapsed() < RENEW {
                return;
            }
            *renewed = Instant::now();
        }
        self.renew_now();
    }

    /// Renews this book's seats from a thread of its own until `stopped` is raised or the book is let go, and answers the
    /// thread: a host's, whose sessions and tasks come and go while it serves.
    pub(crate) fn renew_in_background(
        self: &Arc<Self>,
        stopped: Arc<core::sync::atomic::AtomicBool>,
    ) -> Option<std::thread::JoinHandle<()>> {
        let book = Arc::downgrade(self);
        let started = std::thread::Builder::new()
            .name("canoa-seats".to_owned())
            .spawn(move || {
                // Looked at often, so that the host's end waits for no sleep.
                let mut looked = Instant::now();
                while !stopped.load(core::sync::atomic::Ordering::SeqCst) {
                    if looked.elapsed() >= Duration::from_secs(1) {
                        let Some(book) = book.upgrade() else { break };
                        book.renew_due();
                        looked = Instant::now();
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
            });
        started
            .inspect_err(|error| {
                tracing::warn!(
                    "the seats are not renewed, and lapse while their runs go on: {error}"
                );
            })
            .ok()
    }

    /// Renews every seat this process holds now.
    pub(crate) fn renew_now(&self) {
        let held: Vec<(String, Kept)> = self
            .held()
            .iter()
            .map(|(run, kept)| (run.clone(), kept.clone()))
            .collect();
        if held.is_empty() {
            return;
        }
        let runs: Vec<&str> = held.iter().map(|(run, _)| run.as_str()).collect();
        let lost = self
            .runs
            .store()
            .write(|tx| -> Result<Vec<String>, SeatError> {
                self.seats
                    .hold(tx, &[])?
                    .renew(&self.holder.id, &runs, self.lifetime)
            });
        let lost = match lost {
            Ok(lost) => lost,
            Err(error) => {
                tracing::warn!("the seats were not renewed, and are tried again: {error}");
                return;
            }
        };
        for run in lost {
            // Released meanwhile by this process: nothing to keep.
            let Some(kept) = self.held().get(&run).cloned() else {
                continue;
            };
            tracing::info!(
                run,
                "a seat lapsed while its run went on: it is kept on the login the run uses"
            );
            if let Err(why) = self.keep_lapsed(&run, &kept) {
                tracing::warn!(run, "a lapsed seat was not kept, and is tried again: {why}");
            }
        }
    }

    /// The `Room` a take would be handed for `accounts` now, removing nothing: what a listing shows.
    ///
    /// # Errors
    ///
    /// The database refused.
    pub(crate) fn counts(&self, accounts: &[String]) -> Result<Room, String> {
        counts_in(&self.runs, &self.seats, accounts)
    }
}

/// The `Room` of `accounts` in `runs`, read in a transaction that writes nothing.
///
/// # Errors
///
/// The database refused.
pub(crate) fn counts_in(runs: &Runs, seats: &Seats, accounts: &[String]) -> Result<Room, String> {
    runs.store()
        .read(|tx| -> Result<Room, SeatError> { seats.counts(tx, accounts) })
        .map_err(|error| error.to_string())
}

/// Keeps a seat a pick took until it is dropped: a task's attempt holds it from its pick to its end, however that end comes.
#[derive(Debug)]
pub(crate) struct Ticket {
    book: Arc<SeatBook>,
    run: String,
}

impl Ticket {
    pub(crate) const fn new(book: Arc<SeatBook>, run: String) -> Self {
        Self { book, run }
    }
}

impl PartialEq for Ticket {
    fn eq(&self, other: &Self) -> bool {
        self.run == other.run
    }
}

impl Eq for Ticket {}

impl Drop for Ticket {
    fn drop(&mut self) {
        self.book.release(&self.run);
    }
}

#[cfg(test)]
#[path = "seats_tests.rs"]
mod tests;
