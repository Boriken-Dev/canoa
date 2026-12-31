//! What a sign-in and a Store job share: a question sealed to its owner, the answer opened, and a watch of the rows.
//! Neither copies the other's. A sign-in does not join the Store's queue.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "channels are std's"
)]

use std::sync::mpsc;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use coqui_acp_api::guatiao::schema::inline_refs;
use coqui_acp_api::{Credentials, LoginAnswer, LoginForm};
use serde_json::Value;

use crate::config::Settings;
use crate::secrets::ask::{Asked, Asker};

fn locked<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The params of the request that puts `form` to the person, sealed to the key `asker` asks, and what opens the answer.
// typed-boundary: free-form the request's params are the secret relay's own message, handed on whole
pub(super) fn form_params(
    asker: &Asker,
    form: &LoginForm,
    session: &str,
    wait: Duration,
) -> Result<(Value, Asked), String> {
    let schema = inline_refs(&form.schema)
        .ok()
        .and_then(|schema| serde_json::to_string(&guatiao_serde::Serializable::from(&schema)).ok())
        .unwrap_or_default();
    asker.ask(session, &form.title, &schema, wait)
}

/// What the person typed, from the application's `result` to the request `asked`: opened, and checked to be bound to it.
// typed-boundary: free-form the application's sealed answer, which the secret relay reads
pub(super) fn open_answer(
    asker: &Asker,
    asked: Asked,
    result: &Value,
) -> Result<LoginAnswer, String> {
    let opened = asker
        .open(asked, result)?
        .ok_or_else(|| "the person gave no answer".to_owned())?;
    let values = Settings::from_json(&opened.plain)?.into_map();
    let mut secrets = Credentials::new();
    for (key, value) in &opened.secrets {
        secrets.insert(key.clone(), value.to_string());
    }
    Ok(LoginAnswer::new(
        coqui_acp_api::guatiao::Value::from(values),
        secrets,
    ))
}

/// Every link that watches, and a row sent to each of them. A link that has gone is dropped.
pub(super) struct Fanout<T> {
    senders: Mutex<Vec<mpsc::Sender<T>>>,
}

impl<T> Default for Fanout<T> {
    fn default() -> Self {
        Self {
            senders: Mutex::new(Vec::new()),
        }
    }
}

impl<T: Clone + Send> Fanout<T> {
    /// A channel that gets each later row.
    pub(super) fn subscribe(&self) -> mpsc::Receiver<T> {
        let (sender, receiver) = mpsc::channel();
        locked(&self.senders).push(sender);
        receiver
    }

    /// Sends `item` to every watcher still there.
    pub(super) fn send(&self, item: &T) {
        locked(&self.senders).retain(|sender| sender.send(item.clone()).is_ok());
    }
}

/// What one link has been sent and has not yet written. The latest row of each id is kept, and the earlier of that id dropped.
pub(super) struct Inbox<T> {
    incoming: Mutex<Option<mpsc::Receiver<T>>>,
}

impl<T> Default for Inbox<T> {
    fn default() -> Self {
        Self {
            incoming: Mutex::new(None),
        }
    }
}

impl<T> Inbox<T> {
    /// Begins to hear `fanout`, once.
    pub(super) fn follow(&self, fanout: &Fanout<T>)
    where
        T: Clone + Send,
    {
        let mut incoming = locked(&self.incoming);
        if incoming.is_none() {
            *incoming = Some(fanout.subscribe());
        }
    }

    /// The rows waiting, the latest of each `key` once, in the order each id was first seen.
    pub(super) fn drain<K: PartialEq>(&self, key: impl Fn(&T) -> K) -> Vec<T> {
        let incoming = locked(&self.incoming);
        let Some(incoming) = incoming.as_ref() else {
            return Vec::new();
        };
        let mut latest = Vec::new();
        while let Ok(item) = incoming.try_recv() {
            let id = key(&item);
            match latest.iter().position(|seen| key(seen) == id) {
                Some(at) => latest[at] = item,
                None => latest.push(item),
            }
        }
        latest
    }
}
