//! The links of `canoa link`: one cabuya multiplexer carrying a stream for each link, the stream's protocol the link's name
//! (`@hello`, `@control`, `@tools` or an entry's). A second `canoa` of this user reaches a running host over a pipe or Unix socket of the
//! home. The operating system's access control stands first (this user alone); then the caller proves the home's link key, which
//! the host takes and no other, and the host proves the home's own Noise key, which the caller takes and no other. The host
//! then says whether it takes the link: a program an agent started is told why not ([`super::caller`]).
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "threads, atomics and the clock are std's"
)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use cabuya::auth::{self, Identity, Method, Proof, Sealed, Trust};
use cabuya::mux::{CloseReason, Limits, LinkStream as _, Mux, Side, Stream, StreamLife};
use coqui_peer::storage::Folder;
use coqui_transport::{Channel, Failure};

use super::{LINK_CLOSE_LIMIT, Local, LocalError, Shared, caller};
use crate::home::Home;
use crate::local::{Link, LinkError};
use crate::pipe::{self, PipeChannel, PipeName};

#[derive(serde::Serialize)]
struct Hello<'a> {
    web_app: Option<&'a super::WebAppAddress>,
}

/// The file of the key a `canoa link` proves, in the home.
pub(crate) const KEY_FILE: &str = "links.key";
/// The largest frame of the multiplexer: a part of a message and its header.
pub(crate) const MAX_FRAME: usize = 64 * 1024 + 1024;
/// How long a peer has to prove its key.
const PROOF_LIMIT: Duration = Duration::from_secs(15);
/// What the host says, sealed, to a caller whose link it takes; anything else it says is why it does not.
const WELCOME: &[u8] = b"welcome";
/// How often a wait looks whether the host is stopping or the stream has ended.
const POLL: Duration = Duration::from_millis(100);
/// How long after a stop a link is still sent what was on its way to it, within [`LINK_CLOSE_LIMIT`].
const STOP_DRAIN: Duration = Duration::from_secs(1);

fn name(home: &Path) -> Result<PipeName, pipe::Error> {
    crate::native::name_in(home, "links", "-links")
}

fn key(home: &Home) -> Result<Identity, String> {
    Identity::open_or_create(&Folder::at(home.dir()), KEY_FILE, Method::Noise)
        .map_err(|error| format!("{KEY_FILE}: {error}"))
}

/// A running host's end of the pipe.
pub(super) struct LinkDoor {
    listener: pipe::Listener,
    identity: Identity,
    client: Identity,
    local: Local,
    home: PathBuf,
    /// The one user a connection is taken from: this process's own.
    #[cfg(unix)]
    user: u32,
}

impl LinkDoor {
    /// Binds the pipe in the home `dir`.
    pub(super) fn bind(dir: &Path, local: Local) -> Result<Self, String> {
        let home = Home::at(dir);
        let name = name(dir).map_err(|error| error.to_string())?;
        let identity = home.noise_identity().map_err(|error| error.to_string())?;
        let client = key(&home)?;
        Ok(Self {
            listener: pipe::Listener::bind(&name).map_err(|error| error.to_string())?,
            identity,
            client,
            local,
            home: dir.to_owned(),
            #[cfg(unix)]
            user: rustix::process::geteuid().as_raw(),
        })
    }

    /// Whether the system says `stream` comes from the user the pipe is for.
    fn admits(&self, stream: &pipe::Stream) -> bool {
        let Ok(identity) = stream.peer() else {
            return false;
        };
        #[cfg(unix)]
        return identity.user.and_then(|user| user.parse().ok()) == Some(self.user);
        #[cfg(not(unix))]
        crate::native::same_user(&identity).is_ok_and(|same| same)
    }

    /// Takes connections until the host stops. It returns once each has ended, or [`LINK_CLOSE_LIMIT`] after the stop: the
    /// connection of a program that reads nothing is closed and its thread left.
    pub(super) fn run(self, shared: &Arc<Shared>) {
        let mut connections = Vec::new();
        while !shared.stopped.load(Ordering::SeqCst) {
            let stream = match self.listener.accept_timeout(Some(POLL)) {
                Ok(stream) => stream,
                Err(pipe::Error::TimedOut) => continue,
                Err(error) => {
                    tracing::warn!("a connection to the link pipe failed: {error}");
                    thread::sleep(POLL);
                    continue;
                }
            };
            // The system's access control already keeps others off the name; who is there is asked all the same.
            if !self.admits(&stream) {
                tracing::warn!("a connection to the link pipe from another user was closed");
                continue;
            }
            let Some(entered) = shared.unproven.enter() else {
                tracing::warn!("a connection to the link pipe was dropped: too many are unproven");
                continue;
            };
            let (identity, client, local, home) = (
                self.identity.clone(),
                self.client.peer_id(),
                self.local.clone(),
                self.home.clone(),
            );
            // The system's word for which program this is.
            let process = stream.peer().ok().and_then(|peer| peer.process);
            let channel = match PipeChannel::new(stream, auth::MAX_PROOF_MESSAGE) {
                Ok(channel) => Arc::new(channel),
                Err(error) => {
                    tracing::warn!("a connection to the link pipe was dropped: {error}");
                    continue;
                }
            };
            let held = Arc::downgrade(&channel);
            let closing = Arc::clone(&shared.closing);
            let spawned = thread::Builder::new()
                .name("canoa-link".to_owned())
                .spawn(move || {
                    // Until it is served, a stop closes it rather than wait for it.
                    let open = closing.add(Arc::clone(&channel) as Arc<dyn Channel>);
                    let proof = match Proof::builder(identity)
                        .initiators(Trust::pinned([client]))
                        .build()
                    {
                        Ok(proof) => proof,
                        Err(error) => return tracing::warn!("the link's proof: {error}"),
                    };
                    let length = proof.method().record_length(MAX_FRAME);
                    let established = match auth::prove(&proof, &*channel, PROOF_LIMIT, length) {
                        Ok(established) if established.peer == client => established,
                        Ok(_) => return tracing::info!("a key was refused on the link pipe"),
                        Err(error) => {
                            return tracing::info!("a key was refused on the link pipe: {error}");
                        }
                    };
                    drop(entered);
                    let sealed = Sealed::new(&*channel, established.session);
                    if let Some(why) = caller::refusal(&home, process) {
                        tracing::warn!("a link was refused to process {process:?}: {why}");
                        // The caller reads it and ends the connection, which would otherwise cut it off.
                        if sealed.send(why.as_bytes()).is_ok() {
                            let _ = sealed.receive(Some(PROOF_LIMIT));
                        }
                    } else if sealed.send(WELCOME).is_ok() {
                        // A link that is served is told why it ends.
                        drop(open);
                        serve(&sealed, &local);
                    }
                    sealed.close();
                    channel.close();
                });
            match spawned {
                Ok(handle) => connections.push((held, handle)),
                Err(error) => tracing::warn!("a connection to the link pipe was dropped: {error}"),
            }
            connections.retain(|(_, handle)| !handle.is_finished());
        }
        let until = (Instant::now() + LINK_CLOSE_LIMIT).min(shared.ends_by());
        while connections.iter().any(|(_, handle)| !handle.is_finished()) && Instant::now() < until
        {
            thread::sleep(Duration::from_millis(10));
        }
        for (channel, handle) in connections {
            if handle.is_finished() {
                let _ = handle.join();
            } else if let Some(channel) = channel.upgrade() {
                channel.close();
            }
        }
    }
}

/// Serves the links opened on `channel` as [`Local`] opens them, until the channel ends or the host stops.
fn serve<C: Channel + Sync>(channel: &C, local: &Local) {
    let Some(shared) = local.host() else {
        return;
    };
    let shared = &shared;
    let mut limits = Limits::default();
    limits.max_message = shared.max_line;
    shared.linking.fetch_add(1, Ordering::SeqCst);
    // A program that is linked uses the host, with a link open or with none.
    let _linked = shared.activity.hold(crate::activity::kind::CONNECTION);
    Mux::run(channel, Side::Answered, limits, None, |mux| {
        thread::scope(|scope| {
            while !shared.stopped.load(Ordering::SeqCst) {
                let incoming = match mux.accept(Some(POLL)) {
                    Ok(Some(incoming)) => incoming,
                    Err(Failure::Timeout) => continue,
                    Ok(None) | Err(_) => break,
                };
                let stream = incoming.stream;
                if incoming.protocol == crate::native::HELLO {
                    let hello = Hello {
                        web_app: shared.web_app.get(),
                    };
                    if let Ok(message) = serde_json::to_vec(&hello) {
                        let _ = stream.send_within(&message, POLL);
                    }
                    continue;
                }
                let number = shared.linked.fetch_add(1, Ordering::Relaxed);
                match local.open_linked(&incoming.protocol, number) {
                    Ok(link) => {
                        let spawned = thread::Builder::new()
                            .name("canoa-link-stream".to_owned())
                            .spawn_scoped(scope, move || {
                                carry(&stream, &link, &shared.stopped);
                            });
                        if let Err(error) = spawned {
                            tracing::warn!("a link was dropped: {error}");
                        }
                    }
                    Err(error @ LocalError::NoEntry) => {
                        stream.close_with(CloseReason::Refused, &error.to_string());
                    }
                    Err(error) => stream.close_with(CloseReason::Revoked, &error.to_string()),
                }
            }
        });
    });
    shared.linking.fetch_sub(1, Ordering::SeqCst);
}

/// One link: each message of the stream to the host's connection and back, until either ends.
fn carry<C: Channel + Sync>(stream: &Stream<'_, C>, link: &Link, stopped: &AtomicBool) {
    thread::scope(|scope| {
        let from_client = scope.spawn(|| {
            // Closing the stream, below, ends a wait here.
            while let Ok(Some(message)) = stream.receive(None) {
                match link.send(&message) {
                    Ok(()) => {}
                    Err(error @ LinkError::TooLong { .. }) => {
                        stream.close_with(CloseReason::Broken, &error.to_string());
                        break;
                    }
                    Err(_) => break,
                }
            }
            // The client is done with it, or it is over: the host's connection ends with it.
            link.close();
        });
        // Set at the first send that finds the host stopping, for all that is still to be sent.
        let mut until = None;
        // The client's going and the host's stop both close the link, which ends a wait here.
        while let Ok(Some(message)) = link.receive(None) {
            if !message.is_empty() && !hand_over(stream, &message, stopped, &mut until) {
                break;
            }
        }
        link.close();
        if stopped.load(Ordering::SeqCst) {
            stream.close_with(CloseReason::Revoked, "the host is stopping");
        } else {
            stream.close_with(CloseReason::Done, "");
        }
        let _ = from_client.join();
    });
}

/// Sends one message, waiting for as long as the client is slow to read this link and the host runs, and for [`STOP_DRAIN`]
/// past the stop (`until`); `false` once the link cannot take it, and for one that has not taken it by then.
fn hand_over<C: Channel>(
    stream: &Stream<'_, C>,
    message: &[u8],
    stopped: &AtomicBool,
    until: &mut Option<Instant>,
) -> bool {
    loop {
        if stopped.load(Ordering::SeqCst) {
            until.get_or_insert_with(|| Instant::now() + STOP_DRAIN);
        }
        match stream.send_within(message, POLL) {
            Ok(()) => return true,
            Err(Failure::NoProgress)
                if stream.life() != StreamLife::Gone
                    && until.is_none_or(|end| Instant::now() < end) => {}
            Err(_) => return false,
        }
    }
}

/// Why a running host's links could not be reached.
pub(crate) enum DialError {
    /// Nothing listens: no host is up yet, or the one running takes no link.
    NotListening,
    /// The host does not take a link from this program, and why.
    Refused(String),
    /// Anything else, in words.
    Failed(String),
}

/// Reaches the links of the host that runs on `home` and runs `work` with the sealed channel they are carried on.
pub(crate) fn dial<T>(
    home: &Home,
    work: impl FnOnce(&Sealed<'_, PipeChannel>) -> T,
) -> Result<T, DialError> {
    let failed = |error: &dyn core::fmt::Display| DialError::Failed(error.to_string());
    let name = name(home.dir()).map_err(|error| failed(&error))?;
    let channel =
        PipeChannel::connect(&name, auth::MAX_PROOF_MESSAGE).map_err(|error| match error {
            pipe::Error::NotListening => DialError::NotListening,
            other => failed(&other),
        })?;
    // Whatever listens on the name is this user's own process or it is told nothing.
    let owner = channel
        .peer()
        .and_then(|identity| crate::native::same_user(&identity));
    if !owner.is_ok_and(|same| same) {
        return Err(failed(&"the link pipe is not held by this user"));
    }
    let host = home.noise_identity().map_err(|error| failed(&error))?;
    let host = host.peer_id();
    let proof = Proof::builder(key(home).map_err(DialError::Failed)?)
        .responders(Trust::pinned([host]))
        .build()
        .map_err(|error| failed(&error))?;
    let length = proof.method().record_length(MAX_FRAME);
    let established = auth::prove_out(&proof, &channel, PROOF_LIMIT, length)
        .map_err(|error| failed(&format!("the running host did not prove its key: {error}")))?;
    if established.peer != host {
        return Err(failed(
            &"the running host proved a key other than this home's",
        ));
    }
    let sealed = Sealed::new(&channel, established.session);
    let said = match sealed.receive(Some(PROOF_LIMIT)) {
        Ok(Some(said)) => said,
        Ok(None) | Err(_) => return Err(failed(&"the running host did not say it takes the link")),
    };
    if said != WELCOME {
        sealed.close();
        channel.close();
        return Err(DialError::Refused(
            String::from_utf8_lossy(&said).into_owned(),
        ));
    }
    let outcome = work(&sealed);
    sealed.close();
    channel.close();
    Ok(outcome)
}

#[cfg(all(test, unix))]
mod tests {
    use std::io::Read as _;

    use coqui_peer_webcrypto::TrustStore;
    use coqui_transport_pipe::ReadTimeout as _;

    use super::*;
    use crate::{Config, ServeOptions, Serving};

    /// The door is told its user is the one after this one, so this process's connection is another user's.
    #[test]
    fn a_connection_from_another_user_is_closed_before_a_byte_is_read() {
        crate::isolated();
        let dir = crate::test_isolation::temp_dir().join(format!("ct-link-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a home");
        let config = Config::from_str_in("", &dir).expect("a configuration");
        let options = ServeOptions::new("canoa")
            .with_nothing_to_serve(true)
            .with_state_dir(&dir);
        let identity = Identity::generate(Method::Noise).expect("a key");
        let store = TrustStore::open(Folder::at(dir.join("peers").join("peers")));
        let mut serving = Serving::bind(&config, identity, store, &options).expect("bound");
        let mut door = serving.link.take().expect("the link pipe");
        door.user = door.user.wrapping_add(1);
        let shared = Arc::clone(&serving.shared);
        let stopper = serving.stopper();
        let running = thread::spawn(move || door.run(&shared));
        let stream = pipe::Stream::connect(&name(&dir).expect("a name")).expect("connected");
        let mut reader = &stream;
        reader
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("a timeout");
        let mut byte = [0_u8; 1];
        let read = reader.read(&mut byte);
        stopper.stop();
        running.join().expect("no panic");
        let _ = std::fs::remove_dir_all(&dir);
        assert!(matches!(read, Ok(0)), "another user was kept on: {read:?}");
    }
}
