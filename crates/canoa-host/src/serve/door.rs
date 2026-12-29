//! The door: one pipe or Unix socket per home, owner-only, that the browser's native messaging host relays to. A connection says
//! in its first message which entry it opens, and from there it is the ordinary link: the same proof, trust store and scope as
//! on an entry's address. The door admits nobody by itself.

use alloc::sync::Arc;
use core::sync::atomic::Ordering;
use core::time::Duration;
use std::sync::{Mutex, PoisonError};
use std::thread;

use cabuya::auth::{self, Proof};
use coqui_transport::Channel as _;
use serde_json::{Value, json};

use super::{Entered, Served, Shared, ThroughDoor, connection, stage_session_bound};
use crate::native::{self, MAX_PREAMBLE};
use crate::pipe;

/// How long a connection has to say what it opens.
const PREAMBLE_WAIT: Duration = Duration::from_secs(5);
/// How often the accept loop looks to see whether the host is stopping.
const STOP_POLL: Duration = Duration::from_millis(100);

/// What `@control` and `@tools` run.
pub(super) type Doors = (Arc<Served>, Arc<Served>);

/// What the door serves.
pub(super) struct Door {
    listener: pipe::Listener,
    /// What the host proves itself by here when its listeners prove by a method the browser extension does not pair with;
    /// `None` when the listeners' own is Noise.
    proof: Option<Arc<Proof>>,
    /// What `@hello` answers: a claim, with no proof, to a process of this user.
    hello: Arc<Mutex<Value>>,
    served: Vec<Arc<Served>>,
    /// `@control` and `@tools`.
    control: Doors,
    /// Whether `@office-tools` is taken: `[host.web]` with `office` and `office_local`.
    office_tools: bool,
}

impl Door {
    pub(super) fn new(
        listener: pipe::Listener,
        proof: Option<Arc<Proof>>,
        hello: Value,
        served: Vec<Arc<Served>>,
        control: Doors,
        office_tools: bool,
    ) -> Self {
        Self {
            listener,
            proof,
            hello: Arc::new(Mutex::new(hello)),
            served,
            control,
            office_tools,
        }
    }

    /// What `@hello` answers, to be added to once the web server has an address.
    pub(super) fn hello(&self) -> Arc<Mutex<Value>> {
        Arc::clone(&self.hello)
    }

    /// Takes connections until the host stops.
    pub(super) fn run(&self, shared: &Arc<Shared>) {
        while !shared.stopped.load(Ordering::SeqCst) {
            let stream = match self.listener.accept_timeout(Some(STOP_POLL)) {
                Ok(stream) => stream,
                Err(pipe::Error::TimedOut) => continue,
                Err(error) => {
                    tracing::warn!("a connection to the native door failed: {error}");
                    thread::sleep(STOP_POLL);
                    continue;
                }
            };
            let Some(entered) = shared.unproven.enter() else {
                tracing::warn!(
                    "a connection to the native door was dropped: too many are unproven"
                );
                continue;
            };
            let channel = match pipe::PipeChannel::new(stream, MAX_PREAMBLE) {
                Ok(channel) => Arc::new(channel),
                Err(error) => {
                    tracing::warn!("a connection to the native door was dropped: {error}");
                    continue;
                }
            };
            let shared = Arc::clone(shared);
            let hello = self
                .hello
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            let served = self.served.clone();
            let control = self.control.clone();
            let office_tools = self.office_tools;
            let proof = self.proof.clone();
            let spawned = thread::Builder::new()
                .name("canoa-door".to_owned())
                .spawn(move || {
                    meet(
                        &shared,
                        proof.as_deref(),
                        (&hello, &served, &control, office_tools),
                        &channel,
                        entered,
                    );
                    channel.close();
                });
            if let Err(error) = spawned {
                tracing::warn!("a connection to the native door was dropped: {error}");
            }
        }
    }
}

fn reply(channel: &pipe::PipeChannel, value: &Value) -> bool {
    channel.send(value.to_string().as_bytes()).is_ok()
}

fn meet(
    shared: &Arc<Shared>,
    proof: Option<&Proof>,
    (hello, served, (control, tools), office_tools): (&Value, &[Arc<Served>], &Doors, bool),
    channel: &Arc<pipe::PipeChannel>,
    entered: Entered,
) {
    // A stop closes it rather than wait for what it has yet to say.
    let open = shared
        .closing
        .add(Arc::clone(channel) as Arc<dyn coqui_transport::Channel>);
    let Ok(Some(first)) = channel.receive(Some(PREAMBLE_WAIT)) else {
        return;
    };
    let Some(wanted) = native::read_preamble(&first) else {
        reply(channel, &json!({ "error": "not a native door request" }));
        return;
    };
    if let Some(browser) = wanted.open.strip_prefix(native::BROWSER) {
        // It proves nothing and stays as long as its program: it is no longer one of the connections still to prove a key.
        drop(entered);
        // It watches for the stop itself.
        drop(open);
        browser_link(shared, browser, channel);
        return;
    }
    let target = match wanted.open.as_str() {
        native::HELLO => {
            reply(channel, hello);
            return;
        }
        native::OFFICE_TOOLS => {
            office_tools_link(shared, office_tools, channel);
            return;
        }
        crate::control::NAME => control,
        native::TOOLS => tools,
        name => match served.iter().find(|served| served.name == name) {
            Some(served) => served,
            None => {
                reply(channel, &json!({ "error": "no such entry" }));
                return;
            }
        },
    };
    if !reply(channel, &json!({ "opened": true })) {
        return;
    }
    channel.set_max_message(auth::MAX_PROOF_MESSAGE);
    // The connection registers itself for as long as it has not proven.
    drop(open);
    tracing::debug!(
        entry = target.name,
        origin = wanted.origin,
        "a browser reached the door"
    );
    // Only a key bound to the extension that paired it is served, and to that extension alone.
    let origin = wanted.origin;
    let admit = |peer: &coqui_peer_webcrypto::PeerId| {
        native::origin_allows_in(&shared.state_db, &peer.to_string(), &origin)
    };
    // A key admitted here is one the extension's PIN pairing bound to this origin, so it speaks for the extension: what it
    // says of a page's session (which Office tools its pane holds) is taken from it and from no other key.
    let through = ThroughDoor {
        proof: proof.unwrap_or(&shared.method),
        admit: &admit,
    };
    stage_session_bound(channel, through.proof, shared.max_line);
    connection(shared, target, channel, entered, Some(&through));
}

/// The key the Office add-in's provider is held under: one add-in per application, the newest replacing the older.
const OFFICE_KEY: &str = "office";

/// One entry in the door's `hello`, as the browser extension reads it.
#[derive(serde::Serialize)]
pub(super) struct HelloEntry<'a> {
    pub(super) name: &'a str,
    /// Its name for people.
    pub(super) label: &'a str,
    pub(super) kind: &'static str,
    /// Whether it has no address of its own.
    pub(super) local: bool,
    /// Whether a website's session starts with MCP servers the person gave the agent for themselves (`Served::keeps_own_mcp`),
    /// which the extension says where the person lets a website use it.
    pub(super) keeps_own_mcp: bool,
}

/// The door's answer to a request it opens.
#[derive(serde::Serialize)]
struct Opened {
    opened: bool,
}

/// The door's answer to a request it turns away.
#[derive(serde::Serialize)]
struct Turned {
    error: &'static str,
}

fn say(channel: &pipe::PipeChannel, answer: &impl serde::Serialize) -> bool {
    serde_json::to_vec(answer).is_ok_and(|bytes| channel.send(&bytes).is_ok())
}

/// `@office-tools`: the add-in of an Office application on this computer offers that application's tools to the host's sessions.
/// What its sessions are allowed to do with them is the host's permissions' and the person's to say, as for every provider; this
/// only decides who may register one, and only the four Office applications' names are taken.
fn office_tools_link(shared: &Arc<Shared>, on: bool, channel: &pipe::PipeChannel) {
    // An application that offers its tools uses the host for as long as it does.
    let _connected = shared.activity.hold(crate::activity::kind::CONNECTION);
    if !on {
        say(
            channel,
            &Turned {
                error: "the host does not take Office add-ins' tools: set office = true and office_local = true in [host.web]",
            },
        );
        return;
    }
    // Raised before the answer: the add-in sends its tools as soon as it has it, and the channel reads ahead.
    channel.set_max_message(crate::client_tools::MAX_MESSAGE);
    if !say(channel, &Opened { opened: true }) {
        return;
    }
    tracing::debug!("an Office add-in reached the door to offer its tools");
    shared.client_tools.provide_among(
        OFFICE_KEY,
        &[crate::control::Grant::ToolsProvide].into(),
        channel,
        Some(&crate::client_tools::OFFICE_PROVIDERS),
    );
}

/// `@browser:NAME`: a program of this user that runs outside any session reaches the tools of the browser that registered as NAME.
/// Whether it may do more than ask for one tab is the extension's to say, by what the person turned on there.
fn browser_link(shared: &Arc<Shared>, browser: &str, channel: &Arc<pipe::PipeChannel>) {
    use crate::client_tools::{MAX_MESSAGE, program};
    if !program::is_browser(browser) {
        say(
            channel,
            &Turned {
                error: "no browser has such a name",
            },
        );
        return;
    }
    // Raised before the answer, as above.
    channel.set_max_message(MAX_MESSAGE);
    if !say(channel, &Opened { opened: true }) {
        return;
    }
    shared
        .client_tools
        .serve_program(browser, channel, &shared.stopped);
}

/// The origin of the host's own web server as `hello` claims it, for a page on this computer that the extension serves: `http` or
/// `https` by whether the server has a certificate, and the loopback address in place of an unspecified one. `None` when the
/// server takes its port from the system (the address is then not known before it binds).
pub(super) fn web_origin(web: &crate::config::WebConfig) -> Option<String> {
    use core::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
    if web.listen.port() == 0 {
        return None;
    }
    let ip = match web.listen.ip() {
        IpAddr::V4(ip) if ip.is_unspecified() => IpAddr::V4(Ipv4Addr::LOCALHOST),
        IpAddr::V6(ip) if ip.is_unspecified() => IpAddr::V6(Ipv6Addr::LOCALHOST),
        ip => ip,
    };
    let scheme = if web.tls.is_some() { "https" } else { "http" };
    Some(format!(
        "{scheme}://{}",
        SocketAddr::new(ip, web.listen.port())
    ))
}

#[cfg(test)]
mod tests {
    use super::web_origin;
    use crate::config::{WebConfig, WebTls};

    fn web(listen: &str, tls: bool) -> WebConfig {
        WebConfig {
            listen: listen.parse().unwrap(),
            tls: tls.then(|| WebTls::new("web.crt", "web.key")),
            ..WebConfig::default()
        }
    }

    #[test]
    fn the_web_origin_names_the_scheme_the_server_speaks_and_a_loopback_for_an_unspecified_address()
    {
        assert_eq!(
            web_origin(&web("127.0.0.1:7800", false)).as_deref(),
            Some("http://127.0.0.1:7800")
        );
        assert_eq!(
            web_origin(&web("0.0.0.0:7800", true)).as_deref(),
            Some("https://127.0.0.1:7800")
        );
        assert_eq!(
            web_origin(&web("[::]:7800", true)).as_deref(),
            Some("https://[::1]:7800")
        );
    }

    #[test]
    fn a_port_the_system_picks_is_no_address_to_claim() {
        assert_eq!(web_origin(&web("127.0.0.1:0", false)), None);
    }
}
