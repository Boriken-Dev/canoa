//! The host's own database, `HOME/state.sqlite3`, kept through coqui-db's records: what the host remembers between two runs and
//! that no person typed (when the last run began and whether it ended in order). Each remembered thing is a table of its own, a
//! column to each field and one row to each thing, so a program that changes one row writes that row alone.
//!
//! Several processes open one home at once: the host, `canoa run`, `canoa control` and the application's own. An open is cheap
//! (one file, the tables made where they are missing), a read waits for a writer only as long as the write takes (SQLite's
//! write-ahead log lets readers go on), and two processes that change one row at once lose nothing: the database serialises
//! the writes and `Store::write` runs one again that lost a race. A secret never goes in: a secret is a reference to the secret
//! store, and the database would hold that reference, never its value.
//!
//! What a person sees when the file cannot be used: the host starts all the same and remembers this run in memory only, with one
//! warning naming the file and why ([`HostDb::kept`]); a home that cannot be written, a file that is damaged and a file a newer
//! build made are each a reason. The file is never moved or deleted by the host, so a newer build finds its own again. What must
//! fail closed (the door's origins, the owner's keys) is not kept here yet.
//!
//! The file is this user's alone, and so are its `-wal` and `-shm` files, which SQLite makes with the mode of the database file.
//! A copy of the home made while a host runs is a database that opens: the main file and its `-wal` copied together are the state
//! at the moment of the copy (SQLite makes the `-shm` again), which a test makes while the file is held and opens.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "paths and the clock are std's"
)]

use alloc::sync::Arc;
use std::path::Path;

use coqui_acp_api::guatiao::{FromValue, Schema, ToValue};
use coqui_db::records::{ColumnKind, RecordSchema, Step, Store, Table};
use coqui_db::{Database, Location, Value};
use core::time::Duration;

/// The file, in the host's home.
pub(crate) const FILE: &str = "state.sqlite3";
/// The schema's name, where its version is kept.
const SCHEMA: &str = "canoa_host";
/// The newest version of the schema.
const VERSION: i64 = 2;
/// How long a write waits for another process's before it says it could not.
const BUSY: Duration = Duration::from_secs(5);

/// What the home remembers of its last run: the version that ran, when it began (Unix seconds) and whether it ended in order.
#[derive(ToValue, FromValue, Schema, Clone, Debug, Default, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct LastRun {
    /// The host's version.
    pub(crate) version: String,
    /// Unix seconds.
    pub(crate) started_at: i64,
    /// Whether the run ended in order.
    pub(crate) ended: bool,
}

/// The assistant's session: the id, the entry that runs it and the name `[host.assistant]` gave its source when it was made, so a
/// configuration that now names another source makes a new session.
#[derive(ToValue, FromValue, Schema, Clone, Debug, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct AssistantSession {
    /// The session's id.
    pub(crate) session: String,
    /// The entry that runs it.
    pub(crate) entry: String,
    /// The source's name when it was made.
    pub(crate) source: String,
}

/// What one limit has said in its current window: it warned, or it stopped. The window is the one that began at `window_start`
/// (Unix seconds); a new window starts over.
#[derive(ToValue, FromValue, Schema, Clone, Debug, Default, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct LimitAnnounced {
    /// The limit's name.
    pub(crate) limit: String,
    /// When the window began, in Unix seconds.
    pub(crate) window_start: i64,
    /// Whether the warning was said in this window.
    pub(crate) warned: bool,
    /// Whether the stop was said in this window.
    pub(crate) stopped: bool,
}

/// The tables, each the one place its rows are declared.
#[derive(Clone, Debug)]
pub(crate) struct Tables {
    /// One row, slot 0.
    pub(crate) last_run: Table<LastRun>,
    /// One row, slot 0 (version 2).
    pub(crate) assistant_session: Table<AssistantSession>,
    /// One row for each limit, by its name (version 2).
    pub(crate) limit_announcements: Table<LimitAnnounced>,
}

impl Tables {
    fn new() -> Self {
        Self {
            last_run: Table::new::<LastRun>("last_run").key_column("slot", ColumnKind::Int),
            assistant_session: Table::new::<AssistantSession>("assistant_session")
                .key_column("slot", ColumnKind::Int),
            limit_announcements: Table::new::<LimitAnnounced>("limit_announcements")
                .key(&["limit"]),
        }
    }

    fn schema(&self) -> Result<RecordSchema, coqui_db::Error> {
        RecordSchema::builder(SCHEMA, VERSION)
            .table(&self.last_run)
            .table(&self.assistant_session)
            .table(&self.limit_announcements)
            .step(2, Step::add_table("assistant_session"))
            .step(2, Step::add_table("limit_announcements"))
            .build()
    }
}

/// Why the database could not be opened.
#[derive(Debug)]
pub(crate) enum Error {
    /// The file or its folder could not be made or made private.
    File(std::io::Error),
    /// The database refused: damaged, made by a newer build, locked for longer than the wait, or not writable.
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
            Self::File(error) => write!(formatter, "the file cannot be made or made private: {error}"),
            Self::Db(error) => write!(formatter, "{error}"),
        }
    }
}

/// The host's state database: in `HOME/state.sqlite3`, or in memory when there is no home.
#[derive(Debug)]
pub(crate) struct HostDb {
    store: Store,
    tables: Tables,
}

impl HostDb {
    /// Opens (making when absent) the database of `home`, the file this user's alone; with no home, a database in memory that
    /// nothing else shares.
    ///
    /// # Errors
    ///
    /// The home cannot be written, the file is damaged or a newer build made it, or another process holds it past the wait.
    pub(crate) fn open(home: Option<&Path>) -> Result<Arc<Self>, Error> {
        let tables = Tables::new();
        let schema = tables.schema()?;
        let location = match home {
            Some(home) => {
                std::fs::create_dir_all(home).map_err(Error::File)?;
                let file = home.join(FILE);
                // SQLite gives its journal and write-ahead files the mode of the database file, so they are this user's too.
                crate::control::owned_file(&file).map_err(Error::File)?;
                Location::file(&file)
            }
            None => Location::memory(),
        };
        let database = Database::builder(location).busy_timeout(BUSY).open()?;
        let store = Store::with_database(database, &schema)?;
        Ok(Arc::new(Self { store, tables }))
    }

    /// The database of `home`, or, when it cannot be used, one in memory for this run, with a warning that says which file and
    /// why: the host lives without what it would remember, and says so once.
    pub(crate) fn kept(home: Option<&Path>) -> Arc<Self> {
        match Self::open(home) {
            Ok(db) => db,
            Err(error) => {
                if let Some(home) = home {
                    tracing::warn!(
                        "the host's state file {} cannot be used ({error}); what the host remembers between runs is kept in memory for this run only",
                        home.join(FILE).display()
                    );
                }
                Self::open(None).expect("a database in memory opens")
            }
        }
    }

    /// The store the tables are kept in.
    pub(crate) const fn store(&self) -> &Store {
        &self.store
    }

    /// The tables.
    pub(crate) const fn tables(&self) -> &Tables {
        &self.tables
    }
}

/// The key of a table that holds one row.
pub(crate) fn only() -> [Value; 1] {
    [Value::from(0_i64)]
}

#[cfg(test)]
mod tests;
