//! Accept loops, key proof handshake, and routing proven connections to agents, harnesses, providers, and tools.

use alloc::collections::BTreeSet;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use canoa::brand::PROGRAM;
use core::net::SocketAddr;
use core::sync::atomic::{AtomicU32, Ordering};
use core::time::Duration;
use std::ffi::OsString;
use std::thread;

use cabuya::auth::{self, Proof, Sealed};
use cabuya::link::Prefilled;
use cabuya::mux;
use coqui_builder::builder::BuildError;
use coqui_peer_webcrypto::PeerId;
use coqui_transport::{Channel, Failure};
use coqui_transport_web::websocket::{self, Frames};
use coqui_transport_web::{Limits, ListenFault};

use super::{
    Agent, Entered, FIRST_MESSAGE, MAX_BEFORE_INITIALIZE, PROOF_LIMIT, Process, Run, STOP_POLL,
    Served, Shared, UNPROVEN_PENDING,
};
use crate::accounts::{Gated, Held};
use crate::child;
use crate::client_tools::{self, ToolsLayer, ToolsPeek};
use crate::control;
use crate::delegate::{self, Delegating, Peek, Principal};
use crate::environments::{self, observe::Observing};
use crate::history::Recording;
use crate::inproc::{self, InProcess};
use crate::kind;
use crate::layers::{self, Layer, Raw};
use crate::limit_notice::LimitNotice;
use crate::mcp_list::{Given, Layer as McpListLayer};
use crate::model_scope::ModelScope;
use crate::network::routes::unlocks::Owner;
use crate::no_mcp::NoMcp;
use crate::pipe;
use crate::profile::hosted::{self, Connection, Hosted, Offer, Starting};
use crate::profile::{Session, Who, account_words, plain_launch_line};
use crate::provider::HostLine;
use crate::scope::{Scope, Scoped};
use crate::store::mcp::{self as store_mcp, StoreLayer, StorePeek};
use crate::transport;
use crate::worktree::Worktrees;

pub(super) fn url_of(bound: SocketAddr) -> String {
    format!("ws://{bound}")
}

pub(super) fn unproven_limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_message = auth::MAX_PROOF_MESSAGE;
    limits.pending = UNPROVEN_PENDING;
    limits
}

/// A plain WebSocket listener of binary frames on `address`, for peers that prove themselves in-band.
///
/// `origins` are the pages that may connect; none given lets any.
///
/// Where the socket sits is the person's to choose, so a non-loopback address binds; the caller reports it through
/// [`websocket::Listener::plain_beyond_loopback`].
pub(crate) fn plain_listener(
    address: SocketAddr,
    limits: Limits,
    origins: Vec<String>,
) -> Result<websocket::Listener, Failure> {
    websocket::Listener::builder(address, websocket::ServerTls::Plain)
        .limits(limits)
        .frames(Frames::Binary)
        .origins((!origins.is_empty()).then_some(origins))
        .plain_beyond_loopback(true)
        .build()
        .map_err(|error| match error {
            BuildError::Failed(failure) => failure,
            // The address and the TLS choice are both given above; no other kind of error exists.
            _ => Failure::Unsupported,
        })
}

pub(super) fn accept_loop(
    shared: &Arc<Shared>,
    served: &Arc<Served>,
    listener: &websocket::Listener,
) {
    while !shared.stopped.load(Ordering::SeqCst) {
        let pending = match listener.next(Some(STOP_POLL)) {
            Ok(Some(pending)) => pending,
            Ok(None) => continue,
            Err(error) if error.fault == ListenFault::Listener => {
                tracing::error!(entry = served.name, "it takes no more connections: {error}");
                return;
            }
            // Where the system has nothing left for another connection, `next` paused before it said so.
            Err(error) => {
                tracing::warn!(entry = served.name, "{error}");
                continue;
            }
        };
        let Some(entered) = shared.unproven.enter() else {
            tracing::warn!(
                entry = served.name,
                "a connection was dropped: too many are unproven"
            );
            continue;
        };
        // A handshake is waited for with the host let go: nothing closes a connection that is not one yet.
        let shared = Arc::downgrade(shared);
        let served = Arc::downgrade(served);
        let spawned = thread::Builder::new()
            .name("canoa-peer".to_owned())
            .spawn(move || match pending.handshake() {
                Ok(channel) => {
                    let channel = Arc::new(channel);
                    if let (Some(shared), Some(served)) = (shared.upgrade(), served.upgrade()) {
                        connection(&shared, &served, &channel, entered, None);
                    }
                    channel.close();
                }
                Err(failure) => tracing::debug!("a handshake failed: {failure}"),
            });
        if let Err(error) = spawned {
            tracing::warn!("a connection was dropped: {error}");
        }
    }
}

/// [`accept_loop`] for a transport provider: what it hands over is already a connection, so the proof runs on it at once.
pub(super) fn accept_transport_loop(
    shared: &Arc<Shared>,
    served: &Arc<Served>,
    listening: &transport::Listening,
) {
    while !shared.stopped.load(Ordering::SeqCst) {
        let (from, link) = match listening.next(STOP_POLL) {
            transport::Next::Nobody => continue,
            transport::Next::Ended(status, reason) => {
                tracing::warn!(
                    entry = served.name,
                    status,
                    "its transport stopped listening: {reason}"
                );
                return;
            }
            transport::Next::Peer(from, link) => (from, link),
        };
        let Some(entered) = shared.unproven.enter() else {
            tracing::warn!(
                entry = served.name,
                "a connection was dropped: too many are unproven"
            );
            continue;
        };
        tracing::debug!(entry = served.name, from, "a connection on a transport");
        let shared = Arc::clone(shared);
        let served = Arc::clone(served);
        let spawned = thread::Builder::new()
            .name("canoa-peer".to_owned())
            .spawn(move || {
                let link = Arc::new(link);
                connection(&shared, &served, &link, entered, None);
                link.close();
            });
        if let Err(error) = spawned {
            tracing::warn!("a connection was dropped: {error}");
        }
    }
    listening.close();
}

/// [`accept_loop`] for a pipe or Unix socket: there is no handshake to run before the proof.
pub(super) fn accept_pipe_loop(
    shared: &Arc<Shared>,
    served: &Arc<Served>,
    listener: &pipe::Listener,
) {
    while !shared.stopped.load(Ordering::SeqCst) {
        let stream = match listener.accept_timeout(Some(STOP_POLL)) {
            Ok(stream) => stream,
            Err(pipe::Error::TimedOut) => continue,
            Err(error) => {
                tracing::warn!(entry = served.name, "a connection failed: {error}");
                thread::sleep(STOP_POLL);
                continue;
            }
        };
        let Some(entered) = shared.unproven.enter() else {
            tracing::warn!(
                entry = served.name,
                "a connection was dropped: too many are unproven"
            );
            continue;
        };
        if let Some(uid) = shared.portal_uid
            && !crate::portal_link::from_user(&stream, uid)
        {
            tracing::warn!(
                entry = served.name,
                "a connection from a user other than the portal's was refused"
            );
            continue;
        }
        match stream.peer() {
            Ok(peer) => tracing::debug!(entry = served.name, ?peer, "a connection on a pipe"),
            Err(error) => tracing::debug!(entry = served.name, "no peer identity: {error}"),
        }
        let channel = match pipe::PipeChannel::new(stream, auth::MAX_PROOF_MESSAGE) {
            Ok(channel) => Arc::new(channel),
            Err(error) => {
                tracing::warn!("a connection was dropped: {error}");
                continue;
            }
        };
        let shared = Arc::clone(shared);
        let served = Arc::clone(served);
        let spawned = thread::Builder::new()
            .name("canoa-peer".to_owned())
            .spawn(move || {
                stage_session_bound(&channel, &shared.method, shared.max_line);
                connection(&shared, &served, &channel, entered, None);
                channel.close();
            });
        if let Err(error) = spawned {
            tracing::warn!("a connection was dropped: {error}");
        }
    }
}

/// What a connection through the native door is held to.
pub(super) struct ThroughDoor<'a> {
    /// What the host proves itself by there.
    pub(super) proof: &'a Proof,
    /// Whether the key is bound to the extension that opened the connection; asked once the key is known.
    pub(super) admit: &'a dyn Fn(&PeerId) -> bool,
}

/// Holds a pipe's messages after the proof's to the session's bound from before the proof ends.
pub(super) fn stage_session_bound(channel: &pipe::PipeChannel, proof: &Proof, max_line: usize) {
    let bound = proof.method().record_length(max_line);
    // A pipe stages a bound; the proof sets the same one when it ends.
    let _ = channel.set_max_receive_after(pipe::PROOF_MESSAGES, bound);
}

/// A connection's proof and what follows it. `door` is given for a connection through the native door.
pub(super) fn connection<C: Channel + 'static>(
    shared: &Arc<Shared>,
    served: &Arc<Served>,
    channel: &Arc<C>,
    unproven: Entered,
    door: Option<&ThroughDoor<'_>>,
) {
    // Until it is served, a stop closes it rather than wait for it.
    let open = shared.closing.add(Arc::clone(channel) as Arc<dyn Channel>);
    let proof = door.map_or(&shared.method, |door| door.proof);
    let established = match auth::prove(
        proof,
        &**channel,
        PROOF_LIMIT,
        proof.method().record_length(shared.max_line),
    ) {
        Ok(established) => established,
        Err(error @ cabuya::Error::OtherMethod { .. }) => {
            return tracing::info!(entry = served.name, "a client was refused: {error}");
        }
        Err(error @ cabuya::Error::Proof(_)) => {
            return tracing::info!(
                entry = served.name,
                "a key was refused: {error}; a key that proved itself and is not paired waits for `{PROGRAM} accept`"
            );
        }
        Err(error) => {
            return tracing::info!(
                entry = served.name,
                "a connection ended before its proof: {error}"
            );
        }
    };
    drop(unproven);
    let peer = established.peer;
    if !shared.allows(&peer, served) {
        return tracing::info!(entry = served.name, %peer, "a paired key this entry does not list was turned away");
    }
    if let Some(door) = door
        && !(door.admit)(&peer)
    {
        tracing::info!(entry = served.name, %peer, "a browser's key was turned away: no extension is recorded for it, or it was paired by another");
        // Said to the key, sealed, in words: the first thing it sends is answered with the refusal, and the link ends.
        let sealed = Sealed::new(&**channel, established.session);
        let first = sealed
            .receive(Some(core::time::Duration::from_secs(5)))
            .ok()
            .flatten();
        let _ = sealed.send(&crate::native::pair_again(first.as_deref()));
        sealed.close();
        return;
    }
    let store = Arc::clone(&shared.store);
    let stopped = Arc::clone(&shared.stopped);
    let checked = peer;
    let sealed = Sealed::new(&**channel, established.session)
        .with_check(move || !stopped.load(Ordering::SeqCst) && store.is_accepted(&checked));
    // A key that came through the door was admitted as the one the extension's PIN pairing bound to its origin.
    let reach = if door.is_some() {
        Reach::Extension
    } else {
        Reach::Remote
    };
    let carrier: Arc<dyn Channel> = channel.clone();
    // A served connection ends by itself, and says why, when the host stops.
    drop(open);
    serve_proven(shared, served, &sealed, &peer, None, (reach, &carrier));
    sealed.close();
}

/// How a connection reached the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reach {
    /// A key that proved itself over a listener.
    Remote,
    /// A key the browser extension's PIN pairing bound to its origin, through the native door.
    Extension,
    /// The application in this process.
    InProcess,
    /// A program of this user that `canoa link` carries, held to what the application in this process is: it proved the home's
    /// link key, or this process serves it over its own standard streams. The number tells its client id from another's.
    Linked(u32),
}

impl Reach {
    pub(crate) const fn in_process(self) -> bool {
        matches!(self, Self::InProcess | Self::Linked(_))
    }
}

/// Serves a connection whose peer is known, from its first message to its end; the caller closes `channel` after. `reach` is
/// [`Reach::InProcess`] only for the connections [`super::Local`] opens, whose peer is this process.
pub(super) fn serve_proven<C: Channel>(
    shared: &Arc<Shared>,
    served: &Arc<Served>,
    sealed: &C,
    peer: &PeerId,
    context: Option<&delegate::ChildContext>,
    (reach, carrier): (Reach, &Arc<dyn Channel>),
) {
    let Some(_running) = served.running.enter() else {
        tracing::info!(entry = served.name, %peer, "turned away: max_peers are running");
        return;
    };
    let _attached = match reach {
        // The host's own connection to an entry: what it does there for a person is held by the turn or the task it is.
        Reach::InProcess => shared
            .activity
            .hold_own_for(crate::activity::kind::CONNECTION, &served.name),
        _ => shared
            .activity
            .hold_for(crate::activity::kind::CONNECTION, &served.name),
    };
    let mut first = sealed.receive(Some(FIRST_MESSAGE));
    // An agent starts as its connection's `initialize` says (for a website, without the person's own MCP servers), so nothing else
    // starts one, whoever sends it. The app's worktree requests come before it and start none.
    if let Run::Agent { worktrees, .. } = &served.run {
        let mut answered = 0;
        while let Ok(Some(message)) = &first
            && !mux::starts_mux(message)
            && crate::site::Opening::read(message).is_none()
        {
            if answered == MAX_BEFORE_INITIALIZE {
                tracing::info!(entry = served.name, %peer, "turned away: too many messages before initialize");
                return;
            }
            answered += 1;
            let reply = if Worktrees::is_request(message) {
                worktrees.answer(message)
            } else {
                error_answer(message, INVALID_REQUEST, "initialize first")
            };
            if let Some(reply) = reply
                && sealed.send(&reply).is_err()
            {
                return;
            }
            first = sealed.receive(Some(FIRST_MESSAGE));
        }
    }
    match first {
        Ok(Some(first)) if mux::starts_mux(&first) => {
            match shared.delegation.as_ref().filter(|_| served.delegable) {
                Some(delegation) => {
                    tracing::info!(entry = served.name, %peer, "a link of streams");
                    delegation.serve_link(sealed, first, &peer.to_string(), shared.max_line);
                }
                None => {
                    tracing::info!(entry = served.name, %peer, "a link of streams was refused: this entry serves plain ACP");
                }
            }
        }
        Ok(Some(first)) => {
            tracing::info!(entry = served.name, %peer, "proven");
            let copy = first.clone();
            let closing = ClosesOnRevoked(sealed);
            give_agent(
                shared,
                served,
                &Prefilled::new(&super::limit::Naming::new(&closing, shared.max_line), first),
                (&copy, peer),
                (context, reach, carrier),
            );
        }
        Ok(None) | Err(_) => {}
    }
}

/// `inner`, closed at once when its `receive` answers [`Failure::Permission`] (a peer removed while connected). A sealed
/// channel leaves itself open for that first answer so a link of streams can tell each stream why; a plain ACP link has no
/// streams, and what an agent sends back after that answer must not reach the removed key.
struct ClosesOnRevoked<'a, C: Channel + ?Sized>(&'a C);

impl<C: Channel + ?Sized> Channel for ClosesOnRevoked<'_, C> {
    fn send(&self, message: &[u8]) -> Result<(), Failure> {
        self.0.send(message)
    }

    fn receive(&self, timeout: Option<Duration>) -> Result<Option<Vec<u8>>, Failure> {
        let received = self.0.receive(timeout);
        if received == Err(Failure::Permission) {
            self.0.close();
        }
        received
    }

    fn close(&self) {
        self.0.close();
    }

    fn set_max_message(&self, bytes: usize) {
        self.0.set_max_message(bytes);
    }

    fn set_max_receive(&self, bytes: usize) {
        self.0.set_max_receive(bytes);
    }
}

fn give_agent<C: Channel>(
    shared: &Arc<Shared>,
    served: &Arc<Served>,
    channel: &C,
    (first, peer): (&[u8], &PeerId),
    (context, reach, carrier): (Option<&delegate::ChildContext>, Reach, &Arc<dyn Channel>),
) {
    // A delegated agent's answers are its parent's, inside the host: only a client's are stamped.
    let via = match reach {
        _ if context.is_some() => None,
        Reach::InProcess | Reach::Linked(_) => Some("app"),
        Reach::Extension => Some("extension"),
        Reach::Remote if shared.is_admitted(peer) => Some("page"),
        Reach::Remote => Some("device"),
    };
    let channel = &crate::answers::Stamped::new(channel, via);
    if let (Some(keep), Run::Agent { .. }, None) = (&served.keep, &served.run, context) {
        return super::sessions::serve(shared, served, keep, channel, (first, peer), reach);
    }
    give_agent_flow(
        shared,
        served,
        channel,
        (first, peer),
        AgentFlow {
            context,
            reach,
            pid: None,
            hub: None,
            carrier,
        },
    );
}

fn dispatch_non_agent<C: Channel>(
    shared: &Shared,
    served: &Served,
    channel: &C,
    peer: &PeerId,
    in_process: bool,
) -> bool {
    match &served.run {
        Run::Provider {
            program,
            args,
            line,
        } => {
            let mut line = line.clone();
            shared.control.recorded_now(&mut line.extensions);
            give_provider(shared, served, channel, peer, (program, args), &line);
            true
        }
        Run::Control {
            grants,
            everyone,
            own_keys,
        } => {
            let grants = if let Some(everyone) = everyone {
                everyone.clone()
            } else {
                let mut own: BTreeSet<control::Grant> = grants
                    .iter()
                    .find(|(key, _)| *key == peer)
                    .map(|(_, grants)| grants.clone())
                    .unwrap_or_default();
                if shared.is_admitted(peer) {
                    own.extend(shared.page_grants.iter().copied());
                }
                own
            };
            let own = *own_keys && shared.is_own(peer);
            let caller = control::Caller::Peer {
                id: peer.to_string(),
                grants,
                own,
            };
            control::serve(&shared.control, &caller, channel);
            true
        }
        Run::Tools { grants } => {
            let grants = if in_process {
                control::Grant::all().into_iter().collect()
            } else {
                grants.clone()
            };
            shared
                .client_tools
                .provide(&peer.to_string(), &grants, channel);
            true
        }
        Run::Agent { .. } => false,
    }
}

fn attach_connection_tools(
    shared: &Shared,
    first: &[u8],
    connection: Option<Connection>,
    store: Option<&store_mcp::Link>,
    (conn, layers): (Option<&Arc<delegate::Conn>>, Option<&Arc<layers::Open>>),
) -> Option<Connection> {
    let connection = connection.map(|connection| {
        if store.is_some_and(store_mcp::Link::serves_store) && store_mcp::asked_in(first) {
            connection.with_tool_skill(store_mcp::SKILL_NAME, store_mcp::skill_files())
        } else {
            connection
        }
    });
    let connection = connection.map(|connection| {
        let mut connection = connection;
        for server in shared.services.servers() {
            if store.is_some_and(|link| link.offers(&server))
                && let Some((name, files)) = shared.services.skill_of(&server)
            {
                connection = connection.with_tool_skill(&name, files);
            }
        }
        connection
    });
    // The knowledge tools are the layer `kb`'s, which reads what this connection applies from the host.
    let kb = connection.as_ref().is_some_and(|connection| {
        let knowledge = connection.knowledge();
        let stands = layers.is_some_and(|open| open.stands(canoa_kb::ID));
        if let Some(open) = layers {
            open.offer_knowledge(knowledge.clone());
        }
        stands && !knowledge.sources.is_empty() && canoa_kb::asked_in(first)
    });
    let connection = connection.map(|connection| {
        if kb {
            connection
                .with_kb_tools()
                .with_tool_skill(canoa_kb::SKILL_NAME, canoa_kb::skill_files())
        } else {
            connection
        }
    });
    if let (Some(conn), Some(connection)) = (conn, &connection) {
        conn.suggest_with(connection.delegate_hints());
    }
    connection
}

struct ConnectionLinks<'a> {
    conn: Option<&'a Arc<delegate::Conn>>,
    link: Option<&'a Arc<layers::Open>>,
    store: Option<&'a Arc<store_mcp::Link>>,
    tools: Option<&'a Arc<client_tools::Link>>,
    envs: Option<&'a Arc<environments::Envs>>,
}

#[allow(clippy::too_many_arguments)]
fn launch_agent_program<C: Channel>(
    shared: &Shared,
    served: &Served,
    channel: &C,
    (peer, first): (&PeerId, &[u8]),
    (program, args, named): (&OsString, &[OsString], Option<&OsString>),
    scope: &Scope,
    offer: Option<&Offer>,
    connection: Option<&Connection>,
    identity: &[(String, String)],
    (run_env, links): (Option<&Arc<coqui_acp_env::Env>>, ConnectionLinks<'_>),
    pid: Option<&AtomicU32>,
) {
    let ConnectionLinks {
        conn,
        link,
        store,
        tools,
        envs,
    } = links;
    if let (Some(env), Some(_)) = (run_env, connection) {
        return turn_away(
            channel,
            first,
            (&served.name, peer),
            format!(
                "a profile writes skills and settings on this computer, which the environment {} does not see: run this agent here, or without a profile",
                env.name()
            ),
        );
    }
    let launcher = offer.map_or(&shared.launcher, |offer| &offer.launcher);
    let mut launched = shared.program_args.clone();
    launched.extend([
        OsString::from("launch"),
        OsString::from("--"),
        program.clone(),
    ]);
    launched.extend(args.iter().cloned());
    // In an environment the program is started there, with the session's identity in its environment: the `canoa launch` that
    // would give it on a first line of input is a program of this computer.
    let started = match run_env {
        Some(env) => shared.start_in(env, (program, named), args, identity),
        None => shared.start(launcher, &launched),
    };
    let (key, agent) = match started {
        Ok(Some(started)) => started,
        Ok(None) => return,
        Err(error) => {
            let place = run_env
                .map(|env| format!(" in the environment {}", env.name()))
                .unwrap_or_default();
            let why = format!("the agent could not start{place}: {error}");
            if let Some(answer) = error_answer(first, -32603, &why) {
                let _ = channel.send(&answer);
            }
            return tracing::warn!(entry = served.name, %peer, "{why}");
        }
    };
    if let Some(pid) = pid {
        pid.store(agent.pid(), Ordering::Relaxed);
    }
    let observed = crate::notify::Observed::new(channel, Arc::clone(&shared.notices), &served.name)
        .approvers_through(
            connection
                .map(Connection::approver_notifiers)
                .unwrap_or_default(),
        );
    let identity_of = hosted::harness_identity(None, &served.name);
    let no_mcp = crate::vendors::takes_no_mcp(identity_of);
    let end = match connection {
        Some(connection) => {
            let given = Given::for_connection(Some(connection));
            let hosted = Hosted::new(&observed, scope, connection)
                .agent(agent.pid())
                .given(given.clone())
                .notices(Arc::clone(&shared.notices));
            let recording = Recording::new(
                &hosted,
                &shared.history,
                &served.name,
                identity_of.unwrap_or("stdio"),
            );
            let end = coqui_acp_bridge::relay::relay(
                &LimitNotice::new(
                    &NoMcp::new(
                        &McpListLayer::new(
                            &crate::awake::AwakeChannel::new(
                                &coqui_acp_env::EnvLayer::new(
                                    &environments::folder::Folders::new(
                                        &Observing::new(
                                            &ToolsLayer::new(
                                                &StoreLayer::new(
                                                    &Layer::new(
                                                        &Delegating::new(&recording, conn),
                                                        link,
                                                    ),
                                                    store,
                                                ),
                                                tools,
                                            ),
                                            envs,
                                        ),
                                        run_env,
                                    ),
                                    envs.map(|each| &each.link),
                                ),
                                Arc::clone(&shared.keep_awake),
                            )
                            .counting(Arc::clone(&shared.activity), &served.name),
                            shared.mcp_list,
                            given,
                        ),
                        no_mcp,
                    ),
                    identity_of,
                ),
                &agent,
            );
            drop(recording);
            drop(hosted);
            end
        }
        None => {
            let scoped = if run_env.is_some() {
                Scoped::new(&observed, scope)
            } else {
                Scoped::new(&observed, scope)
                    .agent(agent.pid())
                    .launching(plain_launch_line(identity))
            };
            let recording = Recording::new(
                &scoped,
                &shared.history,
                &served.name,
                identity_of.unwrap_or("stdio"),
            );
            coqui_acp_bridge::relay::relay(
                &LimitNotice::new(
                    &NoMcp::new(
                        &McpListLayer::new(
                            &crate::awake::AwakeChannel::new(
                                &coqui_acp_env::EnvLayer::new(
                                    &environments::folder::Folders::new(
                                        &Observing::new(
                                            &ToolsLayer::new(
                                                &StoreLayer::new(
                                                    &Layer::new(
                                                        &Delegating::new(&recording, conn),
                                                        link,
                                                    ),
                                                    store,
                                                ),
                                                tools,
                                            ),
                                            envs,
                                        ),
                                        run_env,
                                    ),
                                    envs.map(|each| &each.link),
                                ),
                                Arc::clone(&shared.keep_awake),
                            )
                            .counting(Arc::clone(&shared.activity), &served.name),
                            shared.mcp_list,
                            Given::for_connection(None),
                        ),
                        no_mcp,
                    ),
                    identity_of,
                ),
                &agent,
            )
        }
    };
    if matches!(
        end,
        coqui_acp_bridge::relay::LinkEnd::AgentEnded | coqui_acp_bridge::relay::LinkEnd::AgentStuck
    ) {
        observed.agent_ended();
    }
    tracing::info!(entry = served.name, %peer, "left: {end:?}");
    shared.forget(key);
    let _ = agent.stop();
}

/// What a connection's agent flow knows about its caller and the link that owns it.
pub(super) struct AgentFlow<'a> {
    pub(super) context: Option<&'a delegate::ChildContext>,
    pub(super) reach: Reach,
    /// Told the agent's process id once a program entry's agent has started (0 in an environment).
    pub(super) pid: Option<&'a AtomicU32>,
    pub(super) hub: Option<&'a Arc<crate::approve::shared::Answers>>,
    pub(super) carrier: &'a Arc<dyn Channel>,
}

/// Serves one connection with an agent of its own, until either ends.
pub(super) fn give_agent_flow<C: Channel>(
    shared: &Shared,
    served: &Served,
    channel: &C,
    (first, peer): (&[u8], &PeerId),
    AgentFlow {
        context,
        reach,
        pid,
        hub,
        carrier,
    }: AgentFlow<'_>,
) {
    if dispatch_non_agent(shared, served, channel, peer, reach.in_process()) {
        return;
    }
    let Run::Agent {
        agent,
        scope,
        offer,
        refresh,
        ..
    } = &served.run
    else {
        return;
    };
    let agent = &agent.now();
    let any_account = shared
        .store_grants(peer, context.is_some())
        .is_some_and(|grants| grants.contains(&control::Grant::Accounts));
    // Where the agent runs, and what else its sessions use: the entry's environment, or the one the client names.
    let attached = match environments::attach(
        &shared.env_tools,
        served.environment.as_deref(),
        {
            let harness = match agent {
                Agent::Harness(harness) => Some(harness.id()),
                Agent::Program { .. } => None,
            };
            let takes_no_mcp =
                crate::vendors::takes_no_mcp(hosted::harness_identity(harness, &served.name));
            (harness, takes_no_mcp)
        },
        first,
    ) {
        Ok(attached) => attached,
        Err(why) => return turn_away(channel, first, (&served.name, peer), why),
    };
    let (run_env, envs) = (attached.run, attached.envs);
    // What the client holds its connection to is never started without: an entry that cannot hold it turns the client away.
    let requirements = match kind::requirements_of(first) {
        Ok(requirements) => requirements,
        Err(why) => return turn_away(channel, first, (&served.name, peer), why),
    };
    if !requirements.is_empty() {
        let names = requirements
            .iter()
            .map(|requirement| requirement.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let why = match agent {
            Agent::Harness(harness) => harness.refusal_of(&requirements),
            Agent::Program { .. } => Some(format!(
                "{} runs a program of its own, which the host cannot hold to {names}",
                served.name
            )),
        };
        if let Some(why) = why {
            return turn_away(channel, first, (&served.name, peer), why);
        }
    }
    // A website's session gets none of the MCP servers the person gave the agent for themselves.
    let website = crate::site::Opening::read(first).and_then(|opening| opening.website);
    let requirements = match agent {
        Agent::Harness(harness) if website.is_some() => harness
            .holding_own_mcp(&requirements)
            .unwrap_or(requirements),
        _ => requirements,
    };
    let settled;
    let (first, pool, model) = match agent {
        Agent::Harness(harness) => {
            match crate::run::readings::through_any(shared.seats.as_ref(), || {
                harness.settle(first, any_account)
            }) {
                Ok(done) => {
                    settled = done;
                    (
                        settled.first.as_slice(),
                        settled.pool.as_deref(),
                        settled.model.as_deref(),
                    )
                }
                Err(why) => return turn_away(channel, first, (&served.name, peer), why),
            }
        }
        Agent::Program { .. } => (first, None, None),
    };
    let scope = &match context.and_then(|context| context.parent_session.clone()) {
        Some(parent) => scope.child_of(Some(parent)),
        None => scope.clone(),
    }
    .opening(crate::site::Openings::new(
        Arc::clone(&shared.state_db),
        served.name.clone(),
        website.clone(),
    ));
    let conn = shared
        .delegation
        .as_ref()
        .filter(|_| served.delegable)
        .map(|delegation| {
            delegation.connection(match context {
                Some(context) => delegate::ConnInfo {
                    principal: context.principal.clone(),
                    entry: served.name.clone(),
                    roots: context.roots.clone(),
                    depth: context.depth,
                    child: true,
                },
                None => delegate::ConnInfo {
                    principal: if *peer == shared.method.peer_id() {
                        Principal::Owner
                    } else {
                        Principal::Key(*peer)
                    },
                    entry: served.name.clone(),
                    roots: scope.roots().to_vec(),
                    depth: 0,
                    child: false,
                },
            })
        });
    if let (Some(conn), Some(server)) = (&conn, context.and_then(|context| context.task.clone())) {
        conn.serve_task(server);
    }
    let link = shared
        .layers
        .for_connection(peer, reach.in_process(), context.is_some());
    let store = shared.store_tools.for_agent(
        shared.store_grants(peer, context.is_some()).as_ref(),
        // The assistant's connection is the one held to `mcp_only`.
        requirements
            .iter()
            .any(|requirement| requirement.name == coqui_acp_api::MCP_ONLY),
        Some(served.name.as_str()),
        shared.of_run && context.is_some_and(|context| context.task.is_some()),
    );
    let peeked = Peek::new(channel, conn.as_ref());
    let raw = Raw::new(&peeked, link.as_ref());
    let store_peek = StorePeek::new(&raw, store.as_ref());
    let tools = shared.client_tools.for_connection(
        context.is_some(),
        client_tools::Who {
            agent: served.name.clone(),
            via: if reach.in_process() {
                client_tools::Via::App
            } else {
                client_tools::Via::Paired(peer.to_string())
            },
            extension: reach == Reach::Extension,
            pane: shared.is_admitted(peer),
        },
    );
    let tools_peek = ToolsPeek::new(&store_peek, tools.as_ref());
    let channel = &tools_peek;
    let fresh = refresh
        .as_ref()
        .map_or_else(|| offer.clone(), |refresh| refresh.offer());
    let offer = fresh.as_ref();
    let account = match &agent {
        Agent::Harness(harness) => harness.account_facts(first, any_account),
        Agent::Program { .. } => None,
    };
    let provider = match &agent {
        Agent::Harness(harness) => Some(harness.id()),
        Agent::Program { .. } => None,
    };
    let harness_id = hosted::harness_identity(provider, &served.name);
    let makers = match &agent {
        Agent::Harness(harness) => Arc::clone(harness.makers()),
        Agent::Program { .. } => Arc::default(),
    };
    let (account_kind, account_provider) = account
        .as_ref()
        .map_or((None, None), |(_, kind, provides)| {
            account_words(kind, provides, harness_id, &makers)
        });
    let version = hosted::harness_version(provider);
    let who = Who {
        harness: harness_id,
        version: version.as_deref(),
        account: account.as_ref().map(|(label, ..)| label.as_str()),
        account_kind,
        account_provider,
        role: context.is_some().then_some("delegate"),
        ..Who::default()
    };
    // The route of the session's account, looked up once by the account's id, before anything starts.
    let account_route = match crate::network::session::account_rule(
        match &agent {
            Agent::Harness(harness) => harness.account_service(first, any_account),
            Agent::Program { .. } => None,
        }
        .as_ref(),
    ) {
        Ok(route) => route,
        Err(why) => return no_account_network(channel, first, (&served.name, peer), &why),
    };
    if let (Some(rule), Some(env)) = (&account_route, &run_env)
        && !env.info().local
    {
        let why = format!(
            "the agent would run in the environment {}, which does not reach route {} of this computer: run it here, or on an account with no route",
            env.name(),
            rule.route
        );
        return no_account_network(channel, first, (&served.name, peer), &why);
    }
    // The control link the client says it unlocked routes on, as that key's: its sessions reach a route that asks to be unlocked
    // through the lease that link holds, and through no other.
    let route_owner = match hosted::choose_link(first) {
        Ok(link) => link.map(|link| {
            Owner::new(
                if reach.in_process() {
                    "owner".to_owned()
                } else {
                    peer.to_string()
                },
                link,
            )
        }),
        Err(refusal) => {
            if let Some(answer) = refusal.answer {
                let _ = channel.send(&answer);
            }
            tracing::info!(entry = served.name, %peer, "{}", refusal.log);
            return;
        }
    };
    let mut connection = match offer {
        Some(offer) => match prepare(
            served,
            channel,
            first,
            peer,
            offer,
            *peer == shared.method.peer_id(),
            (
                Starting {
                    who,
                    host: hosted::host_variables(provider),
                    account: match &agent {
                        Agent::Harness(harness) => harness.account_environment(first, any_account),
                        Agent::Program { .. } => Vec::new(),
                    },
                    task: context.is_some(),
                },
                account_route.as_ref(),
                route_owner.as_ref(),
                *peer == shared.method.peer_id() || shared.is_own(peer),
            ),
        ) {
            Some(connection) => Some(connection.sharing(hub.cloned())),
            None => return,
        },
        None => None,
    };
    let mut _account_network = None;
    let mut identity: Vec<(String, String)> = if offer.is_none() {
        Session::new(who, Vec::new(), &|name| std::env::var(name).ok())
            .identity()
            .to_vec()
    } else {
        Vec::new()
    };
    if offer.is_none() {
        let private = crate::profile::hosted::Private::new("canoa-profile");
        let ensure = || private.ensure();
        let started = account_route
            .as_ref()
            .map(|route| {
                let services = crate::network::session::Services {
                    private: None,
                    ensure_private: Some(&ensure),
                };
                crate::network::session::start(
                    &canoa::profile_item::RouteEffect::new(),
                    Some(route),
                    &services,
                    route_owner.as_ref(),
                )
            })
            .transpose();
        match started {
            Ok(Some(started)) => {
                let _ = crate::network::session::put_variables(
                    &mut identity,
                    &started.variables,
                    true,
                    str::to_owned,
                );
                _account_network = Some((started, private));
            }
            Ok(None) => {}
            Err(why) => return no_account_network(channel, first, (&served.name, peer), &why),
        }
    }
    // A run's task adds its depth and, for an agent that takes no MCP server, the task tools' address and bearer, ahead of anything
    // of the same name: to a profile's environment where the entry has one, which is then all the agent is given, else to the
    // identity variables.
    for (name, value) in context.map(|context| &context.env.0).into_iter().flatten() {
        if let Some(connection) = &mut connection {
            connection.tell(name, value);
        }
        identity.retain(|(each, _)| !each.eq_ignore_ascii_case(name));
        identity.push((name.clone(), value.clone()));
    }
    // A program's own variables are all the host can give it; a harness is given its provider's settings too, as it starts.
    if website.is_some()
        && matches!(agent, Agent::Program { .. })
        && let Some(known) = harness_id.and_then(crate::vendors::by_aos)
    {
        let without = match crate::vendors::without_own_mcp(
            known.agent,
            canoa::vendor::OwnMcpRequest::default(),
        ) {
            Ok(without) => without,
            Err(why) => {
                return keeps_own_mcp(channel, first, (&served.name, peer), &why.to_string());
            }
        };
        for variable in without.map(|without| without.variables).unwrap_or_default() {
            identity.retain(|(each, _)| !each.eq_ignore_ascii_case(&variable.name));
            identity.push((variable.name, variable.value));
        }
    }
    let connection = attach_connection_tools(
        shared,
        first,
        connection,
        store.as_deref(),
        (conn.as_ref(), link.as_ref()),
    );
    // A session the person started counts on its login while its agent runs; a task's is counted by the pick that gave it.
    let person = context.is_none();
    match agent {
        Agent::Program {
            program,
            args,
            named,
        } => {
            let _seat = person_seat(shared, person, || {
                Some(crate::run::seats::agent_login(&served.name))
            });
            launch_agent_program(
                shared,
                served,
                channel,
                (peer, first),
                (program, args, named.as_ref()),
                scope,
                offer.map(Arc::as_ref),
                connection.as_ref(),
                &identity,
                (
                    run_env.as_ref(),
                    ConnectionLinks {
                        conn: conn.as_ref(),
                        link: link.as_ref(),
                        store: store.as_ref(),
                        tools: tools.as_ref(),
                        envs: envs.as_ref(),
                    },
                ),
                pid,
            )
        }
        Agent::Harness(options) => give_harness(
            shared,
            served,
            channel,
            (
                peer,
                first,
                any_account,
                (pool, model),
                requirements,
                carrier,
                person,
            ),
            options,
            scope,
            (
                connection.as_ref(),
                conn.as_ref(),
                link.as_ref(),
                store.as_ref(),
                tools.as_ref(),
                &identity,
                (run_env.as_ref(), envs.as_ref()),
            ),
        ),
    }
}

/// Answers the `initialize` in `first` that the session's account cannot be reached as the person says, so no agent starts.
fn no_account_network<C: Channel>(
    channel: &C,
    first: &[u8],
    (entry, peer): (&str, &PeerId),
    why: &str,
) {
    if let Some(answer) = error_answer(
        first,
        -32603,
        &format!("the account's network cannot be started: {why}"),
    ) {
        let _ = channel.send(&answer);
    }
    tracing::info!(entry, %peer, "the account's network could not start, so no agent started: {why}");
}

/// The profile the client chose in its first message, ready for its agent; `None` once it was refused, answered and logged.
fn prepare<C: Channel>(
    served: &Served,
    channel: &C,
    first: &[u8],
    peer: &PeerId,
    offer: &Offer,
    in_process: bool,
    // `told`: whether the peer is the person's own, who is told why a profile cannot be applied.
    (starting, account_route, route_owner, told): (
        Starting<'_>,
        Option<&crate::network::session::Extra>,
        Option<&Owner>,
        bool,
    ),
) -> Option<Connection> {
    let refuse = |answer: Option<Vec<u8>>, log: &str| {
        if let Some(answer) = answer {
            let _ = channel.send(&answer);
        }
        tracing::info!(entry = served.name, %peer, "{log}");
    };
    let index = match hosted::choose(offer, first) {
        Ok(index) => index,
        Err(refusal) => {
            refuse(refusal.answer, refusal.log);
            return None;
        }
    };
    let only = match hosted::choose_overlays(first) {
        Ok(only) => only,
        Err(refusal) => {
            refuse(refusal.answer, refusal.log);
            return None;
        }
    };
    let loadout = match hosted::choose_loadout(offer, index, first) {
        Ok(loadout) => loadout,
        Err(refusal) => {
            refuse(refusal.answer, refusal.log);
            return None;
        }
    };
    let preset = match hosted::choose_preset(offer, index, first) {
        Ok(preset) => preset,
        Err(refusal) => {
            refuse(refusal.answer, refusal.log);
            return None;
        }
    };
    let client = match hosted::choose_client(first) {
        Ok(client) => client,
        Err(refusal) => {
            refuse(refusal.answer, refusal.log);
            return None;
        }
    };
    let lookup = |name: &str| std::env::var(name).ok();
    match Connection::prepare_with(
        offer,
        index,
        &served.name,
        &lookup,
        hosted::Choices {
            only: only.as_deref(),
            loadout: loadout.as_deref(),
            preset: preset.as_deref(),
            client: client.as_deref(),
            route_owner,
            account_route,
        },
        starting,
    ) {
        Ok(connection) => Some(connection.asking(in_process)),
        Err(why) => {
            let mut message = "the host's profile for this entry cannot be applied".to_owned();
            if told {
                message = format!("{message}: {why}");
            }
            let answer = error_answer(first, -32603, &message);
            refuse(
                answer,
                &format!("the profile could not be applied, so no agent started: {why}"),
            );
            None
        }
    }
}

/// What a connection's sessions are given beside the agent: its profile, and the delegation, secret and store tools.
type Joined<'a> = (
    Option<&'a Connection>,
    Option<&'a Arc<delegate::Conn>>,
    Option<&'a Arc<layers::Open>>,
    Option<&'a Arc<store_mcp::Link>>,
    Option<&'a Arc<client_tools::Link>>,
    &'a [(String, String)],
    (
        Option<&'a Arc<coqui_acp_env::Env>>,
        Option<&'a Arc<environments::Envs>>,
    ),
);

/// The id of a request, present even when it is `null`.
#[derive(serde::Deserialize)]
struct Asked {
    #[serde(default, deserialize_with = "present")]
    id: Option<serde_json::Value>,
}

fn present<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<serde_json::Value>, D::Error> {
    serde::Deserialize::deserialize(deserializer).map(Some)
}

/// A JSON-RPC error reply.
#[derive(serde::Serialize)]
struct ErrorReply<'a> {
    jsonrpc: &'static str,
    id: serde_json::Value,
    error: ErrorBody<'a>,
}

#[derive(serde::Serialize)]
struct ErrorBody<'a> {
    code: i32,
    message: &'a str,
}

/// JSON-RPC's code for a request that is not one now, which an agent answers with before its `initialize`.
const INVALID_REQUEST: i32 = -32600;

/// The error reply to the request in `first`, or `None` when `first` is not a request with an id.
pub(super) fn error_answer(first: &[u8], code: i32, message: &str) -> Option<Vec<u8>> {
    let asked = serde_json::from_slice::<Asked>(first).ok()?;
    serde_json::to_vec(&ErrorReply {
        jsonrpc: "2.0",
        id: asked.id?,
        error: ErrorBody { code, message },
    })
    .ok()
}

/// Answers the `initialize` in `first` with `-32602` and `why`, and says in the log that the connection was turned away.
fn turn_away<C: Channel>(channel: &C, first: &[u8], (entry, peer): (&str, &PeerId), why: String) {
    if let Some(answer) = error_answer(first, crate::control::BAD_PARAMS, &why) {
        let _ = channel.send(&answer);
    }
    tracing::info!(entry, %peer, "turned away: {why}");
}

/// Turns a website's connection away because its agent would start with the MCP servers its person gave it. `why` goes to the log
/// alone: it can quote the person's own settings, and the page reads the answer.
fn keeps_own_mcp<C: Channel>(channel: &C, first: &[u8], (entry, peer): (&str, &PeerId), why: &str) {
    tracing::warn!(entry, %peer, "the agent's own MCP servers could not be left out for a website: {why}");
    turn_away(
        channel,
        first,
        (entry, peer),
        "a website's session starts without the MCP servers the person gave the agent, and they could not be left out"
            .to_owned(),
    );
}

/// What a harness connection is given besides the entry: who asked, its first message, whether it may choose any account, the
/// pool it runs on and the model it starts on, and the requirements it is held to.
type GivenTo<'a> = (
    &'a PeerId,
    &'a [u8],
    bool,
    (Option<&'a str>, Option<&'a str>),
    Vec<coqui_acp_api::Requirement>,
    &'a Arc<dyn Channel>,
    bool,
);

/// The seat a session the person started holds on `login` while its agent runs, kept over the role's cap if need be: nobody's
/// own session is refused for a count. `None` for a task's session, and when the host keeps no seats.
fn person_seat(
    shared: &Shared,
    person: bool,
    login: impl FnOnce() -> Option<String>,
) -> Option<crate::run::seats::Ticket> {
    if !person {
        return None;
    }
    shared.seats.as_ref()?.keep_over("session", login()?)
}

/// Serves one connection with an `acp_harness` provider in this process, which [`super::Stopper::stop_agents`] ends like any agent.
fn give_harness<C: Channel>(
    shared: &Shared,
    served: &Served,
    channel: &C,
    (peer, first, any_account, (pool, model), requirements, carrier, person): GivenTo<'_>,
    harness: &kind::Harness,
    scope: &Scope,
    (connection, conn, link, store, tools, identity, (run, envs)): Joined<'_>,
) {
    let turn_away = |why: String| turn_away(channel, first, (&served.name, peer), why);
    let lifetime = match harness.lifetime_of(first) {
        Ok(lifetime) => lifetime,
        Err(why) => return turn_away(why),
    };
    let account = match harness.choose(
        first,
        &format!("a connection to {}", served.name),
        any_account,
    ) {
        Ok(account) => account,
        Err(why) => return turn_away(why),
    };
    // The harness's programs start where the environment says; its refusal turns the connection away before anything starts.
    let env_spawner = match run.map(|env| env.spawner()).transpose() {
        Ok(spawner) => spawner,
        Err(why) => return turn_away(why),
    };
    // A session whose agent's own tools are turned to an environment takes the host's plugin; an agent started so that it takes
    // none would do its work on this computer.
    let plugins = envs.is_some_and(|envs| envs.link.gives_plugins());
    if plugins && !harness.takes_plugins() {
        return turn_away(format!(
            "{} does its own file and shell work, and the hook that turns it to an environment is a plugin its provider does not take",
            served.name
        ));
    }
    if plugins
        && connection.is_none()
        && let Some(envs) = envs
    {
        envs.link.plugins_are_hosts();
    }
    let control = InProcess::for_link(carrier);
    let key = match shared.record(|| Ok((Process::Translator(Arc::clone(&control)), ()))) {
        Ok(Some((key, ()))) => key,
        Ok(None) | Err(_) => return,
    };
    if let Some(account) = &account {
        account.closing_with(&control);
    }
    // This connection starts a process of its own, as nothing ahead was started for its lifetime; the one kept ahead from now
    // on is started for it.
    if harness.note_lifetime(lifetime) {
        super::warm::top_up(shared, served);
    }
    let placed = run.map(|env| kind::Placed {
        name: env.name(),
        program: environments::lookup::of_harness(env, harness.id()),
        local: env.info().local,
    });
    let mut started = harness.connection_as(
        connection.map(|connection| {
            let environment = connection
                .env()
                .iter()
                .map(|(name, value)| (name.clone(), value.expose().to_owned()))
                .collect();
            (environment, connection.skills())
        }),
        (identity, plugins),
        account.as_ref(),
        lifetime,
        placed.clone(),
        model,
    );
    if crate::site::is_website(first)
        && !requirements
            .iter()
            .any(|each| each.name == coqui_acp_api::NO_PROJECT_MCP)
    {
        // The files of an agent on another computer are not read.
        let folder = placed
            .is_none()
            .then(|| {
                harness.agent_folder(&started, &harness.account_environment(first, any_account))
            })
            .flatten();
        let applied = harness
            .without_own_mcp(folder)
            .map_err(|error| error.to_string())
            .and_then(|without| match without {
                Some(without) => harness.leave_out_own_mcp(&mut started, without, placed.as_ref()),
                None => Ok(()),
            });
        if let Err(why) = applied {
            shared.forget(key);
            return keeps_own_mcp(channel, first, (&served.name, peer), &why);
        }
    }
    if let Some(spawner) = env_spawner {
        started.spawner = spawner;
    }
    if let Some(connection) = connection {
        started.spawner =
            kind::launch_args::spawner(started.spawner, connection.harness_launch_args());
    }
    // Only this connection is held to them: another client's connection to the entry starts its own program.
    started.request.requirements = requirements;
    let observed = crate::notify::Observed::new(channel, Arc::clone(&shared.notices), &served.name)
        .approvers_through(
            connection
                .map(Connection::approver_notifiers)
                .unwrap_or_default(),
        );
    let gated = Gated::new(
        &observed,
        account.as_ref().map(|held| {
            let mut report = held.report();
            if let (Some(pool), Some(map)) = (pool, report.as_object_mut()) {
                map.insert("pool".to_owned(), serde_json::Value::from(pool));
            }
            report
        }),
        account.as_ref().is_some_and(Held::rotates),
    )
    .on_copies(account.as_ref().and_then(|held| held.copies().cloned()));
    let accounted;
    let scope = match &account {
        Some(held) => {
            accounted = scope.clone().account(held.usage_id());
            &accounted
        }
        None => scope,
    };
    // One program per client connection, which carries every session of that connection: a second line for the same peer
    // and entry means a client connected again, never that a prompt restarted the program.
    tracing::info!(entry = %served.name, harness = harness.id(), %peer, "starting the harness program: a client connected");
    let _seat = person_seat(shared, person, || match &account {
        Some(held) => Some(crate::run::seats::login_named(held.name(), || {
            held.usage_id()
        })),
        None => harness
            .config()
            .and_then(|config| crate::run::seats::login_of(config, &served.name, None)),
    });
    let to_provider = (started.request, started.spawner);
    let given = Given::for_connection(connection);
    let identity_of = hosted::harness_identity(Some(harness.id()), &served.name);
    let no_mcp = crate::vendors::takes_no_mcp(identity_of);
    // What the account the connection runs on lists, asked with the account's own credential from the first request that opens a
    // session: the session offers the models the account lists and no others, whatever address the account is at.
    let who = account
        .as_ref()
        .map(|held| format!("account {:?}", held.name()));
    let catalog_of = || -> crate::model_scope::Asked {
        let (Some(held), Some(who)) = (account.as_ref(), who.clone()) else {
            return crate::model_scope::Asked::Unscoped;
        };
        let Some(config) = harness.config() else {
            return crate::model_scope::Asked::Unscoped;
        };
        crate::model_scope::Catalog::looked_up(
            who,
            &crate::options::held_models(config, harness, held),
            identity_of,
        )
    };
    // A sign-in or a sign-out on the connection forgets what was listed for the login it runs on.
    let signed = || match account.as_ref() {
        Some(held) => crate::options::forget_listed(None, held.id()),
        None => crate::options::forget_listed(Some(harness.id()), coqui_acp_api::LOCAL_ACCOUNT),
    };
    let end = std::thread::scope(|threads| {
        let catalog =
            crate::model_scope::Listing::new(threads, &catalog_of, who.clone().unwrap_or_default());
        match connection {
            Some(connection) => inproc::serve_kind(
                &LimitNotice::new(
                    &NoMcp::new(
                        &ModelScope::new(
                            &McpListLayer::new(
                                &crate::awake::AwakeChannel::new(
                                    &coqui_acp_env::EnvLayer::new(
                                        &environments::folder::Folders::new(
                                            &Observing::new(
                                                &ToolsLayer::new(
                                                    &StoreLayer::new(
                                                        &Layer::new(
                                                            &Delegating::new(
                                                                &Recording::new(
                                                                    &Hosted::in_process(
                                                                        &gated, scope, connection,
                                                                    )
                                                                    .given(given.clone())
                                                                    .notices(Arc::clone(
                                                                        &shared.notices,
                                                                    )),
                                                                    &shared.history,
                                                                    &served.name,
                                                                    harness.id(),
                                                                ),
                                                                conn,
                                                            ),
                                                            link,
                                                        ),
                                                        store,
                                                    ),
                                                    tools,
                                                ),
                                                envs,
                                            ),
                                            run,
                                        ),
                                        envs.map(|each| &each.link),
                                    ),
                                    Arc::clone(&shared.keep_awake),
                                )
                                .counting(Arc::clone(&shared.activity), &served.name),
                                shared.mcp_list,
                                given,
                            ),
                            &catalog,
                        )
                        .named(model.is_some())
                        .signing(&signed),
                        no_mcp,
                    ),
                    identity_of,
                ),
                &*started.harness,
                to_provider,
                started.watch,
                shared.max_line,
                &control,
            ),
            None => inproc::serve_kind(
                &LimitNotice::new(
                    &NoMcp::new(
                        &ModelScope::new(
                            &McpListLayer::new(
                                &crate::awake::AwakeChannel::new(
                                    &coqui_acp_env::EnvLayer::new(
                                        &environments::folder::Folders::new(
                                            &Observing::new(
                                                &ToolsLayer::new(
                                                    &StoreLayer::new(
                                                        &Layer::new(
                                                            &Delegating::new(
                                                                &Recording::new(
                                                                    &Scoped::new(&gated, scope),
                                                                    &shared.history,
                                                                    &served.name,
                                                                    harness.id(),
                                                                ),
                                                                conn,
                                                            ),
                                                            link,
                                                        ),
                                                        store,
                                                    ),
                                                    tools,
                                                ),
                                                envs,
                                            ),
                                            run,
                                        ),
                                        envs.map(|each| &each.link),
                                    ),
                                    Arc::clone(&shared.keep_awake),
                                )
                                .counting(Arc::clone(&shared.activity), &served.name),
                                shared.mcp_list,
                                given,
                            ),
                            &catalog,
                        )
                        .named(model.is_some())
                        .signing(&signed),
                        no_mcp,
                    ),
                    identity_of,
                ),
                &*started.harness,
                to_provider,
                started.watch,
                shared.max_line,
                &control,
            ),
        }
    });
    drop(account);
    control.finish();
    if end == crate::inproc::End::AgentFailed {
        observed.agent_ended();
    }
    tracing::info!(entry = served.name, %peer, "left: {end:?}");
    shared.forget(key);
    if end != crate::inproc::End::Stopped {
        super::warm::top_up(shared, served);
    }
}

/// Serves one connection with a provider process of its own, which [`super::Stopper::stop_agents`] ends like any agent.
fn give_provider<C: Channel>(
    shared: &Shared,
    served: &Served,
    channel: &C,
    peer: &PeerId,
    (program, args): (&OsString, &[OsString]),
    line: &HostLine,
) {
    let mut prepared = match child::prepare(program, args) {
        Ok(prepared) => prepared,
        Err(error) => {
            return refuse_provider(
                served,
                channel,
                peer,
                &format!("the provider could not start: {error}"),
            );
        }
    };
    let started = shared.record(|| {
        let (running, streams) = prepared.start()?;
        let running = Arc::new(running);
        Ok((Process::Provider(Arc::clone(&running)), (running, streams)))
    });
    let (key, (running, streams)) = match started {
        Ok(Some(started)) => started,
        Ok(None) => return,
        Err(error) => {
            return refuse_provider(
                served,
                channel,
                peer,
                &format!("the provider could not start: {error}"),
            );
        }
    };
    let end = child::serve(
        &served.name,
        prepared,
        &running,
        streams,
        line,
        shared.max_line,
        &crate::scope::Screening::new(channel),
    );
    shared.forget(key);
    running.stop();
    match end {
        Ok(end) => tracing::info!(entry = served.name, %peer, "left: {end}"),
        Err(why) => refuse_provider(served, channel, peer, why),
    }
}

/// Answers the client's first request with why its provider does not serve, so that it is not left with a link that only
/// closed.
fn refuse_provider<C: Channel>(served: &Served, channel: &C, peer: &PeerId, why: &str) {
    tracing::warn!(entry = served.name, %peer, "{why}");
    if let Ok(Some(first)) = channel.receive(Some(FIRST_MESSAGE))
        && let Some(answer) = error_answer(&first, -32603, why)
    {
        let _ = channel.send(&answer);
    }
}
