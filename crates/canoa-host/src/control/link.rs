//! The link a request arrives on, for what belongs to one connection and ends with it (a route's unlock).
//!
//! `serve` numbers each link it serves and has the thread that answers a request name the link while it does; a request that comes
//! by any other way (the command line, a test) has none.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "thread-locals and atomics are std's"
)]

use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};

/// Numbers the links this process serves: a number is only ever compared with another of this process.
static NEXT: AtomicU64 = AtomicU64::new(1);

thread_local! {
    /// The link whose request this thread is answering.
    static CURRENT: Cell<Option<u64>> = const { Cell::new(None) };
}

/// A link being served. What its requests unlocked ends when it is dropped.
pub(super) struct Link {
    id: u64,
}

impl Link {
    pub(super) fn open() -> Self {
        Self {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
        }
    }

    pub(super) const fn id(&self) -> u64 {
        self.id
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        crate::network::routes::unlocks::end_link(self.id);
    }
}

/// The thread is answering a request of `link`, until this is dropped.
pub(super) struct Answering {
    before: Option<u64>,
}

pub(super) fn answering(link: u64) -> Answering {
    Answering {
        before: CURRENT.with(|current| current.replace(Some(link))),
    }
}

impl Drop for Answering {
    fn drop(&mut self) {
        CURRENT.with(|current| current.set(self.before));
    }
}

/// The link of the request this thread is answering, when it came on one.
pub(super) fn current() -> Option<u64> {
    CURRENT.with(Cell::get)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thread_names_the_link_it_answers_for_and_no_other_thread_does() {
        assert_eq!(current(), None);
        let first = Link::open();
        let second = Link::open();
        assert_ne!(first.id(), second.id());
        {
            let _answering = answering(first.id());
            assert_eq!(current(), Some(first.id()));
            std::thread::scope(|scope| {
                scope.spawn(|| assert_eq!(current(), None));
            });
        }
        assert_eq!(current(), None, "the request is answered");
    }
}
