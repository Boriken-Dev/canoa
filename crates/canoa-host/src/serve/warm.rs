//! Starts the agent processes `[host.warm]` keeps ahead of a session, when the host begins to serve and again when a connection ends,
//! so that the first session of an entry finds one running as the later ones do.

use alloc::string::String;
use alloc::sync::{Arc, Weak};
use alloc::vec::Vec;
use core::sync::atomic::Ordering;
use core::time::Duration;
use std::sync::PoisonError;
use std::thread;

use super::{Agent, Run, Served, Serving, Shared};
use crate::environments::{self, HERE};
use crate::free_memory::{Computer, Memory};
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
        let watching = self.watch_memory(&entries);
        let started = thread::Builder::new()
            .name("canoa-warm".to_owned())
            .spawn(move || {
                // Under memory pressure at the start, the watcher starts them once there is room.
                if !watching {
                    for served in entries {
                        warm(&hub, &served);
                    }
                }
            });
        if let Err(error) = started {
            tracing::warn!("no processes are started ahead of sessions: {error}");
        }
    }

    /// Starts the thread that stops what is kept ahead while the computer is short of memory, unless `[host.warm]` keeps none or
    /// has no floor. Returns whether the computer is short already, so that the first start waits for the watcher.
    fn watch_memory(&self, entries: &[Arc<Served>]) -> bool {
        let policy = self.shared.warm;
        if policy.ahead == 0 || policy.memory_floor == 0 {
            return false;
        }
        let source: Arc<dyn Memory> = Arc::new(Computer);
        let mut level = Level::new(policy.memory_floor);
        let short = source
            .available_mib()
            .is_some_and(|mib| level.step(mib) == Step::Stop);
        if short {
            self.shared.memory_short.store(true, Ordering::SeqCst);
        }
        let shared = Arc::downgrade(&self.shared);
        // The watcher sleeps between reads and may outlast the host: it holds nothing of an entry or of the host.
        let entries: Vec<Weak<Served>> = entries.iter().map(Arc::downgrade).collect();
        let hub = Arc::downgrade(&self.shared.env_tools);
        let started = thread::Builder::new()
            .name("canoa-warm-memory".to_owned())
            .spawn(move || {
                watch(
                    &*source,
                    level,
                    Duration::from_secs(policy.memory_check),
                    &|| {
                        shared
                            .upgrade()
                            .is_some_and(|shared| !shared.stopped.load(Ordering::SeqCst))
                    },
                    &|step| {
                        let Some(shared) = shared.upgrade() else {
                            return;
                        };
                        match step {
                            Step::Stop => {
                                if !shared.memory_short.swap(true, Ordering::SeqCst) {
                                    tracing::info!(
                                        "the computer is short of memory: the processes kept ahead of sessions are stopped"
                                    );
                                }
                                coqui_acp_harness::drop_all();
                            }
                            Step::Start => {
                                shared.memory_short.store(false, Ordering::SeqCst);
                                tracing::info!(
                                    "the computer has memory again: processes are kept ahead of sessions"
                                );
                                if let Some(hub) = hub.upgrade() {
                                    for served in entries.iter().filter_map(Weak::upgrade) {
                                        warm(&hub, &served);
                                    }
                                }
                            }
                            Step::Wait => {}
                        }
                    },
                );
            });
        match started {
            Ok(_) => short,
            Err(error) => {
                tracing::warn!("memory is not watched for the processes kept ahead: {error}");
                self.shared.memory_short.store(false, Ordering::SeqCst);
                false
            }
        }
    }
}

/// What the memory read says to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    /// Under the floor: stop what is kept ahead (said at every read while under, since a process a session took is replaced).
    Stop,
    /// Back above the floor with room to spare: keep processes ahead again.
    Start,
    /// Nothing to do.
    Wait,
}

/// The floor and whether the computer is under it. It starts again at a quarter above the floor, so that a figure hovering at
/// the floor does not start and stop processes in turn.
#[derive(Clone, Copy, Debug)]
pub(super) struct Level {
    floor: u64,
    short: bool,
}

impl Level {
    pub(super) const fn new(floor: u64) -> Self {
        Self {
            floor,
            short: false,
        }
    }

    pub(super) fn step(&mut self, available_mib: u64) -> Step {
        if available_mib < self.floor {
            self.short = true;
            Step::Stop
        } else if self.short && available_mib >= self.floor.saturating_add(self.floor / 4) {
            self.short = false;
            Step::Start
        } else {
            Step::Wait
        }
    }
}

/// Reads `source` every `every` while `alive` says so, and gives `act` what the level says. A read that gives no figure is skipped.
pub(super) fn watch(
    source: &dyn Memory,
    mut level: Level,
    every: Duration,
    alive: &dyn Fn() -> bool,
    act: &dyn Fn(Step),
) {
    while alive() {
        if let Some(available) = source.available_mib() {
            let step = level.step(available);
            if step != Step::Wait {
                act(step);
            }
        }
        thread::sleep(every);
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
    if shared.memory_short.load(Ordering::SeqCst) {
        return;
    }
    let hub = Arc::clone(&shared.env_tools);
    let agents = Arc::clone(&shared.agents);
    let harness = harness.current();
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
    warm_entry(
        hub,
        &served.name,
        served.environment.as_deref(),
        &harness.current(),
    );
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
                let local = env.as_ref().is_ok_and(|env| env.info().local);
                let program = env.map_or(environments::lookup::Program::Here, |env| {
                    environments::lookup::of_harness(&env, harness.id())
                });
                let placed = Placed {
                    name,
                    program,
                    local,
                };
                Some((placed, spawner))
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
        let registry = kind::registry(None).expect("a registry");
        Harness::new(
            &registry,
            "claude",
            (&Settings::literal(map), &Settings::default()),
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

    struct Figures(std::sync::Mutex<Vec<u64>>);

    impl Memory for Figures {
        fn available_mib(&self) -> Option<u64> {
            let mut figures = self.0.lock().expect("figures");
            (!figures.is_empty()).then(|| figures.remove(0))
        }
    }

    #[test]
    fn memory_under_the_floor_stops_and_a_quarter_above_it_starts_again() {
        let mut level = Level::new(1000);
        let steps: Vec<Step> = [5000, 999, 100, 1100, 1249, 1250, 1250, 10]
            .into_iter()
            .map(|mib| level.step(mib))
            .collect();
        assert_eq!(
            steps,
            [
                Step::Wait,
                Step::Stop,
                Step::Stop,
                Step::Wait,
                Step::Wait,
                Step::Start,
                Step::Wait,
                Step::Stop
            ],
            "stopped at every read under the floor, started once at a quarter above it"
        );
    }

    #[test]
    fn the_watch_acts_on_each_read_until_the_host_is_done() {
        let source = Figures(std::sync::Mutex::new(vec![4000, 500, 600, 3000, 3000]));
        let seen = std::sync::Mutex::new(Vec::new());
        let reads = core::sync::atomic::AtomicUsize::new(0);
        watch(
            &source,
            Level::new(1024),
            Duration::from_millis(1),
            &|| reads.fetch_add(1, Ordering::SeqCst) < 5,
            &|step| seen.lock().expect("seen").push(step),
        );
        assert_eq!(
            *seen.lock().expect("seen"),
            [Step::Stop, Step::Stop, Step::Start]
        );
    }

    #[test]
    fn a_computer_that_gives_no_figure_stops_nothing() {
        let source = Figures(std::sync::Mutex::new(Vec::new()));
        let seen = std::sync::Mutex::new(Vec::new());
        let reads = core::sync::atomic::AtomicUsize::new(0);
        watch(
            &source,
            Level::new(1024),
            Duration::from_millis(1),
            &|| reads.fetch_add(1, Ordering::SeqCst) < 3,
            &|step| seen.lock().expect("seen").push(step),
        );
        assert!(seen.lock().expect("seen").is_empty());
    }
}
