//! Where the asks are kept: one table of records, `asks.sqlite3` in the service's folder of the host's home, through coqui-db.
//!
//! A change reads the row, makes the new one and writes it only if the row is still at the revision it was read at, all in one write
//! transaction, so two sessions changing one ask at once cannot both apply: the second is told it is stale. The key is assigned by the
//! database and never given twice, an ask that was settled included, since nothing is deleted.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "files and locks are std's"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use canoa::owned_files;
use coqui_db::records::{Filter, Order, Query, RecordSchema, Step, Store as Records, Table};
use coqui_db::{Database, Location, Value};

use crate::model::{
    Ask, AskView, ClaimItem, ClaimRecord, ClaimSource, Code, Counts, Sending, State, id_of,
    number_of,
};

/// The file, in the service's folder.
pub const FILE: &str = "asks.sqlite3";
/// The schema's name, where its version is kept.
const SCHEMA: &str = "canoa_asks";
/// The newest version of the schema.
const VERSION: i64 = 3;
/// How long a fresh external claim is left alone during recovery while its writer may still be flushing output.
pub const EXTERNAL_CLAIM_STALE_MS: i64 = 30_000;

/// Why a change was not made.
#[derive(Debug)]
pub enum Fail {
    /// The change does not apply, and why.
    Refused(Refusal),
    /// The database failed.
    Db(coqui_db::Error),
}

impl From<coqui_db::Error> for Fail {
    fn from(error: coqui_db::Error) -> Self {
        Self::Db(error)
    }
}

impl From<Refusal> for Fail {
    fn from(refusal: Refusal) -> Self {
        Self::Refused(refusal)
    }
}

/// A change that does not apply, in words the caller can act on.
#[derive(Debug, Clone)]
pub struct Refusal {
    /// Why, as a code.
    pub code: Code,
    /// In words.
    pub message: String,
    /// The ask as it is, for a change that is stale or does not apply.
    pub ask: Option<Box<AskView>>,
}

impl Refusal {
    /// A refusal for `code`, saying `message`.
    #[must_use]
    pub fn new(code: Code, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            ask: None,
        }
    }

    /// This refusal showing `ask` as it is.
    #[must_use]
    pub fn showing(mut self, ask: &Ask) -> Self {
        self.ask = Some(Box::new(AskView::from(ask)));
        self
    }
}

/// What a look at the asks reads of each: whether it moved and who it is for, and none of its words.
#[derive(Debug, Clone)]
pub struct Stamp {
    /// Its number.
    pub n: i64,
    /// The revision it is at.
    pub revision: i64,
    /// Where it stands.
    pub state: State,
    /// The revision of the person's last word.
    pub person_rev: i64,
    /// The revision of the person's last word the agent was given.
    pub told_rev: i64,
    /// When the person last said something.
    pub person_ms: i64,
    /// Where the sending of that word stands.
    pub sending: Sending,
    /// The agent of its session.
    pub agent: Option<String>,
    /// The session that last made or changed it.
    pub session: String,
    /// The workspace of that session.
    pub workspace: String,
    /// Why the host has not sent the person's word.
    pub held: Option<String>,
    /// Until when the host waits to try again.
    pub held_until_ms: Option<i64>,
}

impl Stamp {
    /// The id the agent and the person name it by.
    #[must_use]
    pub fn id(&self) -> String {
        id_of(self.n)
    }

    /// Whether the person said something the agent has not been given.
    #[must_use]
    pub const fn waiting(&self) -> bool {
        self.person_rev > self.told_rev
    }
}

/// The columns of a [`Stamp`], in the order it is read in.
const STAMP: [&str; 12] = [
    "n",
    "revision",
    "state",
    "person_rev",
    "told_rev",
    "person_ms",
    "sending",
    "agent",
    "session",
    "workspace",
    "held",
    "held_until_ms",
];

type StampCells = (
    i64,
    i64,
    String,
    i64,
    i64,
    i64,
    String,
    Option<String>,
    String,
    String,
    Option<String>,
    Option<i64>,
);

/// The rows of one [`Asks::listed`].
#[derive(Debug)]
pub struct Listed {
    /// The ones asked for, newest change first.
    pub asks: Vec<Ask>,
    /// How many the filter takes, the ones past the limit included.
    pub total: u64,
    /// How many asks stand in each state, of all of them.
    pub counts: Counts,
}

/// The asks of one host.
#[derive(Debug)]
pub struct Asks {
    records: Records,
    table: Table<Ask>,
    claims: Table<ClaimRecord>,
}

type Open = Mutex<BTreeMap<PathBuf, Weak<Asks>>>;

/// The databases open now, by folder: calls in flight share one, and one nobody holds is closed.
static OPEN: Open = Mutex::new(BTreeMap::new());

impl Asks {
    fn table() -> Table<Ask> {
        Table::new::<Ask>("asks")
            .assigned_key_field("n")
            .index(&["session"])
            .index(&["workspace"])
            .index(&["agent", "session"])
    }

    fn claims_table() -> Table<ClaimRecord> {
        Table::new::<ClaimRecord>("claims").assigned_key_field("id")
    }

    /// The asks kept in `dir`, made when absent. Calls that overlap share the one database.
    ///
    /// # Errors
    ///
    /// Why the folder or the file cannot be made or used: damaged, made by a newer build, or locked for longer than the wait.
    pub fn open(dir: &Path) -> Result<Arc<Self>, String> {
        let mut open = OPEN.lock().unwrap_or_else(PoisonError::into_inner);
        open.retain(|_, held| held.strong_count() > 0);
        if let Some(held) = open.get(dir).and_then(Weak::upgrade) {
            return Ok(held);
        }
        let made = Arc::new(Self::at(Location::file(&dir.join(FILE)), Some(dir))?);
        open.insert(dir.to_path_buf(), Arc::downgrade(&made));
        Ok(made)
    }

    /// Asks kept in memory only, for a test.
    ///
    /// # Errors
    ///
    /// When the database cannot be made.
    pub fn in_memory() -> Result<Self, String> {
        Self::at(Location::memory(), None)
    }

    fn at(location: Location, dir: Option<&Path>) -> Result<Self, String> {
        // Before the database is opened, so that what SQLite makes beside it is the person's alone too.
        if let Some(dir) = dir {
            owned_files::owned_dir(dir)
                .and_then(|()| owned_files::owned_database(&dir.join(FILE)))
                .map_err(|why| {
                    format!(
                        "the asks in {} cannot be made the person's alone: {why}",
                        dir.display()
                    )
                })?;
        }
        let table = Self::table();
        let claims = Self::claims_table();
        let schema = RecordSchema::builder(SCHEMA, VERSION)
            .table(&table)
            .table(&claims)
            .step(2, Step::add_table("claims"))
            .step(3, Step::add_column("claims", "agent"))
            .step(3, Step::add_index("asks", &["agent", "session"]))
            .build()
            .map_err(|why| why.to_string())?;
        let database = Database::builder(location)
            .busy_timeout(core::time::Duration::from_secs(5))
            .open()
            .map_err(|why| format!("the asks cannot be opened: {why}"))?;
        let records = Records::with_database(database, &schema)
            .map_err(|why| format!("the asks cannot be opened: {why}"))?;
        Ok(Self {
            records,
            table,
            claims,
        })
    }

    /// Adds `ask` (its `n` left 0) and answers it with the number the database gave it, unless the workspace already holds
    /// `open_limit` open asks.
    ///
    /// # Errors
    ///
    /// [`Code::Full`] over the limit; the database's failure.
    pub fn add(&self, ask: &Ask, open_limit: u64) -> Result<Ask, Fail> {
        self.records.write(|tx| {
            if !ask.workspace.is_empty() {
                let waiting = Filter::eq("workspace", ask.workspace.as_str()).and(
                    Filter::eq("state", "open").or(Filter::eq("state", "answered")),
                );
                if tx.count(&self.table, &waiting)? >= open_limit {
                    return Err(Fail::Refused(Refusal::new(
                        Code::Full,
                        format!(
                            "this folder already has {open_limit} open asks: withdraw the ones that no longer matter, or wait for the \
                             person"
                        ),
                    )));
                }
            }
            let assigned = tx.insert_assigned(&self.table, ask)?;
            let mut kept = ask.clone();
            kept.n = assigned.key;
            Ok(kept)
        })
    }

    /// The ask numbered by `id`, if there is one.
    ///
    /// # Errors
    ///
    /// The database's failure.
    pub fn get(&self, id: &str) -> Result<Option<Ask>, coqui_db::Error> {
        let Some(n) = number_of(id) else {
            return Ok(None);
        };
        self.records.read(|tx| {
            Ok(tx
                .get(&self.table, &[Value::from(n)])?
                .map(|stored| stored.row))
        })
    }

    /// Every ask, newest change first, then by number.
    ///
    /// # Errors
    ///
    /// The database's failure.
    pub fn all(&self) -> Result<Vec<Ask>, coqui_db::Error> {
        self.find(&Filter::all())
    }

    /// The asks of `workspace`, newest change first.
    ///
    /// # Errors
    ///
    /// The database's failure.
    pub fn of_workspace(&self, workspace: &str) -> Result<Vec<Ask>, coqui_db::Error> {
        self.find(&Filter::eq("workspace", workspace))
    }

    /// The asks that `(agent, session)` last made or changed, newest change first.
    ///
    /// # Errors
    ///
    /// The database's failure.
    pub fn of_session(
        &self,
        agent: Option<&str>,
        session: &str,
    ) -> Result<Vec<Ask>, coqui_db::Error> {
        self.find(&owner_filter(agent, session))
    }

    fn find(&self, filter: &Filter) -> Result<Vec<Ask>, coqui_db::Error> {
        let order = Order::desc("updated_ms").then_desc("n");
        self.records.read(|tx| {
            Ok(tx
                .find(&self.table, filter, &order, usize::MAX)?
                .into_iter()
                .map(|stored| stored.row)
                .collect())
        })
    }

    /// Changes the ask `id`: `make` is given it as it is and answers what it becomes, or why it does not. Written only if the row is
    /// still as `make` read it, in the transaction that read it.
    ///
    /// # Errors
    ///
    /// [`Code::NotFound`] when there is no such ask; whatever `make` refuses with; the database's failure.
    pub fn change(
        &self,
        id: &str,
        mut make: impl FnMut(&Ask) -> Result<Ask, Refusal>,
    ) -> Result<Ask, Fail> {
        let Some(n) = number_of(id) else {
            return Err(not_found(id));
        };
        self.records.write(|tx| {
            let key = [Value::from(n)];
            let Some(stored) = tx.get(&self.table, &key)? else {
                return Err(not_found(id));
            };
            let made = make(&stored.row)?;
            tx.update_if(&self.table, &key, stored.revision, &made)?;
            Ok(made)
        })
    }

    /// Claims, for an outside caller (`canoa asks waiting`, `canoa mcp-asks`), what the person said that `(agent, session)` has not
    /// been given: every ask it last made or changed whose person's word is newer than the agent's last, not being sent already. They
    /// are "being sent" until [`Self::confirm`] or [`Self::unconfirm`] is told the claim; two calls at once cannot both take one.
    ///
    /// # Errors
    ///
    /// The database's failure.
    pub fn take_told(
        &self,
        agent: Option<&str>,
        session: &str,
        now_ms: i64,
    ) -> Result<(i64, Vec<Ask>), Fail> {
        self.claim_as(agent, session, ClaimSource::External, now_ms)
    }

    /// [`Self::take_told`] recording `source` as the claimer.
    ///
    /// # Errors
    ///
    /// The database's failure.
    pub fn take_told_as(
        &self,
        agent: Option<&str>,
        session: &str,
        source: ClaimSource,
        now_ms: i64,
    ) -> Result<(i64, Vec<Ask>), Fail> {
        self.claim_as(agent, session, source, now_ms)
    }

    /// What a look at every ask needs, by number.
    ///
    /// # Errors
    ///
    /// The database's failure.
    pub fn stamps(&self) -> Result<Vec<Stamp>, coqui_db::Error> {
        self.stamps_of(Filter::all())
    }

    /// The asks of every session that a turn of the host's could carry: waiting for the agent and not being sent. Oldest first.
    ///
    /// # Errors
    ///
    /// The database's failure.
    pub fn to_send(&self) -> Result<Vec<Stamp>, coqui_db::Error> {
        let mut idle = self.stamps_of(Filter::eq("sending", Sending::Idle.word()))?;
        idle.retain(Stamp::waiting);
        Ok(idle)
    }

    fn stamps_of(&self, filter: Filter) -> Result<Vec<Stamp>, coqui_db::Error> {
        let query = Query::table(&self.table)
            .columns(&STAMP)
            .filter(filter)
            .order(Order::asc("n"));
        let rows: Vec<StampCells> = self.records.read(|tx| tx.select(&query))?;
        // A word this build does not know is in no file it opens: the schema's version says which wrote it.
        Ok(rows
            .into_iter()
            .filter_map(
                |(
                    n,
                    revision,
                    state,
                    person_rev,
                    told_rev,
                    person_ms,
                    sending,
                    agent,
                    session,
                    workspace,
                    held,
                    held_until_ms,
                )| {
                    Some(Stamp {
                        n,
                        revision,
                        state: State::ALL.into_iter().find(|each| each.word() == state)?,
                        person_rev,
                        told_rev,
                        person_ms,
                        sending: Sending::ALL
                            .into_iter()
                            .find(|each| each.word() == sending)?,
                        agent,
                        session,
                        workspace,
                        held,
                        held_until_ms,
                    })
                },
            )
            .collect())
    }

    /// The asks `filter` takes, and `keep` when there is one, newest change first and no more than `limit` of them, with how many
    /// those are and how many asks stand in each state, all as of one moment.
    ///
    /// # Errors
    ///
    /// The database's failure.
    pub fn listed(
        &self,
        filter: &Filter,
        keep: Option<&dyn Fn(&Ask) -> bool>,
        limit: usize,
    ) -> Result<Listed, coqui_db::Error> {
        let order = Order::desc("updated_ms").then_desc("n");
        self.records.read(|tx| {
            let mut counts = Counts::default();
            for state in State::ALL {
                let held = tx.count(&self.table, &Filter::eq("state", state.word()))?;
                *match state {
                    State::Open => &mut counts.open,
                    State::Answered => &mut counts.answered,
                    State::Delivered => &mut counts.delivered,
                    State::Withdrawn => &mut counts.withdrawn,
                    State::Dismissed => &mut counts.dismissed,
                } = held;
            }
            // Words are matched here, so every row the rest takes is read before the limit cuts them.
            let (read, total) = match keep {
                None => (limit, Some(tx.count(&self.table, filter)?)),
                Some(_) => (usize::MAX, None),
            };
            let mut asks: Vec<Ask> = tx
                .find(&self.table, filter, &order, read)?
                .into_iter()
                .map(|stored| stored.row)
                .filter(|ask| keep.is_none_or(|keep| keep(ask)))
                .collect();
            let total = total.unwrap_or_else(|| u64::try_from(asks.len()).unwrap_or(u64::MAX));
            asks.truncate(limit);
            Ok(Listed {
                asks,
                total,
                counts,
            })
        })
    }

    /// Marks as being sent by the standing host, in one transaction, the waiting asks of `(agent, session)` that are not being sent,
    /// and answers the unique claim id assigned by the database with them as they were claimed.
    ///
    /// # Errors
    ///
    /// The database's failure.
    pub fn claim(
        &self,
        agent: Option<&str>,
        session: &str,
        now_ms: i64,
    ) -> Result<(i64, Vec<Ask>), Fail> {
        self.claim_as(agent, session, ClaimSource::Host, now_ms)
    }

    /// Marks as being sent by `source`, in one transaction, the waiting asks of `(agent, session)` that are not being sent,
    /// allocating a globally unique claim record with the exact asks and person revisions taken.
    ///
    /// # Errors
    ///
    /// The database's failure.
    pub fn claim_as(
        &self,
        agent: Option<&str>,
        session: &str,
        source: ClaimSource,
        now_ms: i64,
    ) -> Result<(i64, Vec<Ask>), Fail> {
        self.records.write(|tx| {
            let rows = tx.find(
                &self.table,
                &owner_filter(agent, session),
                &Order::asc("n"),
                usize::MAX,
            )?;
            let eligible: Vec<_> = rows
                .into_iter()
                .filter(|stored| stored.row.waiting() && stored.row.sending == Sending::Idle)
                .collect();
            if eligible.is_empty() {
                return Ok((0, Vec::new()));
            }
            let items: Vec<ClaimItem> = eligible
                .iter()
                .map(|stored| ClaimItem {
                    n: stored.row.n,
                    sending_rev: stored.row.person_rev,
                })
                .collect();
            let record = ClaimRecord {
                id: 0,
                agent: agent.map(str::to_owned),
                session: session.to_owned(),
                claimed_ms: now_ms,
                pid: u64::from(std::process::id()),
                source,
                items,
            };
            let assigned = tx.insert_assigned(&self.claims, &record)?;
            let claim_id = assigned.key;
            let mut claimed = Vec::with_capacity(eligible.len());
            for stored in eligible {
                let mut after = stored.row;
                after.sending = Sending::InFlight;
                after.sending_rev = after.person_rev;
                after.sending_thread = i64::try_from(after.thread.len()).unwrap_or(i64::MAX);
                after.claim = claim_id;
                after.held = None;
                after.held_until_ms = None;
                after.revision += 1;
                after.updated_ms = now_ms;
                tx.update_if(
                    &self.table,
                    &[Value::from(after.n)],
                    stored.revision,
                    &after,
                )?;
                claimed.push(after);
            }
            Ok((claim_id, claimed))
        })
    }

    /// What `claim` carried arrived: each exact ask and revision recorded in `claim` for `(agent, session)` is marked given, and an
    /// answered one is delivered unless the person has changed it since (it then still waits, for the newer word).
    ///
    /// # Errors
    ///
    /// The database's failure.
    pub fn confirm(
        &self,
        agent: Option<&str>,
        session: &str,
        claim: i64,
        now_ms: i64,
    ) -> Result<Vec<Ask>, Fail> {
        self.settle_claim(agent, session, claim, now_ms, |ask| {
            ask.told_rev = ask.sending_rev;
            ask.told_ms = Some(now_ms);
            ask.told_thread = ask.sending_thread;
            ask.sending = Sending::Idle;
            if ask.state == State::Answered && ask.person_rev == ask.sending_rev {
                ask.state = State::Delivered;
            }
        })
    }

    /// Nothing of `claim` was sent: its asks wait again, with `held` (why, and until when) when the host is to try later.
    ///
    /// # Errors
    ///
    /// The database's failure.
    pub fn release(
        &self,
        agent: Option<&str>,
        session: &str,
        claim: i64,
        now_ms: i64,
        held: Option<(&str, Option<i64>)>,
    ) -> Result<Vec<Ask>, Fail> {
        self.settle_claim(agent, session, claim, now_ms, |ask| {
            ask.sending = Sending::Idle;
            ask.held = held.map(|(why, _)| why.to_owned());
            ask.held_until_ms = held.and_then(|(_, until)| until);
        })
    }

    /// Records why the waiting asks of `(agent, session)` are not being sent now, without claiming them.
    ///
    /// # Errors
    ///
    /// The database's failure.
    pub fn hold(
        &self,
        agent: Option<&str>,
        session: &str,
        now_ms: i64,
        why: &str,
        until_ms: Option<i64>,
    ) -> Result<Vec<Ask>, Fail> {
        self.mark(agent, session, now_ms, |ask| {
            if !(ask.waiting() && ask.sending == Sending::Idle)
                || (ask.held.as_deref() == Some(why) && ask.held_until_ms == until_ms)
            {
                return false;
            }
            ask.held = Some(why.to_owned());
            ask.held_until_ms = until_ms;
            true
        })
    }

    /// What `claim` carried may or may not have arrived: its asks are "not confirmed" and are never sent again by themselves.
    ///
    /// # Errors
    ///
    /// The database's failure.
    pub fn unconfirm(
        &self,
        agent: Option<&str>,
        session: &str,
        claim: i64,
        now_ms: i64,
    ) -> Result<Vec<Ask>, Fail> {
        self.settle_claim(agent, session, claim, now_ms, |ask| {
            ask.sending = Sending::NotConfirmed;
        })
    }

    /// Marks every abandoned in-flight sending as "not confirmed" on host startup: the claims a host took before `since_ms` (when
    /// this one started serving), rows in flight with no claim record, and stale or dead external claims. This host's own claims and
    /// fresh claims held by a live outside process are left alone.
    ///
    /// # Errors
    ///
    /// The database's failure.
    pub fn recover(&self, since_ms: i64, now_ms: i64) -> Result<usize, Fail> {
        self.records.write(|tx| {
            let claims = tx.find(&self.claims, &Filter::all(), &Order::asc("id"), usize::MAX)?;
            let mut live = BTreeSet::new();
            let mut count = 0usize;
            for stored in claims {
                let record = stored.row;
                let under_way = match record.source {
                    ClaimSource::Host => record.claimed_ms >= since_ms,
                    ClaimSource::External => !external_is_stale(&record, now_ms),
                };
                if under_way {
                    live.insert(record.id);
                    continue;
                }
                for item in &record.items {
                    let key = [Value::from(item.n)];
                    if let Some(ask_row) = tx.get(&self.table, &key)?
                        && ask_row.row.sending == Sending::InFlight
                        && ask_row.row.claim == record.id
                    {
                        let mut after = ask_row.row;
                        after.sending = Sending::NotConfirmed;
                        after.revision += 1;
                        after.updated_ms = now_ms;
                        tx.update_if(&self.table, &key, ask_row.revision, &after)?;
                        count += 1;
                    }
                }
                tx.delete(&self.claims, &[Value::from(record.id)])?;
            }
            // Any in-flight ask no claim under way backs (for example, a row left in flight by a schema-v1 crash).
            let stray = tx.find(
                &self.table,
                &Filter::eq("sending", "in_flight"),
                &Order::asc("n"),
                usize::MAX,
            )?;
            for stored in stray {
                if live.contains(&stored.row.claim) {
                    continue;
                }
                let key = [Value::from(stored.row.n)];
                let mut after = stored.row;
                after.sending = Sending::NotConfirmed;
                after.revision += 1;
                after.updated_ms = now_ms;
                tx.update_if(&self.table, &key, stored.revision, &after)?;
                count += 1;
            }
            Ok(count)
        })
    }

    /// Moves expired or dead external claims to "not confirmed" without touching live host claims. Uncertain deliveries are never
    /// reset to waiting.
    ///
    /// # Errors
    ///
    /// The database's failure.
    pub fn recover_stale_external(&self, now_ms: i64) -> Result<Vec<Ask>, Fail> {
        let external = Filter::eq("source", "external");
        // Asked first by reading, so that a tick with nothing outside under way takes no write lock.
        if self.records.read(|tx| tx.count(&self.claims, &external))? == 0 {
            return Ok(Vec::new());
        }
        self.records.write(|tx| {
            let claims = tx.find(&self.claims, &external, &Order::asc("id"), usize::MAX)?;
            let mut changed = Vec::new();
            for stored in claims {
                let record = stored.row;
                if !external_is_stale(&record, now_ms) {
                    continue;
                }
                for item in &record.items {
                    let key = [Value::from(item.n)];
                    if let Some(ask_row) = tx.get(&self.table, &key)?
                        && ask_row.row.sending == Sending::InFlight
                        && ask_row.row.claim == record.id
                    {
                        let mut after = ask_row.row;
                        after.sending = Sending::NotConfirmed;
                        after.revision += 1;
                        after.updated_ms = now_ms;
                        tx.update_if(&self.table, &key, ask_row.revision, &after)?;
                        changed.push(after);
                    }
                }
                tx.delete(&self.claims, &[Value::from(record.id)])?;
            }
            Ok(changed)
        })
    }

    /// Applies `edit` to the asks and revisions recorded in `claim` (when owned by `(agent, session)`) that it still carries, one
    /// taken over by another conversation since included, then retires `claim`.
    fn settle_claim(
        &self,
        agent: Option<&str>,
        session: &str,
        claim: i64,
        now_ms: i64,
        mut edit: impl FnMut(&mut Ask),
    ) -> Result<Vec<Ask>, Fail> {
        self.records.write(|tx| {
            let claim_key = [Value::from(claim)];
            let Some(held) = tx.get(&self.claims, &claim_key)? else {
                return Ok(Vec::new());
            };
            if held.row.agent.as_deref() != agent || held.row.session != session {
                return Ok(Vec::new());
            }
            let mut changed = Vec::new();
            for item in &held.row.items {
                let ask_key = [Value::from(item.n)];
                let Some(stored) = tx.get(&self.table, &ask_key)? else {
                    continue;
                };
                if stored.row.sending != Sending::InFlight
                    || stored.row.claim != claim
                    || stored.row.sending_rev != item.sending_rev
                {
                    continue;
                }
                let mut after = stored.row;
                edit(&mut after);
                after.revision += 1;
                after.updated_ms = now_ms;
                tx.update_if(&self.table, &ask_key, stored.revision, &after)?;
                changed.push(after);
            }
            tx.delete(&self.claims, &claim_key)?;
            Ok(changed)
        })
    }

    /// Applies `edit` to each ask of `(agent, session)`, writing the ones it changed; answers those.
    fn mark(
        &self,
        agent: Option<&str>,
        session: &str,
        now_ms: i64,
        mut edit: impl FnMut(&mut Ask) -> bool,
    ) -> Result<Vec<Ask>, Fail> {
        self.records.write(|tx| {
            let rows = tx.find(
                &self.table,
                &owner_filter(agent, session),
                &Order::asc("n"),
                usize::MAX,
            )?;
            let mut changed = Vec::new();
            for stored in rows {
                let mut after = stored.row;
                if !edit(&mut after) {
                    continue;
                }
                after.revision += 1;
                after.updated_ms = now_ms;
                tx.update_if(
                    &self.table,
                    &[Value::from(after.n)],
                    stored.revision,
                    &after,
                )?;
                changed.push(after);
            }
            Ok::<_, Fail>(changed)
        })
    }
}

/// Filter matching asks owned by `(agent, session)`.
fn owner_filter(agent: Option<&str>, session: &str) -> Filter {
    let by_agent = match agent {
        Some(agent) => Filter::eq("agent", agent),
        None => Filter::is_null("agent"),
    };
    by_agent.and(Filter::eq("session", session))
}

/// Whether `pid` is known not to be alive on this host without unsafe OS calls.
fn process_known_dead(pid: u64) -> bool {
    if pid == 0 {
        return false;
    }
    #[cfg(target_os = "linux")]
    {
        let proc_root = Path::new("/proc");
        if proc_root.is_dir() {
            return !proc_root.join(pid.to_string()).exists();
        }
    }
    false
}

fn external_is_stale(record: &ClaimRecord, now_ms: i64) -> bool {
    now_ms.saturating_sub(record.claimed_ms) >= EXTERNAL_CLAIM_STALE_MS
        || process_known_dead(record.pid)
}

fn not_found(id: &str) -> Fail {
    Fail::Refused(Refusal::new(
        Code::NotFound,
        format!("there is no ask {id}: ids are as ask_add and ask_list gave them"),
    ))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt as _;

    #[test]
    fn the_asks_are_the_persons_alone_also_where_an_earlier_build_left_them_open() {
        let dir = std::env::temp_dir().join(format!("canoa-asks-mode-{}", std::process::id()));
        drop(std::fs::remove_dir_all(&dir));
        let names = [
            FILE.to_owned(),
            format!("{FILE}-wal"),
            format!("{FILE}-shm"),
        ];
        let mode =
            |path: &Path| std::fs::metadata(path).expect("there").permissions().mode() & 0o777;
        let private = || {
            assert_eq!(mode(&dir), 0o700, "the folder");
            for name in &names {
                assert_eq!(mode(&dir.join(name)), 0o600, "{name}");
            }
        };

        // Made new, the folder included.
        let asks = Asks::open(&dir).expect("made");
        private();
        drop(asks);

        // What a build that left the process's umask in charge had written.
        let widen = |path: &Path, to| {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(to)).expect("a mode");
        };
        widen(&dir, 0o755);
        for name in &names {
            let path = dir.join(name);
            if !path.exists() {
                std::fs::write(&path, b"").expect("a file");
            }
            widen(&path, 0o644);
        }
        let asks = Asks::open(&dir).expect("opened");
        private();
        drop(asks);
        std::fs::remove_dir_all(&dir).expect("removed");
    }
}
