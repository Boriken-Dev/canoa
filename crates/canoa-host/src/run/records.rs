//! The runs of a home, kept in `HOME/runs/runs.sqlite3` through coqui-db's records: one row a run, written by the runner that
//! holds it and read by every command that lists or waits. A runner holds its row by a claim it renews; a row that is not final
//! and whose claim lapsed is a run whose runner ended without saying how its task ended, which every reader shows as `lost`.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "paths and the clock are std's"
)]

use std::path::Path;
use std::time::Duration;

use coqui_acp_api::guatiao::{FromValue, Schema, ToValue};
use coqui_db::records::{Filter, Order, RecordSchema, Store, Table};
use coqui_db::{Claims, Location, Settings, Value};

/// The file the rows are kept in, under `HOME/runs`.
pub(crate) const FILE: &str = "runs.sqlite3";
/// The table of runs.
const RUNS: &str = "runs";
/// The schema's name and version.
const SCHEMA: &str = "canoa_runs";
const VERSION: i64 = 1;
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
#[derive(ToValue, FromValue, Schema, Clone, Debug, Default, PartialEq)]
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
    /// The account or login it ran on.
    pub(crate) login: Option<String>,
    /// The agent entry.
    pub(crate) agent: Option<String>,
    pub(crate) model: Option<String>,
    /// The folder the agent works in.
    pub(crate) folder: String,
    pub(crate) project: Option<String>,
    pub(crate) title: Option<String>,
    /// One of [`state`]'s, never `lost`: that is a reading of a row whose claim lapsed.
    pub(crate) state: String,
    /// The kind of the last update the runner saw, and when, in Unix milliseconds.
    pub(crate) last_kind: Option<String>,
    pub(crate) last_at: Option<i64>,
    /// The agent's own session id.
    pub(crate) session_id: Option<String>,
    /// The runner's process id.
    pub(crate) pid: Option<i64>,
    /// Where the runner answers: `pipe:NAME` or `unix:PATH`.
    pub(crate) pipe: Option<String>,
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
    /// The A2A task as A2A writes it (its JSON form), the last the runner saw.
    pub(crate) task: Option<String>,
}

impl Run {
    /// The state a reader shows: the row's, or `lost` for a row that is not final and whose runner's claim lapsed at `now`
    /// (Unix seconds).
    pub(crate) fn shown_state(&self, now: f64) -> &str {
        if !state::is_final(&self.state)
            && self.claimed_until.is_none_or(|until| until < now)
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
        }
    }
}

impl Runs {
    /// Opens (making when absent) the rows under `dir`, which is `HOME/runs`.
    ///
    /// # Errors
    ///
    /// The folder or the database could not be made or opened.
    pub(crate) fn open(dir: &Path) -> Result<Self, Error> {
        std::fs::create_dir_all(dir).map_err(Error::Folder)?;
        let table = table();
        let schema = RecordSchema::builder(SCHEMA, VERSION).table(&table).build()?;
        let store = Store::open(Location::file(&dir.join(FILE)), &schema, Settings::default())?;
        Ok(Self { store, table })
    }

    /// Writes `run` whole, as it is now.
    ///
    /// # Errors
    ///
    /// The write failed.
    pub(crate) fn put(&self, run: &Run) -> Result<(), Error> {
        self.store.write(|tx| {
            tx.put(&self.table, run)?;
            Ok(())
        })
    }

    /// Writes `run` and claims it for `holder`, for [`CLAIM`] from the database's now.
    ///
    /// # Errors
    ///
    /// The write failed.
    pub(crate) fn put_claimed(&self, run: &Run, holder: &str) -> Result<(), Error> {
        self.store.write(|tx| {
            let now = tx.now()?;
            let mut row = run.clone();
            row.claimed_by = Some(holder.to_owned());
            row.claimed_until = Some(seconds(now) + CLAIM.as_secs_f64());
            tx.put(&self.table, &row)?;
            Ok(())
        })
    }

    /// Moves `holder`'s claim on `id` to [`CLAIM`] from now; false when another holds it.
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
    #[allow(clippy::cast_precision_loss, reason = "a second's fraction is all a claim needs")]
    let whole = at.seconds() as f64;
    whole + f64::from(at.nanoseconds()) / 1e9
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_whose_claim_lapsed_reads_lost_and_a_final_one_never_does() {
        let dir = super::super::tests::scratch("records");
        let runs = Runs::open(&dir).expect("opens");
        let run = Run {
            id: "r1".to_owned(),
            folder: "/work".to_owned(),
            state: state::WORKING.to_owned(),
            created: 1,
            ..Run::default()
        };
        runs.put_claimed(&run, "runner-1").expect("written");
        let now = runs.now().expect("a clock");
        let read = runs.get("r1").expect("read").expect("there");
        assert_eq!(read.shown_state(now), state::WORKING);
        assert!(runs.renew("r1", "runner-1").expect("renewed"));
        assert!(!runs.renew("r1", "another").expect("not another's"));
        // Past its claim it is lost, unless it already ended.
        let later = now + CLAIM.as_secs_f64() + 1.0;
        assert_eq!(read.shown_state(later), state::LOST);
        let ended = Run {
            state: state::COMPLETED.to_owned(),
            ..read
        };
        assert_eq!(ended.shown_state(later), state::COMPLETED);
        let (listed, _) = runs.list(10).expect("listed");
        assert_eq!(listed.len(), 1);
    }
}
