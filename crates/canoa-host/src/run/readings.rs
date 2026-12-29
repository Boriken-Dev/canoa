//! The usage readings of a home, kept beside the runs and the seats in `HOME/runs/runs.sqlite3`: what a login's `UsageReport` gave,
//! one row a bucket, and one row a login saying when it was read (by the database's clock) and whether it could be. Every process
//! that picks a member or lists the roles reads them, so a reading made by one serves the others while it is fresh. Beside them,
//! in a schema of its own so an older build can still open the database, one row a login and model whose turn ran into a limit.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "the clock is std's"
)]

use std::time::Duration;

use coqui_acp_api::guatiao::{FromValue, Schema, Timestamp, ToValue};
use coqui_acp_api::{Bucket, Coverage, UsageReport};
use coqui_acp_pool::{Standing, Usage};
use coqui_db::Value;
use coqui_db::records::{Filter, Order, RecordSchema, RecordTx, Table};

use super::records::{Error, Runs};
use crate::pools::policy;

/// How long a reading serves a pick before it is read again.
pub(crate) const FRESH: Duration = Duration::from_secs(120);

/// The schema's name and version.
const SCHEMA: &str = "canoa_readings";
const VERSION: i64 = 1;
/// The limits' own schema.
const LIMITS_SCHEMA: &str = "canoa_limits";
const LIMITS_VERSION: i64 = 1;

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

/// The limit a login's turn on one model ran into.
#[derive(ToValue, FromValue, Schema, Clone, Debug, PartialEq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct Limit {
    pub(crate) login: String,
    /// The model the turn was asked for, as canoa.cfg names it; empty when it named none.
    pub(crate) model: String,
    /// The Unix second it lapses at.
    pub(crate) until: i64,
    /// When it was noted, by the database's clock: a reading made after it that shows room lifts it.
    pub(crate) noted_at: Timestamp,
}

impl Limit {
    /// The model it names, when it names one.
    pub(crate) fn named(&self) -> Option<&str> {
        (!self.model.is_empty()).then_some(self.model.as_str())
    }

    /// Whether it holds a turn on `model` at `now`, given the login's last reading. A limit whose turn named no model may be any
    /// model's, so it holds each until a reading shows room for that one.
    pub(crate) fn holds(&self, model: Option<&str>, last: Option<&Last>, now: i64) -> bool {
        self.until > now
            && (self.model.is_empty() || model == Some(self.model.as_str()))
            && !last.is_some_and(|last| {
                last.read_at > self.noted_at
                    && last
                        .report
                        .as_ref()
                        .is_some_and(|report| shows_room(report, model, now))
            })
    }
}

/// The tables and their schemas.
pub(crate) struct Readings {
    buckets: Table<Reading>,
    reads: Table<Read>,
    schema: RecordSchema,
    limits: Table<Limit>,
    limits_schema: RecordSchema,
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
    /// When a turn of the login last ran into a limit, by the same clock.
    pub(crate) limited_at: Option<Timestamp>,
}

impl Last {
    /// How old it was when looked up.
    pub(crate) fn age(&self) -> Duration {
        Duration::from_secs(
            u64::try_from(self.now.seconds().saturating_sub(self.read_at.seconds())).unwrap_or(0),
        )
    }

    /// Whether it still serves a pick: a limit noted since it was read says that its figures are no longer so.
    pub(crate) fn fresh(&self) -> bool {
        self.age() < FRESH && self.limited_at.is_none_or(|at| self.read_at > at)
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
        let limits = Table::new::<Limit>("login_limits").key(&["login", "model"]);
        let limits_schema = RecordSchema::builder(LIMITS_SCHEMA, LIMITS_VERSION)
            .table(&limits)
            .build()?;
        Ok(Self {
            buckets,
            reads,
            schema,
            limits,
            limits_schema,
        })
    }

    pub(crate) const fn schema(&self) -> &RecordSchema {
        &self.schema
    }

    pub(crate) const fn limits_schema(&self) -> &RecordSchema {
        &self.limits_schema
    }

    /// Keeps that a turn of `login` on `model` ran into a limit that lapses at `until`. Of two that are in force, the later
    /// `until` stands, since both hold; one that lapsed, or that a reading lifted since, is replaced.
    ///
    /// # Errors
    ///
    /// The database refused.
    pub(crate) fn note_limit(
        &self,
        runs: &Runs,
        (login, model): (&str, Option<&str>),
        until: i64,
    ) -> Result<(), Error> {
        let model = model.unwrap_or_default();
        Ok(runs.store().write(|tx| -> Result<(), coqui_db::Error> {
            let noted_at = tx.now()?;
            let last = self.last_in(tx, login)?;
            let until = tx
                .get(&self.limits, &[Value::from(login), Value::from(model)])?
                .map(|had| had.row)
                .filter(|had| had.holds(had.named(), last.as_ref(), noted_at.seconds()))
                .map_or(until, |had| until.max(had.until));
            tx.put(
                &self.limits,
                &Limit {
                    login: login.to_owned(),
                    model: model.to_owned(),
                    until,
                    noted_at,
                },
            )?;
            Ok(())
        })?)
    }

    /// Forgets the limit `login` ran into on `model`: a turn of it ended well since.
    ///
    /// # Errors
    ///
    /// The database refused.
    pub(crate) fn lift_limit(
        &self,
        runs: &Runs,
        (login, model): (&str, Option<&str>),
    ) -> Result<(), Error> {
        Ok(runs.store().write(|tx| -> Result<(), coqui_db::Error> {
            let key = [Value::from(login), Value::from(model.unwrap_or_default())];
            tx.delete(&self.limits, &key)?;
            Ok(())
        })?)
    }

    /// The last limit of each model `login` ran into one on, lapsed or not.
    ///
    /// # Errors
    ///
    /// The database refused.
    pub(crate) fn limits(&self, runs: &Runs, login: &str) -> Result<Vec<Limit>, Error> {
        Ok(runs
            .store()
            .read(|tx| -> Result<Vec<Limit>, coqui_db::Error> { self.limits_in(tx, login) })?)
    }

    fn limits_in(&self, tx: &mut RecordTx<'_>, login: &str) -> Result<Vec<Limit>, coqui_db::Error> {
        Ok(tx
            .find(
                &self.limits,
                &Filter::eq("login", login),
                &Order::by_key(),
                usize::MAX,
            )?
            .into_iter()
            .map(|stored| stored.row)
            .collect())
    }

    /// The last reading of `login`, of any age.
    ///
    /// # Errors
    ///
    /// The database refused.
    pub(crate) fn last(&self, runs: &Runs, login: &str) -> Result<Option<Last>, Error> {
        Ok(runs
            .store()
            .read(|tx| -> Result<Option<Last>, coqui_db::Error> { self.last_in(tx, login) })?)
    }

    fn last_in(&self, tx: &mut RecordTx<'_>, login: &str) -> Result<Option<Last>, coqui_db::Error> {
        let now = tx.now()?;
        let Some(read) = tx.get(&self.reads, &[Value::from(login)])? else {
            return Ok(None);
        };
        let read = read.row;
        let limited_at = self
            .limits_in(tx, login)?
            .iter()
            .map(|limit| limit.noted_at)
            .max();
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
            limited_at,
        }))
    }

    /// Records what reading `login` gave: its report, or why it could not be made. The time is the database's. A limit whose model
    /// it shows room for is over, and does not come back when a later reading shows none.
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
                for limit in self.limits_in(tx, login)? {
                    if limit.noted_at < now && shows_room(report, limit.named(), now.seconds()) {
                        let key = [Value::from(login), Value::from(limit.model.as_str())];
                        tx.delete(&self.limits, &key)?;
                    }
                }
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

/// `report` with every model-specific bucket widened to cover any turn when no bucket literally names `model` (such as a full
/// model id beside a window called `opus`, or no model at all).
fn widen(report: &UsageReport, model: Option<&str>) -> UsageReport {
    let named = report.buckets.iter().any(|bucket| {
        matches!(&bucket.models, Coverage::Only { models }
            if model.is_some_and(|asked| models.iter().any(|each| each == asked)))
    });
    let mut report = report.clone();
    if !named {
        for bucket in &mut report.buckets {
            if matches!(bucket.models, Coverage::Only { .. }) {
                bucket.models = Coverage::Unknown;
            }
        }
    }
    report
}

/// Whether `report` says a turn on `model` can run now: it gives a figure for it, and no bucket of its is used up. When no bucket
/// names `model` (a full id beside a window called `opus`, or no model at all), any of them may be its, so each counts.
pub(crate) fn shows_room(report: &UsageReport, model: Option<&str>, now: i64) -> bool {
    let widened = widen(report, model);
    let counted = |bucket: &Bucket| match &bucket.models {
        Coverage::Only { models } => model.is_some_and(|asked| models.iter().any(|m| m == asked)),
        _ => true,
    };
    widened.supported
        && widened
            .buckets
            .iter()
            .any(|bucket| counted(bucket) && UsageReport::fraction_permille(bucket).is_some())
        && policy::blocker(&Standing::new().usage(Usage::Known(widened)), model, now).is_none()
}

/// What in `report` holds a turn on `model` at `now` back, if any bucket is used up and has not refilled yet, by the same
/// model-matching rule as [`shows_room`].
pub(crate) fn blocker(
    report: &UsageReport,
    model: Option<&str>,
    now: i64,
) -> Option<coqui_acp_pool::Reason> {
    if !report.supported {
        return None;
    }
    let widened = widen(report, model);
    policy::blocker(&Standing::new().usage(Usage::Known(widened)), model, now)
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

/// [`through`] `book` when the host keeps one, else `work` alone.
pub(crate) fn through_any<T>(
    book: Option<&std::sync::Arc<super::seats::SeatBook>>,
    work: impl FnOnce() -> T,
) -> T {
    match book {
        Some(book) => through(book, work),
        None => work(),
    }
}

/// The seats [`through`] named for this thread, when it runs.
pub(crate) fn current() -> Option<std::sync::Arc<super::seats::SeatBook>> {
    THROUGH.with(|through| through.borrow().clone())
}
