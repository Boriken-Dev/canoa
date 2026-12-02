//! The keys that are the person's own devices: a browser, a phone or another computer the person paired for themselves.
//!
//! A key marked here is served the control channel as the application in this process is: every method, the person's own
//! records. It is a record the pairing made (the person chose, at this computer, that the device is theirs), so it is a file in
//! the home beside the trust store, and `canoa peers`, `canoa own` and the Paired keys list read and change the same file. Every
//! other key keeps what `[host.control]` grants it.

use alloc::collections::BTreeSet;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

/// The file in the home that holds the marked keys.
const FILE: &str = "own_keys.json";

/// Changes of the file are made one at a time in this process; two processes changing it at once is the person at two
/// prompts, which a read before each change handles.
static CHANGING: Mutex<()> = Mutex::new(());

/// The marked keys of one home.
#[derive(Clone, Debug)]
pub struct OwnKeys {
    file: PathBuf,
}

impl OwnKeys {
    /// The keys of the home `home`.
    #[must_use]
    pub fn at(home: &Path) -> Self {
        Self {
            file: home.join(FILE),
        }
    }

    /// Every marked key, as its id's text; a file that is not there or cannot be read marks none.
    #[must_use]
    pub fn list(&self) -> BTreeSet<String> {
        let Ok(text) = std::fs::read_to_string(&self.file) else {
            return BTreeSet::new();
        };
        serde_json::from_str::<serde_json::Value>(&text)
            .ok()
            .and_then(|value| {
                value.get("keys").and_then(|keys| {
                    keys.as_array().map(|keys| {
                        keys.iter()
                            .filter_map(|key| key.as_str().map(str::to_owned))
                            .collect()
                    })
                })
            })
            .unwrap_or_default()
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
    /// The file could not be written.
    pub fn set(&self, id: &str, own: bool) -> io::Result<()> {
        let _held = CHANGING.lock().unwrap_or_else(PoisonError::into_inner);
        let mut keys = self.list();
        let changed = if own {
            keys.insert(id.to_owned())
        } else {
            keys.remove(id)
        };
        if !changed {
            return Ok(());
        }
        let keys: Vec<String> = keys.iter().map(ToString::to_string).collect();
        let text = serde_json::json!({ "keys": keys }).to_string();
        crate::replace::write_file(&self.file, text.as_bytes(), crate::replace::PRIVATE)
    }
}

#[cfg(test)]
mod tests {
    use super::OwnKeys;

    #[test]
    fn a_key_is_marked_and_unmarked_and_a_missing_file_marks_none() {
        let dir = std::env::temp_dir().join(format!("canoa-own-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let own = OwnKeys::at(&dir);
        assert!(!own.contains("sha256:a"));
        own.set("sha256:a", true).expect("set");
        own.set("sha256:b", true).expect("set");
        assert!(own.contains("sha256:a") && own.contains("sha256:b"));
        own.set("sha256:a", false).expect("unset");
        assert!(!own.contains("sha256:a") && own.contains("sha256:b"));
        std::fs::write(dir.join("own_keys.json"), "not json").expect("write");
        assert!(own.list().is_empty());
        std::fs::remove_dir_all(&dir).expect("clean");
    }
}
