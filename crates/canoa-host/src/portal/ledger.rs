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
mod tests;
