//! The runs of a home, kept in `HOME/runs/runs.sqlite3` through coqui-db's records: one row a run, written by the runner that
//! holds it and read by every command that lists or waits. A runner holds its row by a claim taken through coqui-db's `Claims`
//! and renewed until it ends; a row that is not final, whose claim lapsed and whose runner is gone is a run whose runner ended
//! without saying how its task ended, which every reader shows as `lost`. The clock alone never makes a run lost: a laptop that
//! slept, or a clock moved forward, finds its runners still there.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "paths and the clock are std's"
)]

use std::path::Path;
use std::time::Duration;

use coqui_acp_api::guatiao::{FromValue, Schema, ToValue};
use coqui_db::records::{Expr, Filter, Order, RecordSchema, Step, Store, Table};
use coqui_db::{Claims, Location, Settings, Value};

/// The file the rows are kept in, under `HOME/runs`.
pub(crate) const FILE: &str = "runs.sqlite3";
/// The table of runs.
const RUNS: &str = "runs";
/// The schema's name and version.
const SCHEMA: &str = "canoa_runs";
/// Version 2 adds `follows`, `followed_by`, `depth` and `config`.
const VERSION: i64 = 2;
/// How long a claim lasts unless renewed, and how often the runner renews it.
pub(crate) const CLAIM: Duration = Duration::from_secs(20);
pub(crate) const RENEW: Duration = Duration::from_secs(5);

/// The states a run's row can be in: A2A's task states by their wire names, and `lost`.
pub(crate) mod state {
    pub(crate) const STARTING: &str = "starting";
    pub(crate) const SUBMITTED: &str = "submitted";
    pub(crate) const WORKING: &str = "working";
    pub(crate) const INPUT_REQUIRED: &str = "input_required";
    pub(crate) const COMPLETED: &str = "completed";
    pub(crate) const FAILED: &str = "failed";
    pub(crate) const CANCELED: &str = "canceled";
    pub(crate) const REJECTED: &str = "rejected";
    pub(crate) const LOST: &str = "lost";

    /// Whether nothing comes after `state`.
    pub(crate) fn is_final(state: &str) -> bool {
        matches!(state, COMPLETED | FAILED | CANCELED | REJECTED | LOST)
    }
}

/// One run, as its row holds it.
#[derive(ToValue, FromValue, Schema, serde::Serialize, Clone, Debug, Default, PartialEq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct Run {
    /// The run's id, which is also its task's.
    pub(crate) id: String,
    /// The A2A context the task belongs to.
    pub(crate) context_id: Option<String>,
    /// The role it was given to, when one was.
    pub(crate) role: Option<String>,
    /// The member of the role that took it.
    pub(crate) member: Option<String>,
    /// The login it ran on: an account of canoa.cfg by name, or `local:<harness>` for the program's usual login (the caller's
    /// variables that would choose another taken out), `local:<harness>:<folder>` for an entry's `login_dir`.
    pub(crate) login: Option<String>,
    /// The agent entry.
    pub(crate) agent: Option<String>,
    pub(crate) model: Option<String>,
    /// The folder the agent works in.
    pub(crate) folder: String,
    pub(crate) project: Option<String>,
    pub(crate) title: Option<String>,
    /// One of [`state`]'s, never `lost`: that is a reading of a row whose runner is gone.
    pub(crate) state: String,
    /// The kind of the last update the runner saw, and when, in Unix milliseconds; for a task that never began, why
    /// ([`super::refusal`]).
    pub(crate) last_kind: Option<String>,
    pub(crate) last_at: Option<i64>,
    /// The agent's own session id.
    pub(crate) session_id: Option<String>,
    /// The process that answers for the run: the command that made the row until its runner holds it, then the runner.
    pub(crate) pid: Option<i64>,
    /// When that process started, in the system's own count, so a process that later took its id is not taken for it.
    pub(crate) pid_started: Option<i64>,
    /// Where the runner answers: `pipe:NAME` or `unix:PATH`.
    pub(crate) pipe: Option<String>,
    /// The id of the key the runner proves on its pipe, the only one a caller takes there.
    pub(crate) runner_key: Option<String>,
    /// Unix milliseconds.
    pub(crate) created: i64,
    pub(crate) ended: Option<i64>,
    /// What the task's session spent, in millionths of a dollar, when its agent said.
    pub(crate) spend: Option<i64>,
    /// The runner that holds the row, and until when, in Unix seconds by the database's clock.
    pub(crate) claimed_by: Option<String>,
    pub(crate) claimed_until: Option<f64>,
    /// Why the run ended before its task began, in words.
    pub(crate) why: Option<String>,
    /// The reasoning effort asked for.
    pub(crate) effort: Option<String>,
    /// How the role's members were ordered, when the run asked.
    pub(crate) strategy: Option<String>,
    /// The A2A task as A2A writes it (its JSON form), the last the runner saw, without its history, which holds the brief.
    pub(crate) task: Option<String>,
    /// The run this one follows up: its agent's session goes on here, in its context.
    pub(crate) follows: Option<String>,
    /// The run that follows this one up, once one was started: a run is followed up once.
    pub(crate) followed_by: Option<String>,
    /// How deep in runs it is: 1 for a run a person started, one more for each run's agent it was started from.
    pub(crate) depth: Option<i64>,
    /// The canoa.cfg the run was started with, as `--config` or `CANOA_CONFIG` named it, each file by its absolute path; none for
    /// the usual layers. A follow-up is started with it too.
    pub(crate) config: Option<String>,
}

impl Run {
    /// The state a reader shows at `now` (Unix seconds by the database's clock): the row's, or `lost` for a row that is not final,
    /// whose claim lapsed and whose runner `gone` says is no more. `gone` is asked only of such a row.
    pub(crate) fn shown_state(&self, now: f64, gone: impl FnOnce(&Self) -> bool) -> &str {
        if !state::is_final(&self.state)
            && self.claimed_until.is_none_or(|until| until < now)
            && gone(self)
        {
            state::LOST
        } else {
            &self.state
        }
    }
}

fn table() -> Table<Run> {
    Table::new::<Run>(RUNS).key(&["id"]).index(&["created"])
}

fn claims() -> Claims {
    Claims::new(RUNS)
        .key("id")
        .holder("claimed_by")
        .until("claimed_until")
}

/// The runs of one home.
pub(crate) struct Runs {
    store: Store,
    table: Table<Run>,
}

impl core::fmt::Debug for Runs {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.debug_struct("Runs").finish_non_exhaustive()
    }
}

/// Why the rows could not be read or written.
#[derive(Debug)]
pub(crate) enum Error {
    /// The folder could not be made.
    Folder(std::io::Error),
    /// The database refused.
    Db(coqui_db::Error),
    /// The seats refused what they were asked.
    Seats(String),
}

impl From<coqui_db::Error> for Error {
    fn from(error: coqui_db::Error) -> Self {
        Self::Db(error)
    }
}

impl core::fmt::Display for Error {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Folder(error) => write!(formatter, "the runs' folder: {error}"),
            Self::Db(error) => write!(formatter, "the runs' records: {error}"),
            Self::Seats(error) => write!(formatter, "the runs' seats: {error}"),
        }
    }
}

/// What a runner's claim on its run came to.
#[derive(Debug)]
pub(crate) enum Claimed {
    /// The run is the runner's now, as its row holds it.
    Held(Box<Run>),
    /// There is no such run.
    Missing,
    /// Another runner holds it, or held it: a run is held once, from its start.
    Taken,
    /// It already ended, in this state.
    Over(String),
}

impl Runs {
    /// Opens (making when absent) the rows under `dir`, which is `HOME/runs`: the folder and the file this user's alone, whoever
    /// made them, since a brief and what the agent answered are kept there.
    ///
    /// # Errors
    ///
    /// The folder or the database could not be made or opened.
    pub(crate) fn open(dir: &Path) -> Result<Self, Error> {
        crate::control::owned_dir(dir).map_err(Error::Folder)?;
        let file = dir.join(FILE);
        // coqui-db makes a new file this user's alone; one that is there is brought to it. SQLite gives its journal and
        // write-ahead files the database file's mode.
        canoa::owned_files::restrict(&file, 0o600).map_err(Error::Folder)?;
        let table = table();
        let schema = RecordSchema::builder(SCHEMA, VERSION)
            .table(&table)
            .step(2, Step::add_column(RUNS, "follows"))
            .step(2, Step::add_column(RUNS, "followed_by"))
            .step(2, Step::add_column(RUNS, "depth"))
            .step(2, Step::add_column(RUNS, "config"))
            .build()?;
        let mut store = Store::open(Location::file(&file), &schema, Settings::default())?;
        // The seats and the usage readings live beside the runs, each its own schema, so one write can take a seat and change a
        // run's row.
        store.attach(coqui_acp_seats::Seats::new().schema())?;
        let readings = super::readings::Readings::new()?;
        store.attach(readings.schema())?;
        store.attach(readings.limits_schema())?;
        store.attach(readings.failures_schema())?;
        Ok(Self { store, table })
    }

    /// The store the runs, the seats and the readings are kept in.
    pub(crate) const fn store(&self) -> &Store {
        &self.store
    }

    /// Writes a new run, held by nobody: the command that made it answers for it by `run.pid` until a runner claims it.
    ///
    /// # Errors
    ///
    /// The write failed.
    pub(crate) fn put_new(&self, run: &Run) -> Result<(), Error> {
        self.store.write(|tx| {
            let mut row = run.clone();
            row.claimed_by = None;
            row.claimed_until = None;
            tx.put(&self.table, &row)?;
            Ok(())
        })
    }

    /// Takes the run `id` for `holder`, the process `pid` that started at `started`: only a run that is still `starting` and
    /// that no runner holds, so a run is held once and a second runner for it is refused.
    ///
    /// # Errors
    ///
    /// The write failed.
    pub(crate) fn claim(
        &self,
        id: &str,
        holder: &str,
        (pid, started): (i64, Option<i64>),
    ) -> Result<Claimed, Error> {
        let claims = claims().ready("id = $5 AND state = $6");
        self.store.write(|tx| {
            let taken = tx.sql(|tx| {
                claims.claim_with(
                    tx,
                    holder,
                    CLAIM,
                    1,
                    &[Value::from(id), Value::from(state::STARTING)],
                )
            })?;
            let Some(stored) = tx.get(&self.table, &[Value::from(id)])? else {
                return Ok(Claimed::Missing);
            };
            let mut row = stored.row;
            if taken.is_empty() {
                return Ok(if state::is_final(&row.state) {
                    Claimed::Over(row.state)
                } else {
                    Claimed::Taken
                });
            }
            row.pid = Some(pid);
            row.pid_started = started;
            tx.put(&self.table, &row)?;
            Ok(Claimed::Held(Box::new(row)))
        })
    }

    /// Writes `run` for `holder`, renewing its claim in the same write; false, with nothing written, when another holds it.
    ///
    /// # Errors
    ///
    /// The write failed.
    pub(crate) fn update(&self, run: &Run, holder: &str) -> Result<bool, Error> {
        let claims = claims();
        // The task's JSON is cloned before the write is held, so a turn's row is not copied under that lock.
        let mut row = run.clone();
        self.store.write(|tx| {
            let key = [Value::from(row.id.as_str())];
            let renewed = tx.sql(|tx| claims.renew(tx, holder, &key, CLAIM))?;
            if renewed == 0 {
                return Ok(false);
            }
            let Some(stored) = tx.get(&self.table, &key)? else {
                return Ok(false);
            };
            row.claimed_by.clone_from(&stored.row.claimed_by);
            row.claimed_until = stored.row.claimed_until;
            tx.put(&self.table, &row)?;
            Ok(true)
        })
    }

    /// Writes the kind of the agent's last update and when (`last_kind`, `last_at`) on the run `id` that `holder` holds, those two
    /// columns alone: what a streaming agent changes many times a second, which leaves the rest of the row, its task and the
    /// artifacts it carries, as it was. False, with nothing written, when another holds it.
    ///
    /// # Errors
    ///
    /// The write failed.
    pub(crate) fn note_activity(
        &self,
        id: &str,
        holder: &str,
        (kind, at): (&str, i64),
    ) -> Result<bool, Error> {
        let held = Filter::eq("id", id).and(Filter::eq("claimed_by", holder));
        self.store.write(|tx| {
            let written = tx.update_where(
                &self.table,
                &held,
                &[
                    ("last_kind", Expr::value(kind)),
                    ("last_at", Expr::value(at)),
                ],
            )?;
            Ok(written > 0)
        })
    }

    /// Moves `holder`'s claim on `id` to [`CLAIM`] from now, a claim that lapsed meanwhile included (nobody else can take a run
    /// that began); false when another holds it.
    ///
    /// # Errors
    ///
    /// The write failed.
    pub(crate) fn renew(&self, id: &str, holder: &str) -> Result<bool, Error> {
        let claims = claims();
        self.store.write(|tx| {
            let renewed = tx.sql(|tx| claims.renew(tx, holder, &[Value::from(id)], CLAIM))?;
            Ok(renewed > 0)
        })
    }

    /// Ends the run `id` as `failed` for `why`, when it is still `starting` and no runner holds it: the command that made it saw
    /// its runner end first. True when it did.
    ///
    /// # Errors
    ///
    /// The write failed.
    pub(crate) fn fail_unheld(&self, id: &str, why: &str, ended: i64) -> Result<bool, Error> {
        self.store.write(|tx| {
            let Some(stored) = tx.get(&self.table, &[Value::from(id)])? else {
                return Ok(false);
            };
            let mut row = stored.row;
            if row.state != state::STARTING || row.claimed_by.is_some() {
                return Ok(false);
            }
            row.state = state::FAILED.to_owned();
            row.why = Some(why.to_owned());
            row.ended = Some(ended);
            tx.put(&self.table, &row)?;
            Ok(true)
        })
    }

    /// Runs `work` while this process holds the runs' write lock, so two commands doing the same work at once do it one after the
    /// other. `work` may run again when the database was contended.
    ///
    /// # Errors
    ///
    /// The lock could not be taken.
    pub(crate) fn one_at_a_time<T>(&self, mut work: impl FnMut() -> T) -> Result<T, Error> {
        self.store.write(|tx| {
            // The first statement of the write takes the lock.
            let _ = tx.now()?;
            Ok(work())
        })
    }

    /// Writes `follow_up`, a new run that follows up the run `earlier`, and marks `earlier` as followed, in one write: a run is
    /// followed up once, so of two follow-ups started at once one is written and the other is told the first's id. A follow-up
    /// that ended, or was lost, before its agent opened the session (its login had no room, its runner never started) went on
    /// with nothing, and no longer counts: this one takes its place. `gone` says whether a row's runner is no more, as
    /// [`Run::shown_state`] asks.
    ///
    /// # Errors
    ///
    /// The write failed; `Ok(Err(id))` when `earlier` already has the follow-up `id`, or `Ok(Err(""))` when there is no such run.
    pub(crate) fn follow(
        &self,
        earlier: &str,
        follow_up: &Run,
        gone: impl Fn(&Run) -> bool,
    ) -> Result<Result<(), String>, Error> {
        self.store.write(|tx| {
            let Some(stored) = tx.get(&self.table, &[Value::from(earlier)])? else {
                return Ok(Err(String::new()));
            };
            let mut row = stored.row;
            if let Some(already) = row.followed_by.take() {
                let now = seconds(tx.now()?);
                let counts = tx
                    .get(&self.table, &[Value::from(already.as_str())])?
                    .is_some_and(|prior| {
                        let prior = prior.row;
                        prior.session_id.is_some()
                            || !state::is_final(prior.shown_state(now, &gone))
                    });
                if counts {
                    return Ok(Err(already));
                }
            }
            row.followed_by = Some(follow_up.id.clone());
            tx.put(&self.table, &row)?;
            let mut new = follow_up.clone();
            new.claimed_by = None;
            new.claimed_until = None;
            tx.put(&self.table, &new)?;
            Ok(Ok(()))
        })
    }

    /// Takes the follow-up `id` of `earlier` out again, one refused before it began: `earlier` is followed by none.
    ///
    /// # Errors
    ///
    /// The write failed.
    pub(crate) fn unfollow(&self, earlier: &str, id: &str) -> Result<(), Error> {
        self.store.write(|tx| {
            if let Some(stored) = tx.get(&self.table, &[Value::from(earlier)])? {
                let mut row = stored.row;
                if row.followed_by.as_deref() == Some(id) {
                    row.followed_by = None;
                    tx.put(&self.table, &row)?;
                }
            }
            tx.delete(&self.table, &[Value::from(id)])?;
            Ok(())
        })
    }

    /// The run `id`, as its row holds it.
    ///
    /// # Errors
    ///
    /// The read failed.
    pub(crate) fn get(&self, id: &str) -> Result<Option<Run>, Error> {
        self.store.read(|tx| {
            Ok(tx
                .get(&self.table, &[Value::from(id)])?
                .map(|stored| stored.row))
        })
    }

    /// Every run, newest first, and the database's now in Unix seconds, to read each one's state by.
    ///
    /// # Errors
    ///
    /// The read failed.
    pub(crate) fn list(&self, limit: usize) -> Result<(Vec<Run>, f64), Error> {
        self.store.read(|tx| {
            let now = seconds(tx.now()?);
            let rows = tx.find(&self.table, &Filter::all(), &Order::desc("created"), limit)?;
            Ok((rows.into_iter().map(|stored| stored.row).collect(), now))
        })
    }

    /// Runs that were active or ended on or after `from` (Unix milliseconds).
    pub(crate) fn since_activity(&self, from: i64) -> Result<Vec<Run>, Error> {
        let since = Filter::ge("last_at", from).or(Filter::ge("ended", from));
        self.store.read(|tx| {
            let rows = tx.find(
                &self.table,
                &since,
                &Order::desc("created"),
                isize::MAX as usize,
            )?;
            Ok(rows.into_iter().map(|stored| stored.row).collect())
        })
    }

    /// The database's now, in Unix seconds.
    ///
    /// # Errors
    ///
    /// The read failed.
    pub(crate) fn now(&self) -> Result<f64, Error> {
        self.store.read(|tx| Ok(seconds(tx.now()?)))
    }
}

/// An instant as Unix seconds.
fn seconds(at: coqui_acp_api::guatiao::Timestamp) -> f64 {
    #[allow(
        clippy::cast_precision_loss,
        reason = "a second's fraction is all a claim needs"
    )]
    let whole = at.seconds() as f64;
    whole + f64::from(at.nanoseconds()) / 1e9
}

#[cfg(test)]
mod tests {
    use super::*;

    fn starting(id: &str) -> Run {
        Run {
            id: id.to_owned(),
            folder: "/work".to_owned(),
            state: state::STARTING.to_owned(),
            created: 1,
            ..Run::default()
        }
    }

    #[test]
    fn the_agents_last_update_is_written_alone_by_the_holder_and_leaves_the_task_as_it_was() {
        let dir = super::super::tests::scratch("activity");
        let runs = Runs::open(&dir).expect("opens");
        runs.put_new(&starting("r1")).expect("written");
        let Claimed::Held(mut row) = runs.claim("r1", "runner-1", (7, None)).expect("asked") else {
            panic!("held");
        };
        row.state = state::WORKING.to_owned();
        row.task = Some("{\"id\":\"task-1\"}".to_owned());
        assert!(runs.update(&row, "runner-1").expect("written"));
        assert!(
            runs.note_activity("r1", "runner-1", ("agent_message_chunk", 42))
                .expect("written")
        );
        assert!(
            !runs
                .note_activity("r1", "runner-2", ("tool_call", 43))
                .expect("not its own")
        );
        let stored = runs.get("r1").expect("read").expect("there");
        assert_eq!(
            (stored.last_kind.as_deref(), stored.last_at),
            (Some("agent_message_chunk"), Some(42))
        );
        assert_eq!(stored.task, row.task);
        assert_eq!(stored.state, state::WORKING);
        assert_eq!(stored.claimed_by.as_deref(), Some("runner-1"));
    }

    #[test]
    fn a_run_is_held_once_and_its_holder_alone_writes_it() {
        let dir = super::super::tests::scratch("records");
        let runs = Runs::open(&dir).expect("opens");
        assert!(matches!(
            runs.claim("r0", "runner-0", (1, None)).expect("asked"),
            Claimed::Missing
        ));
        runs.put_new(&starting("r1")).expect("written");
        let Claimed::Held(mut row) = runs.claim("r1", "runner-1", (7, Some(9))).expect("asked")
        else {
            panic!("the first runner holds it");
        };
        assert_eq!((row.pid, row.pid_started), (Some(7), Some(9)));
        // A second runner for the same run is refused while the first holds it, and after the first lets it lapse.
        assert!(matches!(
            runs.claim("r1", "runner-2", (8, None)).expect("asked"),
            Claimed::Taken
        ));
        row.state = state::WORKING.to_owned();
        assert!(runs.update(&row, "runner-1").expect("written"));
        assert!(!runs.update(&row, "runner-2").expect("not its own"));
        assert!(runs.renew("r1", "runner-1").expect("renewed"));
        assert!(!runs.renew("r1", "another").expect("not another's"));
        assert!(matches!(
            runs.claim("r1", "runner-2", (8, None)).expect("asked"),
            Claimed::Taken
        ));
        row.state = state::COMPLETED.to_owned();
        assert!(runs.update(&row, "runner-1").expect("written"));
        assert!(matches!(
            runs.claim("r1", "runner-2", (8, None)).expect("asked"),
            Claimed::Over(state) if state == state::COMPLETED
        ));
        // A run nobody took yet is failed by the command that made it when its runner ended first; one a runner holds is not.
        runs.put_new(&starting("r2")).expect("written");
        assert!(runs.fail_unheld("r2", "ended", 2).expect("written"));
        assert!(!runs.fail_unheld("r1", "ended", 2).expect("written"));
        let (listed, _) = runs.list(10).expect("listed");
        assert_eq!(listed.len(), 2);
    }

    #[test]
    fn a_follow_up_that_ended_before_its_session_opened_gives_its_place_to_the_next_and_a_live_one_does_not()
     {
        let dir = super::super::tests::scratch("follow");
        let runs = Runs::open(&dir).expect("opens");
        let earlier = Run {
            state: state::COMPLETED.to_owned(),
            session_id: Some("session-1".to_owned()),
            ..starting("e")
        };
        runs.put_new(&earlier).expect("written");
        let alive = |_: &Run| false;
        assert_eq!(
            runs.follow("e", &starting("f1"), alive).expect("written"),
            Ok(())
        );
        // Its login had no room: it ended with no session of its own.
        assert!(runs.fail_unheld("f1", "no room", 2).expect("written"));
        assert_eq!(
            runs.follow("e", &starting("f2"), alive).expect("written"),
            Ok(())
        );
        assert_eq!(
            runs.get("e")
                .expect("read")
                .expect("there")
                .followed_by
                .as_deref(),
            Some("f2")
        );
        // A follow-up still starting counts: of two at once, one starts.
        assert_eq!(
            runs.follow("e", &starting("f3"), alive).expect("written"),
            Err("f2".to_owned())
        );
        // One whose starter is gone, before any runner held it, is lost and counts no more.
        let gone = |_: &Run| true;
        assert_eq!(
            runs.follow("e", &starting("f4"), gone).expect("written"),
            Ok(())
        );
        // One that ended after its agent opened the session went on with it: words go to it.
        let mut opened = runs.get("f4").expect("read").expect("there");
        opened.session_id = Some("session-1".to_owned());
        opened.state = state::COMPLETED.to_owned();
        runs.put_new(&opened).expect("written");
        assert_eq!(
            runs.follow("e", &starting("f5"), gone).expect("written"),
            Err("f4".to_owned())
        );
    }

    #[test]
    fn a_lapsed_claim_reads_lost_only_when_the_runner_is_gone_and_a_final_row_never_does() {
        let dir = super::super::tests::scratch("lapsed");
        let runs = Runs::open(&dir).expect("opens");
        runs.put_new(&starting("r1")).expect("written");
        let Claimed::Held(mut row) = runs.claim("r1", "runner-1", (1, None)).expect("asked") else {
            panic!("held");
        };
        row.state = state::WORKING.to_owned();
        assert!(runs.update(&row, "runner-1").expect("written"));
        let read = runs.get("r1").expect("read").expect("there");
        let now = runs.now().expect("a clock");
        let alive = |_: &Run| false;
        let gone = |_: &Run| true;
        assert_eq!(read.shown_state(now, gone), state::WORKING);
        // Long past its claim, as after a sleep or a clock moved forward: still working while its runner is there.
        let later = now + 3600.0;
        assert_eq!(read.shown_state(later, alive), state::WORKING);
        assert_eq!(read.shown_state(later, gone), state::LOST);
        let ended = Run {
            state: state::COMPLETED.to_owned(),
            ..read
        };
        assert_eq!(ended.shown_state(later, gone), state::COMPLETED);
    }

    #[cfg(unix)]
    #[test]
    fn the_folder_and_the_file_are_this_users_alone_whatever_the_umask_made() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = super::super::tests::scratch("modes");
        let runs = dir.join("runs");
        std::fs::create_dir(&runs).expect("made");
        std::fs::set_permissions(&runs, std::fs::Permissions::from_mode(0o775)).expect("set");
        std::fs::write(runs.join(FILE), b"").expect("written");
        std::fs::set_permissions(runs.join(FILE), std::fs::Permissions::from_mode(0o664))
            .expect("set");
        let _open = Runs::open(&runs).expect("opens");
        let mode =
            |path: &Path| std::fs::metadata(path).expect("there").permissions().mode() & 0o777;
        assert_eq!(mode(&runs), 0o700);
        assert_eq!(mode(&runs.join(FILE)), 0o600);
    }
}
