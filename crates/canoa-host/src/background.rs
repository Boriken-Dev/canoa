//! The work a Claude Code session has left running, read from the program's own stream: the background tasks it lists, and
//! the turns it begins by itself when one ends. Claude's translator says neither over ACP, so a task's driver reads them here.
//!
//! Every line of every harness program passes through [`observe`]; it is read only while some task watches a session.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "locks, maps and the clock are std's"
)]

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError, Weak};
use std::time::Instant;

use coqui_acp_api::guatiao::Secret;
use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_api::{
    FileInfo, HarnessNotice, LinkState, ProcessExit, ProcessSpawner, SecretBytes, SpawnSpec,
    SpawnedProcess, SpawnerInfo, TerminalSize,
};
use serde::Deserialize;

/// A line longer than this is not kept: the lines this reads are short.
const MAX_LINE: usize = 1 << 20;
/// The most pieces of work a session is kept as having open.
const MAX_OPEN: usize = 64;
/// The most of an error's words that is kept, in bytes.
const MAX_ERROR_BYTES: usize = 4096;
/// The capability a program names as a turn starts when its results say which messages they answer.
const DELIVERY: &str = "msg_lifecycle_v1";

/// The sessions watched, by the id the program names them by.
static WATCHED: LazyLock<Mutex<HashMap<String, Weak<Watch>>>> = LazyLock::new(Mutex::default);
/// How many are watched, so that with none no line is read.
static WATCHING: AtomicUsize = AtomicUsize::new(0);

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One piece of work a session has open.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, serde::Serialize)]
pub(crate) struct Open {
    #[serde(rename(deserialize = "task_id"))]
    pub(crate) id: String,
    /// The program's word for its kind: `local_bash`, `local_agent`.
    #[serde(rename(deserialize = "task_type"), default)]
    pub(crate) kind: String,
    #[serde(default)]
    pub(crate) description: String,
}

/// The end of one turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Ended {
    /// The program began the turn by itself, as it does when background work ends, and no message was taken into it.
    pub(crate) own: bool,
    /// What the error said that ended the turn, when one did. The program says it here alone, never as the agent's message.
    pub(crate) error: Option<String>,
}

/// What a session's program has said of its turns and its background work.
#[derive(Clone, Debug)]
pub(crate) struct Seen {
    /// The work open now, as the program last listed it.
    pub(crate) open: Vec<Open>,
    /// Every turn that has ended since the session was watched, oldest first.
    pub(crate) ended: Vec<Ended>,
    /// A turn is under way.
    pub(crate) running: bool,
    /// The program says which messages a turn answers, so a prompt ends with its own turn and not with the first to end.
    pub(crate) delivery: bool,
    /// The work that has ended, by description, oldest first.
    pub(crate) finished: Vec<Open>,
    /// Work ended while no turn ran, and no turn has begun or ended since: nothing said what came of it.
    pub(crate) unheard: bool,
    /// When the program last said anything of its work or its turns.
    pub(crate) news: Instant,
}

/// A watched session.
#[derive(Debug)]
pub(crate) struct Watch {
    session: String,
    seen: Mutex<Seen>,
}

impl Watch {
    pub(crate) fn seen(&self) -> Seen {
        lock(&self.seen).clone()
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        let mut watched = lock(&WATCHED);
        if watched
            .get(&self.session)
            .is_some_and(|held| held.strong_count() == 0)
        {
            watched.remove(&self.session);
        }
        WATCHING.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Watches the session `session` from now on, until what this returns is dropped.
pub(crate) fn watch(session: &str) -> Arc<Watch> {
    let watch = Arc::new(Watch {
        session: session.to_owned(),
        seen: Mutex::new(Seen {
            open: Vec::new(),
            ended: Vec::new(),
            running: false,
            delivery: false,
            finished: Vec::new(),
            unheard: false,
            news: Instant::now(),
        }),
    });
    WATCHING.fetch_add(1, Ordering::SeqCst);
    lock(&WATCHED).insert(session.to_owned(), Arc::downgrade(&watch));
    watch
}

/// The words of a stream line that are read; all else is skipped.
#[derive(Deserialize)]
struct Line {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    subtype: Option<String>,
    #[serde(default)]
    session_id: Option<String>,
    #[serde(default)]
    tasks: Option<Vec<Open>>,
    #[serde(default)]
    origin: Option<Origin>,
    /// The messages a result's turn answered, by the ids the program gave them.
    #[serde(default)]
    user_message_uuids: Option<Vec<serde::de::IgnoredAny>>,
    #[serde(default)]
    is_error: bool,
    /// What a result says: the reply, or the error's words.
    #[serde(default)]
    result: Option<Words>,
    #[serde(default)]
    capabilities: Option<Vec<String>>,
}

/// The words of a result; any other value is no words, and no reason to miss the end of a turn.
#[derive(Deserialize)]
#[serde(untagged)]
enum Words {
    Said(String),
    Other(serde::de::IgnoredAny),
}

/// Who began the turn a result ends.
#[derive(Deserialize)]
struct Origin {
    #[serde(default)]
    kind: String,
}

/// Takes one line the program wrote.
fn hear(line: &[u8]) {
    let Ok(line) = serde_json::from_slice::<Line>(line) else {
        return;
    };
    let subtype = line.subtype.as_deref();
    let listed = line.kind == "system" && subtype == Some("background_tasks_changed");
    // The program says this as each turn starts; a message alone starts none, so no stray one leaves a turn open.
    let began = line.kind == "system" && subtype == Some("init");
    let result = line.kind == "result";
    if !(listed || began || result) {
        return;
    }
    let Some(watch) = line
        .session_id
        .as_deref()
        .and_then(|session| lock(&WATCHED).get(session).and_then(Weak::upgrade))
    else {
        return;
    };
    let mut seen = lock(&watch.seen);
    if listed {
        let mut open = line.tasks.unwrap_or_default();
        open.truncate(MAX_OPEN);
        let ended: Vec<Open> = seen
            .open
            .iter()
            .filter(|was| open.iter().all(|now| now.id != was.id))
            .cloned()
            .collect();
        seen.unheard |= !ended.is_empty() && !seen.running;
        seen.finished.extend(ended);
        seen.open = open;
    } else if began {
        seen.running = true;
        seen.unheard = false;
        seen.delivery = line
            .capabilities
            .is_some_and(|named| named.iter().any(|name| name == DELIVERY));
    } else {
        seen.running = false;
        seen.unheard = false;
        // A turn the program began by itself that took a message in is that message's answer too.
        let took = line.user_message_uuids.is_some_and(|ids| !ids.is_empty());
        seen.ended.push(Ended {
            own: !took && line.origin.is_some_and(|origin| origin.kind != "human"),
            error: line.is_error.then(|| match line.result {
                Some(Words::Said(mut words)) => {
                    words.truncate(words.floor_char_boundary(MAX_ERROR_BYTES));
                    words
                }
                Some(Words::Other(_)) | None => String::new(),
            }),
        });
    }
    seen.news = Instant::now();
}

/// Gathers a stream's lines.
#[derive(Default)]
struct Lines {
    line: Vec<u8>,
    skipped: bool,
}

impl Lines {
    fn take(&mut self, bytes: &[u8], mut each: impl FnMut(&[u8])) {
        for &byte in bytes {
            if byte == b'\n' {
                if !self.skipped && !self.line.is_empty() {
                    each(&self.line);
                }
                self.line.clear();
                self.skipped = false;
            } else if !self.skipped {
                if self.line.len() < MAX_LINE {
                    self.line.push(byte);
                } else {
                    self.line.clear();
                    self.skipped = true;
                }
            }
        }
    }
}

/// `spawner`, with what each program it starts writes read for the sessions watched.
pub(crate) fn observe(spawner: Object<dyn ProcessSpawner>) -> Object<dyn ProcessSpawner> {
    Observed { inner: spawner }.into_object()
}

struct Observed {
    inner: Object<dyn ProcessSpawner>,
}

impl canoa::environment::spawner::ProcessSpawnerWrapper for Observed {
    const KNOWS: u32 = 0;

    fn inner(&self) -> &dyn ProcessSpawner {
        &*self.inner
    }

    fn describe(&self) -> Result<SpawnerInfo, ProviderError> {
        self.inner.describe()
    }

    fn spawn(&self, spec: SpawnSpec) -> Result<Object<dyn SpawnedProcess>, ProviderError> {
        let inner = self.inner.spawn(spec)?;
        Ok(ObservedProcess {
            inner,
            lines: Mutex::default(),
        }
        .into_object())
    }

    fn write_file(
        &self,
        path: &str,
        bytes: Secret<SecretBytes>,
        private: bool,
    ) -> Result<(), ProviderError> {
        self.inner.write_file(path, bytes, private)
    }

    fn read_file(&self, path: &str, max_bytes: u64) -> Result<Secret<SecretBytes>, ProviderError> {
        self.inner.read_file(path, max_bytes)
    }

    fn file_info(&self, path: &str) -> Result<Option<FileInfo>, ProviderError> {
        self.inner.file_info(path)
    }

    fn remove_file(&self, path: &str) -> Result<(), ProviderError> {
        self.inner.remove_file(path)
    }

    fn notice(&self, notice: HarnessNotice) -> Result<(), ProviderError> {
        self.inner.notice(notice)
    }
}

struct ObservedProcess {
    inner: Object<dyn SpawnedProcess>,
    lines: Mutex<Lines>,
}

impl canoa::environment::spawner::SpawnedProcessWrapper for ObservedProcess {
    const KNOWS: u32 = 0;

    fn inner(&self) -> &dyn SpawnedProcess {
        &*self.inner
    }

    fn write(&self, bytes: &[u8]) -> Result<(), ProviderError> {
        self.inner.write(bytes)
    }

    fn close_input(&self) -> Result<(), ProviderError> {
        self.inner.close_input()
    }

    fn read(&self, dst: &mut [u8], timeout_ms: u64) -> Result<i64, ProviderError> {
        let count = self.inner.read(dst, timeout_ms)?;
        // Read before the translator has the bytes, so what a line says is known by the time it is passed on.
        if let Ok(count) = usize::try_from(count)
            && count > 0
            && WATCHING.load(Ordering::SeqCst) > 0
            && let Some(bytes) = dst.get(..count)
        {
            lock(&self.lines).take(bytes, hear);
        }
        Ok(count)
    }

    fn read_error(&self, dst: &mut [u8], timeout_ms: u64) -> Result<i64, ProviderError> {
        self.inner.read_error(dst, timeout_ms)
    }

    fn resize(&self, size: TerminalSize) -> Result<(), ProviderError> {
        self.inner.resize(size)
    }

    fn wait(&self, timeout_ms: u64) -> Result<ProcessExit, ProviderError> {
        self.inner.wait(timeout_ms)
    }

    fn kill(&self) -> Result<(), ProviderError> {
        self.inner.kill()
    }

    fn link(&self) -> Result<LinkState, ProviderError> {
        self.inner.link()
    }
}

#[cfg(test)]
mod tests;
