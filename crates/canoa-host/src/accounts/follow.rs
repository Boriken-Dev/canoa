//! Hearing that somebody else changed the login of an account sessions here run on: one thread asks each vault, and ends with the last of
//! those sessions.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "threads are std's"
)]

use std::sync::Weak;
use std::thread;
use std::time::Duration;

use canoa::network::Network;
use canoa_guacara::hold::Known;

use super::Accounts;
use crate::secrets::handle::Handle;

/// How long one question to a vault waits for a change.
const WAIT: Duration = Duration::from_secs(10);
/// How long a vault that did not answer is left alone.
const PAUSE: Duration = Duration::from_secs(30);

/// Follows, in `vault`, the logins that sessions of `accounts` run on.
pub(super) fn start(accounts: Weak<Accounts>, vault: Handle) {
    let network = Network::try_current();
    let entry = vault.entry().to_owned();
    let of = accounts.clone();
    let follow = move || run(&of, &vault);
    let started = thread::Builder::new()
        .name("canoa-logins".to_owned())
        .spawn(move || match network {
            Some(network) => Network::within(network, follow),
            None => follow(),
        });
    if let Err(error) = started {
        tracing::warn!("a login changed by another program is not heard of: {error}");
        if let Some(accounts) = accounts.upgrade() {
            accounts.state().followed.remove(&entry);
        }
    }
}

fn run(accounts: &Weak<Accounts>, vault: &Handle) {
    let mut said = false;
    loop {
        // The accounts are not kept alive while the vault is asked.
        let Some(known) = accounts.upgrade().and_then(|each| each.followed(vault)) else {
            return;
        };
        let items: Vec<Known> = known
            .iter()
            .map(|(_, item, revision)| Known::new(item.as_str(), Some(revision.clone())))
            .collect();
        let news = match vault.watch(&items, WAIT) {
            Ok(news) => news,
            Err(why) => {
                if !said {
                    said = true;
                    tracing::info!(
                        "the vault {} does not say when a login changes: {why}",
                        vault.entry()
                    );
                }
                thread::sleep(PAUSE);
                continue;
            }
        };
        said = false;
        let Some(accounts) = accounts.upgrade() else {
            return;
        };
        let mut unread = false;
        for each in news {
            crate::secrets::vault::changed_elsewhere(vault.entry(), &each.item);
            for (id, ..) in known.iter().filter(|(_, item, _)| *item == each.item) {
                // What is gone or cannot be read now stays news, so it is not asked for again at once.
                unread |= each.gone || !accounts.changed(id);
            }
        }
        drop(accounts);
        if unread {
            thread::sleep(PAUSE);
        }
    }
}
