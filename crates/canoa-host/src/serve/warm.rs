//! Starts the agent processes `[host.warm]` keeps ahead of a session, when the host begins to serve, so that the first session of
//! an entry finds one running as the later ones do.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use std::thread;

use super::{Agent, Run, Served, Serving};
use crate::environments::{self, HERE};
use crate::profile::hosted;
use crate::profile::{Session, Who};

impl Serving {
    /// Starts, on a thread of its own, what each harness entry that keeps processes ahead (`[host.warm] ahead` above 0) runs a
    /// connection on: in its folder (see [`crate::kind::Harness::default_folder`]) and, for an entry that runs in an environment,
    /// through that environment's spawner. An entry with profiles, whose connections start with the profile's own environment, is
    /// left to start its processes with its first session, and so is one whose folder is not known.
    pub(super) fn start_warm(&self) {
        let entries: Vec<Arc<Served>> = self
            .listeners
            .iter()
            .map(|(served, _)| Arc::clone(served))
            .chain(self.local_only.iter().map(Arc::clone))
            .filter(|served| {
                matches!(
                    &served.run,
                    Run::Agent {
                        agent: Agent::Harness(_),
                        offer: None,
                        ..
                    }
                )
            })
            .collect();
        if entries.is_empty() {
            return;
        }
        let hub = Arc::clone(&self.shared.env_tools);
        let started = thread::Builder::new()
            .name("canoa-warm".to_owned())
            .spawn(move || {
                for served in entries {
                    warm(&hub, &served);
                }
            });
        if let Err(error) = started {
            tracing::warn!("no processes are started ahead of sessions: {error}");
        }
    }
}

/// What `served` keeps ahead, started.
fn warm(hub: &environments::hub::Hub, served: &Served) {
    let Run::Agent {
        agent: Agent::Harness(harness),
        ..
    } = &served.run
    else {
        return;
    };
    let name = served.environment.as_deref().filter(|name| *name != HERE);
    let Some(folder) = harness.default_folder(name.is_some()) else {
        tracing::debug!(entry = served.name, "no folder to start a process ahead in");
        return;
    };
    let placed = match name {
        Some(name) => match hub.environments().get(name).and_then(|env| env.spawner()) {
            Ok(spawner) => Some((name, spawner)),
            Err(why) => {
                tracing::debug!(entry = served.name, "no process is started ahead: {why}");
                return;
            }
        },
        None => None,
    };
    let identity = identity_of(&served.name, harness.id());
    if let Err(error) = harness.prewarm(&folder, &identity, placed) {
        tracing::warn!(entry = served.name, "no process is started ahead: {error}");
    }
}

/// The variables a connection of the entry gives its program to say who the session is, when it runs on no account, profile or
/// role.
fn identity_of(entry: &str, provider: &str) -> Vec<(String, String)> {
    let version = hosted::harness_version(Some(provider));
    let who = Who {
        harness: hosted::harness_identity(Some(provider), entry),
        version: version.as_deref(),
        ..Who::default()
    };
    Session::new(who, Vec::new(), &|name| std::env::var(name).ok())
        .identity()
        .to_vec()
}
