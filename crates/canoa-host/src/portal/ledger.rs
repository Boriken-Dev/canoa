//! The portal's ledger of people: for each person a controller runs an instance for, the stable key the sign-in gave them, the name
//! they signed in with and a slot, the number their instance, storage and range of ids are named by.
//!
//! It is a file of JSON lines, `{"key", "name", "slot"}` for a person and `{"next": N}` where a release left the counter. A slot
//! is the next number of the counter and is never given twice, so a person never inherits another's storage, whatever was
//! released. Writers take a lock on a file beside it, so the portal and an administrator's command agree. A ledger that cannot be
//! read is an error, never an empty ledger: nothing is made again from nothing while instances may exist.

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use rustix::fs::{FlockOperation, flock};

/// One person in the ledger.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Entry {
    /// The stable id of the person: `uid:N` or `name:NAME`.
    pub key: String,
    /// The name they signed in with when they were first given a slot.
    pub name: String,
    /// Their number.
    pub slot: u32,
}

/// Why the ledger gave no slot.
#[derive(Debug)]
#[non_exhaustive]
pub enum LedgerError {
    /// The file cannot be read or written.
    Io(io::Error),
    /// A line of the file is not a line of the ledger.
    Corrupt {
        /// Which line, from 1.
        line: usize,
        /// What is wrong.
        why: String,
    },
    /// Every slot of the range is taken.
    Full {
        /// How many people the range has room for.
        people: u32,
    },
    /// The key is the ledger's under another name.
    Renamed {
        /// The person's key.
        key: String,
        /// The name the ledger holds.
        held: String,
        /// The name that asked.
        asked: String,
    },
}

impl core::fmt::Display for LedgerError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "the ledger of people cannot be used: {error}"),
            Self::Corrupt { line, why } => {
                write!(
                    f,
                    "the ledger of people is not readable at line {line}: {why}"
                )
            }
            Self::Full { people } => write!(
                f,
                "the id range is full: its {people} slots are all given, and a slot is never given twice"
            ),
            Self::Renamed { key, held, asked } => write!(
                f,
                "{key} is {held} in the ledger of people and signed in as {asked}: a directory that gives two accounts one id is refused, and `canoa portal people release {key}` frees the key"
            ),
        }
    }
}

impl core::error::Error for LedgerError {}

impl From<io::Error> for LedgerError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// What a read of the file found.
#[derive(Debug, Default)]
struct Contents {
    entries: Vec<Entry>,
    /// The next slot to give: past every slot seen and every counter line.
    next: u32,
}

fn read(path: &Path) -> Result<Contents, LedgerError> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Contents::default()),
        Err(error) => return Err(error.into()),
    };
    let mut contents = Contents::default();
    for (index, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let corrupt = |why: &str| LedgerError::Corrupt {
            line: index + 1,
            why: why.to_owned(),
        };
        let value: serde_json::Value =
            serde_json::from_str(line).map_err(|_| corrupt("not JSON"))?;
        if let Some(next) = value.get("next") {
            let next = next
                .as_u64()
                .and_then(|next| u32::try_from(next).ok())
                .ok_or_else(|| corrupt("`next` is not a number"))?;
            contents.next = contents.next.max(next);
            continue;
        }
        let field = |name: &str| value.get(name).and_then(serde_json::Value::as_str);
        let (Some(key), Some(name), Some(slot)) = (
            field("key"),
            field("name"),
            value
                .get("slot")
                .and_then(serde_json::Value::as_u64)
                .and_then(|slot| u32::try_from(slot).ok()),
        ) else {
            return Err(corrupt("a person has a key, a name and a slot"));
        };
        contents.next = contents.next.max(slot.saturating_add(1));
        // A key twice (the file was edited): the first line stays.
        if !contents.entries.iter().any(|entry| entry.key == key) {
            contents.entries.push(Entry {
                key: key.to_owned(),
                name: name.to_owned(),
                slot,
            });
        }
    }
    Ok(contents)
}

/// The lock file beside the ledger, held exclusively while the ledger is read to be changed.
struct Locked {
    /// The open file holds the lock until it is dropped.
    _held: File,
}

impl Locked {
    fn of(ledger: &Path) -> io::Result<Self> {
        let mut name = ledger.as_os_str().to_owned();
        name.push(".lock");
        let name = PathBuf::from(name);
        let made = !name.exists();
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&name)?;
        if made && let Ok(owner) = std::fs::metadata(ledger) {
            // A lock file the portal's user cannot open would stop the portal from giving anyone a slot: it is the ledger's own user's.
            let _ = keep_owner(&file, &owner);
        }
        flock(&file, FlockOperation::LockExclusive).map_err(io::Error::from)?;
        Ok(Self { _held: file })
    }
}

/// Gives `file` the owner, group and mode of the file `like` describes, so that a file that replaces another stays that file's:
/// whoever runs the command that rewrote it (root, say) does not take it from the portal.
fn keep_owner(file: &File, like: &std::fs::Metadata) -> io::Result<()> {
    use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _, fchown};
    let (uid, gid) = (like.uid(), like.gid());
    let mine = (
        rustix::process::geteuid().as_raw(),
        rustix::process::getegid().as_raw(),
    );
    if (uid, gid) != mine {
        fchown(file, Some(uid), Some(gid))?;
    }
    file.set_permissions(std::fs::Permissions::from_mode(like.mode() & 0o7777))
}

fn line_of(entry: &Entry) -> String {
    format!(
        "{}\n",
        serde_json::json!({"key": entry.key, "name": entry.name, "slot": entry.slot})
    )
}

/// The ledger of people.
#[derive(Debug)]
pub struct Ledger {
    path: PathBuf,
    /// How many people the range has room for.
    people: u32,
    known: Mutex<HashMap<String, Entry>>,
}

impl Ledger {
    /// The ledger in `path`, made when the first person is given a slot, for a range with room for `people`. The file is read now,
    /// so that one that cannot be read stops the portal before it binds.
    ///
    /// # Errors
    ///
    /// When the file cannot be read, or has a line that is not the ledger's.
    pub fn open(path: impl Into<PathBuf>, people: u32) -> Result<Self, LedgerError> {
        let path = path.into();
        let contents = read(&path)?;
        Ok(Self {
            path,
            people,
            known: Mutex::new(
                contents
                    .entries
                    .into_iter()
                    .map(|entry| (entry.key.clone(), entry))
                    .collect(),
            ),
        })
    }

    /// The person `key`, called `name`: the slot they have, or the next one if they have none.
    ///
    /// # Errors
    ///
    /// [`LedgerError::Renamed`] when the key is held under another name, [`LedgerError::Full`] when the range has no slot left,
    /// and the errors of reading and writing the file. Nothing is given on an error.
    pub fn person(&self, key: &str, name: &str) -> Result<Entry, LedgerError> {
        if let Some(entry) = self.held(key) {
            return Self::same_name(entry, key, name);
        }
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let _lock = Locked::of(&self.path)?;
        // Another process may have given the person a slot while this one waited.
        let contents = read(&self.path)?;
        if let Some(entry) = contents.entries.iter().find(|entry| entry.key == key) {
            self.remember(entry);
            return Self::same_name(entry.clone(), key, name);
        }
        if contents.next >= self.people {
            return Err(LedgerError::Full {
                people: self.people,
            });
        }
        let entry = Entry {
            key: key.to_owned(),
            name: name.to_owned(),
            slot: contents.next,
        };
        let made = !self.path.exists();
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        file.write_all(line_of(&entry).as_bytes())?;
        file.sync_all()?;
        if made && let Some(parent) = self.path.parent() {
            // The new file's name is in the folder only once the folder says so.
            let _ = File::open(parent).and_then(|folder| folder.sync_all());
        }
        if let Some(other) = contents.entries.iter().find(|other| other.name == name) {
            tracing::warn!(
                "non-default: {name} is {} in the ledger of people and signed in as {key}: a new slot ({}) is given, and the old one ({}) keeps its storage",
                other.key,
                entry.slot,
                other.slot
            );
        }
        self.remember(&entry);
        Ok(entry)
    }

    fn same_name(entry: Entry, key: &str, name: &str) -> Result<Entry, LedgerError> {
        if entry.name == name {
            Ok(entry)
        } else {
            Err(LedgerError::Renamed {
                key: key.to_owned(),
                held: entry.name,
                asked: name.to_owned(),
            })
        }
    }

    fn held(&self, key: &str) -> Option<Entry> {
        self.known
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(key)
            .cloned()
    }

    fn remember(&self, entry: &Entry) {
        self.known
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(entry.key.clone(), entry.clone());
    }

    /// Whether the ledger gave `key` this `slot`: what an instance a controller lists must say of itself to be taken for theirs.
    #[must_use]
    pub fn holds(&self, key: &str, slot: u32) -> bool {
        self.held(key).is_some_and(|entry| entry.slot == slot)
    }

    /// The person last given a slot under `name`, for an instance a controller lists by name alone.
    #[must_use]
    pub fn named(&self, name: &str) -> Option<Entry> {
        self.known
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .filter(|entry| entry.name == name)
            .max_by_key(|entry| entry.slot)
            .cloned()
    }
}

/// Everyone the ledger in `path` holds, in the order they were given a slot.
///
/// # Errors
///
/// When the file cannot be read.
pub fn people(path: &Path) -> Result<Vec<Entry>, LedgerError> {
    Ok(read(path)?.entries)
}

/// Takes `key` out of the ledger in `path`, and says whether it was there. The counter stays: the slot is not given again.
///
/// # Errors
///
/// When the file cannot be read or rewritten; it is then as it was.
pub fn release(path: &Path, key: &str) -> Result<bool, LedgerError> {
    let _lock = Locked::of(path)?;
    let contents = read(path)?;
    if !contents.entries.iter().any(|entry| entry.key == key) {
        return Ok(false);
    }
    let mut text = String::new();
    for entry in contents.entries.iter().filter(|entry| entry.key != key) {
        text.push_str(&line_of(entry));
    }
    text.push_str(&format!("{}\n", serde_json::json!({"next": contents.next})));
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".new");
    let temporary = PathBuf::from(temporary);
    // The ledger is the portal's file, and whoever rewrites it (an administrator as root, say) leaves it its owner's, with its mode.
    let owner = std::fs::metadata(path)?;
    let mut file = File::create(&temporary)?;
    let written = keep_owner(&file, &owner)
        .and_then(|()| file.write_all(text.as_bytes()))
        .and_then(|()| file.sync_all())
        .and_then(|()| std::fs::rename(&temporary, path));
    if let Err(error) = written {
        let _ = std::fs::remove_file(&temporary);
        return Err(error.into());
    }
    if let Some(parent) = path.parent() {
        let _ = File::open(parent).and_then(|folder| folder.sync_all());
    }
    Ok(true)
}

/// The ids outside a container the portal gives its people: `people` slices of `size`, from `base`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Range {
    /// The first id outside.
    pub base: u64,
    /// How many ids each person has.
    pub size: u32,
    /// How many people there is room for.
    pub people: u32,
}

impl Range {
    /// The first id outside of the slice of `slot`.
    #[must_use]
    pub fn start(&self, slot: u32) -> u64 {
        self.base + u64::from(slot) * u64::from(self.size)
    }

    /// One past the last id of the range.
    #[must_use]
    pub fn end(&self) -> u64 {
        self.base + u64::from(self.people) * u64::from(self.size)
    }

    /// Why the range cannot be used, or `None`: it has room for someone, ends below the largest id and gives each person ids.
    #[must_use]
    pub fn problem(&self) -> Option<String> {
        if self.size == 0 || self.people == 0 {
            return Some("a range of ids has people and ids for each".to_owned());
        }
        (self.end() >= u64::from(u32::MAX)).then(|| {
            format!(
                "the range {}..{} must end below 4294967295, the largest id",
                self.base,
                self.end()
            )
        })
    }

    /// What of the machine's own ids lies inside the range, one line each: an account of `passwd`, a range of `subuid` or
    /// `subgid` that overlaps it. The texts are those files'.
    #[must_use]
    pub fn overlaps(&self, passwd: &str, subuid: &str, subgid: &str) -> Vec<String> {
        let mut found = Vec::new();
        for line in passwd.lines() {
            let mut fields = line.split(':');
            let (Some(name), Some(uid)) = (fields.next(), fields.nth(1)) else {
                continue;
            };
            if let Ok(uid) = uid.parse::<u64>()
                && uid >= self.base
                && uid < self.end()
            {
                found.push(format!("account {name} has id {uid}"));
            }
        }
        for (file, text) in [("/etc/subuid", subuid), ("/etc/subgid", subgid)] {
            for line in text.lines() {
                let mut fields = line.split(':');
                let (Some(name), Some(start), Some(count)) = (
                    fields.next(),
                    fields.next().and_then(|start| start.parse::<u64>().ok()),
                    fields.next().and_then(|count| count.parse::<u64>().ok()),
                ) else {
                    continue;
                };
                if start < self.end() && start + count > self.base {
                    found.push(format!(
                        "{file} gives {name} the ids {start}..{}",
                        start + count
                    ));
                }
            }
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::{Ledger, LedgerError, Range, people, release};

    fn folder(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("canoa-ledger-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("made");
        dir
    }

    #[test]
    fn a_person_is_given_the_next_slot_once_and_keeps_it_across_a_restart() {
        let dir = folder("slots");
        let path = dir.join("sub").join("people.jsonl");
        let ledger = Ledger::open(&path, 10).expect("opened");
        let alice = ledger.person("uid:1001", "alice").expect("a slot");
        let bob = ledger.person("uid:1002", "bob").expect("a slot");
        assert_eq!((alice.slot, bob.slot), (0, 1));
        assert_eq!(ledger.person("uid:1001", "alice").expect("same").slot, 0);
        let again = Ledger::open(&path, 10).expect("reopened");
        assert_eq!(again.person("uid:1002", "bob").expect("same").slot, 1);
        assert_eq!(again.person("uid:1003", "carol").expect("next").slot, 2);
        assert_eq!(again.named("bob").expect("known").key, "uid:1002");
        assert!(again.named("nobody").is_none());
        std::fs::remove_dir_all(&dir).expect("cleaned");
    }

    #[test]
    fn two_names_for_one_key_are_refused_and_one_name_for_two_keys_gets_a_new_slot() {
        let dir = folder("collide");
        let ledger = Ledger::open(dir.join("people.jsonl"), 10).expect("opened");
        ledger.person("uid:7", "alice").expect("a slot");
        let refused = ledger.person("uid:7", "alicia").expect_err("a second name");
        assert!(
            matches!(&refused, LedgerError::Renamed { held, asked, .. } if held == "alice" && asked == "alicia"),
            "{refused}"
        );
        assert!(refused.to_string().contains("alice") && refused.to_string().contains("alicia"));
        // The name recreated under another id is another person: a slot of their own, the old one untouched.
        let again = ledger.person("uid:8", "alice").expect("a new slot");
        assert_eq!(again.slot, 1);
        assert_eq!(ledger.person("uid:7", "alice").expect("kept").slot, 0);
        assert_eq!(ledger.named("alice").expect("the latest").slot, 1);
        std::fs::remove_dir_all(&dir).expect("cleaned");
    }

    #[test]
    fn a_full_range_gives_nobody_a_slot_and_a_released_slot_is_never_given_again() {
        let dir = folder("full");
        let path = dir.join("people.jsonl");
        let ledger = Ledger::open(&path, 2).expect("opened");
        ledger.person("name:a", "a").expect("0");
        ledger.person("name:b", "b").expect("1");
        let full = ledger.person("name:c", "c").expect_err("no room");
        assert!(matches!(full, LedgerError::Full { people: 2 }), "{full}");
        assert!(release(&path, "name:b").expect("released"));
        assert!(!release(&path, "name:b").expect("already gone"));
        // The slot of b is not free: the counter is past it.
        let after = Ledger::open(&path, 2).expect("reopened");
        assert!(matches!(
            after.person("name:c", "c"),
            Err(LedgerError::Full { .. })
        ));
        let roomy = Ledger::open(&path, 5).expect("reopened");
        assert_eq!(roomy.person("name:c", "c").expect("next").slot, 2);
        // The released person asks again and is a new person.
        assert_eq!(roomy.person("name:b", "b").expect("new").slot, 3);
        let held: Vec<_> = people(&path)
            .expect("read")
            .into_iter()
            .map(|entry| (entry.key, entry.slot))
            .collect();
        assert_eq!(
            held,
            [
                ("name:a".to_owned(), 0),
                ("name:c".to_owned(), 2),
                ("name:b".to_owned(), 3)
            ]
        );
        std::fs::remove_dir_all(&dir).expect("cleaned");
    }

    #[test]
    fn a_release_keeps_the_ledgers_mode_whatever_the_umask_of_whoever_rewrites_it() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = folder("mode");
        let path = dir.join("people.jsonl");
        let ledger = Ledger::open(&path, 5).expect("opened");
        ledger.person("name:a", "a").expect("0");
        ledger.person("name:b", "b").expect("1");
        // A mode no umask makes of a new file.
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o604)).expect("set");
        assert!(release(&path, "name:b").expect("released"));
        let mode = std::fs::metadata(&path)
            .expect("there")
            .permissions()
            .mode()
            & 0o7777;
        assert_eq!(mode, 0o604, "{mode:o}");
        assert!(
            !path.with_extension("jsonl.new").exists(),
            "the temporary file is gone"
        );
        std::fs::remove_dir_all(&dir).expect("cleaned");
    }

    #[test]
    #[ignore = "needs root: it gives the ledger to another user id"]
    fn a_release_run_as_root_leaves_the_ledger_with_its_owner() {
        use std::os::unix::fs::MetadataExt as _;
        let dir = folder("owner");
        let path = dir.join("people.jsonl");
        let ledger = Ledger::open(&path, 5).expect("opened");
        ledger.person("name:a", "a").expect("0");
        ledger.person("name:b", "b").expect("1");
        // The portal's user, by id: no account is needed.
        let (portal_uid, portal_gid) = (64_321_u32, 64_322_u32);
        std::os::unix::fs::chown(&path, Some(portal_uid), Some(portal_gid)).expect("given away");
        // The portal has not made its lock file yet, so the release makes it.
        std::fs::remove_file(path.with_extension("jsonl.lock")).expect("no lock file");
        assert!(release(&path, "name:b").expect("released"));
        let after = std::fs::metadata(&path).expect("there");
        assert_eq!((after.uid(), after.gid()), (portal_uid, portal_gid));
        // A lock file made for the first time by root is the ledger's owner's too, so the portal can take the lock.
        let lock = std::fs::metadata(path.with_extension("jsonl.lock")).expect("a lock file");
        assert_eq!((lock.uid(), lock.gid()), (portal_uid, portal_gid));
        let held: Vec<_> = people(&path)
            .expect("read")
            .into_iter()
            .map(|entry| entry.key)
            .collect();
        assert_eq!(held, ["name:a"]);
        std::fs::remove_dir_all(&dir).expect("cleaned");
    }

    #[test]
    fn a_ledger_that_cannot_be_read_is_an_error_and_is_never_started_again_from_nothing() {
        let dir = folder("corrupt");
        let path = dir.join("people.jsonl");
        for (text, line) in [
            (
                "{\"key\":\"uid:1\",\"name\":\"a\",\"slot\":0}\nnot json\n",
                2,
            ),
            ("{\"key\":\"uid:1\",\"name\":\"a\"}\n", 1),
            ("{\"next\":\"many\"}\n", 1),
            ("{\"key\":\"uid:1\",\"name\":\"a\",\"slot\":-1}\n", 1),
        ] {
            std::fs::write(&path, text).expect("written");
            let error = Ledger::open(&path, 5).expect_err(text);
            assert!(
                matches!(error, LedgerError::Corrupt { line: at, .. } if at == line),
                "{text}: {error}"
            );
        }
        // A path that is a folder cannot be read as a file.
        let folder_path = dir.join("folder");
        std::fs::create_dir_all(&folder_path).expect("made");
        assert!(matches!(
            Ledger::open(&folder_path, 5),
            Err(LedgerError::Io(_))
        ));
        std::fs::remove_dir_all(&dir).expect("cleaned");
    }

    #[test]
    fn two_ledgers_on_one_file_never_give_one_slot_to_two_people() {
        let dir = folder("two");
        let path = dir.join("people.jsonl");
        let (first, second) = (
            Ledger::open(&path, 100).expect("opened"),
            Ledger::open(&path, 100).expect("opened"),
        );
        let (a, b) = std::thread::scope(|scope| {
            let a = scope.spawn(|| {
                (0..20)
                    .map(|n| {
                        first
                            .person(&format!("name:a{n}"), &format!("a{n}"))
                            .expect("a slot")
                            .slot
                    })
                    .collect::<Vec<_>>()
            });
            let b = scope.spawn(|| {
                (0..20)
                    .map(|n| {
                        second
                            .person(&format!("name:b{n}"), &format!("b{n}"))
                            .expect("a slot")
                            .slot
                    })
                    .collect::<Vec<_>>()
            });
            (a.join().expect("joined"), b.join().expect("joined"))
        });
        let mut all: Vec<u32> = a.into_iter().chain(b).collect();
        all.sort_unstable();
        assert_eq!(all, (0..40).collect::<Vec<u32>>());
        std::fs::remove_dir_all(&dir).expect("cleaned");
    }

    #[test]
    fn a_range_says_where_each_slice_is_and_what_of_the_machines_ids_it_overlaps() {
        let range = Range {
            base: 2_200_000_000,
            size: 65_536,
            people: 10_000,
        };
        assert_eq!(range.start(0), 2_200_000_000);
        assert_eq!(range.start(2), 2_200_131_072);
        assert_eq!(range.end(), 2_200_000_000 + 655_360_000);
        assert!(range.problem().is_none());
        for bad in [
            Range { size: 0, ..range },
            Range { people: 0, ..range },
            Range {
                base: 4_294_000_000,
                ..range
            },
        ] {
            assert!(bad.problem().is_some(), "{bad:?}");
        }
        let passwd = "root:x:0:0::/root:/bin/sh\nsvc:x:2200000100:2200000100::/:/bin/false\nfar:x:2900000000:1::/:/bin/false\n";
        let subuid = "gtbuild:165536:65536\ncanoa:2199990000:100000\nlow:100000:65536\n";
        let subgid = "other:2900000000:65536\n";
        let found = range.overlaps(passwd, subuid, subgid);
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(found[0].contains("svc") && found[0].contains("2200000100"));
        assert!(found[1].contains("/etc/subuid") && found[1].contains("canoa"));
        assert!(range.overlaps("", "", "").is_empty());
    }
}
