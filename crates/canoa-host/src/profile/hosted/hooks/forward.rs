//! What an agent's own hooks tell the host: the agent runs `canoa hook-forward` for the moments ACP does not show
//! (compaction, a working directory that changed), and the host, which stays the one place that runs an overlay's hooks,
//! runs them and answers.
//!
//! The forwarder is a program of the host's own that prints nothing to the harness: it reports on a loopback channel only
//! this connection's host reads, and exits with the status the host's answer or the hook's fail mode gives. What an
//! overlay's hook prints never reaches the harness. The channel's address and secret are in a file of a directory made for
//! one session, never on a command line, and the host answers a request only if it carries that secret and the answer
//! carries the request's nonce.
//!
//! The threat is another local user, and another session's agent, writing to the channel: a request is bounded in size and
//! rate, a secret is good for one session, and nothing the harness sends past a few named fields is passed on.

use alloc::collections::{BTreeMap, VecDeque};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::net::{IpAddr, Ipv4Addr, SocketAddr};
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use core::time::Duration;
use std::io::{BufRead as _, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Instant;

use canoa::vendor::{HookCommand, HooksRequest, PluginDelivery};
use serde_json::{Map, Value, json};

use super::super::Written;

/// The file in a session's directory that holds the channel's address and secret.
pub(super) const CHANNEL_FILE: &str = "channel.json";
/// The subcommand the forwarder runs as.
pub(crate) const COMMAND: &str = "hook-forward";
/// The longest request line the host reads. What the harness's payload adds is cut to named fields before it is sent.
const MAX_REQUEST: usize = 8 * 1024;
/// The longest answer line the forwarder reads.
const MAX_ANSWER: usize = 1024;
/// The longest a payload from the harness is read, and the longest each field kept from it.
const MAX_PAYLOAD: u64 = 1024 * 1024;
const MAX_FIELD: usize = 2048;
/// How long a request line may take to arrive in all, from the connection: the forwarder writes it as soon as it connects.
const READ_LIMIT: Duration = Duration::from_millis(250);
/// How long a hook may take to answer: an event's hooks may run for [`coqui_aos::Settings`]' bound, and a margin.
pub(super) const ANSWER_LIMIT: Duration = Duration::from_secs(130);
/// How long the forwarder waits to connect.
const CONNECT_LIMIT: Duration = Duration::from_secs(2);
/// Requests waiting for the host, and handled at once.
const MAX_QUEUED: usize = 64;
const MAX_HANDLERS: usize = 16;
/// Secrets the host holds at once: one for each session it has a channel for.
pub(super) const MAX_SECRETS: usize = 256;
/// How often the accepting thread looks for a connection or for its stop.
const POLL: Duration = Duration::from_millis(20);

/// What a harness's hook reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// A session started, resumed, was compacted into or cleared: `source` says which.
    Start,
    /// A compaction is about to run: `trigger` says whose it is.
    PreCompact,
    /// A batch of tool calls ended: `cwd` is where the session now works.
    Batch,
}

impl Kind {
    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::PreCompact => "pre-compact",
            Self::Batch => "batch",
        }
    }

    pub(super) fn named(name: &str) -> Option<Self> {
        [Self::Start, Self::PreCompact, Self::Batch]
            .into_iter()
            .find(|kind| kind.as_str() == name)
    }
}

/// What the host answers a forwarded report.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Verdict {
    /// The harness is to stop what it was about to do: only a compaction can be stopped.
    pub(super) block: bool,
}

/// One report, as the host holds it until it has run the event's hooks.
#[derive(Debug)]
pub(super) struct Forwarded {
    /// Canoa's id for the session the secret belongs to.
    pub(super) session: String,
    pub(super) kind: Kind,
    /// `source` of a start, `trigger` of a compaction; `cwd` of any.
    pub(super) source: Option<String>,
    pub(super) cwd: Option<String>,
    reply: Sender<Verdict>,
}

impl Forwarded {
    /// Answers the forwarder.
    pub(super) fn answer(self, verdict: Verdict) {
        let _ = self.reply.send(verdict);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the accepting thread and its handlers share with the host.
#[derive(Default)]
struct Shared {
    /// Each session's secret, and when its recent requests came.
    secrets: Mutex<BTreeMap<String, Holder>>,
    queue: Mutex<VecDeque<Forwarded>>,
    handlers: AtomicUsize,
}

struct Holder {
    session: String,
}

/// The host's end of the channel: a loopback listener, and the secrets of the sessions it speaks for.
pub(super) struct Forward {
    shared: Arc<Shared>,
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl core::fmt::Debug for Forward {
    /// Never a secret.
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Forward")
            .field("addr", &self.addr)
            .finish_non_exhaustive()
    }
}

/// A random 128-bit value in hexadecimal.
pub(crate) fn random_hex() -> std::io::Result<String> {
    let mut random = [0_u8; 16];
    getrandom::fill(&mut random).map_err(|error| std::io::Error::other(error.to_string()))?;
    Ok(data_encoding::HEXLOWER.encode(&random))
}

/// Whether two strings are the same, taking as long for any two of the same length.
pub(crate) fn same(a: &str, b: &str) -> bool {
    bool::from(subtle::ConstantTimeEq::ct_eq(a.as_bytes(), b.as_bytes()))
}

impl Forward {
    /// Listens on a loopback port of the system's choosing.
    pub(super) fn open() -> std::io::Result<Self> {
        let listener = TcpListener::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0))?;
        listener.set_nonblocking(true)?;
        let addr = listener.local_addr()?;
        let shared = Arc::new(Shared::default());
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let (shared, stop) = (Arc::clone(&shared), Arc::clone(&stop));
            std::thread::Builder::new()
                .name("canoa-hook-channel".to_owned())
                .spawn(move || accept(&listener, &shared, &stop))?
        };
        Ok(Self {
            shared,
            addr,
            stop,
            thread: Some(thread),
        })
    }

    /// Gives `session` a secret and the file that holds it, with the secret. The secret is good until [`Self::revoke`] or
    /// [`Self::revoke_secret`], or the end of the connection.
    pub(super) fn enroll(&self, session: &str) -> std::io::Result<(String, Vec<u8>)> {
        let mut secrets = lock(&self.shared.secrets);
        if secrets.len() >= MAX_SECRETS {
            return Err(std::io::Error::other("too many sessions have a channel"));
        }
        let secret = random_hex()?;
        secrets.insert(
            secret.clone(),
            Holder {
                session: session.to_owned(),
            },
        );
        let file = json!({"addr": self.addr.to_string(), "secret": &secret});
        Ok((secret, file.to_string().into_bytes()))
    }

    /// Ends one secret.
    pub(super) fn revoke_secret(&self, secret: &str) {
        let gone = lock(&self.shared.secrets).remove(secret);
        if let Some(gone) = gone {
            lock(&self.shared.queue).retain(|each| each.session != gone.session);
        }
    }

    /// Ends every secret `session` holds.
    pub(super) fn revoke(&self, session: &str) {
        lock(&self.shared.secrets).retain(|_, holder| holder.session != session);
        // What it reported and nobody has run yet is not run: its forwarder is answered by the queue's end.
        lock(&self.shared.queue).retain(|each| each.session != session);
    }

    /// Everything reported since the last call, oldest first.
    pub(super) fn take(&self) -> Vec<Forwarded> {
        lock(&self.shared.queue).drain(..).collect()
    }
}

impl Drop for Forward {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        lock(&self.shared.secrets).clear();
        // Dropped with their senders, the waiting handlers end without an answer.
        lock(&self.shared.queue).clear();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The accepting thread: one handler thread for each connection, up to a bound, until `stop`.
fn accept(listener: &TcpListener, shared: &Arc<Shared>, stop: &AtomicBool) {
    while !stop.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((stream, from)) => {
                // Only this user's own processes are heard: a connection from another user is dropped unread.
                let Ok(local) = stream.local_addr() else {
                    continue;
                };
                if !from.ip().is_loopback()
                    || !crate::loopback::ours(from, local)
                    || stream.set_nonblocking(false).is_err()
                {
                    continue;
                }
                // A connection past the bound is dropped, not queued: its forwarder fails as its fail mode says.
                if shared.handlers.fetch_add(1, Ordering::SeqCst) >= MAX_HANDLERS {
                    shared.handlers.fetch_sub(1, Ordering::SeqCst);
                    continue;
                }
                let own = Arc::clone(shared);
                let spawned = std::thread::Builder::new()
                    .name("canoa-hook-request".to_owned())
                    .spawn(move || {
                        handle(&stream, &own);
                        own.handlers.fetch_sub(1, Ordering::SeqCst);
                    });
                if spawned.is_err() {
                    shared.handlers.fetch_sub(1, Ordering::SeqCst);
                }
            }
            Err(_) => std::thread::sleep(POLL),
        }
    }
}

/// The line `stream` sends, read within `deadline` in all (a peer that sends a byte at a time does not hold a handler) and
/// within `max` bytes.
pub(crate) fn read_line(stream: &TcpStream, deadline: Instant, max: usize) -> Option<Vec<u8>> {
    let mut line = Vec::new();
    let mut byte = [0_u8; 256];
    let mut reader = stream;
    loop {
        let left = deadline.checked_duration_since(Instant::now())?;
        stream
            .set_read_timeout(Some(left.max(Duration::from_millis(1))))
            .ok()?;
        let read = reader.read(&mut byte).ok().filter(|read| *read > 0)?;
        line.extend_from_slice(&byte[..read]);
        if let Some(end) = line.iter().position(|byte| *byte == b'\n') {
            line.truncate(end);
            return (end <= max).then_some(line);
        }
        if line.len() > max {
            return None;
        }
    }
}

/// One request. Anything that is not exactly one well-formed request with a good secret is dropped with no answer.
fn handle(stream: &TcpStream, shared: &Shared) {
    let _ = stream.set_write_timeout(Some(READ_LIMIT));
    let Some(line) = read_line(stream, Instant::now() + READ_LIMIT, MAX_REQUEST) else {
        return;
    };
    let Ok(request) = serde_json::from_slice::<Value>(&line) else {
        return;
    };
    let text = |key: &str| request.get(key).and_then(Value::as_str);
    let (Some(secret), Some(nonce), Some(kind)) = (
        text("secret"),
        text("nonce").filter(|nonce| (8..=64).contains(&nonce.len())),
        text("kind").and_then(Kind::named),
    ) else {
        return;
    };
    let field = |key: &str| {
        request
            .get("fields")
            .and_then(|fields| fields.get(key))
            .and_then(Value::as_str)
            .filter(|value| value.len() <= MAX_FIELD)
            .map(str::to_owned)
    };
    let receiver = {
        let secrets = lock(&shared.secrets);
        // Every secret is compared, so how long it takes does not say how many bytes of one were right.
        let mut found = None;
        for (held, holder) in secrets.iter() {
            if same(held, secret) {
                found = Some(holder);
            }
        }
        let Some(holder) = found else {
            return;
        };
        let (sender, receiver) = channel();
        let session = holder.session.clone();
        let mut queue = lock(&shared.queue);
        if queue.len() >= MAX_QUEUED {
            return;
        }
        queue.push_back(Forwarded {
            session,
            kind,
            source: field("source"),
            cwd: field("cwd"),
            reply: sender,
        });
        receiver
    };
    let Ok(verdict) = receiver.recv_timeout(ANSWER_LIMIT) else {
        return;
    };
    let answer = json!({"nonce": nonce, "block": verdict.block});
    let mut out = answer.to_string().into_bytes();
    out.push(b'\n');
    let mut writer = stream;
    let _ = writer.write_all(&out);
}

/// The characters a path may hold to be put inside double quotes in a command an agent runs through a shell. PowerShell also ends
/// or starts a string at the typographic quotes (U+2018 to U+201E), so those are refused too.
pub(crate) fn quotable(text: &str) -> bool {
    !text.chars().any(|c| {
        c.is_control()
            || matches!(c, '"' | '$' | '`' | '\\' | '!' | '%')
            || ('\u{2018}'..='\u{201e}').contains(&c)
    })
}

/// `program [before] hook-forward --channel FILE KIND`, quoted for a shell: `None` when a path holds a character that
/// cannot be quoted safely, so no hook is written rather than one that runs something else.
pub(super) fn command_for(
    program: &str,
    before: &[String],
    channel: &Path,
    kind: Kind,
    refuse: bool,
) -> Option<String> {
    let slashed = |text: &str| text.replace('\\', "/");
    let mut parts = Vec::new();
    for each in core::iter::once(program).chain(before.iter().map(String::as_str)) {
        let each = slashed(each);
        if !quotable(&each) {
            return None;
        }
        parts.push(format!("\"{each}\""));
    }
    parts.push(COMMAND.to_owned());
    parts.push("--channel".to_owned());
    let channel = slashed(&channel.to_string_lossy());
    if !quotable(&channel) {
        return None;
    }
    parts.push(format!("\"{channel}\""));
    if refuse {
        // Not a secret: a forwarder that cannot read its channel still knows to stop what a guard guards.
        parts.push("--refuse".to_owned());
    }
    parts.push(kind.as_str().to_owned());
    Some(parts.join(" "))
}

/// Writes the session's plugin under `under`: the channel file and what the agent whose registry id is `harness` makes of the
/// commands that run the forwarder. `None` when a command cannot be quoted; an error when the agent has no hooks to give.
pub(super) fn write_plugin(
    under: &Path,
    program: &str,
    before: &[String],
    kinds: &[(Kind, bool)],
    channel: Vec<u8>,
    harness: Option<&str>,
) -> std::io::Result<Option<(Written, PluginDelivery)>> {
    let mut files = BTreeMap::new();
    files.insert(CHANNEL_FILE.to_owned(), channel);
    let written = Written::create(under, &files)?;
    let at = written.root().join(CHANNEL_FILE);
    let mut commands = Vec::new();
    for (kind, refuse) in kinds {
        let Some(command) = command_for(program, before, &at, *kind, *refuse) else {
            return Ok(None);
        };
        let hook_kind = match kind {
            Kind::Start => canoa::vendor::HookKind::Start,
            Kind::PreCompact => canoa::vendor::HookKind::PreCompact,
            Kind::Batch => canoa::vendor::HookKind::Batch,
        };
        commands.push(HookCommand::new(hook_kind, command));
    }
    let request = HooksRequest::new(commands, ANSWER_LIMIT.as_secs());
    let delivery = harness
        .and_then(|aos| crate::vendors::behave_aos(aos, |vendor| vendor.hooks_delivery(request)))
        .and_then(Result::ok)
        .flatten()
        .ok_or_else(|| std::io::Error::other("the agent gives no hooks"))?;
    for file in &delivery.files {
        written.add(&file.path, file.text.as_bytes())?;
    }
    Ok(Some((written, delivery.plugin)))
}

/// What `canoa hook-forward` does: reads the harness's payload from standard input, reports its named fields to the host
/// on the channel in `channel`, and returns whether the harness is to stop what it was about to do. It prints nothing.
///
/// # Errors
///
/// A message when the host did not answer and the channel's fail mode for `kind` is to stop; otherwise a forwarder that
/// is not answered, or the host's channel being gone, is no failure.
pub(crate) fn forward(
    kind: &str,
    channel: &Path,
    refuse: bool,
    payload: impl std::io::Read,
) -> Result<bool, String> {
    forward_over(kind, channel, refuse, payload, ask)
}

/// [`forward`] with the connection to the host made by `dial`, which is called only for an address on this computer.
fn forward_over(
    kind: &str,
    channel: &Path,
    refuse: bool,
    mut payload: impl std::io::Read,
    dial: impl FnOnce(SocketAddr, &Value, &str) -> Option<Verdict>,
) -> Result<bool, String> {
    let Some(kind) = Kind::named(kind) else {
        return Err("an event this forwarder does not know".to_owned());
    };
    let stop = |why: &str| {
        if refuse {
            Err(format!(
                "an overlay's hook that guards this could not be asked, so {why}"
            ))
        } else {
            Ok(false)
        }
    };
    let read = std::fs::metadata(channel)
        .ok()
        .filter(|meta| meta.len() <= 4096)
        .and_then(|_| std::fs::read(channel).ok())
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
    // A channel that cannot be read stops what a guard guards, as no answer does: whoever removed it is not the host.
    let Some(read) = read else {
        return stop("it was stopped");
    };
    let (Some(addr), Some(secret)) = (
        read.get("addr")
            .and_then(Value::as_str)
            .and_then(|addr| addr.parse::<SocketAddr>().ok())
            .filter(|addr| addr.ip().is_loopback()),
        read.get("secret").and_then(Value::as_str),
    ) else {
        return stop("it was stopped");
    };
    let mut bytes = Vec::new();
    let _ = (&mut payload).take(MAX_PAYLOAD).read_to_end(&mut bytes);
    let given: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    let mut fields = Map::new();
    for (from, to) in [("source", "source"), ("trigger", "source"), ("cwd", "cwd")] {
        if let Some(value) = given
            .get(from)
            .and_then(Value::as_str)
            .filter(|value| value.len() <= MAX_FIELD)
        {
            fields.insert(to.to_owned(), json!(value));
        }
    }
    let nonce = random_hex().map_err(|error| error.to_string())?;
    let request =
        json!({"secret": secret, "nonce": nonce, "kind": kind.as_str(), "fields": fields});
    let answered = dial(addr, &request, &nonce);
    match answered {
        // Only a compaction can be stopped.
        Some(verdict) => Ok(verdict.block && kind == Kind::PreCompact),
        None => stop("it was stopped"),
    }
}

/// The host's answer to `request`, when it came, was one line within bounds and echoed `nonce`.
fn ask(addr: SocketAddr, request: &Value, nonce: &str) -> Option<Verdict> {
    let mut stream = TcpStream::connect_timeout(&addr, CONNECT_LIMIT).ok()?;
    stream
        .set_read_timeout(Some(ANSWER_LIMIT + CONNECT_LIMIT))
        .ok()?;
    stream.set_write_timeout(Some(CONNECT_LIMIT)).ok()?;
    let mut line = request.to_string().into_bytes();
    line.push(b'\n');
    stream.write_all(&line).ok()?;
    let mut answer = Vec::new();
    std::io::BufReader::new(&stream)
        .take(u64::try_from(MAX_ANSWER + 1).unwrap_or(u64::MAX))
        .read_until(b'\n', &mut answer)
        .ok()?;
    if answer.len() > MAX_ANSWER {
        return None;
    }
    let answer: Value = serde_json::from_slice(&answer).ok()?;
    let block = answer.get("block")?.as_bool()?;
    if answer.get("nonce")?.as_str()? != nonce {
        return None;
    }
    Some(Verdict { block })
}

#[cfg(test)]
mod tests;
