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
use crate::secrets::settings::{Entry, Settings};

/// How long an entry is waited for.
pub(super) const PATIENCE: Duration = Duration::from_secs(10);

/// A question that was given up on: the entry as it was asked, and the mark whose other half the thread that asks holds, so that it
/// ends with the thread however that ends.
struct Asked(Option<Entry>, Arc<()>);

/// The questions that were given up on and still run, by what is asked and the entry's name: such an entry is not asked the same again
/// until it ends, unless its settings are others by now.
#[derive(Default)]
pub(super) struct Late(Mutex<HashMap<(&'static str, String), Asked>>);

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
            if self.is_late(what, settings, &entry) {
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
                    late.extend(waiting.drain().map(|(name, mark)| {
                        let entry = settings.entries.get(&name).cloned();
                        ((what, name), Asked(entry, mark))
                    }));
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        answered
    }

    /// Whether a question that was given up on still runs for the entry `name` as `settings` have it.
    pub(super) fn is_late(&self, what: &'static str, settings: &Settings, name: &str) -> bool {
        lock(&self.late.0)
            .get(&(what, name.to_owned()))
            .is_some_and(|Asked(entry, mark)| {
                Arc::strong_count(mark) > 1 && entry.as_ref() == settings.entries.get(name)
            })
    }

    /// What is said of an entry of `provider` that [`Self::ask_each`] had no answer from.
    pub(in crate::secrets) fn no_answer(&self, provider: &str) -> String {
        let seconds = self.patience.as_secs();
        if self.catalog().reaches_out(provider) {
            format!(
                "it did not answer within {seconds} seconds: it may be waiting for your answer there"
            )
        } else {
            format!("it did not answer within {seconds} seconds")
        }
    }
}
