//! What the stand-in providers of the tests saw of the reach they were lent, so a test can say which scope a call site lends.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a test names what it uses from std"
)]

use std::sync::{Mutex, PoisonError};

use canoa::reach::{HostReach, ReachScope};

static SEEN: Mutex<Vec<(&'static str, ReachScope)>> = Mutex::new(Vec::new());

/// Notes the scope of `reach`, which a stand-in was lent for its slot `slot`.
pub(crate) fn note(slot: &'static str, reach: &dyn HostReach) {
    let scope = reach.scope().expect("a reach is live while its call runs");
    SEEN.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push((slot, scope));
}

/// Every scope the stand-ins noted for `slot`.
pub(crate) fn of(slot: &str) -> Vec<ReachScope> {
    SEEN.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .filter(|(noted, _)| *noted == slot)
        .map(|(_, scope)| scope.clone())
        .collect()
}

/// Says that every scope noted for `slot` is the host's own and that there is one at least.
pub(crate) fn assert_host(slot: &str) {
    let seen = of(slot);
    assert!(!seen.is_empty(), "no stand-in noted a reach for {slot}");
    for scope in seen {
        assert_eq!(scope.kind, "host", "{slot}: {scope:?}");
        assert!(scope.name.is_none(), "{slot}: {scope:?}");
        assert_eq!(scope.place, "here", "{slot}: {scope:?}");
    }
}
