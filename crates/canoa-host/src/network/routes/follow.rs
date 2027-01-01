//! The installed routes as canoa.cfg has them now. Nothing watches the file: a lookup asks the configuration store for its
//! revision, as the host's notices do, and makes the routes again when it has moved.

use std::sync::{Arc, Mutex, PoisonError, RwLock};

use canoa::brand::CONFIG_FILE;
use canoa::config_store::ConfigStore;

use super::{Held, Pin, STATE, State};
use crate::config::Config;
use crate::generation::Generations;

/// Where the installed routes are read again from.
struct Followed {
    store: Arc<dyn ConfigStore>,
    /// Whose libraries offer route providers besides the configuration's; none in a command that runs no host.
    generations: Option<Arc<Generations>>,
    /// The revision the installed routes were made of; none until a lookup has read the store.
    seen: Option<String>,
}

/// Process-wide, as the routes it reads again are.
static FOLLOWED: Mutex<Option<Followed>> = Mutex::new(None);

/// Makes the installed routes follow `store`, or, with none, leaves them as they were installed.
pub(super) fn follow(store: Option<Arc<dyn ConfigStore>>, generations: Option<Arc<Generations>>) {
    *FOLLOWED.lock().unwrap_or_else(PoisonError::into_inner) = store.map(|store| Followed {
        store,
        generations,
        seen: None,
    });
}

/// The routes canoa.cfg asks for now; none when this process installed none. The file is read and the routes are made with no lock
/// held: a slow disk, a provider that is asked or a lease that ends slowly holds up nobody else's lookup.
///
/// # Errors
///
/// canoa.cfg has changed and cannot be read, so what it asks for is not known.
pub(super) fn latest() -> Result<Option<Arc<State>>, String> {
    latest_in(&FOLLOWED, &STATE)
}

/// [`latest`] over the two that keep the routes, which a test makes its own.
fn latest_in(
    followed: &Mutex<Option<Followed>>,
    in_force: &RwLock<Option<Arc<State>>>,
) -> Result<Option<Arc<State>>, String> {
    // The reason goes to the log alone: the words here are for whoever asked, who may be a client.
    let unread = |why: String| {
        tracing::warn!("{CONFIG_FILE} has changed and cannot be read: {why}");
        format!(
            "{CONFIG_FILE} has changed and cannot be read (the host's log says why), so the route to use is not known"
        )
    };
    loop {
        let (store, generations, seen, current) = {
            let followed = followed.lock().unwrap_or_else(PoisonError::into_inner);
            let current = in_force
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            let (Some(followed), Some(current)) = (followed.as_ref(), current.clone()) else {
                return Ok(current);
            };
            (
                Arc::clone(&followed.store),
                followed.generations.clone(),
                followed.seen.clone(),
                current,
            )
        };
        let revision = store
            .revision(&crate::reach::host())
            .map_err(|error| unread(error.message().to_owned()))?;
        if seen.as_ref() == Some(&revision) {
            return Ok(Some(current));
        }
        let (config, revision) =
            Config::read_store(&*store).map_err(|error| unread(error.to_string()))?;
        let next = Arc::new(State::again(&config, &current, generations.as_ref()));
        if publish((followed, in_force), &store, (&current, &next), revision) {
            next.let_go();
            return Ok(Some(next));
        }
        // Another lookup read the file meanwhile, or the host's routes were installed anew: what is there now is the answer.
    }
}

/// Makes `next`, of `revision` of `store`, the routes in force, if `current` still is.
fn publish(
    (followed, in_force): (&Mutex<Option<Followed>>, &RwLock<Option<Arc<State>>>),
    store: &Arc<dyn ConfigStore>,
    (current, next): (&Arc<State>, &Arc<State>),
    revision: String,
) -> bool {
    let mut followed = followed.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(followed) = followed
        .as_mut()
        .filter(|followed| Arc::ptr_eq(&followed.store, store))
    else {
        return false;
    };
    let mut state = in_force.write().unwrap_or_else(PoisonError::into_inner);
    if !state
        .as_ref()
        .is_some_and(|state| Arc::ptr_eq(state, current))
    {
        return false;
    }
    *state = Some(Arc::clone(next));
    followed.seen = Some(revision);
    true
}

impl State {
    /// `config`'s routes after `previous`'s. Three things stay: the host's own route, which the process started with; the route
    /// of an account canoa.cfg no longer has, for the work still on it; and a lease somebody still uses.
    fn again(config: &Config, previous: &Self, generations: Option<&Arc<Generations>>) -> Self {
        let mut next = match generations {
            Some(generations) => Self::following(config, Arc::clone(generations)),
            None => Self::of(config),
        };
        next.default.clone_from(&previous.default);
        next.standalone = previous.standalone;
        for (id, route) in &previous.accounts {
            if !next.names_of_ids.contains_key(id) {
                next.accounts.insert(id.clone(), route.clone());
            }
        }
        next.host = Arc::clone(&previous.host);
        next.startup = Arc::clone(&previous.startup);
        next.pinned = Arc::clone(&previous.pinned);
        next
    }

    /// Lets go of the leases of routes canoa.cfg now defines otherwise, once nobody uses their network. The host's own stays:
    /// the process's network was made from it.
    pub(super) fn let_go(&self) {
        let pinned = || self.pinned.lock().unwrap_or_else(PoisonError::into_inner);
        let now: Vec<Pin> = pinned().clone();
        let stale: Vec<Arc<Held>> = now
            .into_iter()
            .filter(|pin| {
                let held = &pin.held;
                self.host.get().is_none_or(|host| !Arc::ptr_eq(host, held))
                    && (held.definition != self.definition_text(&held.route)
                        || !pin.by_host
                            && !pin.accounts.iter().any(|id| {
                                self.accounts.get(id).is_some_and(|route| {
                                    held.definition == self.definition_text(route)
                                })
                            }))
            })
            .map(|pin| pin.held)
            .collect();
        pinned().retain(|pin| {
            Arc::strong_count(&pin.held.network) > 1
                || !stale.iter().any(|each| Arc::ptr_eq(each, &pin.held))
        });
        // The last hold on a lease let go is `stale`'s, which ends it here: that may take a moment, and nobody waits for it.
        drop(stale);
    }
}

#[cfg(test)]
#[path = "follow_tests.rs"]
mod follow_tests;
