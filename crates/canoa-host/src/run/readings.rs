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
use coqui_acp_api::{Bucket, Coverage, Refill, UsageReport};
use coqui_acp_pool::{Standing, Usage};
use coqui_db::Value;
use coqui_db::records::{Filter, Order, RecordSchema, RecordTx, Step, Table};
use sha2::{Digest as _, Sha256};

use super::records::{Error, Runs};
use crate::pools::policy;

/// How long a reading serves a pick before it is read again.
pub(crate) const FRESH: Duration = Duration::from_secs(120);

/// The schema's name and version.
const SCHEMA: &str = "canoa_readings";
const VERSION: i64 = 1;
/// The limits' own schema. Version 2 adds `kind` and `said`.
const LIMITS_SCHEMA: &str = "canoa_limits";
const LIMITS_VERSION: i64 = 2;
/// The `kind` recorded for a prepaid credit or spending-cap refusal, which applies to the whole login.
pub(crate) const CREDIT_KIND: &str = "credit";
/// The most characters kept of the service's own words for a refusal.
const REFUSAL_SAID_CHARS: usize = 120;
const FAILURES_SCHEMA: &str = "canoa_reading_failures";
/// The wait after a refusal for asking too often (429) that names no time.
const RETRY_SECONDS: i64 = 30;
/// The longest a process waits for another's reading of the same login.
const LOCK_WAIT: Duration = Duration::from_secs(30);

/// The first line of `said`, each address in it without its query, where a credential can be.
pub(crate) fn without_queries(said: &str) -> String {
    let line = said.trim().lines().next().unwrap_or_default();
    line.split(' ')
        .map(|word| match word.split_once('?') {
            Some((address, _)) if address.contains("://") => address,
            _ => word,
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The service's own words for a refusal, on one line, without URL queries or control characters, and kept short.
pub(crate) fn short_said(said: &str) -> Option<String> {
    let cleaned = super::said::shown(&without_queries(said));
    let cleaned = cleaned.trim();
    if cleaned.is_empty() {
        return None;
    }
    if cleaned.chars().count() <= REFUSAL_SAID_CHARS {
        Some(cleaned.to_owned())
    } else {
        let mut cut: String = cleaned.chars().take(REFUSAL_SAID_CHARS - 1).collect();
        cut.push('…');
        Some(cut)
    }
}

/// Why a reading failed, in the provider's own words where it gave any.
struct Failure {
    reason: String,
    /// Whether the provider refused for asking too often: only then is the next reading held off.
    limited: bool,
    /// The Unix second such a refusal names.
    retry_at: Option<i64>,
}

impl Failure {
    fn from_response(
        response: Option<crate::network::reader::UsageResponse>,
        reason: Option<&str>,
    ) -> Self {
        let status = response.map(|response| response.status).or_else(|| {
            let (_, status) = reason?.rsplit_once("status ")?;
            let status = status.get(..3)?.parse::<u16>().ok()?;
            (400..600).contains(&status).then_some(status)
        });
        let reason = match (status, reason) {
            (Some(429), _) => "the provider asked for fewer requests (HTTP 429)".to_owned(),
            (_, Some(said)) if !said.trim().is_empty() => without_queries(said),
            (Some(status), _) => format!("the provider answered HTTP {status}"),
            _ => "the provider could not read the account's usage".to_owned(),
        };
        Self {
            reason,
            limited: status == Some(429),
            retry_at: response
                .filter(|response| response.status == 429)
                .and_then(|response| response.retry_at),
        }
    }
}

#[derive(ToValue, FromValue, Schema)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct FailedRead {
    login: String,
    failed_at: Timestamp,
    reason: String,
    retry_at: i64,
}

#[derive(ToValue, FromValue, Schema)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct Warned {
    login: String,
    reason: String,
}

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

/// What a login's last unanswered refusal says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Refusal {
    /// When it was noted, in Unix seconds.
    pub(crate) at: i64,
    /// What kind of limit refused it (`credit`, `rate_limit`, `usage_quota`, ...), when known.
    pub(crate) kind: Option<String>,
    /// The service's own words, kept short and without URL queries, when known.
    pub(crate) said: Option<String>,
}

impl Refusal {
    /// Whether the refusal was for exhausted prepaid credit.
    pub(crate) fn is_credit(&self) -> bool {
        self.kind.as_deref() == Some(CREDIT_KIND)
    }
}

/// What a limit hit carries beside its end time when noted in `login_limits`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct LimitNote {
    pub(crate) kind: Option<String>,
    pub(crate) said: Option<String>,
}

impl LimitNote {
    /// Reads the kind and cleaned service words from `hit`.
    pub(crate) fn from_hit(hit: &coqui_acp_api::LimitHit) -> Self {
        Self {
            kind: hit.kind.clone().map(String::from),
            said: hit.text.as_deref().and_then(short_said),
        }
    }

    pub(crate) fn is_credit(&self) -> bool {
        self.kind.as_deref() == Some(CREDIT_KIND)
    }
}

/// The limit a login's turn on one model ran into.
#[derive(ToValue, FromValue, Schema, Clone, Debug, PartialEq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct Limit {
    pub(crate) login: String,
    /// The model the turn was asked for, as canoa.cfg names it; empty when it named none or applies to the whole login.
    pub(crate) model: String,
    /// The Unix second it lapses at.
    pub(crate) until: i64,
    /// When it was noted, by the database's clock: a reading made after it that shows room lifts it.
    pub(crate) noted_at: Timestamp,
    /// What kind of limit refused it (`credit`, `rate_limit`, `usage_quota`, ...), when known.
    pub(crate) kind: Option<String>,
    /// The service's own words, kept short and without URL queries, when known.
    pub(crate) said: Option<String>,
}

impl Limit {
    /// The model it names, when it names one.
    pub(crate) fn named(&self) -> Option<&str> {
        (!self.model.is_empty()).then_some(self.model.as_str())
    }

    /// Whether this refusal was for exhausted prepaid credit.
    pub(crate) fn is_credit(&self) -> bool {
        self.kind.as_deref() == Some(CREDIT_KIND)
    }

    /// Whether it holds a turn on `model` at `now`, given the login's last reading. A limit whose turn named no model may be any
    /// model's, so it holds each until a reading shows room for that one.
    pub(crate) fn holds(&self, model: Option<&str>, last: Option<&Last>, now: i64) -> bool {
        self.until > now && self.unanswered(model, last, now)
    }

    /// Whether it is about `model` and no reading made since shows room for that model, lapsed or not.
    pub(crate) fn unanswered(&self, model: Option<&str>, last: Option<&Last>, now: i64) -> bool {
        (self.model.is_empty() || self.is_credit() || model == Some(self.model.as_str()))
            && !last.is_some_and(|last| {
                last.read_at > self.noted_at
                    && last
                        .report
                        .as_ref()
                        .is_some_and(|report| shows_room(report, model, now))
            })
    }
}

/// How long a limit that said no time holds at first, in seconds.
pub(crate) const UNTIMED_HIT: i64 = 15 * 60;
/// The longest such a limit holds before the login is tried again.
const UNTIMED_LONGEST: i64 = 4 * 60 * 60;

/// Until when a limit that said no time holds from `now`: twice as long as the one before it (`had`, when it was noted and its
/// end), so a login nothing says has room again is tried ever less often. `None` when the one before still holds and stays.
pub(crate) fn untimed_until(had: Option<(i64, i64)>, now: i64) -> Option<i64> {
    let held = match had {
        Some((noted, until)) if until > now && until - noted >= UNTIMED_HIT => return None,
        // A longer one named its own end, which says nothing of how long this one lasts.
        Some((noted, until)) if until - noted <= UNTIMED_LONGEST => (until - noted)
            .saturating_mul(2)
            .clamp(UNTIMED_HIT, UNTIMED_LONGEST),
        _ => UNTIMED_HIT,
    };
    Some(now.saturating_add(held))
}

/// The tables and their schemas.
pub(crate) struct Readings {
    buckets: Table<Reading>,
    reads: Table<Read>,
    schema: RecordSchema,
    limits: Table<Limit>,
    limits_schema: RecordSchema,
    failures: Table<FailedRead>,
    warned: Table<Warned>,
    failures_schema: RecordSchema,
}

impl core::fmt::Debug for Readings {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.debug_struct("Readings").finish_non_exhaustive()
    }
}

/// A login's last reading, as the tables hold it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Last {
    /// The last report, rebuilt from its rows.
    pub(crate) report: Option<UsageReport>,
    /// When it was read, by the database's clock.
    pub(crate) read_at: Timestamp,
    /// The database's clock when it was looked up.
    pub(crate) now: Timestamp,
    /// Why the newest reading failed, if it did.
    pub(crate) why: Option<String>,
    /// When the provider can be asked again after a failure.
    pub(crate) retry_at: Option<i64>,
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
        self.report.is_some()
            && self.why.is_none()
            && self.age() < FRESH
            && self.limited_at.is_none_or(|at| self.read_at > at)
    }

    pub(crate) fn waiting_to_retry(&self) -> bool {
        self.retry_at.is_some_and(|at| at > self.now.seconds())
    }

    pub(crate) fn failure_text(&self) -> String {
        let reason = self
            .why
            .as_deref()
            .unwrap_or("the reading could not be made");
        match &self.report {
            Some(_) => format!(
                "the newest reading failed: {reason}; the previous reading was {} s ago",
                self.age().as_secs()
            ),
            None => format!("the newest reading failed: {reason}"),
        }
    }
}

impl Readings {
    /// Reads the provider only when the home has no reading to serve, or a caller asks for a refresh. The wait after a 429
    /// holds even a refresh.
    pub(crate) fn ask_usage(
        &self,
        runs: &Runs,
        locks: &std::path::Path,
        login: &str,
        refresh: bool,
        ask: impl FnOnce() -> Result<crate::options::UsageRead, String>,
    ) -> Result<crate::options::UsageRead, String> {
        let held = || {
            let last = self.last(runs, login).ok().flatten()?;
            if last.waiting_to_retry() {
                return Some(Err(last.failure_text()));
            }
            if !refresh
                && last.fresh()
                && let Some(report) = last.report
            {
                return Some(Ok(crate::options::UsageRead {
                    report,
                    account: None,
                    keep: true,
                }));
            }
            None
        };
        if let Some(read) = held() {
            return read;
        }
        // The lock spans the request and its recorded result, and the OS releases it if the reader dies.
        let lock = reading_lock(locks, login)?;
        if let Some(read) = held() {
            return read;
        }
        let (read, http) = crate::network::reader::observe_usage(ask);
        let read = match read {
            Ok(read) if read.keep && http.is_none_or(|response| response.status != 429) => Ok(read),
            other => Err(Failure::from_response(
                http,
                match &other {
                    Ok(read) => read.report.unsupported_because.as_deref(),
                    Err(reason) => Some(reason),
                },
            )),
        };
        let kept = match &read {
            Ok(read) => self.record(runs, login, &read.report),
            Err(failed) => self.record_failure(runs, login, failed),
        };
        if let Err(error) = kept {
            tracing::warn!("a usage reading was not kept: {error}");
        }
        drop(lock);
        read.map_err(|failed| {
            self.last(runs, login)
                .ok()
                .flatten()
                .map_or(failed.reason, |last| last.failure_text())
        })
    }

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
            .step(2, Step::add_column("login_limits", "kind"))
            .step(2, Step::add_column("login_limits", "said"))
            .build()?;
        let failures = Table::new::<FailedRead>("reading_failures").key(&["login"]);
        let warned = Table::new::<Warned>("reading_warnings").key(&["login", "reason"]);
        let failures_schema = RecordSchema::builder(FAILURES_SCHEMA, 1)
            .table(&failures)
            .table(&warned)
            .build()?;
        Ok(Self {
            buckets,
            reads,
            schema,
            limits,
            limits_schema,
            failures,
            warned,
            failures_schema,
        })
    }

    pub(crate) const fn schema(&self) -> &RecordSchema {
        &self.schema
    }

    pub(crate) const fn limits_schema(&self) -> &RecordSchema {
        &self.limits_schema
    }

    pub(crate) const fn failures_schema(&self) -> &RecordSchema {
        &self.failures_schema
    }

    /// Keeps that a turn of `login` on `model` ran into a limit that lapses at `until`. Of two that are in force, the later
    /// `until` stands, since both hold; one that lapsed, or that a reading lifted since, is replaced. A limit that said no
    /// time (`None`) holds as [`untimed_until`] says.
    ///
    /// # Errors
    ///
    /// The database refused.
    pub(crate) fn note_limit(
        &self,
        runs: &Runs,
        (login, model): (&str, Option<&str>),
        until: Option<i64>,
    ) -> Result<(), Error> {
        self.note_limit_with(runs, (login, model), until, current_note())
    }

    /// As [`Self::note_limit`], carrying `note` (the limit's kind and service words). A credit refusal applies to the whole
    /// login, so it is kept without a model name whatever model the refused turn asked for.
    ///
    /// # Errors
    ///
    /// The database refused.
    pub(crate) fn note_limit_with(
        &self,
        runs: &Runs,
        (login, model): (&str, Option<&str>),
        until: Option<i64>,
        note: Option<LimitNote>,
    ) -> Result<(), Error> {
        let is_credit = note.as_ref().is_some_and(LimitNote::is_credit);
        let model = if is_credit {
            ""
        } else {
            model.unwrap_or_default()
        };
        let (kind, said) = match note {
            Some(note) => (note.kind, note.said),
            None => (None, None),
        };
        Ok(runs.store().write(|tx| -> Result<(), coqui_db::Error> {
            let noted_at = tx.now()?;
            let last = self.last_in(tx, login)?;
            let now = noted_at.seconds();
            let had = tx
                .get(&self.limits, &[Value::from(login), Value::from(model)])?
                .map(|had| had.row)
                .filter(|had| had.unanswered(had.named(), last.as_ref(), now));
            let (until, noted_at) = match until {
                Some(until) => (
                    had.filter(|had| had.until > now)
                        .map_or(until, |had| until.max(had.until)),
                    noted_at,
                ),
                None => {
                    let had_pair = had.as_ref().map(|had| (had.noted_at.seconds(), had.until));
                    if let Some(until) = untimed_until(had_pair, now) {
                        (until, noted_at)
                    } else if let Some(had) = had
                        && ((kind.is_some() && had.kind != kind)
                            || (said.is_some() && had.said != said))
                    {
                        // The existing untimed hold stays in force without extending its backoff; enrich its details.
                        (had.until, had.noted_at)
                    } else {
                        return Ok(());
                    }
                }
            };
            tx.put(
                &self.limits,
                &Limit {
                    login: login.to_owned(),
                    model: model.to_owned(),
                    until,
                    noted_at,
                    kind: kind.clone(),
                    said: said.clone(),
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
        let key = [Value::from(login)];
        let read = tx.get(&self.reads, &key)?.map(|stored| stored.row);
        let failure = tx
            .get(&self.failures, &key)?
            .map(|stored| stored.row)
            .filter(|failed| {
                read.as_ref()
                    .is_none_or(|read| failed.failed_at >= read.read_at)
            });
        if read.is_none() && failure.is_none() {
            return Ok(None);
        }
        let limited_at = self
            .limits_in(tx, login)?
            .iter()
            .map(|limit| limit.noted_at)
            .max();
        let report = if let Some(read) = read.as_ref().filter(|read| read.made) {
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
        let retry_at = failure.as_ref().map(|failed| failed.retry_at);
        let why = failure.map(|failed| failed.reason).or_else(|| {
            read.as_ref()
                .filter(|read| !read.made)
                .map(|_| "the reading could not be made".to_owned())
        });
        Ok(Some(Last {
            report,
            read_at: read.map_or(now, |read| read.read_at),
            now,
            why,
            retry_at,
            limited_at,
        }))
    }

    /// Records a completed reading of `login`. A limit whose model it shows room for is over.
    ///
    /// # Errors
    ///
    /// The database refused.
    fn record(&self, runs: &Runs, login: &str, report: &UsageReport) -> Result<(), Error> {
        Ok(runs.store().write(|tx| -> Result<(), coqui_db::Error> {
            let now = tx.now()?;
            tx.delete(&self.failures, &[Value::from(login)])?;
            tx.put(
                &self.reads,
                &Read {
                    login: login.to_owned(),
                    read_at: now,
                    supported: report.supported,
                    why: report.unsupported_because.clone(),
                    made: true,
                },
            )?;
            tx.delete_where(&self.buckets, &Filter::eq("login", login))?;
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
            Ok(())
        })?)
    }

    fn record_failure(&self, runs: &Runs, login: &str, failed: &Failure) -> Result<(), Error> {
        let warned = Warned {
            login: login.to_owned(),
            reason: failed.reason.clone(),
        };
        let first = runs.store().write(|tx| -> Result<bool, coqui_db::Error> {
            let now = tx.now()?;
            let key = [Value::from(login)];
            let retry_at = if failed.limited {
                failed
                    .retry_at
                    .unwrap_or_else(|| now.seconds().saturating_add(RETRY_SECONDS))
            } else {
                0
            };
            let retry_at = tx
                .get(&self.failures, &key)?
                .map_or(retry_at, |old| retry_at.max(old.row.retry_at));
            tx.put(
                &self.failures,
                &FailedRead {
                    login: login.to_owned(),
                    failed_at: now,
                    reason: warned.reason.clone(),
                    retry_at,
                },
            )?;
            let key = [Value::from(login), Value::from(warned.reason.as_str())];
            if tx.get(&self.warned, &key)?.is_some() {
                return Ok(false);
            }
            tx.put(&self.warned, &warned)?;
            Ok(true)
        })?;
        if first {
            tracing::warn!(login = %super::seats::shown_login(login), "usage reading failed: {}", warned.reason);
        }
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn seed(
        &self,
        runs: &Runs,
        login: &str,
        read: Result<&UsageReport, &str>,
    ) -> Result<(), Error> {
        match read {
            Ok(report) => self.record(runs, login, report),
            Err(why) => self.record_failure(runs, login, &Failure::from_response(None, Some(why))),
        }
    }
}

fn reading_lock(dir: &std::path::Path, login: &str) -> Result<std::fs::File, String> {
    let name = data_encoding::HEXLOWER.encode(&Sha256::digest(login.as_bytes()));
    let path = dir.join(format!("{name}.lock"));
    let refused = |why| format!("the home's usage-reading lock could not be opened: {why}");
    std::fs::create_dir_all(dir).map_err(refused)?;
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(refused)?;
    let until = std::time::Instant::now() + LOCK_WAIT;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(std::fs::TryLockError::WouldBlock) if std::time::Instant::now() < until => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(std::fs::TryLockError::WouldBlock) => {
                return Err("another process is still reading this login".to_owned());
            }
            Err(std::fs::TryLockError::Error(why)) => return Err(refused(why)),
        }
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
            .any(|bucket| {
                counted(bucket)
                    && !matches!(bucket.refill, Refill::FixedWindow { resets_at: Some(at), .. } if at <= now)
                    && UsageReport::fraction_permille(bucket).is_some()
            })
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
    /// The refusal details (`kind`, `said`) attached to a [`Readings::note_limit`] call on this thread while [`noting_hit`] runs.
    static LIMIT_NOTE: core::cell::RefCell<Option<LimitNote>> =
        const { core::cell::RefCell::new(None) };
}

/// Puts back what [`THROUGH`] held, also when the work panics: the thread serves other requests after it.
struct Restore(Option<std::sync::Arc<super::seats::SeatBook>>);

impl Drop for Restore {
    fn drop(&mut self) {
        THROUGH.replace(self.0.take());
    }
}

/// Puts back what [`LIMIT_NOTE`] held, also when the work panics.
struct RestoreNote(Option<LimitNote>);

impl Drop for RestoreNote {
    fn drop(&mut self) {
        LIMIT_NOTE.replace(self.0.take());
    }
}

/// Runs `work` with `hit`'s kind and cleaned words attached to any [`Readings::note_limit`] write made on this thread.
pub(crate) fn noting_hit<T>(hit: &coqui_acp_api::LimitHit, work: impl FnOnce() -> T) -> T {
    let _restore = RestoreNote(LIMIT_NOTE.replace(Some(LimitNote::from_hit(hit))));
    work()
}

fn current_note() -> Option<LimitNote> {
    LIMIT_NOTE.with(|note| note.borrow().clone())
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
