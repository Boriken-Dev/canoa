//! A timing trace of how a connection's session starts, for measuring where the time goes: `CANOA_TRACE_SESSION_START=1` makes
//! every connection to an `acp_harness` provider log, at `info` and under the target `canoa::session_trace`, one line for each
//! step the host can see, with the milliseconds since the connection began.
//!
//! The host sees three places: the client's messages (`client`), the provider's messages to the client (`agent`), and what
//! the provider starts through its spawner (`spawn`, and each line the program reads or writes: `proc in`/`proc out`). Only a
//! message's method, its id and the kind of a stream line are logged, never its text, a path or a value of the environment.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "clocks, maps and locks are std's"
)]

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use coqui_acp_api::guatiao::Secret;
use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_api::{
    FileInfo, HarnessNotice, ProcessSpawner, SecretBytes, SpawnSpec, SpawnedProcess, SpawnerInfo,
};
use serde::Deserialize;
use serde::de::IgnoredAny;

/// The variable that turns the trace on: any value but empty or `0`.
pub(crate) const VARIABLE: &str = "CANOA_TRACE_SESSION_START";
/// Lines of one program's streams that are logged each way, so a long conversation does not fill the log.
const LINES_PER_PROCESS: usize = 80;

/// Whether the trace is on: read where each connection starts, so a process holds no copy of it.
pub(crate) fn enabled() -> bool {
    std::env::var(VARIABLE).is_ok_and(|v| !v.is_empty() && v != "0")
}

/// A JSON-RPC id, which is a number or a text.
#[derive(Deserialize)]
#[serde(untagged)]
enum Id {
    Number(serde_json::Number),
    Text(String),
}

impl core::fmt::Display for Id {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Number(n) => write!(f, "{n}"),
            Self::Text(t) => write!(f, "{t:?}"),
        }
    }
}

/// A list the trace only counts (or, when the line holds something else there, nothing).
#[derive(Deserialize)]
#[serde(untagged)]
enum Listed<T> {
    Items(Vec<T>),
    Other(IgnoredAny),
}

impl<T> Listed<T> {
    fn items(&self) -> Option<&[T]> {
        match self {
            Self::Items(items) => Some(items),
            Self::Other(_) => None,
        }
    }
}

/// Whether the key is there, whatever it holds.
fn present<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    IgnoredAny::deserialize(d).map(|_| true)
}

/// One of a start line's MCP servers.
#[derive(Deserialize)]
struct Server {
    status: Option<String>,
}

/// What the trace reads of a line: a JSON-RPC message's method, id and whether it carries a result or an error, and a stream
/// event's kind and the sizes of the lists it opens with. Every other key is ignored.
#[derive(Deserialize)]
struct Line {
    id: Option<Id>,
    method: Option<String>,
    #[serde(default, deserialize_with = "present")]
    result: bool,
    #[serde(default, deserialize_with = "present")]
    error: bool,
    #[serde(rename = "type")]
    kind: Option<String>,
    subtype: Option<String>,
    mcp_servers: Option<Listed<Server>>,
    plugins: Option<Listed<IgnoredAny>>,
    tools: Option<Listed<IgnoredAny>>,
    agents: Option<Listed<IgnoredAny>>,
    skills: Option<Listed<IgnoredAny>>,
}

/// One connection's clock and the requests still waiting for their answer.
pub(crate) struct Trace {
    began: Instant,
    pending: Mutex<HashMap<String, (String, Instant)>>,
    prompted: Mutex<Option<Instant>>,
    updated: AtomicBool,
}

impl Trace {
    /// A trace starting now, or none when the trace is off.
    pub(crate) fn begin() -> Option<Arc<Self>> {
        enabled().then(|| {
            let trace = Arc::new(Self {
                began: Instant::now(),
                pending: Mutex::default(),
                prompted: Mutex::default(),
                updated: AtomicBool::new(false),
            });
            trace.event("host", "connection begins");
            trace
        })
    }

    fn event(&self, place: &str, what: &str) {
        let ms = self.began.elapsed().as_secs_f64() * 1000.0;
        tracing::info!(target: "canoa::session_trace", "+{ms:9.1} ms {place}: {what}");
    }

    /// Notes the provider's start (`harness.start` returned) as a step of its own.
    pub(crate) fn provider_started(&self) {
        self.event("host", "provider started");
    }

    /// A message the client sent to the provider.
    pub(crate) fn client_message(&self, bytes: &[u8]) {
        if let Some(what) = self.classify("client", "agent", bytes) {
            if what.starts_with("request session/prompt") {
                *self.prompted.lock().unwrap_or_else(PoisonError::into_inner) =
                    Some(Instant::now());
            }
            self.event("client", &what);
        }
    }

    /// A message the provider sent to the client.
    pub(crate) fn agent_message(&self, bytes: &[u8]) {
        let Some(what) = self.classify("agent", "client", bytes) else {
            return;
        };
        self.event("agent", &what);
        let prompted = *self.prompted.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(sent) = prompted
            && what.starts_with("notification session/update")
            && !self.updated.swap(true, Ordering::SeqCst)
        {
            let ms = sent.elapsed().as_secs_f64() * 1000.0;
            self.event(
                "host",
                &format!("first update {ms:.1} ms after the first prompt"),
            );
        }
    }

    /// Wraps the spawner so the programs the provider starts are timed too.
    pub(crate) fn spawner(
        self: &Arc<Self>,
        inner: Object<dyn ProcessSpawner>,
    ) -> Object<dyn ProcessSpawner> {
        Timed {
            inner,
            trace: Arc::clone(self),
        }
        .into_object()
    }

    /// Describes one JSON line by its kind. A request is kept under `side`, and a response is matched to the request kept under `peer`.
    fn classify(&self, side: &str, peer: &str, bytes: &[u8]) -> Option<String> {
        let Ok(line) = serde_json::from_slice::<Line>(bytes) else {
            return Some(format!(
                "{} bytes, not a JSON object of a known shape",
                bytes.len()
            ));
        };
        let id = line.id.as_ref().map(ToString::to_string);
        if let Some(method) = line.method.as_deref() {
            return Some(match id {
                Some(id) => {
                    self.pending
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .insert(format!("{side}:{id}"), (method.to_owned(), Instant::now()));
                    format!("request {method} id={id}")
                }
                None => format!("notification {method}"),
            });
        }
        if line.result || line.error {
            let id = id?;
            let asked = self
                .pending
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&format!("{peer}:{id}"));
            let outcome = if line.error { "error" } else { "response" };
            return Some(match asked {
                Some((method, at)) => format!(
                    "{outcome} {method} id={id}, {:.1} ms after its request",
                    at.elapsed().as_secs_f64() * 1000.0
                ),
                None => format!("{outcome} id={id}"),
            });
        }
        Some(stream_kind(&line))
    }
}

/// The kind of a line of a program's own protocol that is no JSON-RPC message (a stream of events): its `type` and `subtype`,
/// and for a `system` start line how many servers, plugins and tools it lists.
fn stream_kind(line: &Line) -> String {
    let mut out = match (line.kind.as_deref(), line.subtype.as_deref()) {
        (Some(kind), Some(sub)) => format!("event {kind}/{sub}"),
        (Some(kind), None) => format!("event {kind}"),
        _ => "line of another shape".to_owned(),
    };
    let counts = [
        (
            "mcp_servers",
            line.mcp_servers
                .as_ref()
                .and_then(Listed::items)
                .map(<[_]>::len),
        ),
        (
            "plugins",
            line.plugins
                .as_ref()
                .and_then(Listed::items)
                .map(<[_]>::len),
        ),
        (
            "tools",
            line.tools.as_ref().and_then(Listed::items).map(<[_]>::len),
        ),
        (
            "agents",
            line.agents.as_ref().and_then(Listed::items).map(<[_]>::len),
        ),
        (
            "skills",
            line.skills.as_ref().and_then(Listed::items).map(<[_]>::len),
        ),
    ];
    for (key, count) in counts {
        if let Some(n) = count {
            out.push_str(&format!(" {key}={n}"));
        }
    }
    if let Some(servers) = line.mcp_servers.as_ref().and_then(Listed::items) {
        let up = servers
            .iter()
            .filter(|s| s.status.as_deref() == Some("connected"))
            .count();
        out.push_str(&format!(" mcp_connected={up}"));
    }
    out
}

/// The spawner of a traced connection: this one's, with a clock on each program it starts.
struct Timed {
    inner: Object<dyn ProcessSpawner>,
    trace: Arc<Trace>,
}

impl ProcessSpawner for Timed {
    /// What the one this passes its calls to answers: no slot here works without it.
    fn has_slot(&self, slot: canoa::environment::spawner::ProcessSpawnerSlot) -> bool {
        self.inner.has_slot(slot)
    }

    fn describe(&self) -> Result<SpawnerInfo, ProviderError> {
        self.inner.describe()
    }

    fn spawn(&self, spec: SpawnSpec) -> Result<Object<dyn SpawnedProcess>, ProviderError> {
        let name = Path::new(&spec.program)
            .file_stem()
            .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
        self.trace.event("spawn", &format!("{name}: starting"));
        let started = Instant::now();
        let result = self.inner.spawn(spec);
        self.trace.event(
            "spawn",
            &format!(
                "{name}: process started after {:.1} ms",
                started.elapsed().as_secs_f64() * 1000.0
            ),
        );
        let inner = result?;
        Ok(TimedProcess {
            inner,
            trace: Arc::clone(&self.trace),
            name,
            input: Lines::default(),
            output: Lines::default(),
            error_seen: AtomicBool::new(false),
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
        self.trace.event("host", "notice from the provider");
        self.inner.notice(notice)
    }
}

/// The bytes of a stream not yet ended by a newline, and how many lines were logged.
#[derive(Default)]
struct Lines {
    partial: Mutex<Vec<u8>>,
    logged: AtomicUsize,
}

impl Lines {
    /// Feeds `bytes`; calls `each` for every line they end.
    fn feed(&self, bytes: &[u8], mut each: impl FnMut(&[u8])) {
        let mut partial = self.partial.lock().unwrap_or_else(PoisonError::into_inner);
        partial.extend_from_slice(bytes);
        while let Some(end) = partial.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = partial.drain(..=end).collect();
            let line = line.trim_ascii();
            if !line.is_empty() && self.logged.fetch_add(1, Ordering::SeqCst) < LINES_PER_PROCESS {
                each(line);
            }
        }
    }
}

/// A program the provider started, with a clock on its three streams.
struct TimedProcess {
    inner: Object<dyn SpawnedProcess>,
    trace: Arc<Trace>,
    name: String,
    /// What the provider wrote to its standard input (`proc in`).
    input: Lines,
    /// What the program wrote to its standard output (`proc out`).
    output: Lines,
    error_seen: AtomicBool,
}

impl SpawnedProcess for TimedProcess {
    /// What the one this passes its calls to answers: no slot here works without it.
    fn has_slot(&self, slot: canoa::environment::spawner::SpawnedProcessSlot) -> bool {
        self.inner.has_slot(slot)
    }

    fn write(&self, bytes: &[u8]) -> Result<(), ProviderError> {
        self.input.feed(bytes, |line| {
            if let Some(what) = self.trace.classify(
                &format!("{}-in", self.name),
                &format!("{}-out", self.name),
                line,
            ) {
                self.trace.event(&format!("proc in  {}", self.name), &what);
            }
        });
        self.inner.write(bytes)
    }

    fn close_input(&self) -> Result<(), ProviderError> {
        self.inner.close_input()
    }

    fn read(&self, dst: &mut [u8], timeout_ms: u64) -> Result<i64, ProviderError> {
        let count = self.inner.read(dst, timeout_ms)?;
        if let Ok(n) = usize::try_from(count)
            && n > 0
        {
            self.output.feed(&dst[..n], |line| {
                if let Some(what) = self.trace.classify(
                    &format!("{}-out", self.name),
                    &format!("{}-in", self.name),
                    line,
                ) {
                    self.trace.event(&format!("proc out {}", self.name), &what);
                }
            });
        }
        Ok(count)
    }

    fn read_error(&self, dst: &mut [u8], timeout_ms: u64) -> Result<i64, ProviderError> {
        let count = self.inner.read_error(dst, timeout_ms)?;
        if count > 0 && !self.error_seen.swap(true, Ordering::SeqCst) {
            self.trace.event(
                &format!("proc err {}", self.name),
                &format!("first {count} bytes on standard error"),
            );
        }
        Ok(count)
    }

    fn resize(&self, size: coqui_acp_api::TerminalSize) -> Result<(), ProviderError> {
        self.inner.resize(size)
    }

    fn wait(&self, timeout_ms: u64) -> Result<coqui_acp_api::ProcessExit, ProviderError> {
        self.inner.wait(timeout_ms)
    }

    fn kill(&self) -> Result<(), ProviderError> {
        self.inner.kill()
    }

    fn link(&self) -> Result<coqui_acp_api::LinkState, ProviderError> {
        self.inner.link()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trace() -> Trace {
        Trace {
            began: Instant::now(),
            pending: Mutex::default(),
            prompted: Mutex::default(),
            updated: AtomicBool::new(false),
        }
    }

    #[test]
    fn a_response_names_the_request_it_answers_and_logs_no_text() {
        let trace = trace();
        let asked = trace
            .classify(
                "client",
                "agent",
                br#"{"jsonrpc":"2.0","id":7,"method":"session/new","params":{"cwd":"secret"}}"#,
            )
            .unwrap();
        assert_eq!(asked, "request session/new id=7");
        let answered = trace
            .classify(
                "agent",
                "client",
                br#"{"jsonrpc":"2.0","id":7,"result":{"sessionId":"secret"}}"#,
            )
            .unwrap();
        assert!(
            answered.starts_with("response session/new id=7, "),
            "{answered}"
        );
        assert!(!answered.contains("secret"));
    }

    #[test]
    fn a_stream_line_is_named_by_its_type_and_counts() {
        let line = br#"{"type":"system","subtype":"init","mcp_servers":[{"name":"a","status":"connected"},{"name":"b","status":"pending"}],"tools":[1,2,3]}"#;
        let what = trace().classify("a", "b", line).unwrap();
        assert_eq!(
            what,
            "event system/init mcp_servers=2 tools=3 mcp_connected=1"
        );
    }

    #[test]
    fn lines_are_split_across_reads() {
        let lines = Lines::default();
        let mut seen = Vec::new();
        lines.feed(b"{\"a\":1}\n{\"b\"", |line| seen.push(line.to_vec()));
        lines.feed(b":2}\n", |line| seen.push(line.to_vec()));
        assert_eq!(seen, vec![b"{\"a\":1}".to_vec(), b"{\"b\":2}".to_vec()]);
    }
}
