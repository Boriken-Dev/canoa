//! The installed routes as canoa.cfg has them now. Nothing watches the file: a lookup asks the configuration store for its
//! revision, as the host's notices do, and makes the routes again when it has moved.

use std::sync::{Arc, Mutex, PoisonError};

use canoa::brand::CONFIG_FILE;
use canoa::config_store::ConfigStore;

use super::{STATE, State, state};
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

/// The routes canoa.cfg asks for now; none when this process installed none.
///
/// # Errors
///
/// canoa.cfg has changed and cannot be read, so what it asks for is not known.
pub(super) fn latest() -> Result<Option<Arc<State>>, String> {
    let mut followed = FOLLOWED.lock().unwrap_or_else(PoisonError::into_inner);
    let (Some(followed), Some(current)) = (followed.as_mut(), state()) else {
        return Ok(state());
    };
    // The parser's words may quote a line of the file, so they go to the log alone.
    let unread = |why: String| {
        tracing::warn!("{CONFIG_FILE} has changed and cannot be read: {why}");
        format!(
            "{CONFIG_FILE} has changed and cannot be read (the host's log says why), so the route to use is not known"
        )
    };
    let revision = followed
        .store
        .revision(&crate::reach::host())
        .map_err(|error| unread(error.message().to_owned()))?;
    if followed.seen.as_ref() == Some(&revision) {
        return Ok(Some(current));
    }
    let config = Config::from_store(&*followed.store).map_err(|error| unread(error.to_string()))?;
    let next = Arc::new(State::again(
        &config,
        &current,
        followed.generations.as_ref(),
    ));
    *STATE.write().unwrap_or_else(PoisonError::into_inner) = Some(Arc::clone(&next));
    followed.seen = Some(revision);
    Ok(Some(next))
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
        for (name, route) in &previous.account_names {
            if !config.accounts.contains_key(name) {
                next.account_names.insert(name.clone(), route.clone());
            }
        }
        next.host = Arc::clone(&previous.host);
        next.pinned = Arc::clone(&previous.pinned);
        next.let_go();
        next
    }

    /// Lets go of the leases of routes canoa.cfg now defines otherwise, once nobody uses their network. The host's own stays:
    /// the process's network was made from it.
    fn let_go(&self) {
        let mut pinned = self.pinned.lock().unwrap_or_else(PoisonError::into_inner);
        pinned.retain(|held| {
            Arc::strong_count(&held.network) > 1
                || self.host.get().is_some_and(|host| Arc::ptr_eq(host, held))
                || held.definition == self.definition_text(&held.route)
        });
    }
}
