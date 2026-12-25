//! The guard of a test process: every [`Network`](super::Network) made while the `test-guard` feature is on leaves through a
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
//! dials. [`variables`] are what a process sets so that a client which does not use a [`Network`](super::Network) (a bare `ureq`
//! agent, a program a test starts) reaches the same proxy.
//!
//! Not seen: a client that opens its own socket, a network made with [`Network::with`](super::Network::with) (the caller's own
//! resolver), and a PAC script a test names.

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString as _};
use alloc::vec::Vec;
use core::net::SocketAddr;
use std::io::{BufRead as _, BufReader, Write as _};
use std::net::TcpListener;
use std::sync::{Mutex, OnceLock, PoisonError};

use coqui_syshttp::proxy::{Error, ProxySource};
use coqui_syshttp::{BypassRules, Dialect, Proxy, Resolver, ResolverBuilder};

use super::ProxyChoice;

/// The names a test reaches directly.
pub const EXEMPT: [&str; 4] = ["localhost", "127.0.0.1", "::1", "[::1]"];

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
    /// `host:port` to the name of the thread that last asked a network for its route.
    askers: BTreeMap<String, String>,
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
    });
    run(state)
}

/// Makes the guard write down what it refuses and go on, in this process: for the guard's own tests.
pub fn record() {
    with_state(|state| state.mode = Mode::Record);
}

/// What this process's guard has refused so far.
pub fn caught() -> Vec<Dial> {
    with_state(|state| state.caught.clone())
}

/// The address of the refusing proxy, started on the first call.
pub fn address() -> SocketAddr {
    *PROXY.get_or_init(|| {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port for the guard");
        let address = listener.local_addr().expect("its address");
        std::thread::Builder::new()
            .name("refusing-proxy".into())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    drop(
                        std::thread::Builder::new()
                            .name("refusing-proxy-request".into())
                            .spawn(move || refuse(stream)),
                    );
                }
            })
            .expect("the guard's thread");
        address
    })
}

/// The variables that send a client of the proxy variables to the guard.
pub fn variables() -> Vec<(&'static str, String)> {
    let proxy = alloc::format!("http://{}", address());
    let mut pairs: Vec<(&'static str, String)> = ["ALL_PROXY", "HTTPS_PROXY", "HTTP_PROXY"]
        .into_iter()
        .map(|name| (name, proxy.clone()))
        .collect();
    pairs.push(("NO_PROXY", EXEMPT.join(",")));
    pairs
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

fn refuse(stream: std::net::TcpStream) {
    let mut first = String::new();
    drop(BufReader::new(&stream).read_line(&mut first));
    let request = first.trim().to_string();
    let test = target_of(&request)
        .and_then(|target| with_state(|state| state.askers.get(&target).cloned()));
    let ends = with_state(|state| {
        state.caught.push(Dial {
            request: request.clone(),
            test: test.clone(),
        });
        state.mode == Mode::End
    });
    let who = test.as_deref().map_or_else(
        || "from no network that asked (a client of the proxy variables)".to_string(),
        |name| alloc::format!("from the thread {name}"),
    );
    let line = alloc::format!(
        "a test dialled out: {request} {who} (a test reaches loopback only; give it a stand-in)\n"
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
            let name = std::thread::current().name().map_or_else(
                || alloc::format!("{:?}", std::thread::current().id()),
                str::to_string,
            );
            with_state(|state| state.askers.insert(key(host, port), name));
        }
        let proxy = Proxy::parse(&alloc::format!("http://{}", address()))?;
        Ok(Some(alloc::vec![coqui_syshttp::Route::Proxy(proxy)]))
    }
}

/// A resolver builder whose every answer is the guard, but for the exempt names and `extra`, the hosts a setting says go direct.
pub fn builder(extra: &[String]) -> ResolverBuilder {
    Resolver::builder()
        .source(Source)
        .no_proxy(BypassRules::from_entries(
            EXEMPT.into_iter().chain(extra.iter().map(String::as_str)),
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
        ProxyChoice::System | ProxyChoice::None => true,
        ProxyChoice::Proxy(text) => !loopback(text),
        ProxyChoice::Each { http, https, all } => ![http, https, all]
            .into_iter()
            .flatten()
            .all(|text| loopback(text)),
        // A PAC script is the test's own; whether it names a real proxy is not looked at.
        ProxyChoice::Pac(_) => false,
    }
}
