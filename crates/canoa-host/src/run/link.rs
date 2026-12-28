//! A runner's pipe: where `canoa task` reaches the run's task while it runs. The operating system's access control stands first (a
//! named pipe for this user alone on Windows, a `0600` socket in the run's own folder elsewhere); then the caller proves the home's
//! own key, which the runner takes and no other, and the runner proves the key it made for the run, which the caller takes from the
//! run's row and no other (a key cannot prove itself to itself, so the runner does not hold the home's). The link serves `a2a/1`
//! and nothing else, so what reaches the task is a `coqui_a2a::Client` holding the home's key.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "threads and the clock are std's"
)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use cabuya::auth::{self, Identity, Proof, Sealed, Trust};
use cabuya::link::{self, Host as LinkHost, Options, Services};
use cabuya::mux::{Heartbeat, Limits, Mux, Side};
use cabuya::peers::{NoEvents, PeerRecord, PeerStore};
use coqui_a2a::{Client, Server};
use coqui_peer_webcrypto::PeerId;

use coqui_transport::Channel as _;

use crate::delegate::run::{RunSeat, Shared};
use crate::pipe::{self, PROOF_MESSAGES, PipeChannel, PipeName};

/// How long a peer has to prove its key.
const PROOF_LIMIT: Duration = Duration::from_secs(15);
/// How long a stopping runner waits for the answers under way on its pipe.
const LINGER: Duration = Duration::from_secs(10);
/// How often the accept loop looks whether the runner is stopping.
const STOP_POLL: Duration = Duration::from_millis(100);
/// The longest message either way, as a delegated task's are.
pub(crate) const MAX_MESSAGE: usize = 16 * 1024 * 1024;

/// The one key a runner's link grants `a2a/1`: the home's own.
struct OwnKey(String);

impl PeerStore for OwnKey {
    fn get(&self, peer: &str) -> Result<Option<PeerRecord>, cabuya::Error> {
        Ok((peer == self.0).then(|| PeerRecord::new(peer).granting(coqui_a2a::PROTOCOL)))
    }

    fn put(&self, _record: &PeerRecord) -> Result<(), cabuya::Error> {
        Err(cabuya::Error::Identity(
            "a run's link grants the home's own key and no other".to_owned(),
        ))
    }

    fn remove(&self, _peer: &str) -> Result<(), cabuya::Error> {
        Err(cabuya::Error::Identity(
            "a run's link grants the home's own key and no other".to_owned(),
        ))
    }
}

/// Binds the run's pipe.
///
/// # Errors
///
/// The name is taken, or the system has no place for it.
pub(crate) fn bind(name: &PipeName) -> Result<pipe::Listener, pipe::Error> {
    pipe::Listener::bind(name)
}

/// The key a runner proves for its run: made now, of the home's method, and held only in its memory.
///
/// # Errors
///
/// The system gave no randomness.
pub(crate) fn runner_key(home: &Identity) -> Result<Identity, cabuya::Error> {
    Identity::generate(home.method())
}

/// Serves `seat` on `listener` until `stopped`, each connection on a thread of its own: `identity` is the runner's key, and `home`
/// the one key it takes. Once stopped, it waits up to [`LINGER`] for the connections it took to end, so an answer under way (the
/// task a stop answers with, the last events of a watch) reaches its caller before the runner ends.
pub(crate) fn serve(
    listener: &pipe::Listener,
    (identity, home): (&Identity, PeerId),
    seat: &Arc<RunSeat>,
    stopped: &Arc<AtomicBool>,
) {
    let own = home;
    let live = Arc::new(AtomicUsize::new(0));
    while !stopped.load(Ordering::SeqCst) {
        let stream = match listener.accept_timeout(Some(STOP_POLL)) {
            Ok(stream) => stream,
            Err(pipe::Error::TimedOut) => continue,
            Err(error) => {
                tracing::warn!("a connection to the run failed: {error}");
                thread::sleep(STOP_POLL);
                continue;
            }
        };
        let channel = match PipeChannel::new(stream, auth::MAX_PROOF_MESSAGE) {
            Ok(channel) => channel,
            Err(error) => {
                tracing::warn!("a connection to the run was dropped: {error}");
                continue;
            }
        };
        let identity = identity.clone();
        let seat = Arc::clone(seat);
        live.fetch_add(1, Ordering::SeqCst);
        let ending = Arc::clone(&live);
        let spawned = thread::Builder::new()
            .name("canoa-run-link".to_owned())
            .spawn(move || {
                answer(&channel, identity, own, &seat);
                channel.close();
                ending.fetch_sub(1, Ordering::SeqCst);
            });
        if let Err(error) = spawned {
            live.fetch_sub(1, Ordering::SeqCst);
            tracing::warn!("a connection to the run was dropped: {error}");
        }
    }
    let until = Instant::now() + LINGER;
    while live.load(Ordering::SeqCst) > 0 && Instant::now() < until {
        thread::sleep(STOP_POLL);
    }
}

/// One connection: the proof of the home's key (`own`), then `a2a/1` on the seat.
fn answer(channel: &PipeChannel, identity: Identity, own: PeerId, seat: &Arc<RunSeat>) {
    let proof = match Proof::builder(identity)
        .initiators(Trust::pinned([own]))
        .build()
    {
        Ok(proof) => proof,
        Err(error) => return tracing::warn!("the run's proof could not be made: {error}"),
    };
    let bound = proof.method().record_length(MAX_MESSAGE);
    // The caller's first frame comes right behind its last proof message; a pipe stages the bound for it.
    let _ = channel.set_max_receive_after(PROOF_MESSAGES, bound);
    let established = match auth::prove(&proof, channel, PROOF_LIMIT, bound) {
        Ok(established) => established,
        Err(error) => return tracing::info!("a key was refused on the run's pipe: {error}"),
    };
    // The trust set names one key; the key that proved is checked again here, not left to the method.
    if established.peer != own {
        return tracing::info!("a key other than the home's was refused on the run's pipe");
    }
    let sealed = Sealed::new(channel, established.session);
    let services = Server::new(Shared(Arc::clone(seat))).serving(Services::default());
    let grants = OwnKey(own.to_string());
    let mut options = Options::default();
    options.limits.max_message = MAX_MESSAGE;
    options.limits.heartbeat = Some(Heartbeat::new(Duration::from_secs(15), 3));
    let host = LinkHost {
        store: &grants,
        services: &services,
        events: &NoEvents,
    };
    link::serve(
        &sealed,
        Side::Answered,
        options,
        None,
        &own.to_string(),
        &host,
    );
    sealed.close();
}

/// Why a run's pipe could not be used.
#[derive(Debug)]
pub(crate) enum DialError {
    /// Nothing listens there: the runner has ended.
    NotListening,
    /// Anything else, in words.
    Failed(String),
}

impl core::fmt::Display for DialError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::NotListening => formatter.write_str("the run's runner is not listening"),
            Self::Failed(why) => formatter.write_str(why),
        }
    }
}

/// Reaches the run on `name` with the home's `identity`, takes only `runner` (the key its row records) at the other end, and runs
/// `work` with an A2A client on the link.
///
/// # Errors
///
/// The pipe could not be reached, a key was refused, or the link ended before `work` did.
pub(crate) fn dial<T>(
    name: &PipeName,
    (identity, runner): (Identity, PeerId),
    work: impl FnOnce(&Client<'_, '_, Sealed<'_, PipeChannel>>) -> T,
) -> Result<T, DialError> {
    let own = runner;
    let channel =
        PipeChannel::connect(name, auth::MAX_PROOF_MESSAGE).map_err(|error| match error {
            pipe::Error::NotListening => DialError::NotListening,
            other => DialError::Failed(other.to_string()),
        })?;
    let proof = Proof::builder(identity)
        .responders(Trust::pinned([own]))
        .build()
        .map_err(|error| DialError::Failed(error.to_string()))?;
    let established = auth::prove_out(
        &proof,
        &channel,
        PROOF_LIMIT,
        proof.method().record_length(MAX_MESSAGE),
    )
    .map_err(|error| DialError::Failed(format!("the run's key was not proven: {error}")))?;
    if established.peer != own {
        return Err(DialError::Failed(
            "the run proved a key other than the one its row records".to_owned(),
        ));
    }
    let sealed = Sealed::new(&channel, established.session);
    let mut limits = Limits::default();
    limits.max_message = MAX_MESSAGE;
    let outcome = Mux::run(&sealed, Side::Dialed, limits, None, |mux| {
        work(&Client::new(mux))
    });
    sealed.close();
    channel.close();
    Ok(outcome)
}
