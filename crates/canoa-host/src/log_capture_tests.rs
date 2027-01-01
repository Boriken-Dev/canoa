//! What the host logged while a test ran, for the tests that read it.

use alloc::sync::Arc;
use std::sync::{Mutex, OnceLock, PoisonError};

use tracing::subscriber::DefaultGuard;
use tracing::{Dispatch, Level};

/// The log of the thread that made it, and of the threads it handed its dispatch to, until this is dropped.
pub(crate) struct Captured {
    lines: Lines,
    _logging: DefaultGuard,
}

#[derive(Clone, Default)]
struct Lines(Arc<Mutex<Vec<u8>>>);

impl Captured {
    /// Everything logged from here on, down to `level`.
    pub(crate) fn from(level: Level) -> Self {
        // tracing asks only the thread that first meets an event whether anyone wants it while a process has one subscriber,
        // and keeps the answer: a test without one beside this one would turn the event off here too. With a second subscriber
        // alive it asks them all.
        static SECOND: OnceLock<Dispatch> = OnceLock::new();
        SECOND.get_or_init(|| Dispatch::new(tracing_subscriber::registry()));
        let lines = Lines::default();
        let logging = tracing::subscriber::set_default(
            tracing_subscriber::fmt()
                .with_writer(lines.clone())
                .with_ansi(false)
                .with_max_level(level)
                .finish(),
        );
        Self {
            lines,
            _logging: logging,
        }
    }

    /// What was logged so far.
    pub(crate) fn text(&self) -> String {
        let lines = self.lines.0.lock().unwrap_or_else(PoisonError::into_inner);
        String::from_utf8_lossy(&lines).into_owned()
    }
}

impl std::io::Write for Lines {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Lines {
    type Writer = Self;

    fn make_writer(&'a self) -> Self {
        self.clone()
    }
}

/// In a process of its own, where no other test's subscriber is alive.
#[test]
fn an_event_another_thread_met_first_is_still_logged() {
    if !crate::own_process_tests::in_a_process_of_its_own(
        module_path!(),
        "an_event_another_thread_met_first_is_still_logged",
    ) {
        return;
    }
    fn say(who: &str) {
        tracing::warn!("said by {who}");
    }
    let log = Captured::from(Level::INFO);
    std::thread::spawn(|| say("a thread nobody listens to"))
        .join()
        .expect("it ended");
    say("the test");
    let text = log.text();
    assert!(text.contains("said by the test"), "{text}");
    assert!(!text.contains("nobody"), "{text}");
}
