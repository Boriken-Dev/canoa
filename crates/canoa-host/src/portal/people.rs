//! Who a person is to the controller: their key, their slot from the ledger, the ids outside a container that are theirs, and the
//! rest of what a start says about them. A controller that reaches hosts only over sockets has no use for a ledger: the person's own
//! account is their identity, and their slot is their account's id.

use alloc::sync::Arc;
use std::io;

use coqui_db::records::Store;

use canoa::instance_controller::{
    ControllerInfo, IdMap, Limits, LinkKind, LinkSecret, Person, Rights, Start, Storage,
};

use super::ledger::{Ledger, LedgerError, Range};
use super::settings::{IdSource, InstanceSettings, MapMode, RightsMode, StorageMode};
use crate::portal_link::LinkKey;

/// What a start says of the person and of what their instance may have.
#[derive(Debug)]
pub struct People {
    ledger: Option<Ledger>,
    source: IdSource,
    range: Range,
    map: MapMode,
    /// Whether the controller maps ids for each person.
    per_person: bool,
    /// Whether the controller is reached over a link that is proved with a key.
    keyed: bool,
    rights: Rights,
    storage: Storage,
    storage_bytes: Option<u64>,
    limits: Limits,
}

impl People {
    /// What `settings` say of the people of a controller that `info` describes, with the ledger over `store`, the portal's
    /// database, when the controller needs one: it offers no link over sockets.
    ///
    /// # Errors
    ///
    /// A message naming `[instances]`.
    pub fn new(
        settings: &InstanceSettings,
        info: &ControllerInfo,
        store: Arc<Store>,
    ) -> Result<Self, String> {
        let identity = &settings.identity;
        let ledgered = !info.links.contains(&LinkKind::Socket);
        let ledger = ledgered.then(|| Ledger::new(store, identity.people));
        let range = identity.range();
        if ledgered && settings.map != MapMode::Never {
            let read = |path: &str| std::fs::read_to_string(path).unwrap_or_default();
            for overlap in range.overlaps(
                &read("/etc/passwd"),
                &read("/etc/subuid"),
                &read("/etc/subgid"),
            ) {
                tracing::warn!(
                    "the ids {}..{} the portal gives its people overlap the machine's own: {overlap}",
                    range.base,
                    range.end()
                );
            }
        }
        if ledgered && settings.map == MapMode::WhenPossible && !info.maps.per_person {
            tracing::warn!(
                "non-default: {} gives no id range to each person, so people are started with none",
                info.title
            );
        }
        let rights = match settings.rights {
            RightsMode::RootAlias => Rights::RootAlias,
            RightsMode::Sudo => {
                if ledgered {
                    tracing::warn!(
                        "non-default: people have sudo in their instances, which needs more capabilities than root alias"
                    );
                }
                Rights::Sudo
            }
        };
        let mut limits = Limits::default();
        limits.cpu_millis = Some(settings.cpu_millis);
        limits.memory_bytes = Some(settings.memory_bytes);
        limits.pids = Some(settings.pids);
        Ok(Self {
            ledger,
            source: identity.source,
            range,
            map: settings.map,
            per_person: info.maps.per_person,
            keyed: info.links.contains(&LinkKind::Tcp),
            rights,
            storage: match settings.storage {
                StorageMode::Persistent => Storage::Persistent,
                StorageMode::Instance => Storage::Instance,
            },
            storage_bytes: settings.storage_bytes,
            limits,
        })
    }

    /// The start of the instance of `name`, the account of user id `uid`: their key and slot (from the ledger when there is one,
    /// their account id otherwise), the slice of ids outside that is theirs, the storage and limits the settings say and, for a
    /// controller reached over a keyed link, a key made now.
    ///
    /// # Errors
    ///
    /// When the ledger gives no slot, or there is no randomness for a key.
    pub fn start_for(&self, name: &str, uid: u32) -> io::Result<Start> {
        let Some(ledger) = &self.ledger else {
            return Ok(Start::new(Person::new(format!("uid:{uid}"), name, uid)));
        };
        let held = ledger
            .person(&self.key_of(name, uid), name)
            .map_err(|error: LedgerError| io::Error::other(error.to_string()))?;
        let mut person = Person::new(held.key, name, held.slot);
        person.rights = self.rights;
        let mut start = Start::new(person);
        start.id_map = match self.map {
            MapMode::Never => None,
            MapMode::WhenPossible if !self.per_person => None,
            MapMode::Required | MapMode::WhenPossible => {
                Some(IdMap::new(0, self.range.start(held.slot), self.range.size))
            }
        };
        start.storage = self.storage;
        start.storage_bytes = self.storage_bytes;
        start.limits = self.limits;
        if self.keyed {
            start.secret = Some(LinkSecret::new(LinkKey::random()?.to_hex()));
        }
        Ok(start)
    }

    /// The key a person who signed in as `name`, the account of user id `uid`, is known by.
    fn key_of(&self, name: &str, uid: u32) -> String {
        match self.source {
            IdSource::SignIn => format!("uid:{uid}"),
            IdSource::Generated => format!("name:{name}"),
        }
    }

    /// The key and slot of the person `name`, the account of user id `uid`: what an instance and a link made for them are named by,
    /// so that nothing made for another person under the same name is taken for theirs.
    ///
    /// # Errors
    ///
    /// When the ledger gives no slot.
    pub fn identity(&self, name: &str, uid: u32) -> io::Result<(String, u32)> {
        let Some(ledger) = &self.ledger else {
            return Ok((format!("uid:{uid}"), uid));
        };
        ledger
            .person(&self.key_of(name, uid), name)
            .map(|held| (held.key, held.slot))
            .map_err(|error: LedgerError| io::Error::other(error.to_string()))
    }

    /// The key and slot the ledger gave the person last called `name`, for an instance a controller lists by name alone.
    #[must_use]
    pub fn named(&self, name: &str) -> Option<(String, u32)> {
        self.ledger
            .as_ref()?
            .named(name)
            .map(|entry| (entry.key, entry.slot))
    }

    /// Whether an instance a controller lists as `key` in `slot` is a person's the ledger gave that slot. Always so when no ledger is
    /// kept: the person's account is then their identity.
    #[must_use]
    pub fn agrees(&self, key: &str, slot: u32) -> bool {
        self.ledger
            .as_ref()
            .is_none_or(|ledger| ledger.holds(key, slot))
    }

    /// Refuses to start when the people are none and the controller lists `instances`: they were made for people this portal does
    /// not remember, and an empty table would give each of them a new slot, so a new person's storage and ids. The sentence says
    /// what an administrator does: import the old file of people.
    ///
    /// # Errors
    ///
    /// A sentence naming the import, or the database that cannot be read.
    pub fn check_known(&self, instances: usize) -> Result<(), String> {
        let Some(ledger) = &self.ledger else {
            return Ok(());
        };
        if instances == 0 {
            return Ok(());
        }
        match ledger.is_empty() {
            Ok(true) => Err(format!(
                "instances: the controller lists {instances} instance{}, and the portal's database holds no people: if they were made by a portal that kept its people in a file, run `canoa portal people import FILE` (as the portal's account) with that file, once, before the portal starts; their slots are lost otherwise",
                if instances == 1 { "" } else { "s" }
            )),
            Ok(false) => Ok(()),
            Err(error) => Err(format!("instances: {error}")),
        }
    }

    /// Whether a ledger is kept.
    #[must_use]
    pub fn has_ledger(&self) -> bool {
        self.ledger.is_some()
    }
}

#[cfg(test)]
mod tests {
    use canoa::instance_controller::{ControllerInfo, Maps, Rights, Storage};

    use super::*;

    fn info(links: Vec<LinkKind>, per_person: bool) -> ControllerInfo {
        let mut info = ControllerInfo::new("stand-in", vec![Storage::Persistent], links);
        info.maps = {
            let mut maps = Maps::default();
            maps.per_person = per_person;
            maps
        };
        info
    }

    fn settings(tag: &str) -> (InstanceSettings, std::path::PathBuf) {
        let dir = crate::test_isolation::temp_dir()
            .join(format!("canoa-people-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("made");
        (InstanceSettings::default(), dir)
    }

    /// The portal's database in `dir`, as a portal opens it.
    fn store(dir: &std::path::Path) -> Arc<Store> {
        crate::portal::database::open(&dir.join("portal.sqlite3"))
            .expect("opened")
            .1
    }

    #[test]
    fn a_controller_reached_over_sockets_has_no_ledger_and_the_persons_own_id_is_their_slot() {
        let (_, dir) = settings("sockets");
        let people = People::new(
            &InstanceSettings::default(),
            &info(vec![LinkKind::Socket], false),
            store(&dir),
        )
        .expect("people");
        assert!(!people.has_ledger());
        people.check_known(3).expect("nothing to remember");
        std::fs::remove_dir_all(&dir).expect("cleaned");
        let start = people.start_for("alice", 1001).expect("a start");
        assert_eq!(
            (start.person.key.as_str(), start.person.slot),
            ("uid:1001", 1001)
        );
        assert!(start.id_map.is_none());
        assert!(start.secret.is_none());
    }

    #[test]
    fn a_container_controller_gets_the_ledgers_slot_the_slice_of_ids_that_is_theirs_and_a_key_for_each_start()
     {
        let (mut settings, dir) = settings("slice");
        settings.rights = RightsMode::Sudo;
        settings.storage = StorageMode::Instance;
        settings.storage_bytes = Some(1 << 30);
        let people =
            People::new(&settings, &info(vec![LinkKind::Tcp], true), store(&dir)).expect("people");
        assert!(people.has_ledger());
        let alice = people.start_for("alice", 5000).expect("a start");
        let bob = people.start_for("bob", 70_000).expect("a start");
        assert_eq!((alice.person.slot, bob.person.slot), (0, 1));
        assert_eq!(alice.person.key, "uid:5000");
        assert_eq!(alice.person.rights, Rights::Sudo);
        let (a, b) = (alice.id_map.expect("a map"), bob.id_map.expect("a map"));
        assert_eq!(
            (a.inner_start, a.outer_start, a.size),
            (0, 2_200_000_000, 65_536)
        );
        assert_eq!(
            b.outer_start,
            2_200_000_000 + 65_536,
            "slices do not overlap"
        );
        assert_eq!(alice.storage, Storage::Instance);
        assert_eq!(alice.storage_bytes, Some(1 << 30));
        assert_eq!(alice.limits.pids, Some(512));
        assert_eq!(alice.limits.memory_bytes, Some(2 << 30));
        assert_eq!(alice.limits.cpu_millis, Some(2000));
        // Each start has a key of its own, and a second start of one person has another.
        let again = people.start_for("alice", 5000).expect("a start");
        let keys: Vec<_> = [&alice, &bob, &again]
            .iter()
            .map(|start| start.secret.clone().expect("a key").hex)
            .collect();
        assert_eq!(keys[0].len(), 64);
        assert!(keys[0] != keys[1] && keys[0] != keys[2] && keys[1] != keys[2]);
        assert_eq!(again.person.slot, 0, "the same person keeps their slot");
        assert_eq!(people.named("bob"), Some(("uid:70000".to_owned(), 1)));
        std::fs::remove_dir_all(&dir).expect("cleaned");
    }

    #[test]
    fn an_instance_is_a_persons_only_when_the_ledger_gave_that_person_that_slot() {
        let (settings, dir) = settings("agree");
        let people =
            People::new(&settings, &info(vec![LinkKind::Tcp], true), store(&dir)).expect("people");
        people.start_for("alice", 5).expect("slot 0");
        people.start_for("bob", 6).expect("slot 1");
        assert!(people.agrees("uid:5", 0));
        assert!(people.agrees("uid:6", 1));
        // Another person's slot, a slot nobody has and a key nobody was given are not the person's.
        assert!(!people.agrees("uid:5", 1));
        assert!(!people.agrees("uid:5", 7));
        assert!(!people.agrees("uid:99", 0));
        // With no ledger the account is the identity and every instance the controller lists is taken.
        let none = People::new(
            &InstanceSettings::default(),
            &info(vec![LinkKind::Socket], false),
            store(&dir),
        )
        .expect("people");
        assert!(none.agrees("name:anyone", 0));
        std::fs::remove_dir_all(&dir).expect("cleaned");
    }

    #[test]
    fn the_map_setting_decides_whether_a_start_asks_for_ids() {
        let (mut settings, dir) = settings("map");
        let start = |settings: &InstanceSettings, per_person| {
            People::new(
                settings,
                &info(vec![LinkKind::Tcp], per_person),
                store(&dir),
            )
            .expect("people")
            .start_for("alice", 7)
            .expect("a start")
        };
        // Required asks even of a controller that says it cannot: it is the controller that refuses.
        assert!(start(&settings, false).id_map.is_some());
        settings.map = MapMode::WhenPossible;
        assert!(start(&settings, false).id_map.is_none());
        assert!(start(&settings, true).id_map.is_some());
        settings.map = MapMode::Never;
        assert!(start(&settings, true).id_map.is_none());
        std::fs::remove_dir_all(&dir).expect("cleaned");
    }

    #[test]
    fn a_generated_identity_keys_a_person_by_name_whatever_id_the_sign_in_gave() {
        let (mut settings, dir) = settings("generated");
        settings.identity.source = IdSource::Generated;
        let people =
            People::new(&settings, &info(vec![LinkKind::Tcp], true), store(&dir)).expect("people");
        let first = people.start_for("alice", 11).expect("a start");
        let renumbered = people.start_for("alice", 12).expect("a start");
        assert_eq!(first.person.key, "name:alice");
        assert_eq!(first.person.slot, renumbered.person.slot);
        std::fs::remove_dir_all(&dir).expect("cleaned");
    }

    #[test]
    fn a_ledger_that_cannot_give_a_slot_refuses_the_start() {
        let (mut settings, dir) = settings("full");
        settings.identity.people = 1;
        let people =
            People::new(&settings, &info(vec![LinkKind::Tcp], true), store(&dir)).expect("people");
        people.start_for("alice", 1).expect("the only slot");
        let full = people.start_for("bob", 2).expect_err("no room");
        assert!(full.to_string().contains("full"), "{full}");
        // The same person again is not a second slot.
        people.start_for("alice", 1).expect("kept");
        std::fs::remove_dir_all(&dir).expect("cleaned");
    }

    #[test]
    fn an_empty_database_with_running_instances_stops_the_bind_and_names_the_import() {
        let (settings, dir) = settings("empty");
        let people =
            People::new(&settings, &info(vec![LinkKind::Tcp], true), store(&dir)).expect("people");
        // No instance listed: a new portal, nothing to remember.
        people.check_known(0).expect("a new portal starts");
        let why = people
            .check_known(2)
            .expect_err("instances nobody remembers");
        assert!(
            why.contains("canoa portal people import") && why.contains("2 instances"),
            "{why}"
        );
        // Once somebody is known, the listed instances are the adoption's to judge.
        people.start_for("ana", 1).expect("a slot");
        people.check_known(2).expect("known people");
        std::fs::remove_dir_all(&dir).expect("cleaned");
    }
}
