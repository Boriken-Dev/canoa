//! The portal's own database: one SQLite file in its state folder, readable by the portal's account alone, that keeps the
//! sessions of signed-in browsers so that a restart signs nobody out. It holds the digests of the tokens browsers carry, never a
//! token.

use alloc::sync::Arc;
use std::fs::{self, OpenOptions};
use std::io;
use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
use std::path::Path;

use coqui_access_kit::db::{AccessTables, TableNames};
use coqui_db::records::{RecordSchema, Store};
use coqui_db::{Location, Settings};

/// The name the portal's records keep their version under.
const SCHEMA: &str = "canoa_portal";

/// The kind of the sessions' records.
pub const SESSIONS: &str = "canoa:sessions";

/// Opens the database at `path`, made with mode `0600` when it is not there yet, and brought to `0600` when it is.
///
/// # Errors
///
/// A sentence that names the file and says why it cannot be opened.
pub fn open(path: &Path) -> Result<AccessTables, String> {
    let failed = |why: &dyn core::fmt::Display| {
        format!(
            "the portal's database {} cannot be opened: {why}",
            path.display()
        )
    };
    private(path).map_err(|error| failed(&error))?;
    let schema = AccessTables::declare(RecordSchema::builder(SCHEMA, 1), &TableNames::default())
        .build()
        .map_err(|error| failed(&error))?;
    let store = Store::open(Location::file(path), &schema, Settings::default())
        .map_err(|error| failed(&error))?;
    Ok(AccessTables::new(Arc::new(store), TableNames::default()))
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
    use std::os::unix::fs::PermissionsExt as _;

    use super::*;

    /// A new empty folder of this test's own.
    fn folder(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("canoa-portal-db-{tag}-{}", std::process::id()));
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
}
