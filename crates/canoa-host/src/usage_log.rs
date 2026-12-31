//! What the agents spent, kept: each turn's usage by account, harness and model, in the host's home.
//!
//! An agent that reports spend reports running totals for a session. The log keeps the last total it saw for each account,
//! session and model (the `usage_seen` table of the host's state database) and appends only the difference, one line a model to `usage/YYYY-MM.jsonl`, so a
//! client that reconnects, a session that is loaded again and a host that restarts never count a turn twice. A counter the
//! agent never moved stays out of the line, and an agent that reports no spend leaves no line: nothing is written as 0 for
//! unknown. A total that goes down is a counter the agent restarted, and what it now shows is what it spent since.
//!
//! The allowances an agent reports are not history: the log keeps the latest of them for each account (the `account_allowances`
//! table of the same database), with when the host read them. A turn writes the rows of the models it moved, and a report the row of
//! its account, never the whole of either: several processes of one home may record at once, each turn is judged against the row the
//! database holds, and two that record one session's total count it once.
//!
//! The control channel answers `usage/summary` (the lines between two times, grouped) and `usage/limits` from it, to the keys
//! that hold the `usage` grant. Files older than `[host.usage] keep_days` are removed when the host starts.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "files, locks and clocks are std's"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use coqui_acp_api::guatiao::FromValue;
use coqui_acp_api::{Spend, UsageReport};
use coqui_db::records::{Filter, Order};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::{Date, Month, OffsetDateTime};

use crate::host_db::{AccountAllowance, HostDb, UsageSeen};
use crate::limits::Limits;

/// How many days of lines the host keeps unless `[host.usage] keep_days` says otherwise.
pub const DEFAULT_KEEP_DAYS: u32 = 400;

const SECONDS_A_DAY: i64 = 86_400;
/// Sessions and models the seen totals remember; past it the oldest are let go, which at worst counts one turn again.
const MAX_SEEN: usize = 50_000;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Who spent it: the host's id for the account, the harness it ran on, and the session.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Turn<'a> {
    pub(crate) account: &'a str,
    pub(crate) harness: &'a str,
    pub(crate) session: &'a str,
    /// The session this one was started from, when it is a child.
    pub(crate) parent: Option<&'a str>,
    /// The model the session runs, for a report that does not name its models.
    pub(crate) model: Option<&'a str>,
    /// The `[host.profiles]` profile the session runs under, `default` for the host's own sources.
    pub(crate) profile: Option<&'a str>,
    /// The role whose pool gave the session its member, when one did.
    pub(crate) role: Option<&'a str>,
}

/// One line of `YYYY-MM.jsonl`: what a model spent in a turn.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Row {
    /// Unix seconds, from the host's clock.
    time: i64,
    account: String,
    harness: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    model: Option<String>,
    session_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    parent_session_id: Option<String>,
    /// The profile the session ran under; absent for a line written before lines named one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    profile: Option<String>,
    /// The role that served the session; absent for a line written before lines named one and for a session no role serves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    input: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    output: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cache_read: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cache_write: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cost_micro_usd: Option<u64>,
}

/// The running totals of one session's model.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
struct Totals {
    input: u64,
    output: u64,
    cache_read: u64,
    cache_write: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cost_micro_usd: Option<u64>,
}

/// A count as a column holds it.
fn column(count: u64) -> i64 {
    i64::try_from(count).unwrap_or(i64::MAX)
}

impl Totals {
    /// The totals a row of the database holds.
    fn of(row: &UsageSeen) -> Self {
        let count = |column: i64| u64::try_from(column).unwrap_or(0);
        Self {
            input: count(row.input),
            output: count(row.output),
            cache_read: count(row.cache_read),
            cache_write: count(row.cache_write),
            cost_micro_usd: row.cost_micro_usd.map(count),
        }
    }

    /// The row that keeps these totals for the account's session's model, read at `time`.
    fn row(&self, (account, session, model): (&str, &str, &str), time: i64) -> UsageSeen {
        UsageSeen {
            account: account.to_owned(),
            session: session.to_owned(),
            model: model.to_owned(),
            time,
            input: column(self.input),
            output: column(self.output),
            cache_read: column(self.cache_read),
            cache_write: column(self.cache_write),
            cost_micro_usd: self.cost_micro_usd.map(column),
        }
    }
}

/// The allowances last reported for an account.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
struct Snapshot {
    account: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    provider: Option<String>,
    /// When the host read them, Unix seconds.
    updated_at: i64,
    observed_at: i64,
    buckets: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    limit: Option<Value>,
}

impl Snapshot {
    /// The row that keeps these allowances; what is nested in them is kept as the JSON text it is.
    fn row(&self) -> AccountAllowance {
        AccountAllowance {
            account: self.account.clone(),
            provider: self.provider.clone(),
            updated_at: self.updated_at,
            observed_at: self.observed_at,
            buckets: self.buckets.to_string(),
            limit: self.limit.as_ref().map(Value::to_string),
        }
    }

    /// What a row says; none for one whose text is not JSON.
    // typed-boundary: free-form the buckets and limit are what an agent reported, nested values the host passes through
    fn of(row: AccountAllowance) -> Option<Self> {
        Some(Self {
            buckets: serde_json::from_str(&row.buckets).ok()?,
            limit: match row.limit {
                Some(text) => Some(serde_json::from_str(&text).ok()?),
                None => None,
            },
            account: row.account,
            provider: row.provider,
            updated_at: row.updated_at,
            observed_at: row.observed_at,
        })
    }
}

#[derive(Debug, Default)]
struct State {
    seen: BTreeMap<(String, String, String), (Totals, i64)>,
    limits: BTreeMap<String, Snapshot>,
}

/// The host's usage log, in `<home>/usage`.
#[derive(Debug)]
pub(crate) struct UsageLog {
    dir: PathBuf,
    db: Arc<HostDb>,
    state: Mutex<State>,
    /// The limits that read this log, once the host has any to keep.
    rules: Mutex<Option<Arc<Limits>>>,
}

/// The difference between two running totals. A total that fell is a counter that started over.
const fn step(before: u64, after: u64) -> u64 {
    if after >= before {
        after - before
    } else {
        after
    }
}

fn month_of(time: i64) -> Option<(i32, u8, u8)> {
    let at = OffsetDateTime::from_unix_timestamp(time).ok()?;
    Some((at.year(), at.month() as u8, at.day()))
}

fn month_file(time: i64) -> Option<String> {
    let (year, month, _) = month_of(time)?;
    Some(format!("{year:04}-{month:02}.jsonl"))
}

/// The first second after the month a `YYYY-MM.jsonl` name stands for; `None` for any other name.
fn month_end(name: &str) -> Option<i64> {
    let stem = name.strip_suffix(".jsonl")?;
    let (year, month) = stem.split_once('-')?;
    if year.len() != 4 || month.len() != 2 {
        return None;
    }
    let (year, month) = (year.parse::<i32>().ok()?, month.parse::<u8>().ok()?);
    let month = Month::try_from(month).ok()?;
    let (year, month) = if month == Month::December {
        (year.checked_add(1)?, Month::January)
    } else {
        (year, month.next())
    };
    Some(
        Date::from_calendar_date(year, month, 1)
            .ok()?
            .midnight()
            .assume_utc()
            .unix_timestamp(),
    )
}

impl UsageLog {
    /// The log in `dir`, made if it is not there, whose totals and allowances are kept in `db`: lines older than `keep_days` days
    /// before `now` are removed, and the totals and allowances a former run kept are read.
    pub(crate) fn open_in(dir: PathBuf, keep_days: u32, now: i64, db: Arc<HostDb>) -> Self {
        if let Err(error) = crate::control::private_dir(&dir) {
            tracing::warn!("the usage log {} could not be made: {error}", dir.display());
        }
        let log = Self {
            dir,
            db,
            state: Mutex::new(State::default()),
            rules: Mutex::new(None),
        };
        log.retire(keep_days, now);
        log.load(keep_days, now);
        log
    }

    /// The log in `dir` with a state database of its own in the same folder, as a test makes one.
    #[cfg(test)]
    pub(crate) fn open(dir: PathBuf, keep_days: u32, now: i64) -> Self {
        let db = HostDb::open(Some(&dir)).expect("the state database opens");
        Self::open_in(dir, keep_days, now, db)
    }

    /// Removes the months that ended more than `keep_days` before `now`.
    fn retire(&self, keep_days: u32, now: i64) {
        let cutoff = now.saturating_sub(i64::from(keep_days).saturating_mul(SECONDS_A_DAY));
        for name in month_files(&self.dir) {
            if month_end(&name).is_some_and(|end| end < cutoff)
                && let Err(error) = fs::remove_file(self.dir.join(&name))
            {
                tracing::warn!("the usage file {name} could not be removed: {error}");
            }
        }
    }

    fn load(&self, keep_days: u32, now: i64) {
        let cutoff = now.saturating_sub(i64::from(keep_days).saturating_mul(SECONDS_A_DAY));
        let read = self.db.store().write(|tx| {
            // What is older than the log keeps goes, as the lines do.
            tx.delete_where(&self.db.tables().usage_seen, &Filter::lt("time", cutoff))?;
            let seen = tx.find(
                &self.db.tables().usage_seen,
                &Filter::all(),
                &Order::by_key(),
                MAX_SEEN,
            )?;
            let limits = tx.find(
                &self.db.tables().account_allowances,
                &Filter::all(),
                &Order::by_key(),
                MAX_SEEN,
            )?;
            Ok::<_, coqui_db::Error>((seen, limits))
        });
        let (seen, limits) = match read {
            Ok(rows) => rows,
            Err(error) => {
                tracing::warn!("the usage totals could not be read: {error}");
                return;
            }
        };
        let mut state = lock(&self.state);
        for stored in seen {
            let row = stored.row;
            state.seen.insert(
                (row.account.clone(), row.session.clone(), row.model.clone()),
                (Totals::of(&row), row.time),
            );
        }
        for stored in limits {
            if let Some(snapshot) = Snapshot::of(stored.row) {
                state.limits.insert(snapshot.account.clone(), snapshot);
            }
        }
    }

    /// The limits that read this log: they are looked at again each time a line is appended or an account's allowances change. A
    /// log keeps the first it is given.
    pub(crate) fn keep_rules(&self, rules: Arc<Limits>) {
        lock(&self.rules).get_or_insert(rules);
    }

    /// The limits that read this log.
    pub(crate) fn rules(&self) -> Option<Arc<Limits>> {
        lock(&self.rules).clone()
    }

    /// Lets the limits look again, on the thread that changed the log and with none of its locks held.
    fn changed(&self) {
        if let Some(rules) = self.rules() {
            rules.recheck();
        }
    }

    /// Records what `spend` adds to what this account's session was already known to have spent, one line for each model.
    /// A report with nothing new writes nothing.
    pub(crate) fn record(&self, turn: &Turn<'_>, spend: &Spend, now: i64) {
        let mut totals: Vec<(Option<String>, Totals)> = spend
            .by_model
            .iter()
            .map(|model| {
                (
                    Some(model.model.clone()),
                    Totals {
                        input: model.input,
                        output: model.output,
                        cache_read: model.cache_read,
                        cache_write: model.cache_write,
                        cost_micro_usd: model.cost_micro_usd,
                    },
                )
            })
            .collect();
        if totals.is_empty() {
            totals.push((
                turn.model.map(str::to_owned),
                Totals {
                    input: spend.input,
                    output: spend.output,
                    cache_read: spend.cache_read,
                    cache_write: spend.cache_write,
                    cost_micro_usd: spend.cost_micro_usd,
                },
            ));
        }
        // Each turn is judged against the row the database holds, in one write with the rows it changes, so two processes that
        // report one session's total count it once; and only the rows of the models it moved are written.
        let written = self.db.store().write(|tx| {
            let mut rows = Vec::new();
            let mut touched = Vec::new();
            for (model, after) in &totals {
                let name = model.clone().unwrap_or_default();
                let key = [
                    coqui_db::Value::from(turn.account),
                    coqui_db::Value::from(turn.session),
                    coqui_db::Value::from(name.as_str()),
                ];
                let was = tx
                    .get(&self.db.tables().usage_seen, &key)?
                    .map(|stored| Totals::of(&stored.row))
                    .unwrap_or_default();
                let delta = Totals {
                    input: step(was.input, after.input),
                    output: step(was.output, after.output),
                    cache_read: step(was.cache_read, after.cache_read),
                    cache_write: step(was.cache_write, after.cache_write),
                    cost_micro_usd: after
                        .cost_micro_usd
                        .map(|cost| step(was.cost_micro_usd.unwrap_or(0), cost)),
                };
                tx.put(
                    &self.db.tables().usage_seen,
                    &after.row((turn.account, turn.session, name.as_str()), now),
                )?;
                touched.push((name, *after));
                let moved = delta.input
                    + delta.output
                    + delta.cache_read
                    + delta.cache_write
                    + delta.cost_micro_usd.unwrap_or(0);
                if moved == 0 {
                    continue;
                }
                // A counter the agent never moved is one it does not report.
                let counter = |delta: u64, total: u64| (total > 0).then_some(delta);
                rows.push(Row {
                    time: now,
                    account: turn.account.to_owned(),
                    harness: turn.harness.to_owned(),
                    model: model.clone(),
                    session_id: turn.session.to_owned(),
                    parent_session_id: turn.parent.map(str::to_owned),
                    profile: turn.profile.map(str::to_owned),
                    role: turn.role.map(str::to_owned),
                    input: counter(delta.input, after.input),
                    output: counter(delta.output, after.output),
                    cache_read: counter(delta.cache_read, after.cache_read),
                    cache_write: counter(delta.cache_write, after.cache_write),
                    cost_micro_usd: delta.cost_micro_usd,
                });
            }
            // Past the most the log remembers, the oldest are let go: at worst one turn is counted again.
            let held = tx.count(&self.db.tables().usage_seen, &Filter::all())?;
            let mut forgotten = Vec::new();
            if let Some(excess) = usize::try_from(held)
                .ok()
                .and_then(|held| held.checked_sub(MAX_SEEN))
                .filter(|excess| *excess > 0)
            {
                let oldest = tx.find(
                    &self.db.tables().usage_seen,
                    &Filter::all(),
                    &Order::asc("time"),
                    excess,
                )?;
                for stored in oldest {
                    tx.delete(&self.db.tables().usage_seen, &stored.key)?;
                    forgotten.push((stored.row.account, stored.row.session, stored.row.model));
                }
            }
            Ok::<_, coqui_db::Error>((rows, touched, forgotten))
        });
        // The totals first: a stop between the two loses a turn and never counts one twice.
        let (rows, touched, forgotten) = match written {
            Ok(written) => written,
            Err(error) => {
                tracing::warn!("the usage totals could not be written: {error}");
                return;
            }
        };
        {
            let mut state = lock(&self.state);
            for (model, after) in touched {
                state.seen.insert(
                    (turn.account.to_owned(), turn.session.to_owned(), model),
                    (after, now),
                );
            }
            for key in forgotten {
                state.seen.remove(&key);
            }
        }
        if rows.is_empty() {
            return;
        }
        let Some(name) = month_file(now) else { return };
        let mut text = String::new();
        for row in &rows {
            if let Ok(line) = serde_json::to_string(row) {
                text.push_str(&line);
                text.push('\n');
            }
        }
        if let Err(error) = self.append(&name, text.as_bytes()) {
            tracing::warn!("the usage file {name} could not be appended to: {error}");
            return;
        }
        self.changed();
    }

    fn append(&self, name: &str, bytes: &[u8]) -> std::io::Result<()> {
        let mut options = fs::OpenOptions::new();
        options.create(true).append(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(0o600);
        }
        options.open(self.dir.join(name))?.write_all(bytes)
    }

    /// Keeps the allowances `report` shows for `account` as its latest, when they are not what is kept.
    pub(crate) fn note_report(
        &self,
        account: &str,
        provider: Option<&str>,
        report: &UsageReport,
        now: i64,
    ) {
        if !report.supported || (report.buckets.is_empty() && report.limit.is_none()) {
            return;
        }
        let Ok(buckets) = serde_json::to_value(&report.buckets) else {
            return;
        };
        let limit = report
            .limit
            .as_ref()
            .and_then(|limit| serde_json::to_value(limit).ok());
        let provider = provider.filter(|p| !p.is_empty()).map(str::to_owned);
        let snapshot = {
            let mut state = lock(&self.state);
            if state.limits.get(account).is_some_and(|kept| {
                kept.buckets == buckets
                    && kept.limit == limit
                    && kept.observed_at == report.observed_at
                    && (provider.is_none() || kept.provider == provider)
            }) {
                return;
            }
            let kept_provider = provider.or_else(|| {
                state
                    .limits
                    .get(account)
                    .and_then(|kept| kept.provider.clone())
            });
            let snapshot = Snapshot {
                account: account.to_owned(),
                provider: kept_provider,
                updated_at: now,
                observed_at: report.observed_at,
                buckets,
                limit,
            };
            state.limits.insert(account.to_owned(), snapshot.clone());
            snapshot
        };
        // The account's row alone.
        let row = snapshot.row();
        let written = self.db.store().write(|tx| {
            tx.put(&self.db.tables().account_allowances, &row)?;
            Ok::<_, coqui_db::Error>(())
        });
        if let Err(error) = written {
            tracing::warn!("the usage allowances could not be written: {error}");
        }
        self.changed();
    }

    /// The allowances last reported for the account `account` and when they were read, Unix seconds; `None` when it reported none.
    pub(crate) fn reported_buckets(
        &self,
        account: &str,
    ) -> Option<(i64, Vec<coqui_acp_api::usage::Bucket>)> {
        let state = lock(&self.state);
        let kept = state.limits.get(account)?;
        let buckets = serde_json::from_value(kept.buckets.clone()).ok()?;
        Some((kept.updated_at, buckets))
    }

    /// The accounts that have reported allowances.
    pub(crate) fn reporting_accounts(&self) -> Vec<String> {
        lock(&self.state).limits.keys().cloned().collect()
    }

    /// What one session of `account` has spent so far, over every model it ran, as the running totals the log keeps. A counter
    /// the agent never moved is absent; `None` when the session spent nothing the agent reported. A session's own figures only:
    /// the sessions it started are counted in theirs.
    pub(crate) fn session_usage(&self, account: &str, session: &str) -> Option<Counted> {
        let state = lock(&self.state);
        let mut sum = Sum::default();
        for ((who, id, _), (totals, _)) in &state.seen {
            if id != session || who != account {
                continue;
            }
            let counter = |total: u64| (total > 0).then_some(total);
            sum.add(&Row {
                time: 0,
                account: String::new(),
                harness: String::new(),
                model: None,
                session_id: id.clone(),
                parent_session_id: None,
                profile: None,
                role: None,
                input: counter(totals.input),
                output: counter(totals.output),
                cache_read: counter(totals.cache_read),
                cache_write: counter(totals.cache_write),
                cost_micro_usd: totals.cost_micro_usd.filter(|cost| *cost > 0),
            });
        }
        let counted = sum.totals();
        // A sum with no counter is a session that reported none.
        [
            counted.input,
            counted.output,
            counted.cache_read,
            counted.cache_write,
            counted.cost_micro_usd,
        ]
        .iter()
        .any(Option::is_some)
        .then_some(counted)
    }

    /// `usage/limits`: the allowances last reported for each account.
    pub(crate) fn limits(&self) -> Value {
        let state = lock(&self.state);
        json!({"accounts": state.limits.values().collect::<Vec<_>>()})
    }

    /// The buckets of the tokens recorded for the account `account` (its id), counted as input plus output: today (UTC), the
    /// last 30 days, and each model of those 30 days. Empty when nothing was recorded in them.
    pub(crate) fn recorded_buckets(
        &self,
        account: &str,
        now: i64,
    ) -> Vec<coqui_acp_api::usage::Bucket> {
        use coqui_acp_api::usage::{Bucket, Coverage, Refill, Source, Status, Unit};
        const DAY: i64 = 86_400;
        let tokens = |group: &Counted| {
            group
                .input
                .unwrap_or(0)
                .saturating_add(group.output.unwrap_or(0))
        };
        let today = now - now.rem_euclid(DAY);
        let month = now - 30 * DAY;
        let ask = |from: i64, group_by: &str| {
            self.summary(&SummaryParams {
                account: Some(account.to_owned()),
                from: Some(from),
                group_by: Some(group_by.to_owned()),
                ..SummaryParams::default()
            })
            .ok()
        };
        let make = |id: String, label: String, used: u64, models: Coverage, refill: Refill| {
            let mut bucket = Bucket::new(id);
            bucket.label = Some(label);
            bucket.models = models;
            bucket.unit = Unit::Tokens;
            bucket.used = Some(used);
            bucket.status = Status::Ok;
            bucket.refill = refill;
            bucket.observed_at = now;
            bucket.source = Source::Other("recorded".to_owned());
            bucket
        };
        let mut out = Vec::new();
        let by_model = ask(month, "model");
        let in_month = by_model
            .as_ref()
            .map_or(0, |by_model| tokens(&by_model.total));
        if in_month == 0 {
            return out;
        }
        let in_day = ask(today, "account").map_or(0, |by_day| tokens(&by_day.total));
        out.push(make(
            "recorded_today".to_owned(),
            "Recorded by Canoa today (UTC)".to_owned(),
            in_day,
            Coverage::All,
            Refill::FixedWindow {
                length: Some(core::time::Duration::from_secs(86_400)),
                resets_at: Some(today + DAY),
            },
        ));
        out.push(make(
            "recorded_30_days".to_owned(),
            "Recorded by Canoa, last 30 days".to_owned(),
            in_month,
            Coverage::All,
            Refill::Unknown,
        ));
        let mut models: Vec<(String, u64)> = by_model
            .iter()
            .flat_map(|by_model| &by_model.groups)
            .filter_map(|group| Some((group.key.clone()?, tokens(&group.totals))))
            .filter(|(_, used)| *used > 0)
            .collect();
        models.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        for (model, used) in models.into_iter().take(8) {
            out.push(make(
                format!("recorded_model_{model}"),
                format!("Recorded by Canoa, {model}, last 30 days"),
                used,
                Coverage::Only {
                    models: vec![model],
                },
                Refill::Unknown,
            ));
        }
        out
    }

    /// `usage/summary`: the lines with `from <= time < to`, for the account, provider, model, session, profile and role asked, summed by `group_by`
    /// (`day` in UTC, `account`, `provider`, `model`, `session`, `profile` or `role`). A group's counters are absent when no line in it has them.
    /// The host the figures came from is the client's to name, so `host` is read and let go.
    pub(crate) fn summary(&self, asked: &SummaryParams) -> Result<Summary, String> {
        let from = asked.from.unwrap_or(0);
        let to = asked.to.unwrap_or(i64::MAX);
        let group_by = asked.group_by.as_deref().unwrap_or("day");
        if ![
            "day", "account", "provider", "model", "session", "profile", "role",
        ]
        .contains(&group_by)
        {
            return Err(
                "group_by is day, account, provider, model, session, profile or role".to_owned(),
            );
        }
        let (account, provider) = (asked.account.as_deref(), asked.provider.as_deref());
        let (model, session) = (asked.model.as_deref(), asked.session.as_deref());
        let (profile, role) = (asked.profile.as_deref(), asked.role.as_deref());
        let mut groups: BTreeMap<Option<String>, Sum> = BTreeMap::new();
        let mut total = Sum::default();
        for row in rows_since(&self.dir, from) {
            if row.time >= to
                || account.is_some_and(|account| account != row.account)
                || provider.is_some_and(|provider| provider != row.harness)
                || model.is_some_and(|model| row.model.as_deref() != Some(model))
                || session.is_some_and(|session| session != row.session_id)
                || profile.is_some_and(|profile| row.profile.as_deref() != Some(profile))
                || role.is_some_and(|role| row.role.as_deref() != Some(role))
            {
                continue;
            }
            let key = match group_by {
                "day" => month_of(row.time)
                    .map(|(year, month, day)| format!("{year:04}-{month:02}-{day:02}")),
                "account" => Some(row.account.clone()),
                "provider" => Some(row.harness.clone()),
                "model" => row.model.clone(),
                "profile" => row.profile.clone(),
                "role" => row.role.clone(),
                _ => Some(row.session_id.clone()),
            };
            groups.entry(key).or_default().add(&row);
            total.add(&row);
        }
        Ok(Summary {
            from,
            to,
            group_by: group_by.to_owned(),
            timezone: "UTC",
            total: total.totals(),
            groups: groups
                .into_iter()
                .map(|(key, sum)| Group {
                    key,
                    totals: sum.totals(),
                })
                .collect(),
        })
    }
}

/// What `usage/summary` takes.
#[derive(FromValue, Debug, Clone, Default, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct SummaryParams {
    /// The first second counted, as Unix seconds; the start of time when absent.
    pub from: Option<i64>,
    /// The first second not counted; the end of time when absent.
    pub to: Option<i64>,
    /// `day` (in UTC, the default), `account`, `provider`, `model`, `session`, `profile` or `role`.
    pub group_by: Option<String>,
    pub account: Option<String>,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub session: Option<String>,
    pub profile: Option<String>,
    pub role: Option<String>,
    /// The host the figures came from, which the client names and the log does not filter by.
    pub host: Option<String>,
}

/// What a group of lines added up to; a counter no line of the group has is left out.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub(crate) struct Counted {
    pub records: u64,
    pub sessions: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_read: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_write: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_micro_usd: Option<u64>,
}

/// One group of `usage/summary`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Group {
    /// What the group is of; null for the lines that name no such thing.
    pub key: Option<String>,
    #[serde(flatten)]
    pub totals: Counted,
}

/// `usage/summary`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Summary {
    pub from: i64,
    pub to: i64,
    pub group_by: String,
    pub timezone: &'static str,
    pub total: Counted,
    pub groups: Vec<Group>,
}

/// A group's sum.
#[derive(Default)]
struct Sum {
    records: u64,
    sessions: BTreeSet<String>,
    input: Option<u64>,
    output: Option<u64>,
    cache_read: Option<u64>,
    cache_write: Option<u64>,
    cost_micro_usd: Option<u64>,
}

impl Sum {
    fn add(&mut self, row: &Row) {
        let plus = |sum: &mut Option<u64>, value: Option<u64>| {
            if let Some(value) = value {
                *sum = Some(sum.unwrap_or(0).saturating_add(value));
            }
        };
        self.records += 1;
        self.sessions.insert(row.session_id.clone());
        plus(&mut self.input, row.input);
        plus(&mut self.output, row.output);
        plus(&mut self.cache_read, row.cache_read);
        plus(&mut self.cache_write, row.cache_write);
        plus(&mut self.cost_micro_usd, row.cost_micro_usd);
    }

    /// The sum as the counters `usage/summary` answers.
    fn totals(&self) -> Counted {
        Counted {
            records: self.records,
            sessions: self.sessions.len(),
            input: self.input,
            output: self.output,
            cache_read: self.cache_read,
            cache_write: self.cache_write,
            cost_micro_usd: self.cost_micro_usd,
        }
    }
}

/// The `YYYY-MM.jsonl` names in the folder, oldest first.
fn month_files(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| month_end(name).is_some())
        .collect();
    names.sort();
    names
}

/// The host's recorded spend. Reading it does not open a database or start a session.
pub(crate) fn each_spending(
    home: &Path,
    from: i64,
    mut add: impl FnMut(&str, i64, u64, Option<u64>),
) {
    for row in rows_since(&dir_of(home), from) {
        let tokens = crate::run::spending::token_count([
            row.input.unwrap_or(0),
            row.output.unwrap_or(0),
            row.cache_read.unwrap_or(0),
            row.cache_write.unwrap_or(0),
        ]);
        add(&row.account, row.time, tokens, row.cost_micro_usd);
    }
}

fn rows_since(dir: &Path, from: i64) -> impl Iterator<Item = Row> + '_ {
    month_files(dir)
        .into_iter()
        .filter(move |name| month_end(name).is_none_or(|end| end > from))
        .filter_map(|name| fs::read(dir.join(name)).ok())
        .flat_map(move |bytes| {
            bytes
                .split(|byte| *byte == b'\n')
                .filter_map(|line| serde_json::from_slice::<Row>(line).ok())
                .filter(|row| row.time >= from)
                .collect::<Vec<_>>()
        })
}

/// Where the log of a host whose home is `home` lives.
pub(crate) fn dir_of(home: &Path) -> PathBuf {
    home.join("usage")
}

#[cfg(test)]
mod tests;
