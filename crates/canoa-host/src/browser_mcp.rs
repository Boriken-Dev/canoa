//! `canoa browser-mcp`: a browser's tools as an MCP server on standard input and output, for an agent that runs outside any session
//! of the host. It relays to the door of the Canoa on this computer (`@browser:NAME`) and holds no state but its connection. It
//! answers `initialize` itself, so a client starts whether or not Canoa runs; Canoa is started, as the browser extension's Start
//! does, only when a tool is called; and a connection that ends is made again. It ends when its input does.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "threads, streams and the clock are std's"
)]

use std::collections::HashMap;
use std::io::{BufRead, Read as _, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak, mpsc};
use std::time::{Duration, Instant};

use canoa::brand::{NAME, PROGRAM};
use coqui_acp_api::jsonrpc::{
    Carried, Message, Notification, Request, Response, RpcError, RpcId, code,
};
use coqui_acp_api::mcp::ToolResult;
use coqui_transport::Channel as _;
use serde::{Deserialize, Serialize};

use crate::client_tools::program::{self, Hello};
use crate::client_tools::{BROWSER_INSTRUCTIONS, MAX_MESSAGE, SERVER_PREFIX};
use crate::config::Layers;
use crate::home::Home;
use crate::native::{self, Launch, Shut};
use crate::pipe::PipeChannel;

/// How long a Canoa just started has to open its door.
const START_WAIT: Duration = Duration::from_secs(45);
/// How often the door is tried meanwhile.
const TRY_AGAIN: Duration = Duration::from_millis(200);
/// How often a client left without a connection is looked after: a Canoa the person opened later is found within it.
const LOOK: Duration = Duration::from_secs(5);
/// The longest a request waits for its answer: past every wait of the host's own.
const ANSWER_WAIT: Duration = Duration::from_secs(300);
/// Requests answered at once.
const MAX_CALLS: usize = 32;

/// What to serve, and how to reach it.
pub(crate) struct Settings {
    /// The name the browser's extension registers under (`edge`).
    pub(crate) browser: String,
    pub(crate) home: Home,
    pub(crate) layers: Layers,
    /// Whether this runs over ssh, where a program it started would be outside the person's desktop.
    pub(crate) remote: bool,
}

/// What `initialize` says of the client.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Asked {
    #[serde(rename = "clientInfo")]
    client: Client,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Client {
    name: String,
}

/// What a message of the host's is told apart by; the rest of it goes on as it came.
#[derive(Deserialize)]
struct Heard {
    #[serde(default)]
    id: Option<RpcId>,
    #[serde(default)]
    method: Option<String>,
}

#[derive(Serialize)]
struct Empty {}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One connection to the host.
struct Link {
    channel: PipeChannel,
    /// Who waits for which answer; none once the connection ended.
    waiting: Mutex<Option<HashMap<RpcId, mpsc::Sender<Vec<u8>>>>>,
}

impl Link {
    fn is_up(&self) -> bool {
        lock(&self.waiting).is_some()
    }

    /// The host's answer to the request `line`, or `None` when the connection ended without one.
    fn ask(&self, id: &RpcId, line: &[u8]) -> Option<Vec<u8>> {
        let (sender, receiver) = mpsc::channel();
        lock(&self.waiting).as_mut()?.insert(id.clone(), sender);
        let answer = self
            .channel
            .send(line)
            .ok()
            .and_then(|()| receiver.recv_timeout(ANSWER_WAIT).ok());
        if let Some(waiting) = lock(&self.waiting).as_mut() {
            waiting.remove(id);
        }
        answer
    }
}

/// The connection held, and the last reason there is none.
#[derive(Default)]
struct Held {
    link: Option<Arc<Link>>,
    shut: Option<(Instant, String)>,
}

struct Front<W> {
    settings: Settings,
    output: Mutex<W>,
    client: Mutex<String>,
    held: Mutex<Held>,
    calls: Mutex<Vec<RpcId>>,
    /// Whether the client has read a list of tools, which a new connection may have changed.
    listed: AtomicBool,
    ended: AtomicBool,
}

impl<W: Write + Send + 'static> Front<W> {
    fn write(&self, message: &[u8]) {
        if self.ended.load(Ordering::SeqCst) {
            return;
        }
        let mut line = message.to_vec();
        line.push(b'\n');
        let mut output = lock(&self.output);
        let _ = output.write_all(&line).and_then(|()| output.flush());
    }

    fn send<T: Serialize>(&self, message: &T) {
        if let Ok(message) = serde_json::to_vec(message) {
            self.write(&message);
        }
    }

    fn answer<R: Serialize>(&self, id: &RpcId, result: &R) {
        self.send(&Response::<&R, Carried>::ok(id.clone(), result));
    }

    fn fail(&self, id: &RpcId, code: i64, why: &str) {
        let error = RpcError::new(code, why);
        self.send(&Response::<Empty, Carried>::failed(id.clone(), error));
    }

    fn list_changed(&self) {
        if self.listed.load(Ordering::SeqCst) {
            self.send(&Notification::<Empty>::bare(
                "notifications/tools/list_changed",
            ));
        }
    }

    /// The connection, made when there is none; `start` also starts Canoa when it does not run. `Err` says what to do.
    fn link(self: &Arc<Self>, start: bool) -> Result<Arc<Link>, String> {
        let asked = Instant::now();
        let mut held = lock(&self.held);
        if let Some(link) = held.link.as_ref().filter(|link| link.is_up()) {
            return Ok(Arc::clone(link));
        }
        // Calls that waited here for one that failed are told the same, not each made to wait as long again.
        if let Some((_, why)) = held.shut.as_ref().filter(|(at, _)| start && *at > asked) {
            return Err(why.clone());
        }
        let link = self.connect(start);
        match &link {
            Ok(link) => held.link = Some(Arc::clone(link)),
            Err(why) if start => held.shut = Some((Instant::now(), why.clone())),
            Err(_) => {}
        }
        drop(held);
        if link.is_ok() {
            self.list_changed();
        }
        link
    }

    fn connect(self: &Arc<Self>, start: bool) -> Result<Arc<Link>, String> {
        let entry = format!("{}{}", native::BROWSER, self.settings.browser);
        let home = &self.settings.home;
        let until = Instant::now() + START_WAIT;
        let mut started = false;
        loop {
            match native::open_entry(home.dir(), "", &entry) {
                Ok(stream) => {
                    let channel = PipeChannel::new(stream, MAX_MESSAGE)
                        .map_err(|error| format!("{NAME} could not be reached: {error}."))?;
                    return self.attach(channel);
                }
                Err(Shut::Refused(why)) if why == "no such entry" => {
                    return Err(format!(
                        "The {NAME} that runs on this computer is older than this program and gives no browser's tools: ask the \
                         person to update it and start it again."
                    ));
                }
                Err(Shut::Refused(why)) => return Err(format!("{NAME} said no: {why}.")),
                Err(Shut::NotRunning) if !start => return Err(format!("{NAME} is not running.")),
                Err(Shut::NotRunning) => {}
            }
            if !started && !native::running(home) {
                self.start()?;
            }
            started = true;
            if self.ended.load(Ordering::SeqCst) || Instant::now() >= until {
                let why = native::door_error(home.dir())
                    .map_or_else(String::new, |why| format!(" ({why})"));
                return Err(format!(
                    "{NAME} runs, and its door for programs of this computer is not open{why}: ask the person to start it again."
                ));
            }
            std::thread::sleep(TRY_AGAIN);
        }
    }

    /// Starts the program `native install` recorded, as the extension's Start does.
    fn start(&self) -> Result<(), String> {
        if self.settings.remote {
            return Err(format!(
                "{NAME} is not running on that computer, and started over ssh it would run outside the person's desktop: ask the \
                 person to open {NAME} there, then call this again."
            ));
        }
        let launch = Launch::read(&self.settings.layers).map_err(|_| {
            format!(
                "{NAME} is not running, and no program is recorded to start it: ask the person to open {NAME}, or run `{PROGRAM} \
                 serve`, then call this again."
            )
        })?;
        launch
            .start(&self.settings.home)
            .map(drop)
            .map_err(|why| format!("{why}. Ask the person to open {NAME}, then call this again."))
    }

    /// Takes a connection the door opened: says who asks, and reads its messages on a thread of its own.
    fn attach(self: &Arc<Self>, channel: PipeChannel) -> Result<Arc<Link>, String> {
        let left = || format!("{NAME} closed the connection: call this again.");
        let hello = serde_json::to_vec(&Hello {
            client: lock(&self.client).clone(),
        })
        .map_err(|error| error.to_string())?;
        channel.send(&hello).map_err(|_| left())?;
        let link = Arc::new(Link {
            channel,
            waiting: Mutex::new(Some(HashMap::new())),
        });
        let (front, reads) = (Arc::downgrade(self), Arc::clone(&link));
        std::thread::Builder::new()
            .name("canoa-browser-link".to_owned())
            .spawn(move || Self::read(&front, &reads))
            .map_err(|error| error.to_string())?;
        Ok(link)
    }

    fn read(front: &Weak<Self>, link: &Link) {
        while let Ok(Some(bytes)) = link.channel.receive(None) {
            let Ok(heard) = serde_json::from_slice::<Heard>(&bytes) else {
                continue;
            };
            match (heard.id, heard.method) {
                (Some(id), None) => {
                    let waiter = lock(&link.waiting)
                        .as_mut()
                        .and_then(|waiting| waiting.remove(&id));
                    if let Some(waiter) = waiter {
                        let _ = waiter.send(bytes);
                    }
                }
                (None, Some(_)) => {
                    if let Some(front) = front.upgrade() {
                        front.write(&bytes);
                    }
                }
                _ => {}
            }
        }
        // Dropping the senders ends each wait.
        *lock(&link.waiting) = None;
        link.channel.close();
        if let Some(front) = front.upgrade() {
            front.list_changed();
        }
    }

    /// Answers `tools/list` and `tools/call`, whose message is `line`.
    fn relay(self: &Arc<Self>, request: &Request, line: &[u8]) {
        let id = &request.id;
        if request.method == "tools/list" {
            // Reading a list changes nothing, so one the connection ended under is asked again.
            let answer = (0..2).find_map(|_| self.link(false).ok()?.ask(id, line));
            self.listed.store(true, Ordering::SeqCst);
            return match answer {
                Some(answer) => self.write(&answer),
                None => self.answer(id, &program::unconnected(&self.settings.browser)),
            };
        }
        match self.link(true) {
            Err(why) => self.answer(id, &ToolResult::refused(why)),
            Ok(link) => match link.ask(id, line) {
                Some(answer) => self.write(&answer),
                None => self.answer(
                    id,
                    &ToolResult::refused(format!(
                        "{NAME} left before it answered, so whether this was done is not known: look at the page before you do \
                         it again."
                    )),
                ),
            },
        }
    }

    fn request(self: &Arc<Self>, request: Request, line: &[u8]) {
        let id = request.id.clone();
        match request.method.as_str() {
            "initialize" => {
                let params = serde_json::to_value(&request.params).unwrap_or_default();
                let asked = Asked::deserialize(&params).unwrap_or_default();
                *lock(&self.client) = asked.client.name;
                let result = crate::loopback::initialize_with(
                    &format!("{SERVER_PREFIX}{}", self.settings.browser),
                    &params,
                    true,
                    Some(BROWSER_INSTRUCTIONS),
                );
                self.answer(&id, &result);
            }
            "ping" => self.answer(&id, &Empty {}),
            "tools/list" | "tools/call" => {
                {
                    let mut calls = lock(&self.calls);
                    if calls.len() >= MAX_CALLS || calls.contains(&id) {
                        drop(calls);
                        return self.fail(&id, code::INVALID_REQUEST, "too many calls at once");
                    }
                    calls.push(id.clone());
                }
                let (front, line) = (Arc::clone(self), line.to_vec());
                let started = std::thread::Builder::new()
                    .name("canoa-browser-call".to_owned())
                    .spawn(move || {
                        front.relay(&request, &line);
                        lock(&front.calls).retain(|held| *held != request.id);
                    });
                if started.is_err() {
                    lock(&self.calls).retain(|held| *held != id);
                    self.fail(&id, code::INTERNAL, "the call could not be answered");
                }
            }
            _ => self.fail(&id, code::NO_METHOD, "no such method"),
        }
    }
}

/// Connects again when Canoa comes back, so the client hears its list of tools changed. Never starts Canoa.
fn look_after<W: Write + Send + 'static>(front: &Weak<Front<W>>) {
    loop {
        std::thread::sleep(LOOK);
        let Some(front) = front.upgrade() else {
            return;
        };
        if front.ended.load(Ordering::SeqCst) {
            return;
        }
        if front.listed.load(Ordering::SeqCst) {
            let _ = front.link(false);
        }
    }
}

/// Serves MCP messages, one a line, until `input` ends.
///
/// # Errors
///
/// When reading `input` fails, or a line is longer than any message the host takes.
pub(crate) fn serve<R: BufRead, W: Write + Send + 'static>(
    settings: Settings,
    mut input: R,
    output: W,
) -> std::io::Result<()> {
    let front = Arc::new(Front {
        settings,
        output: Mutex::new(output),
        client: Mutex::new(String::new()),
        held: Mutex::new(Held::default()),
        calls: Mutex::new(Vec::new()),
        listed: AtomicBool::new(false),
        ended: AtomicBool::new(false),
    });
    let watched = Arc::downgrade(&front);
    std::thread::Builder::new()
        .name("canoa-browser-look".to_owned())
        .spawn(move || look_after(&watched))?;
    let limit = u64::try_from(MAX_MESSAGE)
        .unwrap_or(u64::MAX)
        .saturating_add(1);
    let mut line = Vec::new();
    loop {
        line.clear();
        if (&mut input).take(limit).read_until(b'\n', &mut line)? == 0 {
            break;
        }
        if line.len() > MAX_MESSAGE {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "a message is longer than the host takes",
            ));
        }
        let text = line.trim_ascii();
        if text.is_empty() {
            continue;
        }
        match serde_json::from_slice::<Message>(text) {
            Ok(Message::Request(request)) => front.request(request, text),
            Ok(Message::Notification(_) | Message::Response(_)) => {}
            Err(_) => front.send(&Response::<Empty, Carried>::unaddressed(RpcError::new(
                code::INVALID_REQUEST,
                "one JSON-RPC 2.0 request or notification a line",
            ))),
        }
    }
    front.ended.store(true, Ordering::SeqCst);
    if let Some(link) = lock(&front.held).link.take() {
        link.channel.close();
    }
    Ok(())
}
