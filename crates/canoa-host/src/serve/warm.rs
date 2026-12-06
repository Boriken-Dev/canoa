//! Starts the agent processes `[host.warm]` keeps ahead of a session, when the host begins to serve and again when a connection ends,
//! so that the first session of an entry finds one running as the later ones do.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::time::Duration;
use std::sync::PoisonError;
use std::thread;

use super::{Agent, Run, Served, Serving, Shared};
use crate::environments::{self, HERE};
use crate::kind::{Harness, Placed};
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

/// What `served` keeps ahead, started again once a connection of it has ended, on a thread of its own.
///
/// The pool starts a taken process's replacement through the spawner that started that process; this covers a pool that was
/// never prewarmed, which has no such spawner. The host's own spawner starts what is missing; with every process ready or
/// starting this starts nothing. It looks twice, since a start still waiting to run when the first look counts it as starting
/// is the one that fails afterwards.
pub(super) fn top_up(shared: &Shared, served: &Served) {
    let Run::Agent {
        agent: Agent::Harness(harness),
        offer: None,
        ..
    } = &served.run
    else {
        return;
    };
    let hub = Arc::clone(&shared.env_tools);
    let agents = Arc::clone(&shared.agents);
    let harness = Arc::clone(harness);
    let entry = served.name.clone();
    let environment = served.environment.clone();
    let started = thread::Builder::new()
        .name("canoa-warm-top-up".to_owned())
        .spawn(move || {
            for wait in [Duration::ZERO, LOOK_AGAIN] {
                thread::sleep(wait);
                let stopping = agents
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .stopping;
                if stopping {
                    return;
                }
                warm_entry(&hub, &entry, environment.as_deref(), &harness);
            }
        });
    if let Err(error) = started {
        tracing::warn!("no process is started ahead of sessions: {error}");
    }
}

/// How long after a connection ends the host looks again at what is kept ahead.
const LOOK_AGAIN: Duration = Duration::from_secs(1);

/// What `served` keeps ahead, started.
fn warm(hub: &environments::hub::Hub, served: &Served) {
    let Run::Agent {
        agent: Agent::Harness(harness),
        ..
    } = &served.run
    else {
        return;
    };
    warm_entry(hub, &served.name, served.environment.as_deref(), harness);
}

/// What the entry `entry` keeps ahead, started: `environment` is the one it runs in, when it names one.
fn warm_entry(
    hub: &environments::hub::Hub,
    entry: &str,
    environment: Option<&str>,
    harness: &Harness,
) {
    let name = environment.filter(|name| *name != HERE);
    // A program that is not installed cannot be started, and may be later: the next start of the host or end of a connection
    // looks again.
    if name.is_none() && harness.program_missing() {
        tracing::debug!(
            entry,
            "no process is started ahead: its program is not installed"
        );
        return;
    }
    let Some(folder) = harness.default_folder(name.is_some()) else {
        tracing::debug!(entry, "no folder to start a process ahead in");
        return;
    };
    let placed = match name {
        Some(name) => match hub.environments().get(name).and_then(|env| env.spawner()) {
            Ok(spawner) => {
                let env = hub.environments().get(name);
                let program = env.map_or(environments::lookup::Program::Here, |env| {
                    environments::lookup::of_harness(&env, harness.id())
                });
                Some((Placed { name, program }, spawner))
            }
            Err(why) => {
                tracing::debug!(entry, "no process is started ahead: {why}");
                return;
            }
        },
        None => None,
    };
    let identity = identity_of(entry, harness.id());
    if let Err(error) = harness.prewarm(&folder, &identity, placed) {
        tracing::warn!(entry, "no process is started ahead: {error}");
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Settings;
    use crate::kind;

    fn harness_with(executable: &std::path::Path) -> Harness {
        let mut map = serde_json::Map::new();
        map.insert(
            "executable".to_owned(),
            serde_json::Value::String(executable.to_string_lossy().into_owned()),
        );
        map.insert("warm_ahead".to_owned(), serde_json::json!(1));
        let registry = Arc::new(kind::registry(None).expect("a registry"));
        Harness::new(
            &registry,
            "claude",
            (&Settings::new(map), &Settings::default()),
            false,
            Vec::new(),
            Arc::default(),
        )
        .expect("the claude harness")
    }

    #[test]
    fn an_entry_is_missing_its_program_when_its_executable_is_not_a_file() {
        let here = std::env::current_exe().expect("this test's own file");
        assert!(!harness_with(&here).program_missing());
        let nowhere = here.with_file_name("canoa-no-such-agent-program");
        assert!(harness_with(&nowhere).program_missing());
    }
}
