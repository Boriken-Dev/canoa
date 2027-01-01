//! The keys that are the person's own devices: a browser, a phone or another computer the person paired for themselves.
//!
//! A key marked here is served the control channel as the application in this process is: every method, the person's own
//! records. It is a record the pairing made (the person chose, at this computer, that the device is theirs), so it is a row of
//! the `own_keys` table of the host's state database (`state.sqlite3` in the home), and `canoa peers`, `canoa own` and the Paired
//! keys list read and change the same rows, whichever process they run in: the database serialises the writes. Every other key
//! keeps what `[host.control]` grants it, and so does every key while the database cannot be read. A secret never goes in.

use alloc::collections::BTreeSet;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use std::io;
use std::path::{Path, PathBuf};

use coqui_db::Value;
use coqui_db::records::{Filter, Order};
use coqui_peer_webcrypto::PeerId;

use crate::host_db::{HostDb, OwnKey, seconds};

/// The most keys read: a person pairs a few.
const MAX_KEYS: usize = 100_000;

/// Where the rows are: a database the caller holds, or the home's, opened when it is read or changed.
#[derive(Clone, Debug)]
enum Held {
    Home(PathBuf),
    Db(Arc<HostDb>),
}

/// The marked keys of one home.
#[derive(Clone, Debug)]
pub struct OwnKeys {
    held: Held,
}

fn failure(error: impl ToString) -> io::Error {
    io::Error::other(error.to_string())
}

impl OwnKeys {
    /// The keys of the home `home`, in its state database.
    #[must_use]
    pub fn at(home: &Path) -> Self {
        Self {
            held: Held::Home(home.to_path_buf()),
        }
    }

    /// The keys in the database `db`, which a running host holds.
    pub(crate) fn of(db: Arc<HostDb>) -> Self {
        Self { held: Held::Db(db) }
    }

    fn db(&self) -> io::Result<Arc<HostDb>> {
        match &self.held {
            Held::Db(db) => Ok(Arc::clone(db)),
            Held::Home(home) => HostDb::open(Some(home)).map_err(failure),
        }
    }

    /// Every marked key, as its id's text; a database that cannot be read marks none.
    #[must_use]
    pub fn list(&self) -> BTreeSet<String> {
        let read = self.db().map_err(failure).and_then(|db| {
            db.store()
                .read(|tx| {
                    tx.find(
                        &db.tables().own_keys,
                        &Filter::all(),
                        &Order::by_key(),
                        MAX_KEYS,
                    )
                })
                .map_err(failure)
        });
        match read {
            Ok(rows) => rows.into_iter().map(|stored| stored.row.peer).collect(),
            Err(error) => {
                tracing::warn!("the keys marked as the person's own could not be read: {error}");
                BTreeSet::new()
            }
        }
    }

    /// Whether the key `id` is marked.
    #[must_use]
    pub fn contains(&self, id: &str) -> bool {
        self.list().contains(id)
    }

    /// Marks the key `id` (`own`) or takes the mark away.
    ///
    /// # Errors
    ///
    /// The database could not be written.
    pub fn set(&self, id: &str, own: bool) -> io::Result<()> {
        let db = self.db()?;
        db.store()
            .write(|tx| {
                let table = &db.tables().own_keys;
                let key = [Value::from(id)];
                if own {
                    if tx.get(table, &key)?.is_none() {
                        tx.put(
                            table,
                            &OwnKey {
                                peer: id.to_owned(),
                                marked_at: seconds(),
                            },
                        )?;
                    }
                } else {
                    tx.delete(table, &key)?;
                }
                Ok::<_, coqui_db::Error>(())
            })
            .map_err(failure)
    }

    /// Takes what the host kept of the key `id`'s pairing away, in one write: its mark as the person's own and the extension it
    /// was bound to at the native door. A key paired again later starts with none of either.
    ///
    /// # Errors
    ///
    /// The database could not be written.
    pub(crate) fn revoked(&self, id: &str) -> io::Result<()> {
        let db = self.db()?;
        crate::native::forget_origin(&db, id).map_err(failure)?;
        self.set(id, false)
    }

    /// [`Self::revoked`] for the key a revoke named and for every key removed with it; the first failure, after all were tried.
    pub(crate) fn revoked_all(&self, named: &str, removed: &[PeerId]) -> io::Result<()> {
        removed.iter().fold(self.revoked(named), |done, id| {
            done.and(self.revoked(&id.to_string()))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::OwnKeys;

    #[test]
    fn a_key_is_marked_and_unmarked_and_a_new_home_marks_none() {
        let dir =
            crate::test_isolation::temp_dir().join(format!("canoa-own-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let own = OwnKeys::at(&dir);
        assert!(!own.contains("sha256:a"));
        own.set("sha256:a", true).expect("set");
        own.set("sha256:b", true).expect("set");
        own.set("sha256:b", true)
            .expect("marked again, changed nothing");
        assert!(own.contains("sha256:a") && own.contains("sha256:b"));
        own.set("sha256:a", false).expect("unset");
        own.set("sha256:a", false).expect("unset again");
        assert!(!own.contains("sha256:a") && own.contains("sha256:b"));
        std::fs::remove_dir_all(&dir).expect("clean");
    }

    #[test]
    fn a_mark_made_by_the_command_line_is_seen_by_the_running_host() {
        let dir =
            crate::test_isolation::temp_dir().join(format!("canoa-own-two-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        // The running host holds its database open; the command line opens the home's file as a second handle.
        let host = crate::host_db::HostDb::open(Some(&dir)).expect("opens");
        let running = OwnKeys::of(host);
        let command_line = OwnKeys::at(&dir);
        command_line.set("sha256:a", true).expect("marked");
        assert!(running.contains("sha256:a"), "seen at once, by no restart");
        running.set("sha256:a", false).expect("unmarked");
        assert!(!command_line.contains("sha256:a"));
        drop(running);
        std::fs::remove_dir_all(&dir).expect("clean");
    }

    #[test]
    fn a_database_that_cannot_be_read_marks_no_key() {
        let dir =
            crate::test_isolation::temp_dir().join(format!("canoa-own-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        std::fs::write(dir.join(crate::host_db::FILE), b"this is not a database").expect("file");
        let own = OwnKeys::at(&dir);
        assert!(own.list().is_empty());
        assert!(own.set("sha256:a", true).is_err());
        std::fs::remove_dir_all(&dir).expect("clean");
    }
}
