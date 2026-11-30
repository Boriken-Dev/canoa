//! A Docker or Podman engine on loopback (and, on Unix, on a socket) for tests: it answers the calls the `docker` controller makes the
//! way an engine does, keeps what is made, and records every request, so that a test reads exactly what the controller asked for. It
//! never leaves the machine and runs nothing: a container "runs" as a record, and a test ends one by hand.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a test names what it uses from std"
)]

use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use serde_json::{Value, json};

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One request the engine was sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recorded {
    /// The method.
    pub method: String,
    /// The path, with the API version in it.
    pub path: String,
    /// The query, decoded, as `key=value` joined by `&`.
    pub query: String,
    /// The body as it arrived.
    pub body: Vec<u8>,
}

impl Recorded {
    /// The body as JSON, when it is.
    #[must_use]
    pub fn json(&self) -> Option<Value> {
        serde_json::from_slice(&self.body).ok()
    }
}

#[derive(Clone, Debug)]
struct Made {
    id: String,
    name: String,
    body: Value,
    libpod: bool,
    running: bool,
    exit: Option<i32>,
    started: String,
    file: Option<(String, Vec<u8>, u32, u64)>,
    port: u16,
}

#[derive(Debug)]
struct Inner {
    podman: bool,
    options: Vec<String>,
    images: BTreeSet<String>,
    containers: Vec<Made>,
    volumes: Vec<(String, Value)>,
    requests: Vec<Recorded>,
    failures: Vec<(String, String, u16)>,
    pull_error: Option<String>,
    end_at_start: bool,
    next: u64,
}

/// A container engine on loopback, stopped when it is dropped.
pub struct Standin {
    address: SocketAddr,
    #[cfg(unix)]
    socket: Option<std::path::PathBuf>,
    state: Arc<Mutex<Inner>>,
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

impl Standin {
    /// A Docker engine with no user namespace: root inside a container is root on the machine.
    ///
    /// # Panics
    ///
    /// When loopback cannot be bound.
    #[must_use]
    pub fn docker() -> Self {
        Self::with(false, Vec::new(), None)
    }

    /// A Podman engine, rootful, which maps ids for one container.
    ///
    /// # Panics
    ///
    /// When loopback cannot be bound.
    #[must_use]
    pub fn podman() -> Self {
        Self::with(true, Vec::new(), None)
    }

    /// An engine of the same kind that says it runs with `option` among its security options (`name=userns`, `name=rootless`).
    ///
    /// # Panics
    ///
    /// When loopback cannot be bound.
    #[must_use]
    pub fn with_option(self, option: &str) -> Self {
        lock(&self.state).options.push(option.to_owned());
        self
    }

    /// A Docker engine that listens on the Unix socket `path` as well as on loopback.
    ///
    /// # Panics
    ///
    /// When the socket cannot be bound.
    #[cfg(unix)]
    #[must_use]
    pub fn docker_on_socket(path: &std::path::Path) -> Self {
        Self::with(false, Vec::new(), Some(path.to_path_buf()))
    }

    fn with(podman: bool, options: Vec<String>, socket: Option<std::path::PathBuf>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("loopback binds");
        listener.set_nonblocking(true).expect("non-blocking");
        let address = listener.local_addr().expect("address");
        let state = Arc::new(Mutex::new(Inner {
            podman,
            options,
            images: BTreeSet::new(),
            containers: Vec::new(),
            volumes: Vec::new(),
            requests: Vec::new(),
            failures: Vec::new(),
            pull_error: None,
            end_at_start: false,
            next: 0,
        }));
        let stop = Arc::new(AtomicBool::new(false));
        #[cfg(unix)]
        let unix_listener = socket.as_ref().map(|path| {
            let listener = std::os::unix::net::UnixListener::bind(path).expect("the socket binds");
            listener.set_nonblocking(true).expect("non-blocking");
            listener
        });
        #[cfg(not(unix))]
        let _ = socket;
        let accept = {
            let (state, stop) = (Arc::clone(&state), Arc::clone(&stop));
            thread::spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    let mut idle = true;
                    if let Ok((stream, _)) = listener.accept() {
                        idle = false;
                        let state = Arc::clone(&state);
                        thread::spawn(move || {
                            if stream.set_nonblocking(false).is_ok()
                                && stream
                                    .set_read_timeout(Some(Duration::from_secs(5)))
                                    .is_ok()
                            {
                                serve(stream, &state);
                            }
                        });
                    }
                    #[cfg(unix)]
                    if let Some(unix) = &unix_listener
                        && let Ok((stream, _)) = unix.accept()
                    {
                        idle = false;
                        let state = Arc::clone(&state);
                        thread::spawn(move || {
                            if stream.set_nonblocking(false).is_ok()
                                && stream
                                    .set_read_timeout(Some(Duration::from_secs(5)))
                                    .is_ok()
                            {
                                serve(stream, &state);
                            }
                        });
                    }
                    if idle {
                        thread::sleep(Duration::from_millis(5));
                    }
                }
            })
        };
        Self {
            address,
            #[cfg(unix)]
            socket,
            state,
            stop,
            accept: Some(accept),
        }
    }

    /// The engine's address, which the controller's `address` names.
    #[must_use]
    pub fn url(&self) -> String {
        format!("tcp://{}", self.address)
    }

    /// The Unix socket the engine also listens on, when it was made with one.
    #[cfg(unix)]
    #[must_use]
    pub fn socket(&self) -> Option<&std::path::Path> {
        self.socket.as_deref()
    }

    /// Makes `image` present, as if it were loaded.
    pub fn add_image(&self, image: &str) {
        lock(&self.state).images.insert(image.to_owned());
    }

    /// Whether the engine holds `image`.
    #[must_use]
    pub fn has_image(&self, image: &str) -> bool {
        lock(&self.state).images.contains(image)
    }

    /// Makes every pull fail, after it began, with `why`.
    pub fn fail_pulls(&self, why: &str) {
        lock(&self.state).pull_error = Some(why.to_owned());
    }

    /// Every request, in the order they came.
    #[must_use]
    pub fn requests(&self) -> Vec<Recorded> {
        lock(&self.state).requests.clone()
    }

    /// The `METHOD path` of every request, without the API version, in the order they came.
    #[must_use]
    pub fn calls(&self) -> Vec<String> {
        lock(&self.state)
            .requests
            .iter()
            .map(|each| format!("{} {}", each.method, strip_version(&each.path)))
            .collect()
    }

    /// The body of the request that made the container `name`, and whether it was Podman's own form.
    #[must_use]
    pub fn created(&self, name: &str) -> Option<(Value, bool)> {
        lock(&self.state)
            .containers
            .iter()
            .find(|each| each.name == name)
            .map(|each| (each.body.clone(), each.libpod))
    }

    /// The names of the containers the engine holds, running or not.
    #[must_use]
    pub fn containers(&self) -> Vec<String> {
        lock(&self.state)
            .containers
            .iter()
            .map(|each| each.name.clone())
            .collect()
    }

    /// Whether the container `name` runs.
    #[must_use]
    pub fn running(&self, name: &str) -> bool {
        lock(&self.state)
            .containers
            .iter()
            .any(|each| each.name == name && each.running)
    }

    /// The names of the volumes the engine holds.
    #[must_use]
    pub fn volumes(&self) -> Vec<String> {
        lock(&self.state)
            .volumes
            .iter()
            .map(|(name, _)| name.clone())
            .collect()
    }

    /// The file put into the container `name`: its path, text, mode and owner.
    #[must_use]
    pub fn file_in(&self, name: &str) -> Option<(String, String, u32, u64)> {
        lock(&self.state)
            .containers
            .iter()
            .find(|each| each.name == name)
            .and_then(|each| each.file.clone())
            .map(|(path, bytes, mode, owner)| {
                (
                    path,
                    String::from_utf8_lossy(&bytes).into_owned(),
                    mode,
                    owner,
                )
            })
    }

    /// The host's own exit: the container `name` ends with `code`, and stays.
    pub fn exit(&self, name: &str, code: i32) {
        if let Some(each) = lock(&self.state)
            .containers
            .iter_mut()
            .find(|each| each.name == name)
        {
            each.running = false;
            each.exit = Some(code);
        }
    }

    /// Every container starts and ends at once with status 1, as one whose command fails does.
    pub fn end_at_start(&self) {
        lock(&self.state).end_at_start = true;
    }

    /// Answers every request whose method is `method` and path contains `fragment` with `status`.
    pub fn fail(&self, method: &str, fragment: &str, status: u16) {
        lock(&self.state)
            .failures
            .push((method.to_owned(), fragment.to_owned(), status));
    }
}

impl Drop for Standin {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(accept) = self.accept.take() {
            let _ = accept.join();
        }
        #[cfg(unix)]
        if let Some(path) = &self.socket {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn strip_version(path: &str) -> String {
    let mut parts = path.trim_start_matches('/').splitn(2, '/');
    match (parts.next(), parts.next()) {
        (Some(first), Some(rest))
            if first.starts_with('v') && first[1..].starts_with(|c: char| c.is_ascii_digit()) =>
        {
            format!("/{rest}")
        }
        _ => path.to_owned(),
    }
}

pub(crate) struct Request {
    pub(crate) method: String,
    pub(crate) path: String,
    pub(crate) query: Vec<(String, String)>,
    pub(crate) body: Vec<u8>,
    pub(crate) authorization: Option<String>,
}

pub(crate) fn read_request<S: Read>(stream: &mut S) -> Option<Request> {
    let mut buffer = Vec::new();
    let mut chunk = [0_u8; 8192];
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
                .map(|value| value.trim().to_owned());
            let target = parsed.path.unwrap_or("/").to_owned();
            let method = parsed.method.unwrap_or("GET").to_owned();
            while buffer.len() < end + length {
                let read = stream.read(&mut chunk).ok()?;
                if read == 0 {
                    return None;
                }
                buffer.extend_from_slice(&chunk[..read]);
            }
            let (path, query) = target.split_once('?').unwrap_or((&target, ""));
            let query = url::form_urlencoded::parse(query.as_bytes())
                .map(|(key, value)| (key.into_owned(), value.into_owned()))
                .collect();
            return Some(Request {
                method,
                path: path.to_owned(),
                query,
                body: buffer[end..end + length].to_vec(),
                authorization,
            });
        }
        let read = stream.read(&mut chunk).ok()?;
        if read == 0 {
            return None;
        }
        buffer.extend_from_slice(&chunk[..read]);
    }
}

pub(crate) fn respond<S: Write>(stream: &mut S, status: u16, content_type: &str, body: &[u8]) {
    let reason = match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        304 => "Not Modified",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        409 => "Conflict",
        _ => "Error",
    };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn serve<S: Read + Write>(mut stream: S, state: &Mutex<Inner>) {
    let Some(request) = read_request(&mut stream) else {
        return;
    };
    let query_text = request
        .query
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>()
        .join("&");
    let (status, content_type, body) = {
        let mut held = lock(state);
        held.requests.push(Recorded {
            method: request.method.clone(),
            path: request.path.clone(),
            query: query_text,
            body: request.body.clone(),
        });
        let injected = held
            .failures
            .iter()
            .find(|(method, fragment, _)| {
                *method == request.method && request.path.contains(fragment.as_str())
            })
            .map(|(_, _, status)| *status);
        match injected {
            Some(status) => (
                status,
                "application/json",
                json!({"message": "refused by the stand-in"})
                    .to_string()
                    .into_bytes(),
            ),
            None => route(&mut held, &request),
        }
    };
    respond(&mut stream, status, content_type, &body);
}

type Answer = (u16, &'static str, Vec<u8>);

fn json_answer(status: u16, value: &Value) -> Answer {
    (status, "application/json", value.to_string().into_bytes())
}

fn message(status: u16, why: &str) -> Answer {
    json_answer(status, &json!({"message": why}))
}

fn query<'a>(request: &'a Request, key: &str) -> Option<&'a str> {
    request
        .query
        .iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.as_str())
}

fn labels_match(filters: Option<&str>, labels: &Value) -> bool {
    let Some(filters) = filters.and_then(|text| serde_json::from_str::<Value>(text).ok()) else {
        return true;
    };
    filters
        .get("label")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .all(|wanted| {
            wanted
                .split_once('=')
                .is_some_and(|(key, value)| labels.get(key).and_then(Value::as_str) == Some(value))
        })
}

fn labels_of(made: &Made) -> Value {
    made.body
        .get("Labels")
        .or_else(|| made.body.get("labels"))
        .cloned()
        .unwrap_or(Value::Null)
}

fn state_name(made: &Made) -> &'static str {
    if made.running {
        "running"
    } else if made.exit.is_some() {
        "exited"
    } else {
        "created"
    }
}

fn find<'a>(held: &'a mut Inner, key: &str) -> Option<&'a mut Made> {
    held.containers
        .iter_mut()
        .find(|each| each.name == key || each.id == key)
}

fn mounts_volume(made: &Made, volume: &str) -> bool {
    let compat = made
        .body
        .pointer("/HostConfig/Mounts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .any(|mount| mount.get("Source").and_then(Value::as_str) == Some(volume));
    let libpod = made
        .body
        .get("volumes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .any(|mount| mount.get("Name").and_then(Value::as_str) == Some(volume));
    compat || libpod
}

#[allow(
    clippy::too_many_lines,
    reason = "one arm for each call an engine answers"
)]
fn route(held: &mut Inner, request: &Request) -> Answer {
    let stripped = strip_version(&request.path);
    let (libpod, path) = stripped
        .strip_prefix("/libpod")
        .map_or((false, stripped.as_str()), |rest| (true, rest));
    let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
    match (request.method.as_str(), parts.as_slice()) {
        ("GET", ["version"]) => {
            let components = if held.podman {
                json!([{"Name": "Podman Engine", "Version": "5.2.0"}])
            } else {
                json!([{"Name": "Engine", "Version": "27.0.0"}])
            };
            json_answer(
                200,
                &json!({"Components": components, "ApiVersion": "1.43"}),
            )
        }
        ("GET", ["info"]) => json_answer(200, &json!({"SecurityOptions": held.options})),
        ("GET", ["images", middle @ .., "json"]) => {
            if held.images.contains(&middle.join("/")) {
                json_answer(200, &json!({"Id": "sha256:0"}))
            } else {
                message(404, "No such image")
            }
        }
        ("POST", ["images", "create"]) => {
            if let Some(why) = &held.pull_error {
                let line = json!({"error": why}).to_string();
                return (
                    200,
                    "application/json",
                    format!("{{\"status\":\"Pulling\"}}\n{line}\n").into_bytes(),
                );
            }
            let from = query(request, "fromImage").unwrap_or_default();
            let image = query(request, "tag")
                .map_or_else(|| from.to_owned(), |tag| format!("{from}:{tag}"));
            held.images.insert(image);
            (
                200,
                "application/json",
                b"{\"status\":\"Downloaded\"}\n".to_vec(),
            )
        }
        ("POST", ["containers", "create"]) => {
            let Ok(body) = serde_json::from_slice::<Value>(&request.body) else {
                return message(400, "not JSON");
            };
            let name = if libpod {
                body.get("name").and_then(Value::as_str).map(str::to_owned)
            } else {
                query(request, "name").map(str::to_owned)
            }
            .unwrap_or_default();
            if held.containers.iter().any(|each| each.name == name) {
                return message(409, "the name is in use");
            }
            held.next += 1;
            let id = format!("{:064x}", held.next);
            held.containers.push(Made {
                id: id.clone(),
                name,
                body,
                libpod,
                running: false,
                exit: None,
                started: String::from("0001-01-01T00:00:00Z"),
                file: None,
                port: 0,
            });
            json_answer(201, &json!({"Id": id, "Warnings": []}))
        }
        ("PUT", ["containers", id, "archive"]) => {
            let directory = query(request, "path").unwrap_or("/").to_owned();
            let Some(made) = find(held, id) else {
                return message(404, "No such container");
            };
            let mut archive = tar::Archive::new(request.body.as_slice());
            let Ok(mut entries) = archive.entries() else {
                return message(400, "not a tar archive");
            };
            let Some(Ok(mut entry)) = entries.next() else {
                return message(400, "an empty archive");
            };
            let mut bytes = Vec::new();
            let name = entry
                .path()
                .map(|path| path.to_string_lossy().into_owned())
                .unwrap_or_default();
            let (mode, owner) = (
                entry.header().mode().unwrap_or(0),
                entry.header().uid().unwrap_or(0),
            );
            let _ = entry.read_to_end(&mut bytes);
            made.file = Some((
                format!("{}/{name}", directory.trim_end_matches('/')),
                bytes,
                mode,
                owner,
            ));
            (200, "application/json", Vec::new())
        }
        ("GET", ["containers", id, "archive"]) => {
            let Some(made) = find(held, id) else {
                return message(404, "No such container");
            };
            let wanted = query(request, "path").unwrap_or_default().to_owned();
            match &made.file {
                Some((path, bytes, mode, owner)) if *path == wanted => {
                    let mut builder = tar::Builder::new(Vec::new());
                    let mut header = tar::Header::new_ustar();
                    header.set_size(bytes.len() as u64);
                    header.set_mode(*mode);
                    header.set_uid(*owner);
                    let name = path.rsplit('/').next().unwrap_or("file");
                    if builder
                        .append_data(&mut header, name, bytes.as_slice())
                        .is_err()
                    {
                        return message(500, "tar");
                    }
                    (
                        200,
                        "application/x-tar",
                        builder.into_inner().unwrap_or_default(),
                    )
                }
                _ => message(404, "Could not find the file in the container"),
            }
        }
        ("POST", ["containers", id, "start"]) => {
            let end = held.end_at_start;
            let mut next_port = 40_000 + u16::try_from(held.next % 20_000).unwrap_or(0);
            let Some(made) = find(held, id) else {
                return message(404, "No such container");
            };
            if made.running {
                return (304, "application/json", Vec::new());
            }
            made.started = String::from("2026-11-30T10:20:30.000000000Z");
            if end {
                made.running = false;
                made.exit = Some(1);
            } else {
                made.running = true;
                made.exit = None;
            }
            if made.port == 0 {
                next_port += 1;
                made.port = next_port;
            }
            (204, "application/json", Vec::new())
        }
        ("POST", ["containers", id, "stop"]) => {
            let Some(made) = find(held, id) else {
                return message(404, "No such container");
            };
            if made.running {
                made.running = false;
                made.exit = Some(0);
                (204, "application/json", Vec::new())
            } else {
                (304, "application/json", Vec::new())
            }
        }
        ("DELETE", ["containers", id]) => {
            let force = query(request, "force") == Some("true");
            let Some(made) = find(held, id) else {
                return message(404, "No such container");
            };
            if made.running && !force {
                return message(409, "the container runs");
            }
            let name = made.name.clone();
            held.containers.retain(|each| each.name != name);
            (204, "application/json", Vec::new())
        }
        ("GET", ["containers", "json"]) => {
            let filters = query(request, "filters");
            let all = query(request, "all") == Some("true");
            let listed: Vec<Value> = held
                .containers
                .iter()
                .filter(|each| (all || each.running) && labels_match(filters, &labels_of(each)))
                .map(|each| {
                    json!({"Id": each.id, "Names": [format!("/{}", each.name)], "Labels": labels_of(each), "State": state_name(each)})
                })
                .collect();
            json_answer(200, &Value::Array(listed))
        }
        ("GET", ["containers", id, "json"]) => {
            let Some(made) = find(held, id) else {
                return message(404, "No such container");
            };
            let exposed = made
                .body
                .get("ExposedPorts")
                .and_then(Value::as_object)
                .and_then(|ports| ports.keys().next().cloned());
            let published = made.body.pointer("/HostConfig/PortBindings").is_some() && made.running;
            let ports = match (&exposed, published) {
                (Some(key), true) => {
                    json!({ key: [{"HostIp": "127.0.0.1", "HostPort": made.port.to_string()}] })
                }
                _ => json!({}),
            };
            json_answer(
                200,
                &json!({
                    "Id": made.id,
                    "Name": format!("/{}", made.name),
                    "State": {
                        "Status": state_name(made),
                        "Running": made.running,
                        "Restarting": false,
                        "ExitCode": made.exit.unwrap_or(0),
                        "StartedAt": made.started,
                    },
                    "Config": {"Labels": labels_of(made)},
                    "NetworkSettings": {"Ports": ports},
                }),
            )
        }
        ("POST", ["volumes", "create"]) => {
            let Ok(body) = serde_json::from_slice::<Value>(&request.body) else {
                return message(400, "not JSON");
            };
            let name = body
                .get("Name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let labels = body.get("Labels").cloned().unwrap_or(Value::Null);
            if !held.volumes.iter().any(|(each, _)| *each == name) {
                held.volumes.push((name.clone(), labels.clone()));
            }
            json_answer(201, &json!({"Name": name, "Labels": labels}))
        }
        ("GET", ["volumes"]) => {
            let filters = query(request, "filters");
            let listed: Vec<Value> = held
                .volumes
                .iter()
                .filter(|(_, labels)| labels_match(filters, labels))
                .map(|(name, labels)| json!({"Name": name, "Labels": labels}))
                .collect();
            json_answer(200, &json!({"Volumes": listed, "Warnings": []}))
        }
        ("GET", ["volumes", name]) => held
            .volumes
            .iter()
            .find(|(each, _)| each == name)
            .map_or_else(
                || message(404, "No such volume"),
                |(name, labels)| json_answer(200, &json!({"Name": name, "Labels": labels})),
            ),
        ("DELETE", ["volumes", name]) => {
            if !held.volumes.iter().any(|(each, _)| each == name) {
                return message(404, "No such volume");
            }
            if held.containers.iter().any(|each| mounts_volume(each, name)) {
                return message(409, "the volume is in use");
            }
            held.volumes.retain(|(each, _)| each != name);
            (204, "application/json", Vec::new())
        }
        _ => message(404, "page not found"),
    }
}
