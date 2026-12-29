//! A peer asked many times over one link, made again when it ended.

use alloc::sync::Arc;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock, PoisonError};

use coqui_peer::PeerId;

use crate::{Error, Identity, Link};

type Dial = Box<dyn Fn() -> Result<Link, Error> + Send + Sync>;

/// A peer to ask: connects on the first question and again whenever the link has ended.
pub struct Dialer {
    dial: Dial,
    held: Mutex<Option<Arc<Link>>>,
}

impl core::fmt::Debug for Dialer {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Dialer").finish_non_exhaustive()
    }
}

impl Dialer {
    /// Makes each link with `dial`.
    pub fn new(dial: impl Fn() -> Result<Link, Error> + Send + Sync + 'static) -> Self {
        Self {
            dial: Box::new(dial),
            held: Mutex::new(None),
        }
    }

    /// Connects to `peer` at `address` as the identity `path` holds, which is opened (or made) at the first question;
    /// with no `path`, [`Identity::default_path`].
    #[must_use]
    pub fn to(address: String, peer: PeerId, path: Option<PathBuf>) -> Self {
        let identity = OnceLock::new();
        Self::new(move || {
            let identity = match identity.get() {
                Some(identity) => identity,
                None => {
                    let path = path.clone().map_or_else(Identity::default_path, Ok)?;
                    let opened = Identity::open_or_create(&path)?;
                    identity.get_or_init(|| opened)
                }
            };
            Link::dial(&address, identity, peer)
        })
    }

    fn link(&self) -> Result<(Arc<Link>, bool), Error> {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(link) = held.as_ref().filter(|link| link.is_up()) {
            return Ok((Arc::clone(link), true));
        }
        let link = Arc::new((self.dial)()?);
        *held = Some(Arc::clone(&link));
        Ok((link, false))
    }

    /// Asks over the link that stands or a new one. When a link that stood before turns out to have ended, `ask` runs
    /// once more over a new one, so it must be a question that may be asked twice.
    ///
    /// # Errors
    ///
    /// Those of [`Link::dial`] and of `ask`.
    pub fn ask<T>(&self, ask: impl Fn(&Link) -> Result<T, Error>) -> Result<T, Error> {
        let (link, stood) = self.link()?;
        match ask(&link) {
            Err(Error::Unreachable { .. }) if stood && !link.is_up() => ask(&self.link()?.0),
            answered => answered,
        }
    }

    /// Asks once, over the link that stands or a new one: for what must not be done twice.
    ///
    /// # Errors
    ///
    /// Those of [`Link::dial`] and of `ask`.
    pub fn ask_once<T>(&self, ask: impl FnOnce(&Link) -> Result<T, Error>) -> Result<T, Error> {
        ask(&self.link()?.0)
    }
}
