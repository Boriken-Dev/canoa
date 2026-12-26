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

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use coqui_db::records::{Filter, Order, RecordSchema, Store as Records, Table};
use coqui_db::{Database, Location, Value};

use crate::model::{Ask, AskView, Code, State, number_of};

/// The file, in the service's folder.
pub const FILE: &str = "asks.sqlite3";
/// The schema's name, where its version is kept.
const SCHEMA: &str = "canoa_asks";
/// The newest version of the schema.
const VERSION: i64 = 1;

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

/// The asks of one host.
#[derive(Debug)]
pub struct Asks {
    records: Records,
    table: Table<Ask>,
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
        if let Some(dir) = dir {
            std::fs::create_dir_all(dir)
                .map_err(|why| format!("the folder {} cannot be made: {why}", dir.display()))?;
        }
        let table = Self::table();
        let schema = RecordSchema::builder(SCHEMA, VERSION)
            .table(&table)
            .build()
            .map_err(|why| why.to_string())?;
        let database = Database::builder(location)
            .busy_timeout(core::time::Duration::from_secs(5))
            .open()
            .map_err(|why| format!("the asks cannot be opened: {why}"))?;
        let records = Records::with_database(database, &schema)
            .map_err(|why| format!("the asks cannot be opened: {why}"))?;
        Ok(Self { records, table })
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

    /// The asks that `session` last made or changed, newest change first.
    ///
    /// # Errors
    ///
    /// The database's failure.
    pub fn of_session(&self, session: &str) -> Result<Vec<Ask>, coqui_db::Error> {
        self.find(&Filter::eq("session", session))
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

    /// Gives `session` what the person said that it has not been given: every ask it last made or changed whose person's word is newer
    /// than the agent's last. Each comes back as it was before and as it is now (an answered one is delivered), and the second is
    /// written; two calls at once cannot both take one.
    ///
    /// # Errors
    ///
    /// The database's failure.
    pub fn take_told(&self, session: &str, now_ms: i64) -> Result<Vec<(Ask, Ask)>, Fail> {
        self.records.write(|tx| {
            let rows = tx.find(
                &self.table,
                &Filter::eq("session", session),
                &Order::asc("n"),
                usize::MAX,
            )?;
            let mut taken = Vec::new();
            for stored in rows.into_iter().filter(|stored| stored.row.waiting()) {
                let before = stored.row.clone();
                let mut after = stored.row;
                after.told_rev = after.person_rev;
                after.told_ms = Some(now_ms);
                after.told_thread = i64::try_from(after.thread.len()).unwrap_or(i64::MAX);
                if after.state == State::Answered {
                    after.state = State::Delivered;
                }
                after.revision += 1;
                after.updated_ms = now_ms;
                tx.update_if(
                    &self.table,
                    &[Value::from(after.n)],
                    stored.revision,
                    &after,
                )?;
                taken.push((before, after));
            }
            Ok::<_, Fail>(taken)
        })
    }
}

fn not_found(id: &str) -> Fail {
    Fail::Refused(Refusal::new(
        Code::NotFound,
        format!("there is no ask {id}: ids are as ask_add and ask_list gave them"),
    ))
}
