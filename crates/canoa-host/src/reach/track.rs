//! What a reach hands out, held to the call: each handle counts against `max_handles`, answers `unavailable` once the call ended, and
//! a program or terminal still running then is killed with its tree.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "atomics and locks are std's"
)]

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use agentic_host::model::{Delivery, FileStat, TerminalExit, TimeModel};
use agentic_host::unavailable;
use canoa::environment::files::{self, word};
use canoa::environment::{File, Process, Terminal};
use coqui_acp_api::guatiao::library::{Object, ProviderError};

/// What the handles of one reach share.
pub(super) struct Shared {
    alive: AtomicBool,
    open: AtomicUsize,
    /// `0` is no limit.
    max: usize,
    /// What is ended with the call.
    ending: Mutex<Vec<Arc<dyn Ends>>>,
}

/// Something that ends with the call.
pub(super) trait Ends: Send + Sync {
    fn end(&self);
    /// Whether it has ended already, so it need not be kept.
    fn over(&self) -> bool;
}

/// One place of a reach's `max_handles`, given back when dropped.
pub(super) struct Slot(Arc<Shared>);

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.open.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Shared {
    pub(super) fn new(max: usize) -> Self {
        Self {
            alive: AtomicBool::new(true),
            open: AtomicUsize::new(0),
            max,
            ending: Mutex::new(Vec::new()),
        }
    }

    /// Refuses once the call has ended.
    pub(super) fn live(&self) -> Result<(), ProviderError> {
        if self.alive.load(Ordering::SeqCst) {
            Ok(())
        } else {
            Err(unavailable("the call that lent this has ended"))
        }
    }

    /// A place for one more handle, or a refusal naming the setting.
    pub(super) fn acquire(self: &Arc<Self>) -> Result<Slot, ProviderError> {
        let now = self.open.fetch_add(1, Ordering::SeqCst) + 1;
        let slot = Slot(Arc::clone(self));
        if self.max != 0 && now > self.max {
            // Dropping the slot gives the place back.
            return Err(files::failure(
                word::INVALID,
                &format!(
                    "this call holds as many open handles as [host.reach] max_handles allows ({})",
                    self.max
                ),
            ));
        }
        Ok(slot)
    }

    /// Keeps `thing` to end with the call.
    pub(super) fn keep(&self, thing: Arc<dyn Ends>) {
        let mut ending = self.ending.lock().unwrap_or_else(PoisonError::into_inner);
        ending.retain(|each| !each.over());
        ending.push(thing);
    }

    /// The call is over: nothing it lent answers any more, and what still runs ends.
    pub(super) fn end(&self) {
        self.alive.store(false, Ordering::SeqCst);
        let ending =
            core::mem::take(&mut *self.ending.lock().unwrap_or_else(PoisonError::into_inner));
        for thing in ending {
            thing.end();
        }
    }
}

/// A program the environment started.
struct ProcessCore {
    inner: Object<dyn Process>,
    ended: AtomicBool,
}

impl Ends for ProcessCore {
    fn end(&self) {
        if !self.ended.swap(true, Ordering::SeqCst) {
            let _ = self.inner.kill();
        }
    }

    fn over(&self) -> bool {
        if self.ended.load(Ordering::SeqCst) {
            return true;
        }
        if matches!(self.inner.wait(0), Ok(Some(_))) {
            self.ended.store(true, Ordering::SeqCst);
            return true;
        }
        false
    }
}

struct ProcessHandle {
    core: Arc<ProcessCore>,
    shared: Arc<Shared>,
    _slot: Slot,
}

pub(super) fn process(
    shared: &Arc<Shared>,
    inner: Object<dyn Process>,
    slot: Slot,
) -> Object<dyn Process> {
    let core = Arc::new(ProcessCore {
        inner,
        ended: AtomicBool::new(false),
    });
    shared.keep(Arc::clone(&core) as Arc<dyn Ends>);
    ProcessHandle {
        core,
        shared: Arc::clone(shared),
        _slot: slot,
    }
    .into_object()
}

impl Process for ProcessHandle {
    /// What the one this passes its calls to answers: no slot here works without it.
    fn has_slot(&self, slot: canoa::environment::exec::ProcessSlot) -> bool {
        self.core.inner.has_slot(slot)
    }

    fn read(&self, stream: u8, dst: &mut [u8], wait_ms: u64) -> Result<i64, ProviderError> {
        self.shared.live()?;
        self.core.inner.read(stream, dst, wait_ms)
    }

    fn write(&self, data: &[u8]) -> Result<u64, ProviderError> {
        self.shared.live()?;
        self.core.inner.write(data)
    }

    fn close_input(&self) -> Result<(), ProviderError> {
        self.shared.live()?;
        self.core.inner.close_input()
    }

    fn wait(&self, wait_ms: u64) -> Result<Option<TerminalExit>, ProviderError> {
        self.shared.live()?;
        self.core.inner.wait(wait_ms)
    }

    fn kill(&self) -> Result<TerminalExit, ProviderError> {
        self.shared.live()?;
        self.core.inner.kill()
    }

    fn pid(&self) -> Result<Option<u64>, ProviderError> {
        self.shared.live()?;
        self.core.inner.pid()
    }

    fn signal(&self, name: &str) -> Result<Delivery, ProviderError> {
        self.shared.live()?;
        self.core.inner.signal(name)
    }
}

/// A terminal the environment opened.
struct TerminalCore {
    inner: Object<dyn Terminal>,
    ended: AtomicBool,
}

impl Ends for TerminalCore {
    fn end(&self) {
        if !self.ended.swap(true, Ordering::SeqCst) {
            let _ = self.inner.kill();
        }
    }

    fn over(&self) -> bool {
        self.ended.load(Ordering::SeqCst) || self.inner.exit().is_ok_and(|exit| exit.is_some())
    }
}

struct TerminalHandle {
    core: Arc<TerminalCore>,
    shared: Arc<Shared>,
    _slot: Slot,
}

pub(super) fn terminal(
    shared: &Arc<Shared>,
    inner: Object<dyn Terminal>,
    slot: Slot,
) -> Object<dyn Terminal> {
    let core = Arc::new(TerminalCore {
        inner,
        ended: AtomicBool::new(false),
    });
    shared.keep(Arc::clone(&core) as Arc<dyn Ends>);
    TerminalHandle {
        core,
        shared: Arc::clone(shared),
        _slot: slot,
    }
    .into_object()
}

impl Terminal for TerminalHandle {
    /// What the one this passes its calls to answers: no slot here works without it.
    fn has_slot(&self, slot: canoa::environment::terminal::TerminalSlot) -> bool {
        self.core.inner.has_slot(slot)
    }

    fn read(&self, dst: &mut [u8], wait_ms: u64) -> Result<i64, ProviderError> {
        self.shared.live()?;
        self.core.inner.read(dst, wait_ms)
    }

    fn write(&self, data: &[u8]) -> Result<u64, ProviderError> {
        self.shared.live()?;
        self.core.inner.write(data)
    }

    fn kill(&self) -> Result<TerminalExit, ProviderError> {
        self.shared.live()?;
        self.core.inner.kill()
    }

    fn exit(&self) -> Result<Option<TerminalExit>, ProviderError> {
        self.shared.live()?;
        self.core.inner.exit()
    }

    fn pid(&self) -> Result<Option<u64>, ProviderError> {
        self.shared.live()?;
        self.core.inner.pid()
    }

    fn resize(&self, cols: u16, rows: u16) -> Result<(), ProviderError> {
        self.shared.live()?;
        self.core.inner.resize(cols, rows)
    }

    fn signal(&self, name: &str) -> Result<Delivery, ProviderError> {
        self.shared.live()?;
        self.core.inner.signal(name)
    }
}

/// A file the environment opened.
struct FileHandle {
    inner: Object<dyn File>,
    shared: Arc<Shared>,
    _slot: Slot,
}

pub(super) fn file(shared: &Arc<Shared>, inner: Object<dyn File>, slot: Slot) -> Object<dyn File> {
    FileHandle {
        inner,
        shared: Arc::clone(shared),
        _slot: slot,
    }
    .into_object()
}

impl File for FileHandle {
    /// What the one this passes its calls to answers: no slot here works without it.
    fn has_slot(&self, slot: canoa::environment::files::FileSlot) -> bool {
        self.inner.has_slot(slot)
    }

    fn read_at(&self, offset: u64, dst: &mut [u8]) -> Result<u64, ProviderError> {
        self.shared.live()?;
        self.inner.read_at(offset, dst)
    }

    fn write_at(&self, offset: u64, data: &[u8]) -> Result<u64, ProviderError> {
        self.shared.live()?;
        self.inner.write_at(offset, data)
    }

    fn set_len(&self, len: u64) -> Result<(), ProviderError> {
        self.shared.live()?;
        self.inner.set_len(len)
    }

    fn sync(&self) -> Result<(), ProviderError> {
        self.shared.live()?;
        self.inner.sync()
    }

    fn stat(&self) -> Result<FileStat, ProviderError> {
        self.shared.live()?;
        self.inner.stat()
    }

    fn set_modified(&self, time: TimeModel) -> Result<(), ProviderError> {
        self.shared.live()?;
        self.inner.set_modified(time)
    }

    fn set_mode(&self, mode: u32) -> Result<(), ProviderError> {
        self.shared.live()?;
        self.inner.set_mode(mode)
    }
}
