//! What the session services report as waiting for the person ([`ServiceHost::waiting`](canoa::session_service::ServiceHost::waiting)),
//! gathered so that a session's turn is one notice: it is sent when the turn ends, or once the session has reported nothing more for
//! a while. The notice says who has something and how many things, and nothing of what they hold. A session this host sees
//! no turns of is told again each time its reports have been quiet.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "threads and locks are std's"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use canoa::notifier::SessionRef;
use canoa::session_service::Waiting;

use super::hub::{Delivered, Hub, Occurrence};

/// How many sessions' titles are kept for a notice that names one.
const TITLES: usize = 1024;

/// What is gathered for one event of one session.
#[derive(Debug, Default)]
struct Held {
    agent: Option<String>,
    /// Each thing not yet told, by the service's id, with what brings it up on the web page.
    items: Vec<(String, Option<String>)>,
    /// Whether this turn's notice has gone.
    told: bool,
    /// Which wait is the latest: an earlier one sends nothing.
    armed: u64,
}

/// What the hub gathers, by event and session.
#[derive(Debug, Default)]
pub(super) struct Gathering {
    held: BTreeMap<(String, String), Held>,
    titles: BTreeMap<String, String>,
    /// The sessions a turn of which this host saw begin: the others (an agent outside it) have no turn to tell one notice by.
    turns: BTreeSet<String>,
    waits: u64,
}

impl Hub {
    fn gathering(&self) -> MutexGuard<'_, Gathering> {
        self.gathering
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Gathers `waiting`; the notice of its session goes `quiet_ms` after the latest one, or when the turn ends.
    pub(crate) fn waiting(self: &Arc<Self>, waiting: &Waiting) {
        let key = (waiting.event.clone(), waiting.session.clone());
        let armed = {
            let mut gathering = self.gathering();
            gathering.waits += 1;
            let armed = gathering.waits;
            let held = gathering.held.entry(key.clone()).or_default();
            if held.told {
                return;
            }
            if waiting.agent.is_some() {
                held.agent.clone_from(&waiting.agent);
            }
            if !held.items.iter().any(|(item, _)| *item == waiting.item) {
                held.items
                    .push((waiting.item.clone(), waiting.open.clone()));
            }
            held.armed = armed;
            armed
        };
        let hub = Arc::clone(self);
        let wait = Duration::from_millis(waiting.quiet_ms);
        let spawned = std::thread::Builder::new()
            .name("canoa-notice-wait".to_owned())
            .spawn(move || {
                std::thread::sleep(wait);
                // The hub's thread is the caller's to drop: nothing here waits on a notifier.
                drop(hub.settle(&key, Some(armed)));
            });
        if let Err(why) = spawned {
            tracing::warn!(
                "a notice could not wait for more, so it waits for the turn's end: {why}"
            );
        }
    }

    /// Takes `item` out of what is gathered for `event`: it no longer waits for the person.
    pub(crate) fn waiting_over(&self, event: &str, item: &str) {
        for ((of, _), held) in &mut self.gathering().held {
            if of == event {
                held.items.retain(|(each, _)| each != item);
            }
        }
    }

    /// The agent calls the session `session` `title`.
    pub(crate) fn titled(&self, session: &str, title: &str) {
        let mut gathering = self.gathering();
        if gathering.titles.len() >= TITLES && !gathering.titles.contains_key(session) {
            gathering.titles.pop_first();
        }
        gathering
            .titles
            .insert(session.to_owned(), title.to_owned());
    }

    /// A turn of `session` began: what it reports is told anew.
    pub(crate) fn turn_began(&self, session: &str) {
        let mut gathering = self.gathering();
        if gathering.turns.len() >= TITLES && !gathering.turns.contains(session) {
            gathering.turns.pop_first();
        }
        gathering.turns.insert(session.to_owned());
        for ((_, of), held) in &mut gathering.held {
            if of == session {
                held.told = false;
            }
        }
    }

    /// The turn of `session` ended: what it gathered and has not told goes now.
    pub(crate) fn turn_over(self: &Arc<Self>, session: &str) -> Vec<JoinHandle<Vec<Delivered>>> {
        let keys: Vec<(String, String)> = self
            .gathering()
            .held
            .keys()
            .filter(|(_, of)| of == session)
            .cloned()
            .collect();
        let sending = keys
            .iter()
            .filter_map(|key| self.settle(key, None))
            .collect();
        let mut gathering = self.gathering();
        for key in &keys {
            gathering.held.remove(key);
        }
        sending
    }

    /// Sends the notice of what `key` gathered, when there is something, unless `armed` names a wait a later one replaced. A session
    /// the person is looking at is not told of, and what it gathered has been seen.
    fn settle(
        self: &Arc<Self>,
        key: &(String, String),
        armed: Option<u64>,
    ) -> Option<JoinHandle<Vec<Delivered>>> {
        let mut gathering = self.gathering();
        let title = gathering.titles.get(&key.1).cloned();
        let held = gathering.held.get_mut(key)?;
        if held.told || held.items.is_empty() || armed.is_some_and(|armed| armed != held.armed) {
            return None;
        }
        let items = core::mem::take(&mut held.items);
        let mut session = SessionRef::new(key.1.clone());
        session.title = title;
        session.agent.clone_from(&held.agent);
        let sending = self.fire(
            &key.0,
            Occurrence {
                session: Some(session),
                figure: Some(items.len().to_string()),
                open: items.into_iter().find_map(|(_, open)| open),
                ..Occurrence::default()
            },
        );
        held.told = sending.is_some();
        if !gathering.turns.contains(&key.1) {
            gathering.held.remove(key);
        }
        sending
    }
}
