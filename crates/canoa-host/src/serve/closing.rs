//! The connections that have not proven themselves, or that nothing tells of a stop: the stop closes them, so that none is
//! waited for.

use alloc::collections::BTreeMap;
use alloc::sync::{Arc, Weak};
use std::sync::{Mutex, PoisonError};

use coqui_transport::Channel;

/// The channels a stop closes.
#[derive(Default)]
pub(super) struct Closing {
    held: Mutex<Held>,
}

#[derive(Default)]
struct Held {
    closed: bool,
    next: u64,
    channels: BTreeMap<u64, Weak<dyn Channel>>,
}

/// A channel the stop closes, for as long as this is held.
pub(super) struct Open {
    closing: Arc<Closing>,
    key: u64,
}

impl Closing {
    /// Has `channel` closed by the stop; at once when the stop has passed.
    pub(super) fn add(self: &Arc<Self>, channel: Arc<dyn Channel>) -> Open {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        held.next += 1;
        let key = held.next;
        if held.closed {
            drop(held);
            channel.close();
        } else {
            held.channels.insert(key, Arc::downgrade(&channel));
        }
        Open {
            closing: Arc::clone(self),
            key,
        }
    }

    /// Closes every channel held, and every one added from here on.
    pub(super) fn close(&self) {
        let channels = {
            let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
            held.closed = true;
            core::mem::take(&mut held.channels)
        };
        // With the lock let go: a close may wait for the channel's own thread.
        for channel in channels
            .into_values()
            .filter_map(|channel| channel.upgrade())
        {
            channel.close();
        }
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        self.closing
            .held
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .channels
            .remove(&self.key);
    }
}
