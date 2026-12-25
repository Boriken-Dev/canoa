//! The portal's own database: one SQLite file in its state folder, readable by the portal's account alone, that keeps the
//! sessions of signed-in browsers so that a restart signs nobody out, and the people the portal gave a slot (`ledger`). It holds
//! the digests of the tokens browsers carry, never a token.

use alloc::sync::Arc;
use core::time::Duration;
use std::fs::{self, OpenOptions};
use std::io;
use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
use std::path::Path;

use coqui_access_kit::db::{AccessTables, TableNames};
use coqui_db::records::{RecordSchema, Store};
use coqui_db::{Database, Location};

/// The name the portal's records keep their version under.
const SCHEMA: &str = "canoa_portal";

/// The kind of the sessions' records.
pub const SESSIONS: &str = "canoa:sessions";

/// How long a write waits for another process's.
const BUSY: Duration = Duration::from_secs(5);

/// Opens the database at `path`, made with mode `0600` when it is not there yet, and brought to `0600` when it is. The store is
/// the one the sessions' tables live in, and the people's.
///
/// # Errors
///
/// A sentence that names the file and says why it cannot be opened: a file that is damaged or that a newer portal made is one.
pub fn open(path: &Path) -> Result<(AccessTables, Arc<Store>), String> {
    let failed = |why: &dyn core::fmt::Display| {
        format!(
            "the portal's database {} cannot be opened: {why}",
            path.display()
        )
    };
    private(path).map_err(|error| failed(&error))?;
    let schema = super::ledger::declare(AccessTables::declare(
        RecordSchema::builder(SCHEMA, 2),
        &TableNames::default(),
    ))
    .build()
    .map_err(|error| failed(&error))?;
    let database = Database::builder(Location::file(path))
        .busy_timeout(BUSY)
        .open()
        .map_err(|error| failed(&error))?;
    let store = Arc::new(Store::with_database(database, &schema).map_err(|error| failed(&error))?);
    Ok((
        AccessTables::new(Arc::clone(&store), TableNames::default()),
        store,
    ))
}

/// Makes `path` a file only its owner reads and writes: a new one is made so, and an existing one is brought to it. A link or a
/// folder there is refused, and so is a missing folder: the state folder is the service manager's to make.
fn private(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_file() => {
            if meta.permissions().mode() & 0o077 != 0 {
                fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
            }
            Ok(())
        }
        Ok(_) => Err(io::Error::other("it is not a file")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)
            .map(drop),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A new empty folder of this test's own.
    fn folder(tag: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("canoa-portal-db-{tag}-{}", std::process::id()));
        drop(fs::remove_dir_all(&dir));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_file_is_made_for_its_owner_alone_and_a_wider_one_is_narrowed() {
        let dir = folder("mode");
        let path = dir.join("portal.sqlite3");
        drop(open(&path).unwrap());
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&path), 0o600);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        drop(open(&path).unwrap());
        assert_eq!(mode(&path), 0o600);
    }

    #[test]
    fn a_file_that_cannot_be_opened_is_named_in_a_plain_sentence() {
        let dir = folder("missing");
        let path = dir.join("missing").join("portal.sqlite3");
        let error = open(&path).unwrap_err();
        assert!(
            error.starts_with(&format!(
                "the portal's database {} cannot be opened: ",
                path.display()
            )),
            "{error}"
        );
        let inside = dir.join("a-folder");
        fs::create_dir(&inside).unwrap();
        assert!(open(&inside).unwrap_err().contains("it is not a file"));
    }

    /// A database of the portal made as an earlier or a later build would, at `version` of the schema.
    fn made_at(path: &Path, version: i64) {
        let schema = AccessTables::declare(
            RecordSchema::builder(SCHEMA, version),
            &TableNames::default(),
        );
        let schema = if version >= 2 {
            super::super::ledger::declare(schema)
        } else {
            schema
        }
        .build()
        .unwrap();
        drop(Store::open(Location::file(path), &schema, coqui_db::Settings::default()).unwrap());
    }

    #[test]
    fn a_database_an_earlier_portal_made_is_brought_forward_and_keeps_working() {
        let dir = folder("earlier");
        let path = dir.join("portal.sqlite3");
        made_at(&path, 1);
        let (_, store) = open(&path).unwrap();
        let ledger = super::super::ledger::Ledger::new(store, 10);
        assert_eq!(ledger.person("uid:1", "ana").unwrap().slot, 0);
        drop(ledger);
        let (_, again) = open(&path).unwrap();
        assert_eq!(
            super::super::ledger::Ledger::new(again, 10)
                .person("uid:1", "ana")
                .unwrap()
                .slot,
            0
        );
    }

    #[test]
    fn a_damaged_file_and_one_a_newer_portal_made_stop_the_portal_and_are_left_as_they_were() {
        let dir = folder("damaged");
        let damaged = dir.join("damaged.sqlite3");
        fs::write(
            &damaged,
            b"this is not a database, and it is long enough to be read as a header",
        )
        .unwrap();
        fs::set_permissions(&damaged, fs::Permissions::from_mode(0o600)).unwrap();
        let before = fs::read(&damaged).unwrap();
        let error = open(&damaged).unwrap_err();
        assert!(error.contains(&damaged.display().to_string()), "{error}");
        assert_eq!(fs::read(&damaged).unwrap(), before);
        let newer = dir.join("newer.sqlite3");
        made_at(&newer, 3);
        let before = fs::read(&newer).unwrap();
        let error = open(&newer).unwrap_err();
        assert!(error.contains(&newer.display().to_string()), "{error}");
        assert_eq!(
            fs::read(&newer).unwrap(),
            before,
            "a newer file is not written over"
        );
    }
}
