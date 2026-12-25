//! The portal's people: for each person a controller runs an instance for, the stable key the sign-in gave them, the name they
//! signed in with and a slot, the number their instance, storage and range of ids are named by.
//!
//! They are two tables of the portal's own database (`people`, and `counters` holding the last slot given). A slot is the next
//! number of the counter and is never given twice, so a person never inherits another's storage, whatever was released. Every
//! change is one write of the database, so portals and an administrator's command agree. A database that cannot be read is an
//! error, never an empty table: nothing is made again from nothing while instances may exist.
//!
//! The file of JSON lines the portal kept them in before is read by [`Ledger::import`], once, and by nothing else.

use alloc::sync::Arc;

use coqui_acp_api::guatiao::{FromValue, Schema, ToValue};
use coqui_db::Value;
use coqui_db::records::{Filter, Order, RecordSchemaBuilder, Step, Store, Table};

/// The name of the counter that holds the last slot given.
const SLOT: &str = "slot";

/// One person, as the database keeps them.
#[derive(ToValue, FromValue, Schema, Clone, Debug, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct Person {
    key: String,
    name: String,
    slot: i64,
}

/// A counter: `next` is the last number given under `name`.
#[derive(ToValue, FromValue, Schema, Clone, Debug, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct Counter {
    name: String,
    next: i64,
}

struct Tables {
    people: Table<Person>,
    counters: Table<Counter>,
}

fn tables() -> Tables {
    Tables {
        people: Table::new::<Person>("people")
            .key(&["key"])
            .unique("people_slot", &["slot"])
            .index(&["name"]),
        counters: Table::new::<Counter>("counters").key(&["name"]),
    }
}

/// Adds the people's tables to the portal's schema, made at version 2.
pub(super) fn declare(schema: RecordSchemaBuilder) -> RecordSchemaBuilder {
    let tables = tables();
    schema
        .table(&tables.people)
        .table(&tables.counters)
        .step(2, Step::add_table("people"))
        .step(2, Step::add_table("counters"))
}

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

impl Entry {
    fn of(person: Person) -> Result<Self, LedgerError> {
        let slot = u32::try_from(person.slot).map_err(|_| {
            LedgerError::Stored(format!(
                "{} holds the slot {}, which is not a number of the range",
                person.key, person.slot
            ))
        })?;
        Ok(Self {
            key: person.key,
            name: person.name,
            slot,
        })
    }
}

/// Why the ledger gave no slot, or an import changed nothing.
#[derive(Debug)]
#[non_exhaustive]
pub enum LedgerError {
    /// The database cannot be read or written.
    Database(coqui_db::Error),
    /// A line of the file to import is not a line of the old ledger.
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
    /// An import found people already in the database.
    NotEmpty {
        /// How many.
        people: u64,
    },
    /// The file to import names a key or a slot twice.
    Repeated(String),
    /// A row of the database is not one a person can be made of.
    Stored(String),
}

impl core::fmt::Display for LedgerError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Database(error) => {
                write!(f, "the portal's database of people cannot be used: {error}")
            }
            Self::Corrupt { line, why } => {
                write!(
                    f,
                    "the file of people is not readable at line {line}: {why}"
                )
            }
            Self::Full { people } => write!(
                f,
                "the id range is full: its {people} slots are all given, and a slot is never given twice"
            ),
            Self::Renamed { key, held, asked } => write!(
                f,
                "{key} is {held} in the people the portal keeps and signed in as {asked}: a directory that gives two accounts one id is refused, and `canoa portal people release {key}` frees the key"
            ),
            Self::NotEmpty { people } => write!(
                f,
                "the portal's database already holds {people} {}: an import is made once, into an empty table, and nothing was changed",
                if *people == 1 { "person" } else { "people" }
            ),
            Self::Repeated(what) => write!(
                f,
                "the file of people names {what} twice: nothing was imported"
            ),
            Self::Stored(why) => write!(
                f,
                "the portal's database of people holds a row that cannot be used: {why}"
            ),
        }
    }
}

impl core::error::Error for LedgerError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Database(error) => Some(error),
            _ => None,
        }
    }
}

impl From<coqui_db::Error> for LedgerError {
    fn from(error: coqui_db::Error) -> Self {
        Self::Database(error)
    }
}

/// What the old file held, read whole.
#[derive(Debug, Default)]
struct Old {
    people: Vec<Person>,
    /// The next slot the file says to give.
    next: i64,
}

/// One line of the old file: a person (`key`, `name`, `slot`) or the counter a release left (`next`).
#[derive(serde::Deserialize)]
struct Line {
    key: Option<String>,
    name: Option<String>,
    slot: Option<u32>,
    next: Option<u32>,
}

/// Reads the text of the old file of people, or says which line is not one of its.
fn parse(text: &str) -> Result<Old, LedgerError> {
    let mut old = Old::default();
    for (index, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let corrupt = |why: &str| LedgerError::Corrupt {
            line: index + 1,
            why: why.to_owned(),
        };
        let line: Line = serde_json::from_str(line).map_err(|error| {
            corrupt(&format!(
                "not a person or a counter of the old file ({error})"
            ))
        })?;
        if let Some(next) = line.next {
            old.next = old.next.max(i64::from(next));
            continue;
        }
        let (Some(key), Some(name), Some(slot)) = (line.key, line.name, line.slot) else {
            return Err(corrupt("a person has a key, a name and a slot"));
        };
        let slot = i64::from(slot);
        if old.people.iter().any(|person| person.key == key) {
            return Err(LedgerError::Repeated(format!(
                "the key {key} (line {})",
                index + 1
            )));
        }
        if old.people.iter().any(|person| person.slot == slot) {
            return Err(LedgerError::Repeated(format!(
                "the slot {slot} (line {})",
                index + 1
            )));
        }
        old.people.push(Person { key, name, slot });
    }
    Ok(old)
}

/// The ledger of people.
#[derive(Debug)]
pub struct Ledger {
    store: Arc<Store>,
    tables: Tables,
    /// How many people the range has room for.
    people: u32,
}

impl core::fmt::Debug for Tables {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Tables").finish_non_exhaustive()
    }
}

impl Ledger {
    /// The people of `store`, a database whose schema [`declare`] added the tables to, for a range with room for `people`.
    pub(crate) fn new(store: Arc<Store>, people: u32) -> Self {
        Self {
            store,
            tables: tables(),
            people,
        }
    }

    /// The person `key`, called `name`: the slot they have, or the next one if they have none.
    ///
    /// # Errors
    ///
    /// [`LedgerError::Renamed`] when the key is held under another name, [`LedgerError::Full`] when the range has no slot left,
    /// and the errors of the database. Nothing is given on an error.
    pub fn person(&self, key: &str, name: &str) -> Result<Entry, LedgerError> {
        let limit = i64::from(self.people);
        let (entry, made, namesake) = self.store.write(|tx| {
            if let Some(held) = tx.get(&self.tables.people, &[Value::from(key)])? {
                return Ok::<_, LedgerError>((Entry::of(held.row)?, false, None));
            }
            // The first call inserts the start and answers its own value, so the counter holds the last slot given.
            let slot = tx.increment(
                &self.tables.counters,
                &Counter {
                    name: SLOT.to_owned(),
                    next: 0,
                },
                "next",
                1,
            )?;
            if slot >= limit {
                return Err(LedgerError::Full {
                    people: self.people,
                });
            }
            let namesake = tx
                .find(
                    &self.tables.people,
                    &Filter::eq("name", name),
                    &Order::by_key(),
                    1,
                )?
                .into_iter()
                .next()
                .map(|other| (other.row.key, other.row.slot));
            let person = Person {
                key: key.to_owned(),
                name: name.to_owned(),
                slot,
            };
            tx.insert(&self.tables.people, &person)?;
            Ok((Entry::of(person)?, true, namesake))
        })?;
        if !made && entry.name != name {
            return Err(LedgerError::Renamed {
                key: key.to_owned(),
                held: entry.name,
                asked: name.to_owned(),
            });
        }
        if let Some((other, slot)) = namesake {
            tracing::warn!(
                "non-default: {name} is {other} in the ledger of people and signed in as {key}: a new slot ({}) is given, and the old one ({slot}) keeps its storage",
                entry.slot,
            );
        }
        Ok(entry)
    }

    /// Whether the ledger gave `key` this `slot`: what an instance a controller lists must say of itself to be taken for theirs. A
    /// database that cannot be read holds nobody.
    #[must_use]
    pub fn holds(&self, key: &str, slot: u32) -> bool {
        match self.store.read(|tx| {
            tx.get(&self.tables.people, &[Value::from(key)])
                .map_err(LedgerError::from)
        }) {
            Ok(held) => held.is_some_and(|held| held.row.slot == i64::from(slot)),
            Err(error) => {
                tracing::warn!("{error}");
                false
            }
        }
    }

    /// The person last given a slot under `name`, for an instance a controller lists by name alone.
    #[must_use]
    pub fn named(&self, name: &str) -> Option<Entry> {
        let found = self.store.read(|tx| {
            tx.find(
                &self.tables.people,
                &Filter::eq("name", name),
                &Order::desc("slot"),
                1,
            )
            .map_err(LedgerError::from)
        });
        match found.map(|rows| rows.into_iter().next()) {
            Ok(row) => row.and_then(|stored| Entry::of(stored.row).ok()),
            Err(error) => {
                tracing::warn!("{error}");
                None
            }
        }
    }

    /// Everyone the ledger holds, in the order they were given a slot.
    ///
    /// # Errors
    ///
    /// When the database cannot be read.
    pub fn list(&self) -> Result<Vec<Entry>, LedgerError> {
        self.store
            .read(|tx| {
                tx.find(
                    &self.tables.people,
                    &Filter::all(),
                    &Order::asc("slot"),
                    usize::MAX,
                )
                .map_err(LedgerError::from)
            })?
            .into_iter()
            .map(|stored| Entry::of(stored.row))
            .collect()
    }

    /// Whether the ledger holds nobody.
    ///
    /// # Errors
    ///
    /// When the database cannot be read.
    pub fn is_empty(&self) -> Result<bool, LedgerError> {
        Ok(self.store.read(|tx| {
            tx.count(&self.tables.people, &Filter::all())
                .map_err(LedgerError::from)
        })? == 0)
    }

    /// Takes `key` out of the ledger, and says whether it was there. The counter stays: the slot is not given again.
    ///
    /// # Errors
    ///
    /// When the database cannot be written; it is then as it was.
    pub fn release(&self, key: &str) -> Result<bool, LedgerError> {
        self.store.write(|tx| {
            tx.delete(&self.tables.people, &[Value::from(key)])
                .map_err(LedgerError::from)
        })
    }

    /// Takes in the old file of people, `text`, whole or not at all, in one write: each person with their slot, and a counter
    /// at least one past the highest slot and the file's own `next`. Answers how many people came in.
    ///
    /// # Errors
    ///
    /// [`LedgerError::Corrupt`] naming the line that is not one of the old file's, [`LedgerError::Repeated`] for a key or a slot
    /// named twice, [`LedgerError::NotEmpty`] when the table already holds people; the database is then as it was.
    pub fn import(&self, text: &str) -> Result<usize, LedgerError> {
        let old = parse(text)?;
        // The counter holds the last slot given: one before the next.
        let last = old
            .people
            .iter()
            .map(|person| person.slot)
            .max()
            .map_or(old.next - 1, |highest| highest.max(old.next - 1));
        self.store.write(|tx| {
            let held = tx.count(&self.tables.people, &Filter::all())?;
            if held != 0 {
                return Err(LedgerError::NotEmpty { people: held });
            }
            for person in &old.people {
                tx.insert(&self.tables.people, person)?;
            }
            if last >= 0 {
                // A counter already past the file's stays: a slot released earlier is never given again.
                let before = tx
                    .get(&self.tables.counters, &[Value::from(SLOT)])?
                    .map_or(-1, |stored| stored.row.next);
                tx.put(
                    &self.tables.counters,
                    &Counter {
                        name: SLOT.to_owned(),
                        next: last.max(before),
                    },
                )?;
            }
            Ok(old.people.len())
        })
    }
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
    use super::{Ledger, LedgerError, Range};
    use crate::portal::database;

    fn folder(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("canoa-ledger-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("made");
        dir
    }

    /// A ledger of its own connection to the database at `path`.
    fn ledger(path: &std::path::Path, people: u32) -> Ledger {
        let (_, store) = database::open(path).expect("opened");
        Ledger::new(store, people)
    }

    #[test]
    fn a_person_is_given_the_next_slot_once_and_keeps_it_across_a_restart() {
        let dir = folder("slots");
        let path = dir.join("portal.sqlite3");
        let ledger = ledger(&path, 10);
        let ana = ledger.person("uid:1001", "ana").expect("a slot");
        let person = ledger.person("uid:1002", "person").expect("a slot");
        assert_eq!((ana.slot, person.slot), (0, 1));
        assert_eq!(ledger.person("uid:1001", "ana").expect("same").slot, 0);
        drop(ledger);
        let again = self::ledger(&path, 10);
        assert_eq!(again.person("uid:1002", "person").expect("same").slot, 1);
        assert_eq!(again.person("uid:1003", "carol").expect("next").slot, 2);
        assert_eq!(again.named("person").expect("known").key, "uid:1002");
        assert!(again.named("nobody").is_none());
        assert!(again.holds("uid:1002", 1) && !again.holds("uid:1002", 2));
        std::fs::remove_dir_all(&dir).expect("cleaned");
    }

    #[test]
    fn two_names_for_one_key_are_refused_and_one_name_for_two_keys_gets_a_new_slot() {
        let dir = folder("collide");
        let ledger = ledger(&dir.join("portal.sqlite3"), 10);
        ledger.person("uid:7", "ana").expect("a slot");
        let refused = ledger.person("uid:7", "anita").expect_err("a second name");
        assert!(
            matches!(&refused, LedgerError::Renamed { held, asked, .. } if held == "ana" && asked == "anita"),
            "{refused}"
        );
        assert!(refused.to_string().contains("ana") && refused.to_string().contains("anita"));
        // A refusal gives no slot.
        assert_eq!(ledger.person("uid:9", "other").expect("next").slot, 1);
        // The name recreated under another id is another person: a slot of their own, the old one untouched.
        let again = ledger.person("uid:8", "ana").expect("a new slot");
        assert_eq!(again.slot, 2);
        assert_eq!(ledger.person("uid:7", "ana").expect("kept").slot, 0);
        assert_eq!(ledger.named("ana").expect("the latest").slot, 2);
        std::fs::remove_dir_all(&dir).expect("cleaned");
    }

    #[test]
    fn a_released_slot_is_never_given_again() {
        let dir = folder("released");
        let path = dir.join("portal.sqlite3");
        let ledger = ledger(&path, 5);
        ledger.person("name:a", "a").expect("0");
        ledger.person("name:b", "b").expect("1");
        assert!(ledger.release("name:b").expect("released"));
        assert!(!ledger.release("name:b").expect("already gone"));
        assert_eq!(ledger.person("name:c", "c").expect("next").slot, 2);
        // The released person asks again and is a new person.
        assert_eq!(ledger.person("name:b", "b").expect("new").slot, 3);
        // Nor does a restart hand the number out.
        drop(ledger);
        let again = self::ledger(&path, 5);
        assert!(again.release("name:c").expect("released"));
        assert_eq!(again.person("name:d", "d").expect("next").slot, 4);
        let held: Vec<_> = again
            .list()
            .expect("read")
            .into_iter()
            .map(|entry| (entry.key, entry.slot))
            .collect();
        assert_eq!(
            held,
            [
                ("name:a".to_owned(), 0),
                ("name:b".to_owned(), 3),
                ("name:d".to_owned(), 4)
            ]
        );
        std::fs::remove_dir_all(&dir).expect("cleaned");
    }

    #[test]
    fn a_full_range_refuses_and_gives_nothing() {
        let dir = folder("full");
        let path = dir.join("portal.sqlite3");
        let ledger = ledger(&path, 2);
        ledger.person("name:a", "a").expect("0");
        ledger.person("name:b", "b").expect("1");
        for _ in 0..3 {
            let full = ledger.person("name:c", "c").expect_err("no room");
            assert!(matches!(full, LedgerError::Full { people: 2 }), "{full}");
        }
        // The refusals did not move the counter: a roomier range gives the next slot, not one past the refusals.
        drop(ledger);
        let roomy = self::ledger(&path, 5);
        assert_eq!(roomy.list().expect("read").len(), 2);
        assert_eq!(roomy.person("name:c", "c").expect("next").slot, 2);
        std::fs::remove_dir_all(&dir).expect("cleaned");
    }

    #[test]
    fn two_portals_give_two_people_two_slots() {
        let dir = folder("two");
        let path = dir.join("portal.sqlite3");
        // Two stores on one file: two connections, as two portal processes have.
        let (first, second) = (ledger(&path, 100), ledger(&path, 100));
        let (a, b) = std::thread::scope(|scope| {
            let give = |ledger: &Ledger, tag: &'static str| {
                (0..20)
                    .map(|n| {
                        ledger
                            .person(&format!("name:{tag}{n}"), &format!("{tag}{n}"))
                            .expect("a slot")
                            .slot
                    })
                    .collect::<Vec<_>>()
            };
            let (first, second) = (&first, &second);
            let a = scope.spawn(move || give(first, "a"));
            let b = scope.spawn(move || give(second, "b"));
            (a.join().expect("joined"), b.join().expect("joined"))
        });
        let mut all: Vec<u32> = a.into_iter().chain(b).collect();
        all.sort_unstable();
        assert_eq!(all, (0..40).collect::<Vec<u32>>());
        // The same person asking from both gets one slot.
        let (x, y) = (
            first.person("uid:5", "ana").expect("a slot"),
            second.person("uid:5", "ana").expect("a slot"),
        );
        assert_eq!(x.slot, y.slot);
        std::fs::remove_dir_all(&dir).expect("cleaned");
    }

    /// The child of the test below: a process of its own that gives slots to the people its environment names, and says them.
    #[test]
    fn a_process_that_gives_slots() {
        let Ok(path) = std::env::var("CANOA_LEDGER_CHILD") else {
            return;
        };
        let tag = std::env::var("CANOA_LEDGER_TAG").expect("a tag");
        let ledger = ledger(std::path::Path::new(&path), 100);
        let slots: Vec<String> = (0..15)
            .map(|n| {
                ledger
                    .person(&format!("name:{tag}{n}"), &format!("{tag}{n}"))
                    .expect("a slot")
                    .slot
                    .to_string()
            })
            .collect();
        println!("SLOTS {}", slots.join(" "));
    }

    #[test]
    fn processes_at_once_never_give_one_slot_to_two_people() {
        let dir = folder("processes");
        let path = dir.join("portal.sqlite3");
        // The database exists, with its tables, before the children race to use it.
        drop(ledger(&path, 100));
        let exe = std::env::current_exe().expect("this test's program");
        let children: Vec<_> = ["a", "b", "c"]
            .into_iter()
            .map(|tag| {
                std::process::Command::new(&exe)
                    .args([
                        "--exact",
                        "portal::ledger::tests::a_process_that_gives_slots",
                        "--nocapture",
                    ])
                    .env("CANOA_LEDGER_CHILD", &path)
                    .env("CANOA_LEDGER_TAG", tag)
                    .stdout(std::process::Stdio::piped())
                    .spawn()
                    .expect("started")
            })
            .collect();
        let mut all: Vec<u32> = Vec::new();
        for child in children {
            let output = child.wait_with_output().expect("finished");
            assert!(output.status.success(), "{output:?}");
            let text = String::from_utf8_lossy(&output.stdout);
            let line = text
                .lines()
                .find_map(|line| line.strip_prefix("SLOTS "))
                .unwrap_or_else(|| panic!("no slots said: {text}"));
            all.extend(
                line.split(' ')
                    .map(|slot| slot.parse::<u32>().expect("a slot")),
            );
        }
        all.sort_unstable();
        assert_eq!(all, (0..45).collect::<Vec<u32>>());
        std::fs::remove_dir_all(&dir).expect("cleaned");
    }

    #[test]
    fn the_old_file_comes_in_whole_with_a_counter_past_every_slot() {
        let dir = folder("import");
        let path = dir.join("portal.sqlite3");
        let ledger = ledger(&path, 100);
        assert!(ledger.is_empty().expect("read"));
        let text = "{\"key\":\"uid:1001\",\"name\":\"ana\",\"slot\":0}\n\n{\"key\":\"uid:1002\",\"name\":\"person\",\"slot\":4}\n{\"next\":9}\n";
        assert_eq!(ledger.import(text).expect("imported"), 2);
        let held: Vec<_> = ledger
            .list()
            .expect("read")
            .into_iter()
            .map(|entry| (entry.key, entry.name, entry.slot))
            .collect();
        assert_eq!(
            held,
            [
                ("uid:1001".to_owned(), "ana".to_owned(), 0),
                ("uid:1002".to_owned(), "person".to_owned(), 4)
            ]
        );
        // The file's own counter wins over the highest slot, and the highest over a counter that is lower.
        assert_eq!(ledger.person("uid:1003", "carol").expect("next").slot, 9);
        std::fs::remove_dir_all(&dir).expect("cleaned");
        let other = folder("import-highest");
        let ledger = self::ledger(&other.join("portal.sqlite3"), 100);
        ledger
            .import("{\"key\":\"uid:1\",\"name\":\"ana\",\"slot\":6}\n{\"next\":2}\n")
            .expect("imported");
        assert_eq!(ledger.person("uid:2", "person").expect("next").slot, 7);
        std::fs::remove_dir_all(&other).expect("cleaned");
    }

    #[test]
    fn an_import_that_is_refused_changes_nothing() {
        let dir = folder("refused");
        let path = dir.join("portal.sqlite3");
        let ledger = ledger(&path, 100);
        for (text, expect) in [
            (
                "{\"key\":\"uid:1\",\"name\":\"ana\",\"slot\":0}\nnot json\n",
                "line 2",
            ),
            ("{\"key\":\"uid:1\",\"name\":\"ana\"}\n", "line 1"),
            ("{\"next\":\"many\"}\n", "line 1"),
            (
                "{\"key\":\"uid:1\",\"name\":\"ana\",\"slot\":-1}\n",
                "line 1",
            ),
            (
                "{\"key\":\"uid:1\",\"name\":\"ana\",\"slot\":0}\n{\"key\":\"uid:1\",\"name\":\"ana\",\"slot\":1}\n",
                "uid:1",
            ),
            (
                "{\"key\":\"uid:1\",\"name\":\"ana\",\"slot\":3}\n{\"key\":\"uid:2\",\"name\":\"person\",\"slot\":3}\n",
                "slot 3",
            ),
        ] {
            let error = ledger.import(text).expect_err(text);
            assert!(error.to_string().contains(expect), "{text}: {error}");
            assert!(ledger.is_empty().expect("read"), "{text}");
        }
        // A table that holds people is not imported into, and stays as it was.
        ledger.person("uid:9", "ana").expect("a slot");
        let error = ledger
            .import("{\"key\":\"uid:1\",\"name\":\"person\",\"slot\":0}\n")
            .expect_err("not empty");
        assert!(
            matches!(error, LedgerError::NotEmpty { people: 1 }),
            "{error}"
        );
        assert_eq!(ledger.list().expect("read").len(), 1);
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
