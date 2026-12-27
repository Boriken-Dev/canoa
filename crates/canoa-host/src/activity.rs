//! What this host is doing, as the portal asks it: whether anything holds the host up, what, and for how long nothing has.
//!
//! Each thing that runs for a person takes a [`Hold`] of a kind while it does and lets go when it ends: a prompt turn, a terminal, a
//! program the host started, a session left going, a call of a service, a channel open on the host, the keep-awake setting. The host
//! is busy while any hold exists. The ledger is the host's, so a person who disconnects and comes back finds what they left running.
//! A hold carries a kind and, at most, the name of an entry or service, never a prompt, a path or an output.
//!
//! Beside busy and idle it keeps whether the host is used: what the host holds for itself (a daemon, a session kept with no turn,
//! its own connection) makes it busy and is no use of it.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "the ledger is shared by threads: std's locks and clock"
)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use canoa::instance_controller::{Activity, Reason};

/// The kinds of hold the host takes.
pub(crate) mod kind {
    /// A prompt turn runs, or waits for a permission or an answer the person has not given.
    pub(crate) const TURN: &str = "turn";
    /// A terminal's shell runs.
    pub(crate) const TERMINAL: &str = "terminal";
    /// A program the host started has not ended.
    pub(crate) const PROGRAM: &str = "program";
    /// A session that outlives its connection, or a task another agent was handed.
    pub(crate) const SESSION: &str = "session";
    /// A call of a service is under way.
    pub(crate) const SERVICE: &str = "service";
    /// A channel is open on the host.
    pub(crate) const CONNECTION: &str = "connection";
    /// The person's keep-awake setting asks the host to stay.
    pub(crate) const AWAKE: &str = "awake";
}

#[derive(Default)]
struct State {
    /// How many holds of each kind, and under which name.
    held: BTreeMap<&'static str, BTreeMap<Option<String>, u32>>,
    /// When the last hold was let go, or the host's own clock started.
    since: Option<Instant>,
    /// How many holds are a use of the host.
    uses: u32,
    /// When the last use ended, or a caller last asked something.
    used_at: Option<Instant>,
    /// The processes the host started for the person and holds now, by process id.
    persons: Vec<u32>,
}

/// Every hold on this host.
pub(crate) struct ActivityLedger {
    state: Mutex<State>,
    started: Instant,
}

impl core::fmt::Debug for ActivityLedger {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("ActivityLedger").finish_non_exhaustive()
    }
}

impl ActivityLedger {
    /// A ledger with nothing held, idle from now.
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(State::default()),
            started: Instant::now(),
        })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A hold of `kind`, until the returned guard is dropped.
    pub(crate) fn hold(self: &Arc<Self>, kind: &'static str) -> Hold {
        self.take(kind, None, false)
    }

    /// A hold of `kind` for the entry or service `name`.
    pub(crate) fn hold_for(self: &Arc<Self>, kind: &'static str, name: &str) -> Hold {
        self.take(kind, Some(name.to_owned()), false)
    }

    /// A hold of `kind` the host takes for itself: it keeps the host busy and is no use of it.
    pub(crate) fn hold_own(self: &Arc<Self>, kind: &'static str) -> Hold {
        self.take(kind, None, true)
    }

    /// [`ActivityLedger::hold_own`] for the entry or service `name`.
    pub(crate) fn hold_own_for(self: &Arc<Self>, kind: &'static str, name: &str) -> Hold {
        self.take(kind, Some(name.to_owned()), true)
    }

    fn take(self: &Arc<Self>, kind: &'static str, name: Option<String>, own: bool) -> Hold {
        let mut state = self.lock();
        *state
            .held
            .entry(kind)
            .or_default()
            .entry(name.clone())
            .or_insert(0) += 1;
        state.uses += u32::from(!own);
        drop(state);
        Hold {
            ledger: Arc::clone(self),
            kind,
            name,
            own,
            person: None,
        }
    }

    /// Whether `pid` is a process the host started for the person: a terminal's shell, an editor.
    pub(crate) fn is_persons(&self, pid: u32) -> bool {
        self.lock().persons.contains(&pid)
    }

    fn release(&self, kind: &'static str, name: &Option<String>, own: bool, person: Option<u32>) {
        let mut state = self.lock();
        if let Some(at) = person.and_then(|pid| state.persons.iter().position(|one| *one == pid)) {
            state.persons.swap_remove(at);
        }
        if !own {
            state.uses = state.uses.saturating_sub(1);
            // The host runs programs of its own now and then: one ending says nothing about when the host was last used.
            if kind != kind::PROGRAM {
                state.used_at = Some(Instant::now());
            }
        }
        if let Some(names) = state.held.get_mut(kind) {
            if let Some(count) = names.get_mut(name) {
                *count = count.saturating_sub(1);
                if *count == 0 {
                    names.remove(name);
                }
            }
            if names.is_empty() {
                state.held.remove(kind);
            }
        }
        if state.held.is_empty() {
            state.since = Some(Instant::now());
        }
    }

    /// Counts the host as used just now: a caller that asked the host for something that is over in a moment, so the time it has
    /// been idle starts again.
    pub(crate) fn touch(&self) {
        let mut state = self.lock();
        state.used_at = Some(Instant::now());
        if state.held.is_empty() {
            state.since = Some(Instant::now());
        }
    }

    /// What the host is doing now.
    pub(crate) fn activity(&self) -> Activity {
        let state = self.lock();
        if state.held.is_empty() {
            let since = state.since.unwrap_or(self.started);
            let idle = Instant::now().saturating_duration_since(since);
            return Activity::idle(u64::try_from(idle.as_millis()).unwrap_or(u64::MAX));
        }
        let mut reasons = Vec::new();
        for (kind, names) in &state.held {
            let total: u32 = names.values().sum();
            let mut reason = Reason::new(*kind, total);
            let named: Vec<&str> = names.keys().filter_map(|name| name.as_deref()).collect();
            if !named.is_empty() {
                reason.detail = Some(named.join(", "));
            }
            reasons.push(reason);
        }
        Activity::busy(reasons)
    }

    /// How long the host has gone unused; zero while something uses it.
    pub(crate) fn unused_for(&self) -> Duration {
        let state = self.lock();
        if state.uses > 0 {
            return Duration::ZERO;
        }
        Instant::now().saturating_duration_since(state.used_at.unwrap_or(self.started))
    }

    /// How long nothing has held the host; zero while something does.
    pub(crate) fn idle_for(&self) -> Duration {
        Duration::from_millis(self.activity().idle_ms)
    }
}

/// One thing that holds the host up, until it is dropped.
pub(crate) struct Hold {
    ledger: Arc<ActivityLedger>,
    kind: &'static str,
    name: Option<String>,
    own: bool,
    person: Option<u32>,
}

impl Hold {
    /// Says the process `pid` this holds the host for was started for the person, so what it starts is theirs, until the hold
    /// is let go.
    pub(crate) fn for_person(&mut self, pid: u32) {
        if self.person.is_none() {
            self.person = Some(pid);
            self.ledger.lock().persons.push(pid);
        }
    }
}

impl core::fmt::Debug for Hold {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Hold").field("kind", &self.kind).finish()
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        self.ledger
            .release(self.kind, &self.name, self.own, self.person);
    }
}

/// This process's ledger: a host is one process, and what it runs takes holds on it wherever it is started from.
pub(crate) fn ledger() -> &'static Arc<ActivityLedger> {
    static LEDGER: OnceLock<Arc<ActivityLedger>> = OnceLock::new();
    LEDGER.get_or_init(ActivityLedger::new)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_host_is_busy_while_anything_holds_it_and_idle_for_as_long_as_nothing_has() {
        let ledger = ActivityLedger::new();
        assert!(!ledger.activity().busy);
        let terminal = ledger.hold(kind::TERMINAL);
        let turn = ledger.hold_for(kind::TURN, "Claude");
        let again = ledger.hold_for(kind::TURN, "Codex");
        let busy = ledger.activity();
        assert!(busy.busy);
        assert_eq!(busy.idle_ms, 0);
        let find = |what: &str| busy.reasons.iter().find(|reason| reason.kind == what);
        assert_eq!(find("terminal").map(|reason| reason.count), Some(1));
        assert_eq!(
            find("terminal").and_then(|reason| reason.detail.clone()),
            None
        );
        assert_eq!(find("turn").map(|reason| reason.count), Some(2));
        assert_eq!(
            find("turn").and_then(|reason| reason.detail.clone()),
            Some("Claude, Codex".to_owned())
        );
        drop(turn);
        drop(again);
        assert!(ledger.activity().busy, "the terminal still holds it");
        drop(terminal);
        assert!(!ledger.activity().busy);
        std::thread::sleep(Duration::from_millis(30));
        assert!(ledger.idle_for() >= Duration::from_millis(30));
    }

    #[test]
    fn letting_go_of_the_last_hold_starts_the_idle_time_again() {
        let ledger = ActivityLedger::new();
        std::thread::sleep(Duration::from_millis(60));
        assert!(ledger.idle_for() >= Duration::from_millis(60));
        let hold = ledger.hold(kind::PROGRAM);
        assert_eq!(ledger.idle_for(), Duration::ZERO);
        drop(hold);
        assert!(
            ledger.idle_for() < Duration::from_millis(60),
            "it counts from the last release, not from the start"
        );
    }

    #[test]
    fn a_touch_counts_from_now_only_when_nothing_holds_the_host() {
        let ledger = ActivityLedger::new();
        std::thread::sleep(Duration::from_millis(60));
        ledger.touch();
        assert!(ledger.idle_for() < Duration::from_millis(60));
        let hold = ledger.hold(kind::SESSION);
        ledger.touch();
        assert!(ledger.activity().busy);
        drop(hold);
    }

    #[test]
    fn what_the_host_holds_for_itself_keeps_it_busy_and_leaves_it_unused() {
        let ledger = ActivityLedger::new();
        let _awake = ledger.hold_own(kind::AWAKE);
        let kept = ledger.hold_own_for(kind::CONNECTION, "Claude");
        std::thread::sleep(Duration::from_millis(60));
        assert!(ledger.activity().busy);
        assert!(ledger.unused_for() >= Duration::from_millis(60));
        drop(kept);
        assert!(ledger.unused_for() >= Duration::from_millis(60));
        let turn = ledger.hold_for(kind::TURN, "Claude");
        assert_eq!(ledger.unused_for(), Duration::ZERO);
        drop(turn);
        assert!(ledger.unused_for() < Duration::from_millis(60));
        std::thread::sleep(Duration::from_millis(60));
        let program = ledger.hold(kind::PROGRAM);
        assert_eq!(ledger.unused_for(), Duration::ZERO);
        drop(program);
        assert!(
            ledger.unused_for() >= Duration::from_millis(60),
            "a program ending is no use of the host"
        );
    }
}
