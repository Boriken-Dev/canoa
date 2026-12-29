//! The `desktop` notifier: a notice is pushed, as `notify/notice`, to every window open on the host that asked for them. A host with
//! no such window answers that nobody can be told.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "the links are the host's"
)]

use canoa::reach::HostReach;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use canoa::notifier::{Delivery, Notice, Notifier, NotifierError, NotifierInfo, SendRequest};
use coqui_acp_api::guatiao::Provider;
use coqui_acp_api::guatiao::library::ProviderError;
use serde_json::json;

/// The most notices held for one window that does not read them.
const QUEUED: usize = 64;

/// One window's link: what it asked for, and what waits to be sent on it.
#[derive(Debug)]
pub(crate) struct LinkState {
    /// The language its fixed phrases are in.
    pub(crate) language: Mutex<String>,
    queue: Mutex<VecDeque<Vec<u8>>>,
    /// Whether a push about asks was dropped from a full queue since the window last took what waits.
    missed: AtomicBool,
    /// The session the person is looking at in that window, while it is focused.
    pub(crate) attended: Mutex<Option<String>>,
    /// Whether this link subscribed to desktop notices (`notify/subscribe`), rather than watching a narrower service stream alone.
    notices: AtomicBool,
    /// Whether the key behind the window may read what the host's services give: only such a window is told that a service's data
    /// moved ([`Hub::push_to_service`](super::Hub::push_to_service)).
    services: AtomicBool,
    /// Whether the key behind the window may watch asks (`asks/watch`, or `notify/subscribe` with `asks` / `services.setup`).
    asks: AtomicBool,
}

impl LinkState {
    pub(crate) fn new(language: &str) -> Arc<Self> {
        Arc::new(Self {
            language: Mutex::new(language.to_owned()),
            queue: Mutex::new(VecDeque::new()),
            missed: AtomicBool::new(false),
            attended: Mutex::new(None),
            notices: AtomicBool::new(true),
            services: AtomicBool::new(false),
            asks: AtomicBool::new(false),
        })
    }

    /// A link that watches `asks/changed` alone: it receives no desktop notices and does not count as a window of the host.
    pub(crate) fn for_asks() -> Arc<Self> {
        Arc::new(Self {
            language: Mutex::new("en".to_owned()),
            queue: Mutex::new(VecDeque::new()),
            missed: AtomicBool::new(false),
            attended: Mutex::new(None),
            notices: AtomicBool::new(false),
            services: AtomicBool::new(false),
            asks: AtomicBool::new(true),
        })
    }

    /// Marks this link as receiving desktop notices (`notify/subscribe`).
    pub(crate) fn receive_notices(&self) {
        self.notices.store(true, Ordering::SeqCst);
    }

    /// Whether this link receives desktop notices and host window pushes.
    pub(crate) fn receives_notices(&self) -> bool {
        self.notices.load(Ordering::SeqCst)
    }

    /// Says whether the key behind this window may read what the host's services give.
    pub(crate) fn read_services(&self, may: bool) {
        self.services.store(may, Ordering::SeqCst);
    }

    /// Whether the key behind this window may read what the host's services give.
    pub(crate) fn reads_services(&self) -> bool {
        self.services.load(Ordering::SeqCst)
    }

    /// Says whether the key behind this link watches `asks/changed`.
    pub(crate) fn read_asks(&self, may: bool) {
        self.asks.store(may, Ordering::SeqCst);
    }

    /// Whether the key behind this link watches `asks/changed`.
    pub(crate) fn reads_asks(&self) -> bool {
        self.asks.load(Ordering::SeqCst)
    }

    /// What waits to be sent on the link, oldest first.
    pub(crate) fn take(&self) -> Vec<Vec<u8>> {
        let mut queue = self.queue.lock().unwrap_or_else(PoisonError::into_inner);
        let mut lines: Vec<Vec<u8>> = queue.drain(..).collect();
        if self.missed.swap(false, Ordering::SeqCst) {
            lines.extend(missed_asks());
        }
        lines
    }

    pub(crate) fn push(&self, line: Vec<u8>) {
        let mut queue = self.queue.lock().unwrap_or_else(PoisonError::into_inner);
        if queue.len() >= QUEUED
            && let Some(dropped) = queue.pop_front()
            && dropped
                .windows(ASKS_CHANGED.len())
                .any(|at| at == ASKS_CHANGED)
        {
            self.missed.store(true, Ordering::SeqCst);
        }
        queue.push_back(line);
    }
}

/// How a line that says an ask moved names itself; inside a notice's words its quotes would be escaped.
const ASKS_CHANGED: &[u8] = br#""method":"asks/changed""#;

/// The line that tells a window it was not told of every ask that moved, so it reads the list again.
fn missed_asks() -> Option<Vec<u8>> {
    #[derive(serde::Serialize)]
    struct Line {
        jsonrpc: &'static str,
        method: &'static str,
        params: Missed,
    }
    #[derive(serde::Serialize)]
    struct Missed {
        missed: bool,
    }
    serde_json::to_vec(&Line {
        jsonrpc: "2.0",
        method: "asks/changed",
        params: Missed { missed: true },
    })
    .ok()
}

/// The windows of one host.
#[derive(Debug, Default)]
pub(crate) struct Links(Mutex<Vec<Arc<LinkState>>>);

impl Links {
    pub(crate) fn add(&self, link: &Arc<LinkState>) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Arc::clone(link));
    }

    pub(crate) fn remove(&self, link: &Arc<LinkState>) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|each| !Arc::ptr_eq(each, link));
    }

    pub(crate) fn all(&self) -> Vec<Arc<LinkState>> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

/// The notice as the line a window reads: no actions, which a window answers in its own way.
pub(crate) fn line_of(notice: &Notice) -> Vec<u8> {
    let session = notice
        .session
        .as_ref()
        .map(|session| json!({"id": session.id, "title": session.title, "agent": session.agent}));
    let urgency = match notice.urgency {
        canoa::notifier::Urgency::Low => "low",
        canoa::notifier::Urgency::High => "high",
        _ => "normal",
    };
    serde_json::to_vec(&json!({
        "jsonrpc": "2.0",
        "method": "notify/notice",
        "params": {
            "id": notice.id, "event": notice.event, "title": notice.title, "body": notice.body,
            "session": session, "urgency": urgency, "at": notice.at,
        },
    }))
    .unwrap_or_default()
}

/// The windows of this host.
#[derive(Default, Provider)]
#[provider(Notifier, id = "desktop", crate = ::coqui_acp_api::guatiao)]
pub struct Desktop;

impl Notifier for Desktop {
    fn describe(&self) -> Result<NotifierInfo, ProviderError> {
        let mut info = NotifierInfo::new("desktop", "Desktop");
        info.help = Some("A notice in the windows open on this host.".to_owned());
        Ok(info)
    }

    /// The host that owns the windows delivers to them itself (see [`push`]); asked by anything else, there is no window to tell.
    fn send(
        &self,
        _request: SendRequest,
        _reach: &dyn HostReach,
    ) -> Result<Delivery, ProviderError> {
        Err(NotifierError::Unavailable("no window is open".to_owned()).into())
    }
}

/// Pushes `notice` to every window of `links` that subscribed to notices, or says that none is open.
pub(crate) fn push(links: &Links, notice: &Notice) -> Result<(), String> {
    let windows: Vec<Arc<LinkState>> = links
        .all()
        .into_iter()
        .filter(|window| window.receives_notices())
        .collect();
    if windows.is_empty() {
        return Err("no window is open".to_owned());
    }
    let line = line_of(notice);
    for window in &windows {
        window.push(line.clone());
    }
    Ok(())
}

coqui_acp_api::guatiao::local_providers!(
    id = "canoa-notify",
    version = env!("CARGO_PKG_VERSION"),
    providers = [Desktop]
);
