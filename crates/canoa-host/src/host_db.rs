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
//! fail closed is kept here and read so: the door's origins admit nobody while they cannot be read, and the keys marked as the
//! person's own are none then, so a key keeps only what `[host.control]` grants it.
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

use crate::host_turns::HostTurn;

/// The file, in the host's home.
pub(crate) const FILE: &str = "state.sqlite3";
/// The schema's name, where its version is kept.
const SCHEMA: &str = "canoa_host";
/// The newest version of the schema.
const VERSION: i64 = 6;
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

/// A page's key this host's own web server admitted, and whether a secret was asked for when it was.
#[derive(ToValue, FromValue, Schema, Clone, Debug, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct AdmittedPage {
    /// The key's id.
    pub(crate) peer: String,
    /// Whether the add-in's secret was asked for when the key was admitted.
    pub(crate) secret: bool,
}

/// What became of a scheduled task's last run.
#[derive(ToValue, FromValue, Schema, Clone, Debug, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct ScheduleRun {
    /// The task's id in canoa.cfg.
    pub(crate) task: String,
    /// When it started, in milliseconds since the Unix epoch.
    pub(crate) at: i64,
    /// `completed`, `needs_you`, `failed`, `stopped` or `missed`.
    pub(crate) result: String,
    /// One line the person reads.
    pub(crate) note: String,
    /// The agent's id for the session, when there was one.
    pub(crate) session: Option<String>,
}

/// A source a session has been exposed to.
#[derive(ToValue, FromValue, Schema, Clone, Debug, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct SessionExposure {
    /// The session's id.
    pub(crate) session: String,
    /// The source, as a service names it.
    pub(crate) source: String,
}

/// The last total the usage log saw for an account's session and model; counts are what the agent reported.
#[derive(ToValue, FromValue, Schema, Clone, Debug, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct UsageSeen {
    /// The host's id for the account.
    pub(crate) account: String,
    /// The session's id.
    pub(crate) session: String,
    /// The model, empty for a report that names none.
    pub(crate) model: String,
    /// When the total was read, in Unix seconds.
    pub(crate) time: i64,
    /// Input tokens.
    pub(crate) input: i64,
    /// Output tokens.
    pub(crate) output: i64,
    /// Tokens read from the cache.
    pub(crate) cache_read: i64,
    /// Tokens written to the cache.
    pub(crate) cache_write: i64,
    /// Cost, in millionths of a dollar, when the agent said.
    pub(crate) cost_micro_usd: Option<i64>,
}

/// The allowances last reported for an account. The buckets and the limit are what the agent reported, kept as the JSON text they
/// are on the control channel.
#[derive(ToValue, FromValue, Schema, Clone, Debug, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct AccountAllowance {
    /// The host's id for the account.
    pub(crate) account: String,
    /// The provider that reported them.
    pub(crate) provider: Option<String>,
    /// When the host read them, in Unix seconds.
    pub(crate) updated_at: i64,
    /// When the agent observed them, in Unix seconds.
    pub(crate) observed_at: i64,
    /// The buckets, as JSON text.
    pub(crate) buckets: String,
    /// The account's own limit, as JSON text.
    pub(crate) limit: Option<String>,
}

/// Why the native door is shut, when it is.
#[derive(ToValue, FromValue, Schema, Clone, Debug, Default, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct DoorStatus {
    /// The reason, in words; none when the door is open.
    pub(crate) error: Option<String>,
}

/// A paired key the person marked as one of their own devices.
#[derive(ToValue, FromValue, Schema, Clone, Debug, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct OwnKey {
    /// The key's id.
    pub(crate) peer: String,
    /// When it was marked, in Unix seconds.
    pub(crate) marked_at: i64,
}

/// The browser extension a key was paired for through the native door: the door serves the key to that origin and to no other.
#[derive(ToValue, FromValue, Schema, Clone, Debug, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct DoorOrigin {
    /// The key's id.
    pub(crate) peer: String,
    /// The extension's origin, as the browser reported it.
    pub(crate) origin: String,
    /// When the key was paired, in Unix seconds.
    pub(crate) paired_at: i64,
}

/// A session an agent was started for a website with, and that nobody but the website has opened since.
#[derive(ToValue, FromValue, Schema, Clone, Debug, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct SiteSession {
    /// The session's id.
    pub(crate) session: String,
    /// The entry that runs it.
    pub(crate) entry: String,
    /// The website's host name.
    pub(crate) site: String,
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
    /// One row for each page key admitted (version 3).
    pub(crate) admitted_pages: Table<AdmittedPage>,
    /// One row for each task, by its id (version 3).
    pub(crate) schedule_runs: Table<ScheduleRun>,
    /// One row for each session and source (version 3).
    pub(crate) session_exposure: Table<SessionExposure>,
    /// One row for each account, session and model (version 3).
    pub(crate) usage_seen: Table<UsageSeen>,
    /// One row for each account (version 3).
    pub(crate) account_allowances: Table<AccountAllowance>,
    /// One row, slot 0 (version 3).
    pub(crate) door_status: Table<DoorStatus>,
    /// One row for each key marked as the person's own (version 4).
    pub(crate) own_keys: Table<OwnKey>,
    /// One row for each key paired through the native door (version 4).
    pub(crate) door_origins: Table<DoorOrigin>,
    /// One row for each turn the host made of its own, by entry, session and the digest of its words (version 5).
    pub(crate) host_turns: Table<HostTurn>,
    /// One row for each website's session, by its id and entry (version 6).
    pub(crate) site_sessions: Table<SiteSession>,
}

impl Tables {
    fn new() -> Self {
        Self {
            last_run: Table::new::<LastRun>("last_run").key_column("slot", ColumnKind::Int),
            assistant_session: Table::new::<AssistantSession>("assistant_session")
                .key_column("slot", ColumnKind::Int),
            limit_announcements: Table::new::<LimitAnnounced>("limit_announcements")
                .key(&["limit"]),
            admitted_pages: Table::new::<AdmittedPage>("admitted_pages").key(&["peer"]),
            schedule_runs: Table::new::<ScheduleRun>("schedule_runs").key(&["task"]),
            session_exposure: Table::new::<SessionExposure>("session_exposure")
                .key(&["session", "source"]),
            usage_seen: Table::new::<UsageSeen>("usage_seen")
                .key(&["account", "session", "model"])
                .index(&["time"]),
            account_allowances: Table::new::<AccountAllowance>("account_allowances")
                .key(&["account"]),
            door_status: Table::new::<DoorStatus>("door_status")
                .key_column("slot", ColumnKind::Int),
            own_keys: Table::new::<OwnKey>("own_keys").key(&["peer"]),
            door_origins: Table::new::<DoorOrigin>("door_origins").key(&["peer"]),
            host_turns: Table::new::<HostTurn>("host_turns").key(&["entry", "session", "digest"]),
            site_sessions: Table::new::<SiteSession>("site_sessions").key(&["session", "entry"]),
        }
    }

    fn schema(&self) -> Result<RecordSchema, coqui_db::Error> {
        RecordSchema::builder(SCHEMA, VERSION)
            .table(&self.last_run)
            .table(&self.assistant_session)
            .table(&self.limit_announcements)
            .table(&self.admitted_pages)
            .table(&self.schedule_runs)
            .table(&self.session_exposure)
            .table(&self.usage_seen)
            .table(&self.account_allowances)
            .table(&self.door_status)
            .table(&self.own_keys)
            .table(&self.door_origins)
            .table(&self.host_turns)
            .table(&self.site_sessions)
            .step(2, Step::add_table("assistant_session"))
            .step(2, Step::add_table("limit_announcements"))
            .step(3, Step::add_table("admitted_pages"))
            .step(3, Step::add_table("schedule_runs"))
            .step(3, Step::add_table("session_exposure"))
            .step(3, Step::add_table("usage_seen"))
            .step(3, Step::add_table("account_allowances"))
            .step(3, Step::add_table("door_status"))
            .step(4, Step::add_table("own_keys"))
            .step(4, Step::add_table("door_origins"))
            .step(5, Step::add_table("host_turns"))
            .step(6, Step::add_table("site_sessions"))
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
            Self::File(error) => write!(
                formatter,
                "the file cannot be made or made private: {error}"
            ),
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
                // coqui-db makes a new file this user's alone; one that is there is brought to it. SQLite gives its journal and
                // write-ahead files the database file's mode.
                canoa::owned_files::restrict(&file, 0o600).map_err(Error::File)?;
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

/// Now, in Unix seconds, as the rows' times are kept.
pub(crate) fn seconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
        })
}

/// The key of a table that holds one row.
pub(crate) fn only() -> [Value; 1] {
    [Value::from(0_i64)]
}

#[cfg(test)]
mod tests;
