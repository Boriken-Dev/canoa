//! A ntfy-style server on loopback for tests: it takes a notice published as JSON at its root, a plain text posted to a topic (what a
//! phone's button does), serves a topic's JSON stream and deletes a notice. It records everything it was sent, and never leaves the
//! machine.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a test names what it uses from std"
)]

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One notice published as JSON at the server's root.
#[derive(Clone, Debug, PartialEq)]
pub struct Published {
    /// The topic it names.
    pub topic: String,
    /// The JSON as it arrived.
    pub body: Value,
    /// The `authorization` header it came with.
    pub authorization: Option<String>,
}

#[derive(Default)]
struct State {
    /// Every message of every topic, in the order they came: what a stream of the topic replays.
    messages: Vec<(String, Value)>,
    published: Vec<Published>,
    deleted: Vec<(String, String)>,
    /// The token a request must carry, when the server asks for one.
    token: Option<String>,
    /// A status every request is answered with instead, when set.
    refusing: Option<u16>,
    next: u64,
}

/// A ntfy-style server on loopback, stopped when it is dropped.
pub struct Standin {
    address: SocketAddr,
    state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
    accept: Option<JoinHandle<()>>,
}

impl core::fmt::Debug for Standin {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Standin")
            .field("address", &self.address)
            .finish_non_exhaustive()
    }
}

/// How long a stream of a topic stays open when nothing ends it.
const HOLD: Duration = Duration::from_secs(20);

impl Standin {
    /// A server that takes any request.
    ///
    /// # Panics
    ///
    /// When loopback cannot be bound.
    #[must_use]
    pub fn start() -> Self {
        Self::with(None)
    }

    /// A server that answers 401 to a request that does not carry `Authorization: Bearer TOKEN`.
    ///
    /// # Panics
    ///
    /// When loopback cannot be bound.
    #[must_use]
    pub fn requiring(token: &str) -> Self {
        Self::with(Some(token.to_owned()))
    }

    fn with(token: Option<String>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("loopback binds");
        listener.set_nonblocking(true).expect("non-blocking");
        let address = listener.local_addr().expect("address");
        let state = Arc::new(Mutex::new(State {
            token,
            ..State::default()
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let accept = {
            let (state, stop) = (Arc::clone(&state), Arc::clone(&stop));
            thread::spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let (state, stop) = (Arc::clone(&state), Arc::clone(&stop));
                            thread::spawn(move || serve(stream, &state, &stop));
                        }
                        Err(_) => thread::sleep(Duration::from_millis(5)),
                    }
                }
            })
        };
        Self {
            address,
            state,
            stop,
            accept: Some(accept),
        }
    }

    /// The server's address, which a notifier entry's `server` names.
    #[must_use]
    pub fn url(&self) -> String {
        format!("http://{}", self.address)
    }

    /// The notices published as JSON at the root, oldest first.
    #[must_use]
    pub fn published(&self) -> Vec<Published> {
        lock(&self.state).published.clone()
    }

    /// The `(topic, id)` of each notice deleted.
    #[must_use]
    pub fn deleted(&self) -> Vec<(String, String)> {
        lock(&self.state).deleted.clone()
    }

    /// What the phone's button does: `text` is posted to `topic`.
    pub fn answer(&self, topic: &str, text: &str) {
        post(&self.state, topic, text);
    }

    /// Every request is answered with `status` from now on, which a test uses to say the server refuses.
    pub fn refuse(&self, status: u16) {
        lock(&self.state).refusing = Some(status);
    }
}

impl Drop for Standin {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(accept) = self.accept.take() {
            let _ = accept.join();
        }
    }
}

fn post(state: &Mutex<State>, topic: &str, text: &str) -> String {
    let mut held = lock(state);
    held.next += 1;
    let id = format!("msg{}", held.next);
    held.messages.push((
        topic.to_owned(),
        json!({"id": id, "time": 0, "event": "message", "topic": topic, "message": text}),
    ));
    id
}

struct Request {
    method: String,
    path: String,
    query: String,
    authorization: Option<String>,
    body: Vec<u8>,
}

fn read_request(stream: &mut TcpStream) -> Option<Request> {
    // A socket accepted from a non-blocking listener is non-blocking too on Windows: a read before the request arrives would fail.
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let mut buffer = Vec::new();
    let mut chunk = [0_u8; 4096];
    loop {
        let mut headers = [httparse::EMPTY_HEADER; 32];
        let mut parsed = httparse::Request::new(&mut headers);
        if let Ok(httparse::Status::Complete(end)) = parsed.parse(&buffer) {
            let length = parsed
                .headers
                .iter()
                .find(|header| header.name.eq_ignore_ascii_case("content-length"))
                .and_then(|header| core::str::from_utf8(header.value).ok())
                .and_then(|value| value.trim().parse::<usize>().ok())
                .unwrap_or(0);
            let authorization = parsed
                .headers
                .iter()
                .find(|header| header.name.eq_ignore_ascii_case("authorization"))
                .and_then(|header| core::str::from_utf8(header.value).ok())
                .map(str::to_owned);
            let target = parsed.path.unwrap_or("/");
            let (path, query) = target.split_once('?').unwrap_or((target, ""));
            let method = parsed.method.unwrap_or("GET").to_owned();
            let (path, query) = (path.to_owned(), query.to_owned());
            while buffer.len() < end + length {
                let read = stream.read(&mut chunk).ok()?;
                if read == 0 {
                    return None;
                }
                buffer.extend_from_slice(&chunk[..read]);
            }
            return Some(Request {
                method,
                path,
                query,
                authorization,
                body: buffer[end..end + length].to_vec(),
            });
        }
        let read = stream.read(&mut chunk).ok()?;
        if read == 0 {
            return None;
        }
        buffer.extend_from_slice(&chunk[..read]);
    }
}

fn respond(stream: &mut TcpStream, status: u16, body: &str) {
    let reason = match status {
        200 => "OK",
        401 => "Unauthorized",
        404 => "Not Found",
        _ => "Error",
    };
    let _ = write!(
        stream,
        "HTTP/1.1 {status} {reason}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
}

fn chunk(stream: &mut TcpStream, line: &str) -> std::io::Result<()> {
    write!(stream, "{:x}\r\n{line}\r\n", line.len())?;
    stream.flush()
}

fn serve(mut stream: TcpStream, state: &Mutex<State>, stop: &AtomicBool) {
    let Some(request) = read_request(&mut stream) else {
        return;
    };
    let (token, refusing) = {
        let held = lock(state);
        (held.token.clone(), held.refusing)
    };
    if let Some(status) = refusing {
        return respond(&mut stream, status, "{}");
    }
    if let Some(token) = token
        && request.authorization.as_deref() != Some(&format!("Bearer {token}"))
    {
        return respond(&mut stream, 401, r#"{"error":"unauthorized"}"#);
    }
    let segments: Vec<&str> = request.path.trim_matches('/').split('/').collect();
    match (request.method.as_str(), segments.as_slice()) {
        ("POST", [""]) => {
            let Ok(body) = serde_json::from_slice::<Value>(&request.body) else {
                return respond(&mut stream, 400, r#"{"error":"not JSON"}"#);
            };
            let topic = body
                .get("topic")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let message = body
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            lock(state).published.push(Published {
                topic: topic.clone(),
                body,
                authorization: request.authorization.clone(),
            });
            let id = post(state, &topic, &message);
            respond(
                &mut stream,
                200,
                &json!({"id": id, "event": "message", "topic": topic}).to_string(),
            );
        }
        ("POST", [topic]) => {
            let id = post(state, topic, &String::from_utf8_lossy(&request.body));
            respond(&mut stream, 200, &json!({"id": id}).to_string());
        }
        ("DELETE", [topic, id]) => {
            lock(state)
                .deleted
                .push(((*topic).to_owned(), (*id).to_owned()));
            respond(&mut stream, 200, "{}");
        }
        ("GET", [topic, "json"]) => stream_topic(&mut stream, state, stop, topic, &request.query),
        _ => respond(&mut stream, 404, r#"{"error":"not found"}"#),
    }
}

/// Replays the topic's messages and then sends each new one as it comes, until the client goes or [`HOLD`] passes.
fn stream_topic(
    stream: &mut TcpStream,
    state: &Mutex<State>,
    stop: &AtomicBool,
    topic: &str,
    _query: &str,
) {
    let head = "HTTP/1.1 200 OK\r\ncontent-type: application/x-ndjson\r\ntransfer-encoding: chunked\r\nconnection: close\r\n\r\n";
    if stream.write_all(head.as_bytes()).is_err() {
        return;
    }
    let open = json!({"id": "open", "time": 0, "event": "open", "topic": topic});
    if chunk(stream, &format!("{open}\n")).is_err() {
        return;
    }
    let (mut sent, until) = (0, Instant::now() + HOLD);
    while !stop.load(Ordering::SeqCst) && Instant::now() < until {
        let fresh: Vec<Value> = {
            let held = lock(state);
            let all: Vec<&Value> = held
                .messages
                .iter()
                .filter(|(each, _)| each == topic)
                .map(|(_, message)| message)
                .collect();
            let fresh = all[sent.min(all.len())..]
                .iter()
                .map(|message| (*message).clone())
                .collect();
            sent = all.len();
            fresh
        };
        for message in fresh {
            if chunk(stream, &format!("{message}\n")).is_err() {
                return;
            }
        }
        thread::sleep(Duration::from_millis(10));
    }
    let _ = stream.write_all(b"0\r\n\r\n");
}
