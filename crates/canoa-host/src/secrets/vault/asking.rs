//! Asking every entry at once for something the page shows, each for no longer than [`PATIENCE`]: a vault on another machine that
//! does not answer holds up neither the others nor the page.

use core::time::Duration;
use std::collections::HashMap;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread::Builder;
use std::time::Instant;

use canoa::network::Network;

use super::{Vault, lock};
use crate::secrets::settings::Settings;

/// How long an entry is waited for.
pub(super) const PATIENCE: Duration = Duration::from_secs(10);

/// The questions that were given up on and still run, by what is asked and the entry it is asked of: such an entry is not asked the
/// same again until it ends. The thread that asks holds the other half of the mark, so it ends with it however that ends.
#[derive(Default)]
pub(super) struct Late(Mutex<HashMap<(&'static str, String), Arc<()>>>);

impl Vault {
    /// What `ask` says of each of `entries`, in no order. An entry that has not answered in time is not among them.
    pub(super) fn ask_each<T: Send + 'static>(
        self: &Arc<Self>,
        what: &'static str,
        settings: &Arc<Settings>,
        entries: Vec<String>,
        ask: fn(&Self, &Settings, &str) -> T,
    ) -> HashMap<String, T> {
        let (sender, answers) = mpsc::channel();
        // One that is still opening is not waited for here: only an entry that needs it waits, within its own time. It may be
        // opening behind a locked entry of these.
        let network = Network::try_current();
        let mut waiting: HashMap<String, Arc<()>> = HashMap::new();
        for entry in entries {
            if self.is_late(what, &entry) {
                continue;
            }
            let mark = Arc::new(());
            let (vault, settings, network) =
                (Arc::clone(self), Arc::clone(settings), network.clone());
            let (sender, name, held) = (sender.clone(), entry.clone(), Arc::clone(&mark));
            let started = Builder::new()
                .name("canoa-vault".to_owned())
                .spawn(move || {
                    let asked = || ask(&vault, &settings, &name);
                    let answer = match network {
                        Some(network) => Network::within(network, asked),
                        None => asked(),
                    };
                    drop(held);
                    let _ = sender.send((name, answer));
                });
            match started {
                Ok(_) => {
                    waiting.insert(entry, mark);
                }
                Err(error) => tracing::warn!(entry, "an entry could not be asked: {error}"),
            }
        }
        drop(sender);
        let until = Instant::now() + self.patience;
        let mut answered = HashMap::new();
        while !waiting.is_empty() {
            match answers.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok((entry, answer)) => {
                    waiting.remove(&entry);
                    answered.insert(entry, answer);
                }
                Err(RecvTimeoutError::Timeout) => {
                    let mut late = lock(&self.late.0);
                    late.extend(waiting.drain().map(|(entry, mark)| ((what, entry), mark)));
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        answered
    }

    /// Whether a question that was given up on still runs.
    pub(super) fn is_late(&self, what: &'static str, entry: &str) -> bool {
        lock(&self.late.0)
            .get(&(what, entry.to_owned()))
            .is_some_and(|mark| Arc::strong_count(mark) > 1)
    }

    /// What is said of an entry that [`Self::ask_each`] had no answer from.
    pub(super) fn no_answer(&self) -> String {
        format!(
            "it did not answer within {} seconds",
            self.patience.as_secs()
        )
    }
}
