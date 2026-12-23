//! The usage readings of a home, kept beside the runs and the seats in `HOME/runs/runs.sqlite3`: what a login's `UsageReport` gave,
//! one row a bucket, and one row a login saying when it was read (by the database's clock) and whether it could be. Every process
//! that picks a member or lists the roles reads them, so a reading made by one serves the others while it is fresh.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "the clock is std's"
)]

use std::time::Duration;

use coqui_acp_api::guatiao::{FromValue, Schema, Timestamp, ToValue};
use coqui_acp_api::{Bucket, UsageReport};
use coqui_db::Value;
use coqui_db::records::{Filter, Order, RecordSchema, Table};

use super::records::{Error, Runs};

/// How long a reading serves a pick before it is read again.
pub(crate) const FRESH: Duration = Duration::from_secs(120);

/// The schema's name and version.
const SCHEMA: &str = "canoa_readings";
const VERSION: i64 = 1;

/// One bucket of a login's last reading.
#[derive(ToValue, FromValue, Schema, Clone, Debug, PartialEq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct Reading {
    /// The login, as [`super::seats::login_of`] names it.
    pub(crate) login: String,
    /// The bucket's own id.
    pub(crate) bucket_id: String,
    /// What the report said of it.
    pub(crate) bucket: Bucket,
}

/// When a login was last read, and what came of it.
#[derive(ToValue, FromValue, Schema, Clone, Debug, PartialEq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct Read {
    pub(crate) login: String,
    /// By the database's clock.
    pub(crate) read_at: Timestamp,
    /// Whether the login reports usage at all.
    pub(crate) supported: bool,
    /// Why it does not, or why the reading could not be made.
    pub(crate) why: Option<String>,
    /// Whether a reading was made: `false` when it failed, and `why` says how.
    pub(crate) made: bool,
}

/// The two tables and their schema.
pub(crate) struct Readings {
    buckets: Table<Reading>,
    reads: Table<Read>,
    schema: RecordSchema,
}

impl core::fmt::Debug for Readings {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.debug_struct("Readings").finish_non_exhaustive()
    }
}

/// A login's last reading, as the tables hold it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Last {
    /// The report, rebuilt from its rows: `None` when the reading could not be made.
    pub(crate) report: Option<UsageReport>,
    /// When it was read, by the database's clock.
    pub(crate) read_at: Timestamp,
    /// The database's clock when it was looked up.
    pub(crate) now: Timestamp,
    /// Why the reading could not be made, or why the login reports none.
    pub(crate) why: Option<String>,
}

impl Last {
    /// How old it was when looked up.
    pub(crate) fn age(&self) -> Duration {
        Duration::from_secs(
            u64::try_from(self.now.seconds().saturating_sub(self.read_at.seconds())).unwrap_or(0),
        )
    }

    /// Whether it still serves a pick.
    pub(crate) fn fresh(&self) -> bool {
        self.age() < FRESH
    }
}

impl Readings {
    pub(crate) fn new() -> Result<Self, coqui_db::Error> {
        let buckets = Table::new::<Reading>("readings").key(&["login", "bucket_id"]);
        let reads = Table::new::<Read>("reading_logins").key(&["login"]);
        let schema = RecordSchema::builder(SCHEMA, VERSION)
            .table(&reads)
            .table(&buckets)
            .build()?;
        Ok(Self {
            buckets,
            reads,
            schema,
        })
    }

    pub(crate) const fn schema(&self) -> &RecordSchema {
        &self.schema
    }

    /// The last reading of `login`, of any age.
    ///
    /// # Errors
    ///
    /// The database refused.
    pub(crate) fn last(&self, runs: &Runs, login: &str) -> Result<Option<Last>, Error> {
        Ok(runs
            .store()
            .read(|tx| -> Result<Option<Last>, coqui_db::Error> {
                let now = tx.now()?;
                let Some(read) = tx.get(&self.reads, &[Value::from(login)])? else {
                    return Ok(None);
                };
                let read = read.row;
                let report = if read.made {
                    let rows = tx.find(
                        &self.buckets,
                        &Filter::eq("login", login),
                        &Order::by_key(),
                        usize::MAX,
                    )?;
                    let mut report = UsageReport::new();
                    report.supported = read.supported;
                    report.unsupported_because = if read.supported {
                        None
                    } else {
                        read.why.clone()
                    };
                    report.buckets = rows.into_iter().map(|stored| stored.row.bucket).collect();
                    report.observed_at = report
                        .buckets
                        .iter()
                        .map(|bucket| bucket.observed_at)
                        .max()
                        .unwrap_or(0);
                    Some(report)
                } else {
                    None
                };
                Ok(Some(Last {
                    report,
                    read_at: read.read_at,
                    now,
                    why: read.why,
                }))
            })?)
    }

    /// Records what reading `login` gave: its report, or why it could not be made. The time is the database's.
    ///
    /// # Errors
    ///
    /// The database refused.
    pub(crate) fn record(
        &self,
        runs: &Runs,
        login: &str,
        read: Result<&UsageReport, &str>,
    ) -> Result<(), Error> {
        Ok(runs.store().write(|tx| -> Result<(), coqui_db::Error> {
            let now = tx.now()?;
            let (supported, why, made) = match read {
                Ok(report) => (report.supported, report.unsupported_because.clone(), true),
                Err(why) => (false, Some(why.to_owned()), false),
            };
            tx.put(
                &self.reads,
                &Read {
                    login: login.to_owned(),
                    read_at: now,
                    supported,
                    why,
                    made,
                },
            )?;
            // A failed reading keeps the buckets of the last that was made out of the way: they are not shown as current.
            tx.delete_where(&self.buckets, &Filter::eq("login", login))?;
            if let Ok(report) = read {
                for bucket in &report.buckets {
                    tx.put(
                        &self.buckets,
                        &Reading {
                            login: login.to_owned(),
                            bucket_id: bucket.id.clone(),
                            bucket: bucket.clone(),
                        },
                    )?;
                }
            }
            Ok(())
        })?)
    }
}

std::thread_local! {
    /// The seats whose readings the usage reads of this thread go through, while [`through`] runs.
    static THROUGH: core::cell::RefCell<Option<std::sync::Arc<super::seats::SeatBook>>> =
        const { core::cell::RefCell::new(None) };
}

/// Puts back what [`THROUGH`] held, also when the work panics: the thread serves other requests after it.
struct Restore(Option<std::sync::Arc<super::seats::SeatBook>>);

impl Drop for Restore {
    fn drop(&mut self) {
        THROUGH.replace(self.0.take());
    }
}

/// Runs `work` with every usage reading it makes on this thread looked up in, and kept in, the readings of `book`'s home: a
/// reading fresher than [`FRESH`] serves, an older one is read again.
pub(crate) fn through<T>(
    book: &std::sync::Arc<super::seats::SeatBook>,
    work: impl FnOnce() -> T,
) -> T {
    let _restore = Restore(THROUGH.replace(Some(std::sync::Arc::clone(book))));
    work()
}

/// The seats [`through`] named for this thread, when it runs.
pub(crate) fn current() -> Option<std::sync::Arc<super::seats::SeatBook>> {
    THROUGH.with(|through| through.borrow().clone())
}
