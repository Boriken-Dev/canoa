//! The application's peer key and what it does with it, as a state machine over byte buffers: the home's Noise key, a proof of
//! a host's key, a PIN pairing, and the sealed records of a session. The application carries every byte (its own sockets, its
//! own proxy and certificates); this module reads no clock, opens no socket and runs no thread. It drives `coqui-peer-noise`'s
//! own handshake, pairing and session types, so the wire is that crate's `PROTOCOL.md` and nothing is written here.
//!
//! Keys, runs and sessions are numbers in one registry that never reuses one, so a stale or invented number is a refusal and
//! never a wild read. The private key stays in the key's `Identity`: the one thing computed with it for the caller is X25519
//! with a point some proof by that key has proved in this process.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "locks and the registry are std's"
)]

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};

use canoa_host::Home;
use coqui_peer::pair::{CodeAlphabet, PairRefusal, Pairing, PairingError, Pin, PinRole};
use coqui_peer::{Handshake as _, Method as _, PeerId};
use coqui_peer_noise::{
    Error, Identity, JoinExchange, Noise, NoiseHandshake, PairingHandshake, PairingMethod, Session,
    Trust,
};
use zeroize::Zeroizing;

use crate::exports::{
    STATUS_BAD_ARGUMENT, STATUS_BUSY, STATUS_FAILED, STATUS_NO_ENTRY, STATUS_REFUSED,
    STATUS_UNKNOWN_PEER,
};

/// Keys a process holds at once.
pub(crate) const MAX_KEYS: usize = 16;
/// Runs (proofs and pairings) a process holds at once.
pub(crate) const MAX_RUNS: usize = 16;
/// Sessions a process holds at once.
pub(crate) const MAX_SESSIONS: usize = 256;
/// The points of hosts a key remembers having proved: the oldest is forgotten past it.
const MAX_PROVED: usize = 256;
/// A `SubjectPublicKeyInfo` of an X25519 key.
pub(crate) const SPKI_LEN: usize = 44;
/// A point and a Diffie-Hellman result.
pub(crate) const POINT_LEN: usize = 32;

type Agreement = Box<dyn Fn(&[u8; POINT_LEN]) -> Option<[u8; POINT_LEN]> + Send + Sync>;

/// The key of a home, and the points of the hosts it has proved.
struct Key {
    identity: Identity,
    /// X25519 of the private key with a point; the key itself is inside it and goes nowhere.
    agree: Agreement,
    proved: Mutex<VecDeque<[u8; POINT_LEN]>>,
}

enum Kind {
    Proof {
        handshake: Option<NoiseHandshake>,
        session: Option<Session>,
    },
    Pair {
        handshake: Option<PairingHandshake>,
        pin: Option<Pin>,
        exchange: Option<Box<JoinExchange>>,
    },
}

/// A proof of a host's key, or a PIN pairing, advanced a message at a time.
struct Run {
    key: Arc<Key>,
    kind: Kind,
    /// How many steps have been taken.
    stage: u8,
    /// What the run has to send, in order, until the application takes it.
    outbox: VecDeque<Vec<u8>>,
    peer: Option<String>,
    peer_spki: Option<[u8; SPKI_LEN]>,
    failure: Option<String>,
    /// A step failed: nothing more is accepted.
    ended: bool,
}

enum Entry {
    Key(Arc<Key>),
    Run(Arc<Mutex<Run>>),
    Session(Arc<Mutex<Session>>),
}

/// One space of numbers for every kind, so a number of one kind never names another's.
static REGISTRY: LazyLock<Mutex<BTreeMap<u64, Entry>>> = LazyLock::new(Mutex::default);
/// 0 is what a refusal writes, so no handle has it, and a number is never used twice.
static NEXT: AtomicU64 = AtomicU64::new(1);

fn registry() -> MutexGuard<'static, BTreeMap<u64, Entry>> {
    REGISTRY
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A lock whose holder panicked guards a state no one knows the shape of: refused, never used.
fn locked<T>(mutex: &Mutex<T>) -> Result<MutexGuard<'_, T>, i32> {
    mutex.lock().map_err(|_| STATUS_REFUSED)
}

fn failed(error: impl core::fmt::Display) -> String {
    error.to_string()
}

fn count(entries: &BTreeMap<u64, Entry>, wanted: fn(&Entry) -> bool) -> usize {
    entries.values().filter(|entry| wanted(entry)).count()
}

fn key_of(handle: u64) -> Result<Arc<Key>, i32> {
    match registry().get(&handle) {
        Some(Entry::Key(key)) => Ok(Arc::clone(key)),
        _ => Err(STATUS_UNKNOWN_PEER),
    }
}

fn run_of(handle: u64) -> Result<Arc<Mutex<Run>>, i32> {
    match registry().get(&handle) {
        Some(Entry::Run(run)) => Ok(Arc::clone(run)),
        _ => Err(STATUS_UNKNOWN_PEER),
    }
}

fn session_of(handle: u64) -> Result<Arc<Mutex<Session>>, i32> {
    match registry().get(&handle) {
        Some(Entry::Session(session)) => Ok(Arc::clone(session)),
        _ => Err(STATUS_UNKNOWN_PEER),
    }
}

/// The key of the home `home` names (this user's when `None`), made when the home has none. It reads or writes one small file.
pub(crate) fn key(home: Option<&str>) -> Result<u64, i32> {
    if count(&registry(), |entry| matches!(entry, Entry::Key(_))) >= MAX_KEYS {
        return Err(STATUS_BUSY);
    }
    let home = match home {
        Some(dir) => Home::at(dir),
        None => Home::of_user().map_err(|_| STATUS_FAILED)?,
    };
    let identity = home.noise_identity().map_err(|_| STATUS_FAILED)?;
    let agree = canoa_host::noise_agreement(&identity).map_err(|_| STATUS_FAILED)?;
    let cabuya::auth::Identity::Noise(identity) = identity else {
        return Err(STATUS_FAILED);
    };
    let key = Arc::new(Key {
        identity,
        agree: Box::new(move |point| agree(point).ok()),
        proved: Mutex::default(),
    });
    let mut entries = registry();
    // Counted again under the lock that inserts, so concurrent calls cannot pass the cap together.
    if count(&entries, |entry| matches!(entry, Entry::Key(_))) >= MAX_KEYS {
        return Err(STATUS_BUSY);
    }
    let handle = NEXT.fetch_add(1, Ordering::Relaxed);
    entries.insert(handle, Entry::Key(key));
    Ok(handle)
}

/// The key's peer id as text, `sha256:` and the digest in hex.
pub(crate) fn key_id(key: u64) -> Result<String, i32> {
    Ok(key_of(key)?.identity.peer_id().to_string())
}

/// The key's public half as a `SubjectPublicKeyInfo`.
pub(crate) fn key_spki(key: u64) -> Result<[u8; SPKI_LEN], i32> {
    Ok(*key_of(key)?.identity.spki_der())
}

fn add_run(key: Arc<Key>, kind: Kind) -> Result<u64, i32> {
    let run = Arc::new(Mutex::new(Run {
        key,
        kind,
        stage: 0,
        outbox: VecDeque::new(),
        peer: None,
        peer_spki: None,
        failure: None,
        ended: false,
    }));
    let mut entries = registry();
    if count(&entries, |entry| matches!(entry, Entry::Run(_))) >= MAX_RUNS {
        return Err(STATUS_BUSY);
    }
    let handle = NEXT.fetch_add(1, Ordering::Relaxed);
    entries.insert(handle, Entry::Run(run));
    Ok(handle)
}

/// A run that proves the host whose id is `expected`, and no other.
pub(crate) fn prove(key: u64, expected: &str) -> Result<u64, i32> {
    let key = key_of(key)?;
    let expected: PeerId = expected.parse().map_err(|_| STATUS_BAD_ARGUMENT)?;
    let handshake = Noise::builder()
        .identity(key.identity.clone())
        .responders(Trust::pinned([expected]))
        .build()
        .map_err(|_| STATUS_FAILED)?
        .initiate()
        .map_err(|_| STATUS_FAILED)?;
    add_run(
        key,
        Kind::Proof {
            handshake: Some(handshake),
            session: None,
        },
    )
}

/// A run that pairs the key by the typed `pin` with whatever host proves a key to it.
pub(crate) fn pair(key: u64, pin: &str) -> Result<u64, i32> {
    let key = key_of(key)?;
    let pin = Pin::parse(&CodeAlphabet::pin(), pin).map_err(|_| STATUS_BAD_ARGUMENT)?;
    let handshake = PairingMethod::builder()
        .identity(key.identity.clone())
        .build()
        .map_err(|_| STATUS_FAILED)?
        .initiate()
        .map_err(|_| STATUS_FAILED)?;
    add_run(
        key,
        Kind::Pair {
            handshake: Some(handshake),
            pin: Some(pin),
            exchange: None,
        },
    )
}

/// `The pairing was refused: wrong-code`: the words a refusal has, one lowercase word for the reason.
fn pairing_message(error: &Error) -> String {
    let Error::Pairing(PairingError::Refused(refusal)) = error else {
        return error.to_string();
    };
    let reason = match refusal {
        PairRefusal::WrongCode => "wrong-code",
        PairRefusal::Expired => "expired",
        PairRefusal::Exhausted => "exhausted",
        PairRefusal::Throttled => "throttled",
        PairRefusal::Denied => "denied",
        PairRefusal::Disabled => "disabled",
        _ => "refused",
    };
    format!("The pairing was refused: {reason}")
}

/// Everything a handshake has to send until it waits for the peer.
fn drain<H: coqui_peer::Handshake>(
    handshake: &mut H,
    out: &mut VecDeque<Vec<u8>>,
) -> Result<(), String> {
    while let Some(message) = handshake.transmit().map_err(failed)? {
        out.push_back(message);
    }
    Ok(())
}

/// Hands the peer's last message to the run and queues what it sends in answer; `received` is `None` for the first step.
pub(crate) fn step(run: u64, received: Option<&[u8]>) -> i32 {
    let run = match run_of(run) {
        Ok(run) => run,
        Err(status) => return status,
    };
    let mut run = match locked(&run) {
        Ok(run) => run,
        Err(status) => return status,
    };
    if run.ended {
        return STATUS_REFUSED;
    }
    match advance(&mut run, received) {
        Ok(()) => crate::exports::STATUS_OK,
        Err(why) => {
            run.ended = true;
            run.scrub();
            run.failure.get_or_insert(why);
            STATUS_REFUSED
        }
    }
}

impl Run {
    /// Drops what a run that ended in a refusal no longer needs: its handshake, its typed PIN and its half of the exchange.
    fn scrub(&mut self) {
        match &mut self.kind {
            Kind::Proof { handshake, session } => {
                *handshake = None;
                *session = None;
            }
            Kind::Pair {
                handshake,
                pin,
                exchange,
            } => {
                *handshake = None;
                *pin = None;
                *exchange = None;
            }
        }
    }
}

fn advance(run: &mut Run, received: Option<&[u8]>) -> Result<(), String> {
    let at = run.stage;
    run.stage = at.saturating_add(1);
    let Run {
        key,
        kind,
        outbox,
        peer,
        peer_spki,
        failure,
        ..
    } = run;
    match kind {
        Kind::Proof { handshake, session } => {
            let active = handshake
                .as_mut()
                .ok_or("Unexpected message after the proof")?;
            match (at, received) {
                (0, None) => {}
                (1, Some(message)) => active.receive(message).map_err(failed)?,
                (0, Some(_)) => return Err("Unexpected message before the proof began".to_owned()),
                (1, None) => return Err("Unexpected step without a message".to_owned()),
                _ => return Err("Unexpected message after the proof".to_owned()),
            }
            drain(active, outbox)?;
            if at == 1 {
                if !active.is_complete() {
                    return Err("The proof did not complete".to_owned());
                }
                let established = handshake
                    .take()
                    .ok_or("Unexpected message after the proof")?
                    .finish()
                    .map_err(failed)?;
                *peer = Some(established.peer.to_string());
                if let Some(material) = established.key {
                    let spki: [u8; SPKI_LEN] = material
                        .bytes
                        .as_slice()
                        .try_into()
                        .map_err(|_| "The proven key is not an X25519 key".to_owned())?;
                    *peer_spki = Some(spki);
                    remember(key, &spki)?;
                }
                *session = Some(established.session);
            }
            Ok(())
        }
        Kind::Pair {
            handshake,
            pin,
            exchange,
        } => match (at, received) {
            (0, None) => drain(handshake.as_mut().ok_or("Unexpected step")?, outbox),
            (1, Some(message)) => {
                let active = handshake.as_mut().ok_or("Unexpected step")?;
                active.receive(message).map_err(failed)?;
                drain(active, outbox)?;
                let session = handshake
                    .take()
                    .ok_or("Unexpected step")?
                    .finish()
                    .map_err(failed)?
                    .session;
                let pin = pin.take().ok_or("Unexpected step")?;
                let mut joining = session
                    .joiner(Pairing::pin(pin, PinRole::Typed))
                    .map_err(|error| pairing_message(&error))?;
                while let Some(record) = joining.transmit().map_err(failed)? {
                    outbox.push_back(record);
                }
                *exchange = Some(Box::new(joining));
                Ok(())
            }
            (0, Some(_)) => Err("Unexpected message before the pairing began".to_owned()),
            (_, None) => Err("Unexpected step without a message".to_owned()),
            (_, Some(message)) => {
                let joining = exchange
                    .as_mut()
                    .filter(|_| peer.is_none() && failure.is_none())
                    .ok_or("Unexpected message after the pairing")?;
                if let Err(error) = joining.receive(message) {
                    // The responder is told why, as far as it can still be sent.
                    while let Ok(Some(record)) = joining.transmit() {
                        outbox.push_back(record);
                    }
                    return Err(pairing_message(&error));
                }
                while let Some(record) = joining.transmit().map_err(failed)? {
                    outbox.push_back(record);
                }
                if joining.is_complete() {
                    let (paired, close) = exchange
                        .take()
                        .ok_or("Unexpected step")?
                        .finish()
                        .map_err(|error| pairing_message(&error))?;
                    outbox.push_back(close);
                    *peer = Some(paired.peer.id().to_string());
                }
                Ok(())
            }
        },
    }
}

/// Records the point of a host a proof of this key proved: the only points [`agree`] answers.
fn remember(key: &Key, spki: &[u8; SPKI_LEN]) -> Result<(), String> {
    let mut point = [0_u8; POINT_LEN];
    point.copy_from_slice(&spki[SPKI_LEN - POINT_LEN..]);
    let mut proved = key
        .proved
        .lock()
        .map_err(|_| "the key is unusable".to_owned())?;
    if !proved.contains(&point) {
        if proved.len() >= MAX_PROVED {
            proved.pop_front();
        }
        proved.push_back(point);
    }
    Ok(())
}

/// The next message the run has to send, or `None` when it has none.
pub(crate) fn take(run: u64) -> Result<Option<Vec<u8>>, i32> {
    let run = run_of(run)?;
    let mut run = locked(&run)?;
    Ok(run.outbox.pop_front())
}

/// The id of the key a run proved or learned, once it has.
pub(crate) fn proved(run: u64) -> Result<Option<String>, i32> {
    let run = run_of(run)?;
    let run = locked(&run)?;
    Ok(run.peer.clone())
}

/// Why a run ended in a refusal, once it has.
pub(crate) fn failure(run: u64) -> Result<Option<String>, i32> {
    let run = run_of(run)?;
    let run = locked(&run)?;
    Ok(run.failure.clone())
}

/// The session a finished proof ended in, once, and the proven key's `SubjectPublicKeyInfo`. [`STATUS_NO_ENTRY`] for a pairing,
/// a proof that has not ended and a session already taken.
pub(crate) fn session(run: u64) -> Result<(u64, [u8; SPKI_LEN]), i32> {
    let run = run_of(run)?;
    let mut run = locked(&run)?;
    if run.ended {
        return Err(STATUS_NO_ENTRY);
    }
    let spki = run.peer_spki.ok_or(STATUS_NO_ENTRY)?;
    let Kind::Proof { session, .. } = &mut run.kind else {
        return Err(STATUS_NO_ENTRY);
    };
    let mut entries = registry();
    if count(&entries, |entry| matches!(entry, Entry::Session(_))) >= MAX_SESSIONS {
        return Err(STATUS_BUSY);
    }
    let taken = session.take().ok_or(STATUS_NO_ENTRY)?;
    let handle = NEXT.fetch_add(1, Ordering::Relaxed);
    entries.insert(handle, Entry::Session(Arc::new(Mutex::new(taken))));
    Ok((handle, spki))
}

/// One message as one record.
pub(crate) fn seal(session: u64, message: &[u8]) -> Result<Vec<u8>, i32> {
    let session = session_of(session)?;
    let mut session = locked(&session)?;
    session.seal(message).map_err(|_| STATUS_REFUSED)
}

/// The message of the next record, or `None` for the peer's close (the ABI's `STATUS_ENDED`). A bad record ends the session.
pub(crate) fn open(session: u64, record: &[u8]) -> Result<Option<Vec<u8>>, i32> {
    let session = session_of(session)?;
    let mut session = locked(&session)?;
    session.open(record).map_err(|_| STATUS_REFUSED)
}

/// The record that ends this direction, to send last.
pub(crate) fn close(session: u64) -> Result<Vec<u8>, i32> {
    let session = session_of(session)?;
    let mut session = locked(&session)?;
    session.close().map_err(|_| STATUS_REFUSED)
}

/// X25519 of the key's private half with `point`, which has to be the point of a host some proof by this key proved. Anything
/// else is [`STATUS_REFUSED`]: the key is never a Diffie-Hellman oracle for a point nobody proved.
pub(crate) fn agree(key: u64, point: &[u8; POINT_LEN]) -> Result<Zeroizing<[u8; POINT_LEN]>, i32> {
    let key = key_of(key)?;
    if !locked(&key.proved)?.contains(point) {
        return Err(STATUS_REFUSED);
    }
    let shared = Zeroizing::new((key.agree)(point).ok_or(STATUS_FAILED)?);
    // A point of small order gives zeros, which proves nothing to anyone.
    if shared.iter().all(|byte| *byte == 0) {
        return Err(STATUS_REFUSED);
    }
    Ok(shared)
}

/// Forgets a key, a run or a session; whether the number named one. Its number never means anything again.
pub(crate) fn free(handle: u64) -> bool {
    registry().remove(&handle).is_some()
}
