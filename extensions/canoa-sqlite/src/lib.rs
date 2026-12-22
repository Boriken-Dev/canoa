//! SQLite for Canoa: the `history_store` provider that keeps recorded conversations, the list of them and the properties of every turn
//! in one database file.
//!
//! [`library`] is what a Canoa host loads. SQLite is built into the binary through coqui-db, so there is nothing to install; the
//! file is `history.sqlite3` in the host's home folder unless the settings name another. A file an earlier build made is not read.
#![forbid(unsafe_code)]

mod db;
mod read;

use canoa::reach::HostReach;
use std::path::PathBuf;

use canoa::history_store::{
    Access, CAP_BLOBS, CAP_COMPACT, CAP_SEARCH, CAP_SQL, HistoryDb, HistoryStore, Limits,
    OpenRequest, StoreError, StoreInfo,
};
use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_api::guatiao::{FromValue, Provider, Schema, ToValue};
use guatiao_intake::Form;

pub use db::{Journal, Options, SqliteDb, Synchronous};

/// The name this crate's library is registered under.
pub const LIBRARY: &str = "canoa-sqlite";

/// The id of the provider, which `canoa.cfg` names it by.
pub const ID: &str = "sqlite";

/// The file's name in the host's home folder when the settings name none.
pub const FILE: &str = "history.sqlite3";

/// The table an earlier build kept each table's description in; a file that has it is not read.
pub(crate) const HELD: &str = "canoa_tables";

/// The table that holds one record for each migration the host applied.
pub(crate) const CATALOG: &str = "canoa_migrations";

/// How the file is made durable.
#[derive(ToValue, FromValue, Schema, Debug, Clone, Copy, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, rename_all = "snake_case")]
pub enum JournalSetting {
    /// A write-ahead log: readers and the writer do not wait for each other.
    Wal,
    /// A rollback journal.
    Delete,
}

/// How often SQLite waits for the disk.
#[derive(ToValue, FromValue, Schema, Debug, Clone, Copy, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, rename_all = "snake_case")]
pub enum SynchronousSetting {
    /// Never: fastest, and a crash of the machine may lose the last writes.
    Off,
    /// At the moments that matter for a write-ahead log.
    Normal,
    /// After every transaction.
    Full,
}

/// The settings of the `sqlite` store.
#[derive(ToValue, FromValue, Schema, Form, Debug, Clone, Default)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
struct SqliteSettings {
    #[schema(title = "File")]
    #[form(placeholder = "history.sqlite3")]
    path: Option<String>,
    #[schema(advanced, title = "Wait for another writer (ms)")]
    busy_timeout_ms: Option<u64>,
    #[schema(advanced, title = "Journal")]
    journal: Option<JournalSetting>,
    #[schema(advanced, title = "Synchronous")]
    synchronous: Option<SynchronousSetting>,
    #[schema(advanced, title = "Open read-only")]
    read_only: Option<bool>,
}

fn bad(why: impl Into<String>) -> ProviderError {
    StoreError::Bad(why.into()).into()
}

/// The options an [`OpenRequest`] asks for.
///
/// # Errors
///
/// The settings are not a JSON object of the keys the store takes.
pub fn options(request: &OpenRequest) -> Result<Options, ProviderError> {
    let given: SqliteSettings = canoa::settings::read(&request.settings).map_err(bad)?;
    let home = PathBuf::from(&request.home);
    let path = match given.path.as_deref() {
        Some(path) if !path.trim().is_empty() => {
            let path = PathBuf::from(path);
            if path.is_absolute() {
                path
            } else {
                home.join(path)
            }
        }
        _ => home.join(FILE),
    };
    let busy_timeout_ms = given.busy_timeout_ms.unwrap_or(5000);
    let journal = match given.journal {
        None | Some(JournalSetting::Wal) => Journal::Wal,
        Some(JournalSetting::Delete) => Journal::Delete,
    };
    let synchronous = match given.synchronous {
        None | Some(SynchronousSetting::Normal) => Synchronous::Normal,
        Some(SynchronousSetting::Full) => Synchronous::Full,
        Some(SynchronousSetting::Off) => Synchronous::Off,
    };
    let read_only = given.read_only.unwrap_or(false);
    Ok(Options {
        path,
        busy_timeout_ms,
        journal,
        synchronous,
        read_only,
        create: request.create && !read_only,
        reply_bytes: usize::try_from(request.reply_bytes).unwrap_or(usize::MAX),
    })
}

/// The `sqlite` history store.
#[derive(Default, Debug, Clone, Copy, Provider)]
#[provider(HistoryStore, id = "sqlite", crate = ::coqui_acp_api::guatiao)]
pub struct SqliteStore;

impl HistoryStore for SqliteStore {
    fn describe(&self) -> Result<StoreInfo, ProviderError> {
        let mut info = StoreInfo::new(ID, "SQLite");
        "One database file, built into Canoa: nothing to install.".clone_into(&mut info.summary);
        "A file named history.sqlite3 in Canoa's home folder, unless you choose another. It holds every conversation in plain \
         text, protected by the folder's permissions, and is not encrypted."
            .clone_into(&mut info.location);
        info.access = Access::ReadWrite;
        info.default = true;
        info.capabilities = vec![
            CAP_SQL.to_owned(),
            CAP_SEARCH.to_owned(),
            CAP_BLOBS.to_owned(),
            CAP_COMPACT.to_owned(),
        ];
        info.dialect = Some("sqlite".to_owned());
        info.limits = Limits {
            max_value_bytes: Some(1_000_000_000),
            max_rows: None,
        };
        info.taking::<SqliteSettings>()
    }

    fn open(
        &self,
        request: OpenRequest,
        _reach: &dyn HostReach,
    ) -> Result<Object<dyn HistoryDb>, ProviderError> {
        let options = options(&request)?;
        Ok(SqliteDb::open(&options)?.into_object())
    }
}

coqui_acp_api::guatiao::local_providers!(
    id = "canoa-sqlite",
    version = env!("CARGO_PKG_VERSION"),
    providers = [SqliteStore]
);

mod texts;

pub use texts::SPANISH;
