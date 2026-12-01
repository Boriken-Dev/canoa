//! An [`InstanceController`] that keeps its instances in memory: the controller of a test, and the second provider that proves
//! nothing above the kind knows what runs the host.

use crate::reach::HostReach;
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use std::sync::{Mutex, MutexGuard, PoisonError};

use coqui_acp_api::guatiao::library::ProviderError;

use super::{
    Activity, ControllerInfo, InstanceController, Link, LinkKind, Listed, RemoveStorage, Start,
    Started, State, Status, StatusOf, Stop, Storage, StorageState, bad_value, not_found,
    unsupported,
};

struct Held {
    key: String,
    name: String,
    state: State,
    storage: Storage,
    activity: Option<Activity>,
}

#[derive(Default)]
struct Inner {
    /// The instances there are, by slot.
    instances: BTreeMap<u32, Held>,
    /// The slots whose persistent storage exists, and whose it is.
    volumes: BTreeMap<u32, String>,
    starts: usize,
    stops: usize,
}

/// Instances held in memory, each reached at a socket folder under `dir`.
pub struct MemoryController {
    dir: String,
    inner: Mutex<Inner>,
}

impl core::fmt::Debug for MemoryController {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("MemoryController").finish_non_exhaustive()
    }
}

impl MemoryController {
    /// A controller whose instances are reached at `DIR/NAME`.
    #[must_use]
    pub fn new(dir: impl Into<String>) -> Self {
        Self {
            dir: dir.into(),
            inner: Mutex::new(Inner::default()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Says what the host of the instance in `slot` reports it is doing, which [`Status::activity`] then carries.
    pub fn report(&self, slot: u32, activity: Option<Activity>) {
        if let Some(held) = self.lock().instances.get_mut(&slot) {
            held.activity = activity;
        }
    }

    /// How many starts and stops were asked of it.
    #[must_use]
    pub fn calls(&self) -> (usize, usize) {
        let inner = self.lock();
        (inner.starts, inner.stops)
    }
}

fn storage_of(inner: &Inner, slot: u32, mode: Storage) -> StorageState {
    let exists = match mode {
        Storage::Persistent => inner.volumes.contains_key(&slot),
        Storage::Instance => inner.instances.contains_key(&slot),
    };
    StorageState::new(mode, exists)
}

fn uid_of(key: &str) -> u32 {
    key.strip_prefix("uid:")
        .and_then(|uid| uid.parse().ok())
        .unwrap_or(0)
}

impl InstanceController for MemoryController {
    fn describe(&self) -> Result<ControllerInfo, ProviderError> {
        Ok(ControllerInfo::new(
            "memory",
            alloc::vec![Storage::Persistent, Storage::Instance],
            alloc::vec![LinkKind::Socket],
        ))
    }

    fn start(&self, request: Start, _reach: &dyn HostReach) -> Result<Started, ProviderError> {
        if request.person.name.is_empty() || request.person.name.contains('/') {
            return Err(bad_value("not a name an instance is made for"));
        }
        if request.id_map.is_some() {
            return Err(unsupported("this controller gives no id map"));
        }
        let mut inner = self.lock();
        inner.starts += 1;
        let person = request.person;
        match inner.instances.get(&person.slot) {
            Some(held) if held.key != person.key => {
                return Err(bad_value("the slot belongs to another person"));
            }
            Some(_) => {}
            None => {
                if request.storage == Storage::Persistent {
                    inner.volumes.insert(person.slot, person.key.clone());
                }
                inner.instances.insert(
                    person.slot,
                    Held {
                        key: person.key.clone(),
                        name: person.name.clone(),
                        state: State::Running,
                        storage: request.storage,
                        activity: None,
                    },
                );
            }
        }
        Ok(Started::at(Link::Socket {
            dir: alloc::format!("{}/{}", self.dir, person.name),
            maker_uid: uid_of(&person.key),
        }))
    }

    fn stop(&self, request: Stop, _reach: &dyn HostReach) -> Result<(), ProviderError> {
        let mut inner = self.lock();
        inner.stops += 1;
        if inner
            .instances
            .get(&request.slot)
            .is_some_and(|held| held.key == request.person_key)
        {
            inner.instances.remove(&request.slot);
        }
        Ok(())
    }

    fn status(&self, request: StatusOf, _reach: &dyn HostReach) -> Result<Status, ProviderError> {
        let inner = self.lock();
        let Some(held) = inner
            .instances
            .get(&request.slot)
            .filter(|held| held.key == request.person_key)
        else {
            return Ok(Status::of(State::Absent));
        };
        let mut status = Status::of(held.state);
        status.link = Some(Link::Socket {
            dir: alloc::format!("{}/{}", self.dir, held.name),
            maker_uid: uid_of(&request.person_key),
        });
        status.activity.clone_from(&held.activity);
        status.storage = Some(storage_of(&inner, request.slot, held.storage));
        Ok(status)
    }

    fn list(&self, _reach: &dyn HostReach) -> Result<Vec<Listed>, ProviderError> {
        let inner = self.lock();
        Ok(inner
            .instances
            .iter()
            .map(|(slot, held)| {
                Listed::new(
                    &held.key,
                    &held.name,
                    *slot,
                    held.state,
                    storage_of(&inner, *slot, held.storage),
                )
            })
            .collect())
    }

    fn remove_storage(
        &self,
        request: RemoveStorage,
        _reach: &dyn HostReach,
    ) -> Result<(), ProviderError> {
        let mut inner = self.lock();
        if inner.instances.contains_key(&request.slot) {
            return Err(bad_value("an instance runs on this storage"));
        }
        match inner.volumes.get(&request.slot) {
            Some(owner) if *owner == request.person_key => {
                inner.volumes.remove(&request.slot);
                Ok(())
            }
            _ => Err(not_found("no storage of this person")),
        }
    }
}
