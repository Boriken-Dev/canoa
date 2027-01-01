//! The guard of a test process: every [`Network`](batey_net::network::Network) made while the `test-guard` feature is on leaves through a
//! proxy on loopback that refuses everyone, whichever comes first, the network or the test's own setup of its environment.
//!
//! A resolver reads the proxy variables once, when it is built, so a network made before the variables were set would go straight
//! out; this one does not read them. Every connection a network makes (`agent`, `tunnel`, `secure_tunnel`) asks a resolver of the
//! guard's, which answers the refusing proxy for every address but loopback (`NO_PROXY`: `localhost`, `127.0.0.1`, `::1`), which a
//! test reaches as it always did. What the network says of its settings (`resolver`, `goes_direct`, `child_variables`) is still
//! what the settings say, so a test of a route's words needs no stand-in. A setting that names a proxy on loopback (a test's own
//! stand-in) is left as it is; one that says "no proxy", the system's, or a proxy elsewhere is replaced for connecting.
//!
//! The refusing proxy ends the process on its first request and names it, with the test that made it when that is known (the
//! thread's name when the resolver was asked, which is the test's own thread for the one thread that makes the request). With
//! `CANOA_DIAL_LOG` set to a file it writes each request there instead, answers `403` and goes on, so one run finds every test that
//! dials. [`variables`] are what a process sets so that a client which does not use a [`Network`](batey_net::network::Network) (a bare `ureq`
//! agent, a program a test starts) reaches the same proxy.
//!
//! A suite that would rather have the one test fail holds a [`watch`] in each of its tests: while any is held, a request is answered
//! `403`, written down, and the watch of the test that made it fails that test when it is dropped. A suite that holds none keeps
//! the default.
//!
//! The guard is on in every process that has the feature, until [`program`] says the process is a program a person runs; the
//! decision is made at each connection ([`active`]), so a feature that unifies into a built program changes nothing it does.
//!
//! Not seen: a client that opens its own socket, and a PAC script a test names (its answer is the test's own: the scripts of
//! `canoa-host`'s tests name a proxy on loopback, or `DIRECT` for an address on loopback).

use alloc::collections::{BTreeMap, VecDeque};
use alloc::string::{String, ToString as _};
use alloc::vec::Vec;
use core::net::{IpAddr, SocketAddr};
use core::sync::atomic::{AtomicBool, Ordering};
use std::io::{BufRead as _, BufReader, Write as _};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock, PoisonError};

use coqui_syshttp::proxy::{Error, ProxySource};
use coqui_syshttp::{BypassRules, Dialect, Proxy, Resolver, ResolverBuilder};

use batey_net::settings::ProxyChoice;

/// The names a test reaches directly.
pub const EXEMPT: [&str; 4] = ["localhost", "127.0.0.1", "::1", "[::1]"];

/// The variable a test process sets for itself and every program it starts: the environment says this is a test, so the guard is
/// on in a program of Canoa's own too (a host a test started stays guarded).
pub const TEST_VARIABLE: &str = "CANOA_TEST_PROCESS";

/// How many addresses are remembered with the thread that asked about them; the oldest is forgotten past it.
const ASKERS: usize = 256;

/// The variable that names a file each caught request is written to, in place of ending the process.
pub const LOG_VARIABLE: &str = "CANOA_DIAL_LOG";

/// A request the guard refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dial {
    /// The request line: `CONNECT host:port HTTP/1.1`, or the plain request's.
    pub request: String,
    /// The thread that asked which proxy to use for the address, by its name, when a network was asked.
    pub test: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    End,
    Record,
}

struct State {
    mode: Mode,
    caught: Vec<Dial>,
    /// `host:port` to the name of the thread that last asked a network for its route, at most [`ASKERS`] of them.
    askers: BTreeMap<String, String>,
    /// The addresses of `askers`, the oldest first.
    order: VecDeque<String>,
    /// One for each [`Watch`] held now.
    watches: Vec<Watched>,
    next_watch: u64,
}

/// What one [`Watch`] has been charged with.
struct Watched {
    id: u64,
    /// The name of the thread that holds it: a test's own thread is named for the test.
    thread: String,
    caught: Vec<Dial>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static PROXY: OnceLock<SocketAddr> = OnceLock::new();

fn with_state<R>(run: impl FnOnce(&mut State) -> R) -> R {
    let mut slot = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    let state = slot.get_or_insert_with(|| State {
        mode: if std::env::var_os(LOG_VARIABLE).is_some() {
            Mode::Record
        } else {
            Mode::End
        },
        caught: Vec::new(),
        askers: BTreeMap::new(),
        order: VecDeque::new(),
        watches: Vec::new(),
        next_watch: 0,
    });
    run(state)
}

fn thread_name() -> String {
    std::thread::current().name().map_or_else(
        || alloc::format!("{:?}", std::thread::current().id()),
        str::to_string,
    )
}

impl State {
    /// Writes a refused request down, and says whether the process ends for it: it does not while a watch is held.
    fn charge(&mut self, own: Option<u64>, request: &str, test: Option<&str>) -> bool {
        let dial = Dial {
            request: request.to_string(),
            test: test.map(str::to_string),
        };
        let theirs = |watched: &Watched| match own {
            Some(id) => watched.id == id,
            None => test == Some(watched.thread.as_str()),
        };
        // A request no watch can claim fails every test that is watching, so it is never dropped.
        let claimed = self.watches.iter().any(theirs);
        for watched in &mut self.watches {
            if !claimed || theirs(watched) {
                watched.caught.push(dial.clone());
            }
        }
        self.caught.push(dial);
        self.watches.is_empty() && self.mode == Mode::End
    }

    fn remember(&mut self, target: String, thread: String) {
        if self.askers.insert(target.clone(), thread).is_none() {
            self.order.push_back(target);
            while self.order.len() > ASKERS {
                if let Some(oldest) = self.order.pop_front() {
                    self.askers.remove(&oldest);
                }
            }
        }
    }
}

/// Set by [`program`]: this process is a program a person runs, not a test.
static PROGRAM: AtomicBool = AtomicBool::new(false);

/// Says this process is a program a person runs (the `canoa` command, the library inside an application): the guard is off in it,
/// unless the environment says it is a test's ([`TEST_VARIABLE`], which a test's isolation sets for the process and so for every
/// program it starts). Called first thing in a program's `main`; in a process that never calls it the guard is on.
pub fn program() {
    PROGRAM.store(true, Ordering::SeqCst);
}

/// Whether a connection is sent to the guard now: always, but in a program that said so and whose environment is not a test's.
/// Decided at each connection, not when a network is made, so a feature unified into a program that is built for a person's use
/// changes nothing of what that program does.
pub fn active() -> bool {
    !PROGRAM.load(Ordering::SeqCst) || std::env::var_os(TEST_VARIABLE).is_some()
}

/// Makes the guard write down what it refuses and go on, in this process: for the guard's own tests.
pub fn record() {
    with_state(|state| state.mode = Mode::Record);
}

/// How many addresses the guard remembers the asking thread of.
pub fn remembered() -> usize {
    with_state(|state| state.askers.len())
}

/// What this process's guard has refused so far.
pub fn caught() -> Vec<Dial> {
    with_state(|state| state.caught.clone())
}

/// The address of the refusing proxy, started on the first call.
pub fn address() -> SocketAddr {
    *PROXY.get_or_init(|| listen(None))
}

/// A refusing proxy of its own on a loopback port; `watch` is the one whose programs it is for.
fn listen(watch: Option<u64>) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port for the guard");
    let address = listener.local_addr().expect("its address");
    std::thread::Builder::new()
        .name("refusing-proxy".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                drop(
                    std::thread::Builder::new()
                        .name("refusing-proxy-request".into())
                        .spawn(move || refuse(stream, watch)),
                );
            }
        })
        .expect("the guard's thread");
    address
}

/// The variables that send a client of the proxy variables to the guard.
pub fn variables() -> Vec<(&'static str, String)> {
    variables_to(address())
}

fn variables_to(address: SocketAddr) -> Vec<(&'static str, String)> {
    let proxy = alloc::format!("http://{address}");
    let mut pairs: Vec<(&'static str, String)> = ["ALL_PROXY", "HTTPS_PROXY", "HTTP_PROXY"]
        .into_iter()
        .map(|name| (name, proxy.clone()))
        .collect();
    pairs.push(("NO_PROXY", EXEMPT.join(",")));
    pairs.push((TEST_VARIABLE, "1".to_string()));
    pairs
}

/// One test's hold on the guard, from [`watch`]. Dropped with a request charged to it, it panics and so fails its test.
#[must_use = "the test fails when the watch is dropped, so it is held to the test's end"]
#[derive(Debug)]
pub struct Watch {
    id: u64,
    proxy: SocketAddr,
    /// Where the guard of a program started with [`variables`](Watch::variables) writes what it refuses.
    log: PathBuf,
}

/// Makes this test one that fails, in place of the process ending, when it dials: hold it to the end of the test, in every test
/// of the suite (`let _watch = guard::watch();`). A request is charged to the watch of the thread that asked for the route, or,
/// from a thread that holds none, to every watch held.
pub fn watch() -> Watch {
    let thread = thread_name();
    let id = with_state(|state| {
        state.next_watch += 1;
        state.watches.push(Watched {
            id: state.next_watch,
            thread,
            caught: Vec::new(),
        });
        state.next_watch
    });
    let log = std::env::temp_dir().join(alloc::format!(
        "canoa-dials-{}-{id}.log",
        std::process::id()
    ));
    drop(std::fs::remove_file(&log));
    Watch {
        id,
        proxy: listen(Some(id)),
        log,
    }
}

impl Watch {
    /// The variables for a program this test starts: what it dials, by the proxy variables or by a network of its own, is
    /// charged to this watch, and it goes on.
    #[must_use]
    pub fn variables(&self) -> Vec<(&'static str, String)> {
        let mut pairs = variables_to(self.proxy);
        pairs.push((LOG_VARIABLE, self.log.to_string_lossy().into_owned()));
        pairs
    }

    /// What has been charged to this watch, which is then no longer held against the test: for a test that means to dial.
    #[must_use]
    pub fn take(&self) -> Vec<Dial> {
        let mut dials = with_state(|state| {
            state
                .watches
                .iter_mut()
                .find(|watched| watched.id == self.id)
                .map(|watched| core::mem::take(&mut watched.caught))
                .unwrap_or_default()
        });
        if let Ok(text) = std::fs::read_to_string(&self.log) {
            drop(std::fs::remove_file(&self.log));
            dials.extend(text.lines().filter_map(written));
        }
        dials
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        let dials = self.take();
        with_state(|state| state.watches.retain(|watched| watched.id != self.id));
        if dials.is_empty() || std::thread::panicking() {
            return;
        }
        let each: Vec<String> = dials
            .iter()
            .map(|dial| alloc::format!("{} {}", dial.request, asker(dial.test.as_deref())))
            .collect();
        panic!(
            "this test dialled out (a test reaches loopback only; give it a stand-in): {}",
            each.join("; ")
        );
    }
}

const DIALLED: &str = "a test dialled out: ";
const FROM_THREAD: &str = "from the thread ";

/// Who made a request, in words.
fn asker(test: Option<&str>) -> String {
    test.map_or_else(
        || "from no network that asked (a client of the proxy variables)".to_string(),
        |name| alloc::format!("{FROM_THREAD}{name}"),
    )
}

/// A line of the log back as the request it says was refused.
fn written(line: &str) -> Option<Dial> {
    let rest = line.strip_prefix(DIALLED)?;
    let (request, who) = rest.split_once(" from ")?;
    let test = who
        .strip_prefix("the thread ")
        .and_then(|name| name.split_once(" (a test reaches"))
        .map(|(name, _)| name.to_string());
    Some(Dial {
        request: request.to_string(),
        test,
    })
}

/// The key a request's target is remembered under: lower case host and port.
fn key(host: &str, port: u16) -> String {
    alloc::format!(
        "{}:{port}",
        host.trim_matches(['[', ']']).to_ascii_lowercase()
    )
}

fn target_of(request: &str) -> Option<String> {
    let mut words = request.split_whitespace();
    let method = words.next()?;
    let target = words.next()?;
    if method.eq_ignore_ascii_case("CONNECT") {
        let (host, port) = target.rsplit_once(':')?;
        return Some(key(host, port.parse().ok()?));
    }
    let url = url::Url::parse(target).ok()?;
    Some(key(url.host_str()?, url.port_or_known_default()?))
}

/// Refuses one request; `own` is the watch whose proxy was asked, when it was one's.
fn refuse(stream: std::net::TcpStream, own: Option<u64>) {
    let mut first = String::new();
    drop(BufReader::new(&stream).read_line(&mut first));
    let request = first.trim().to_string();
    let test = target_of(&request)
        .and_then(|target| with_state(|state| state.askers.get(&target).cloned()));
    let ends = with_state(|state| state.charge(own, &request, test.as_deref()));
    let who = asker(test.as_deref());
    let line = alloc::format!(
        "{DIALLED}{request} {who} (a test reaches loopback only; give it a stand-in)\n"
    );
    // Written to the process's own standard error, which a test's output capture does not hold back.
    drop(std::io::stderr().write_all(line.as_bytes()));
    if ends {
        std::process::abort();
    }
    if let Some(path) = std::env::var_os(LOG_VARIABLE)
        && let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
    {
        drop(file.write_all(line.as_bytes()));
    }
    drop(
        (&stream)
            .write_all(b"HTTP/1.1 403 Forbidden\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"),
    );
}

/// Answers the refusing proxy for every address, and remembers which thread asked about it.
#[derive(Debug)]
struct Source;

impl ProxySource for Source {
    fn routes(&self, url: &str) -> Result<Option<Vec<coqui_syshttp::Route>>, Error> {
        if let Ok(parsed) = url::Url::parse(url)
            && let (Some(host), Some(port)) = (parsed.host_str(), parsed.port_or_known_default())
        {
            with_state(|state| state.remember(key(host, port), thread_name()));
        }
        let proxy = Proxy::parse(&alloc::format!("http://{}", address()))?;
        Ok(Some(alloc::vec![coqui_syshttp::Route::Proxy(proxy)]))
    }
}

/// Whether an entry of a `NO_PROXY` list names only loopback: `localhost`, a name under it, an address of `127.0.0.0/8` or `::1`
/// (with a prefix length that keeps it there).
fn loopback_entry(entry: &str) -> bool {
    let entry = entry
        .trim()
        .trim_start_matches("*.")
        .trim_start_matches('.');
    let (host, bits) = entry.split_once('/').map_or((entry, None), |(host, bits)| {
        (host, bits.parse::<u8>().ok().or(Some(u8::MAX)))
    });
    let host = host.trim_matches(['[', ']']);
    if host.eq_ignore_ascii_case("localhost") || host.to_ascii_lowercase().ends_with(".localhost") {
        return bits.is_none();
    }
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(address)) => {
            address.is_loopback() && bits.is_none_or(|bits| (8..=32).contains(&bits))
        }
        Ok(IpAddr::V6(address)) => address.is_loopback() && bits.is_none_or(|bits| bits == 128),
        Err(_) => false,
    }
}

/// A resolver builder whose every answer is the guard, but for the exempt names and the loopback entries of `extra`, the hosts a
/// setting says go direct: an entry that names anything else is not honoured here, so a setting cannot send a real name out past
/// the guard.
pub fn builder(extra: &[String]) -> ResolverBuilder {
    Resolver::builder()
        .source(Source)
        .no_proxy(BypassRules::from_entries(
            EXEMPT.into_iter().chain(
                extra
                    .iter()
                    .map(String::as_str)
                    .filter(|entry| loopback_entry(entry)),
            ),
            Dialect::NoProxy,
        ))
}

fn loopback(text: &str) -> bool {
    Proxy::parse(text).is_ok_and(|proxy| {
        let host = proxy.host().trim_matches(['[', ']']);
        EXEMPT.contains(&host)
    })
}

/// Whether a setting's proxy is replaced by the guard: all but a proxy on loopback.
pub fn substitutes(choice: &ProxyChoice) -> bool {
    match choice {
        ProxyChoice::Proxy(text) => !loopback(text),
        ProxyChoice::Each { http, https, all } => ![http, https, all]
            .into_iter()
            .flatten()
            .all(|text| loopback(text)),
        // A PAC script is the test's own; whether it names a real proxy is not looked at.
        ProxyChoice::Pac(_) => false,
        _ => true,
    }
}
