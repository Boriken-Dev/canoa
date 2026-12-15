//! The store as a folder of Markdown files, one per memory, written atomically.
//!
//! ```text
//! <folder>/current/<id>.md          the current revision of each memory
//! <folder>/versions/<id>/<rev>.md   the prior revisions kept of it
//! <folder>/retired/<id>.md          memories taken out of the current ones and kept on record
//! <folder>/counter                  the last number an ID was made from
//! <folder>/audit.jsonl              what the service did to memories, one JSON object a line
//! ```
//!
//! A file is `---`, one `key: JSON` line for each member of the record but its text, `---`, then the text exactly as it was
//! written. A change is made in a temporary file of the same folder and renamed over the old one, so a reader sees one revision or
//! the other, and one writer at a time takes the folder's lock, which is also what makes a revision's check and its replacement one
//! step.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "files and locks are std's"
)]

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

use crate::model::{Memory, MemoryStore, StoreError};

/// One writer at a time over every folder of this process: the folders are small and a write is a few files.
static LOCK: Mutex<()> = Mutex::new(());
static TEMPORARY: AtomicU64 = AtomicU64::new(1);

/// The store over one folder.
#[derive(Debug, Clone)]
pub struct FileStore {
    dir: PathBuf,
}

fn failed(what: &str, path: &Path, error: &std::io::Error) -> StoreError {
    StoreError::Failed(format!("{what} {}: {error}", path.display()))
}

/// Whether `id` may name a file: 1 to 64 letters, digits, `-` and `_`.
fn is_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// A memory as the text of its file.
fn render(memory: &Memory) -> String {
    let mut out = String::from("---\n");
    let mut line = |key: &str, value: Result<String, serde_json::Error>| {
        out.push_str(key);
        out.push_str(": ");
        // A string, a number, a list of strings or `null` always serializes.
        out.push_str(&value.unwrap_or_else(|_| "null".to_owned()));
        out.push('\n');
    };
    line("id", serde_json::to_string(&memory.id));
    line("scope", serde_json::to_string(&memory.scope));
    line("kind", serde_json::to_string(&memory.kind));
    line("title", serde_json::to_string(&memory.title));
    line("summary", serde_json::to_string(&memory.summary));
    line("topics", serde_json::to_string(&memory.topics));
    line("revision", serde_json::to_string(&memory.revision));
    line("created_ms", serde_json::to_string(&memory.created_ms));
    line("updated_ms", serde_json::to_string(&memory.updated_ms));
    line("updated_by", serde_json::to_string(&memory.updated_by));
    line("exposures", serde_json::to_string(&memory.exposures));
    out.push_str("---\n");
    out.push_str(&memory.text);
    out
}

/// A memory from the text of its file; none when the file is not one.
fn parse(file: &str) -> Option<Memory> {
    let rest = file.strip_prefix("---\n")?;
    let mut memory = Memory {
        id: String::new(),
        scope: String::new(),
        kind: String::new(),
        title: String::new(),
        summary: None,
        topics: Vec::new(),
        text: String::new(),
        revision: 0,
        created_ms: 0,
        updated_ms: 0,
        updated_by: None,
        exposures: Vec::new(),
    };
    let mut seen = 0u32;
    let mut at = 0;
    loop {
        let line_end = rest[at..].find('\n')? + at;
        let line = &rest[at..line_end];
        at = line_end + 1;
        if line == "---" {
            break;
        }
        let (key, value) = line.split_once(": ")?;
        let bit = match key {
            "id" => {
                memory.id = serde_json::from_str::<String>(value).ok()?;
                1
            }
            "scope" => {
                memory.scope = serde_json::from_str::<String>(value).ok()?;
                2
            }
            "kind" => {
                memory.kind = serde_json::from_str::<String>(value).ok()?;
                4
            }
            "title" => {
                memory.title = serde_json::from_str::<String>(value).ok()?;
                8
            }
            "summary" => {
                memory.summary = serde_json::from_str::<Option<String>>(value).ok()?;
                16
            }
            "topics" => {
                memory.topics = serde_json::from_str::<Vec<String>>(value).ok()?;
                32
            }
            "revision" => {
                memory.revision = serde_json::from_str::<u64>(value).ok()?;
                64
            }
            "created_ms" => {
                memory.created_ms = serde_json::from_str::<u64>(value).ok()?;
                128
            }
            "updated_ms" => {
                memory.updated_ms = serde_json::from_str::<u64>(value).ok()?;
                256
            }
            "updated_by" => {
                memory.updated_by = serde_json::from_str::<Option<String>>(value).ok()?;
                512
            }
            "exposures" => {
                memory.exposures = serde_json::from_str::<Vec<String>>(value).ok()?;
                1024
            }
            _ => 0,
        };
        seen |= bit;
    }
    memory.text = rest[at..].to_owned();
    // Every member but the text is on a line of its own.
    (seen == 0x7FF).then_some(memory)
}

/// Writes `text` to `path` through a temporary file of the same folder.
fn replace(path: &Path, text: &str) -> Result<(), StoreError> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(dir).map_err(|e| failed("cannot make", dir, &e))?;
    let temporary = dir.join(format!(
        ".tmp-{}-{}",
        std::process::id(),
        TEMPORARY.fetch_add(1, Ordering::Relaxed)
    ));
    let written = (|| {
        let mut file = fs::File::create(&temporary)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        fs::rename(&temporary, path)
    })();
    if let Err(error) = written {
        let _ = fs::remove_file(&temporary);
        return Err(failed("cannot write", path, &error));
    }
    Ok(())
}

fn read_memory(path: &Path) -> Result<Option<Memory>, StoreError> {
    match fs::read_to_string(path) {
        Ok(text) => parse(&text)
            .map(Some)
            .ok_or_else(|| StoreError::Failed(format!("{} is not a memory file", path.display()))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(failed("cannot read", path, &error)),
    }
}

impl FileStore {
    /// The store in `dir`, made when first written.
    #[must_use]
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// The folder.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn current(&self, id: &str) -> PathBuf {
        self.dir.join("current").join(format!("{id}.md"))
    }

    fn versions_dir(&self, id: &str) -> PathBuf {
        self.dir.join("versions").join(id)
    }

    fn all(&self) -> Result<Vec<Memory>, StoreError> {
        let dir = self.dir.join("current");
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(failed("cannot list", &dir, &error)),
        };
        let mut memories = Vec::new();
        for entry in entries {
            let path = entry.map_err(|e| failed("cannot list", &dir, &e))?.path();
            if path.extension().is_some_and(|ext| ext == "md")
                && let Some(memory) = read_memory(&path)?
            {
                memories.push(memory);
            }
        }
        Ok(memories)
    }

    /// The prior revisions of `id`, newest first, with the files they are in.
    fn prior(&self, id: &str) -> Result<Vec<(Memory, PathBuf)>, StoreError> {
        let dir = self.versions_dir(id);
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(failed("cannot list", &dir, &error)),
        };
        let mut found = Vec::new();
        for entry in entries {
            let path = entry.map_err(|e| failed("cannot list", &dir, &e))?.path();
            if let Some(memory) = read_memory(&path)? {
                found.push((memory, path));
            }
        }
        found.sort_by_key(|found| core::cmp::Reverse(found.0.revision));
        Ok(found)
    }

    /// Adds `line` to the audit log, which is read by people and tools, so a line is one JSON object.
    ///
    /// # Errors
    ///
    /// Why the log cannot be written.
    pub fn append_audit(&self, line: &str) -> Result<(), String> {
        let _held = LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        let path = self.dir.join("audit.jsonl");
        fs::create_dir_all(&self.dir).map_err(|e| format!("{}: {e}", self.dir.display()))?;
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        file.write_all(format!("{line}\n").as_bytes())
            .and_then(|()| file.sync_all())
            .map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Every memory taken out of the current ones, for a person to read.
    ///
    /// # Errors
    ///
    /// When the folder cannot be read.
    pub fn retired(&self) -> Result<Vec<Memory>, StoreError> {
        let dir = self.dir.join("retired");
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(failed("cannot list", &dir, &error)),
        };
        let mut found = Vec::new();
        for entry in entries {
            let path = entry.map_err(|e| failed("cannot list", &dir, &e))?.path();
            if let Some(memory) = read_memory(&path)? {
                found.push(memory);
            }
        }
        Ok(found)
    }
}

impl MemoryStore for FileStore {
    fn candidates(&self, scopes: &[String], _terms: &[String]) -> Result<Vec<Memory>, StoreError> {
        Ok(self
            .all()?
            .into_iter()
            .filter(|memory| scopes.contains(&memory.scope))
            .collect())
    }

    fn read(&self, id: &str) -> Result<Option<Memory>, StoreError> {
        if !is_id(id) {
            return Ok(None);
        }
        read_memory(&self.current(id))
    }

    fn new_id(&self) -> Result<String, StoreError> {
        let _held = LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        let path = self.dir.join("counter");
        let last = match fs::read_to_string(&path) {
            Ok(text) => text.trim().parse::<u64>().unwrap_or(0),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => 0,
            Err(error) => return Err(failed("cannot read", &path, &error)),
        };
        // A counter lost or older than the files must not hand out an ID a memory has.
        let mut next = last + 1;
        while self.current(&format!("m{next}")).exists()
            || self
                .dir
                .join("retired")
                .join(format!("m{next}.md"))
                .exists()
        {
            next += 1;
        }
        replace(&path, &format!("{next}\n"))?;
        Ok(format!("m{next}"))
    }

    fn write(&self, memory: &Memory, expected: Option<u64>, keep: usize) -> Result<(), StoreError> {
        if !is_id(&memory.id) {
            return Err(StoreError::Failed("the memory has no usable ID".to_owned()));
        }
        let _held = LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        let path = self.current(&memory.id);
        let current = read_memory(&path)?;
        match (expected, current) {
            (None, Some(_)) => Err(StoreError::Failed(format!("{} exists", memory.id))),
            (None, None) => replace(&path, &render(memory)),
            (Some(_), None) => Err(StoreError::NotFound),
            (Some(revision), Some(current)) if current.revision != revision => {
                Err(StoreError::Stale(current.revision))
            }
            (Some(_), Some(current)) => {
                if keep > 0 {
                    replace(
                        &self
                            .versions_dir(&memory.id)
                            .join(format!("{}.md", current.revision)),
                        &render(&current),
                    )?;
                }
                replace(&path, &render(memory))?;
                for (_, old) in self.prior(&memory.id)?.into_iter().skip(keep) {
                    fs::remove_file(&old).map_err(|e| failed("cannot remove", &old, &e))?;
                }
                Ok(())
            }
        }
    }

    fn forget(&self, id: &str, expected: u64) -> Result<(), StoreError> {
        let _held = LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        let path = self.current(id);
        let Some(current) = (is_id(id).then(|| read_memory(&path)).transpose()?).flatten() else {
            return Err(StoreError::NotFound);
        };
        if current.revision != expected {
            return Err(StoreError::Stale(current.revision));
        }
        fs::remove_file(&path).map_err(|e| failed("cannot remove", &path, &e))?;
        let versions = self.versions_dir(id);
        match fs::remove_dir_all(&versions) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(failed("cannot remove", &versions, &error)),
        }
    }

    fn retire(&self, id: &str, expected: u64, by: &str, when: u64) -> Result<(), StoreError> {
        let _held = LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        let path = self.current(id);
        let Some(mut current) = (is_id(id).then(|| read_memory(&path)).transpose()?).flatten()
        else {
            return Err(StoreError::NotFound);
        };
        if current.revision != expected {
            return Err(StoreError::Stale(current.revision));
        }
        current.updated_ms = when;
        current.updated_by = Some(by.to_owned());
        replace(
            &self.dir.join("retired").join(format!("{id}.md")),
            &render(&current),
        )?;
        fs::remove_file(&path).map_err(|e| failed("cannot remove", &path, &e))
    }

    fn versions(&self, id: &str) -> Result<Vec<Memory>, StoreError> {
        if !is_id(id) {
            return Ok(Vec::new());
        }
        Ok(self
            .prior(id)?
            .into_iter()
            .map(|(memory, _)| memory)
            .collect())
    }

    fn count(&self, scope: &str) -> Result<usize, StoreError> {
        Ok(self.all()?.iter().filter(|m| m.scope == scope).count())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(id: &str, revision: u64, text: &str) -> Memory {
        Memory {
            id: id.to_owned(),
            scope: "person".to_owned(),
            kind: "memory".to_owned(),
            title: "Prefers tables".to_owned(),
            summary: Some("Answer with tables".to_owned()),
            topics: vec!["style".to_owned()],
            text: text.to_owned(),
            revision,
            created_ms: 1,
            updated_ms: revision,
            updated_by: Some("person".to_owned()),
            exposures: vec!["tool:x/y".to_owned()],
        }
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("canoa-memory-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn a_file_holds_the_record_and_the_text_exactly() {
        let memory = sample("m1", 1, "---\nline two: \"x\"\r\n\ttabbed <b>\n");
        assert_eq!(parse(&render(&memory)), Some(memory));
    }

    #[test]
    fn a_change_keeps_the_prior_revisions_up_to_the_bound_and_refuses_a_moved_revision() {
        let dir = folder("versions");
        let store = FileStore::new(&dir);
        store.write(&sample("m1", 1, "one"), None, 2).unwrap();
        for revision in 2..=5 {
            store
                .write(&sample("m1", revision, "next"), Some(revision - 1), 2)
                .unwrap();
        }
        let kept: Vec<u64> = store
            .versions("m1")
            .unwrap()
            .iter()
            .map(|m| m.revision)
            .collect();
        assert_eq!(kept, [4, 3]);
        assert_eq!(
            store.write(&sample("m1", 6, "late"), Some(2), 2),
            Err(StoreError::Stale(5))
        );
        assert_eq!(store.forget("m1", 5), Ok(()));
        assert_eq!(store.read("m1"), Ok(None));
        assert_eq!(store.versions("m1"), Ok(Vec::new()));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_id_that_could_name_another_file_is_no_memory() {
        let dir = folder("ids");
        let store = FileStore::new(&dir);
        assert_eq!(store.read("../counter"), Ok(None));
        assert_eq!(store.read("a/b"), Ok(None));
        assert_eq!(store.forget("..", 1), Err(StoreError::NotFound));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ids_are_never_handed_out_twice_and_a_retired_memory_leaves_the_current_ones() {
        let dir = folder("ids2");
        let store = FileStore::new(&dir);
        let first = store.new_id().unwrap();
        let second = store.new_id().unwrap();
        assert_ne!(first, second);
        store.write(&sample(&first, 1, "a"), None, 1).unwrap();
        store.retire(&first, 1, "agent", 9).unwrap();
        assert_eq!(store.read(&first), Ok(None));
        assert_eq!(
            store.retired().unwrap()[0].updated_by.as_deref(),
            Some("agent")
        );
        assert_eq!(store.count("person"), Ok(0));
        let _ = fs::remove_dir_all(&dir);
    }
}
