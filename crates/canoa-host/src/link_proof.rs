//! The proof that opens a TCP link between a portal and the host it started for a person (`serve --portal-link`).
//!
//! The two ends share one key, made when the instance was started and handed to the instance and to nobody else. Over the network
//! neither end can read who the other is from the system, so each shows it knows the key without sending it: the host sends a
//! nonce, the portal answers with its own nonce, the target it wants and a MAC over all three, and the host answers with a MAC of
//! its own. A connection whose MAC is wrong is closed before any request is read and before the host sends anything else.
//!
//! ```text
//! host   -> portal  nonce_h (16 bytes)
//! portal -> host    nonce_p (16) | length of target (1) | target | HMAC-SHA256(key, LABEL "portal" nonce_h nonce_p target) (32)
//! host   -> portal  HMAC-SHA256(key, LABEL "host" nonce_h nonce_p target) (32)
//! ```
//!
//! What follows is the stream the target names on the host's own sockets, byte for byte.

use std::io::{self, Read, Write};

use sha2::{Digest as _, Sha256};

/// Starts every MAC, so that a MAC made for another use of the key is not one of these.
const LABEL: &[u8] = b"canoa-link/1";
/// The size of a nonce.
const NONCE: usize = 16;
/// The size of a MAC.
const TAG: usize = 32;
/// The size of the key.
pub const KEY_BYTES: usize = 32;
/// The longest target: `entry:` and an entry's name.
pub const MAX_TARGET: usize = 6 + MAX_ENTRY_NAME;
/// The longest name of an entry a link opens, as the portal's own relay accepts.
pub const MAX_ENTRY_NAME: usize = 64;
/// The block size of SHA-256, which HMAC pads its key to.
const BLOCK: usize = 64;

/// Which of the host's sockets a link goes to.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Target {
    /// The introduction socket (`portal.sock`): `index`, `accept`, `revoke` and `activity`.
    Introduction,
    /// The control channel.
    Control,
    /// An entry's socket, by the entry's name.
    Entry(String),
}

impl Target {
    /// The words the portal sends for this target.
    #[must_use]
    pub fn wire(&self) -> String {
        match self {
            Self::Introduction => "introduction".to_owned(),
            Self::Control => "control".to_owned(),
            Self::Entry(name) => format!("entry:{name}"),
        }
    }

    /// The target `words` name, or `None` for anything else, an entry's name that is not letters, digits, `_` and `-` included:
    /// a name goes into a socket's path, so nothing that could leave the entries' folder is one.
    #[must_use]
    pub fn parse(words: &str) -> Option<Self> {
        match words {
            "introduction" => Some(Self::Introduction),
            "control" => Some(Self::Control),
            other => {
                let name = other.strip_prefix("entry:")?;
                valid_entry(name).then(|| Self::Entry(name.to_owned()))
            }
        }
    }
}

/// Whether `name` is an entry's name a link may open.
#[must_use]
pub fn valid_entry(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_ENTRY_NAME
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

/// Why a link was not opened.
#[derive(Debug)]
#[non_exhaustive]
pub enum ProofError {
    /// The stream failed or ended before the proof was done.
    Io(io::Error),
    /// The other end did not prove it holds the key, or asked for something that is not a target.
    Refused(&'static str),
}

impl core::fmt::Display for ProofError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "{error}"),
            Self::Refused(why) => f.write_str(why),
        }
    }
}

impl core::error::Error for ProofError {}

impl From<io::Error> for ProofError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// The key of one instance's link. It is never shown: `Debug` says nothing of it.
#[derive(Clone, PartialEq, Eq)]
pub struct Key([u8; KEY_BYTES]);

impl core::fmt::Debug for Key {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("Key(..)")
    }
}

impl Key {
    /// A key made from the system's randomness.
    ///
    /// # Errors
    ///
    /// When the system has none to give.
    pub fn random() -> io::Result<Self> {
        let mut bytes = [0_u8; KEY_BYTES];
        getrandom::fill(&mut bytes).map_err(|error| io::Error::other(error.to_string()))?;
        Ok(Self(bytes))
    }

    /// The key `hex` writes: exactly 64 hexadecimal digits, with a line end after them allowed.
    ///
    /// # Errors
    ///
    /// When it is not that.
    pub fn from_hex(hex: &str) -> Result<Self, &'static str> {
        let hex = hex.trim_end_matches(['\n', '\r']);
        let bytes = data_encoding::HEXLOWER_PERMISSIVE
            .decode(hex.as_bytes())
            .map_err(|_| "the link key is not hexadecimal")?;
        <[u8; KEY_BYTES]>::try_from(bytes.as_slice())
            .map(Self)
            .map_err(|_| "the link key is not 32 bytes (64 hexadecimal digits)")
    }

    /// The key as lower-case hexadecimal.
    #[must_use]
    pub fn to_hex(&self) -> String {
        data_encoding::HEXLOWER.encode(&self.0)
    }

    fn mac(&self, role: &[u8], nonce_h: &[u8], nonce_p: &[u8], target: &[u8]) -> [u8; TAG] {
        hmac_sha256(
            &self.0,
            &[LABEL, role, nonce_h, nonce_p, target],
        )
    }
}

/// HMAC-SHA256 (RFC 2104) of the parts joined, under `key` of at most one block.
fn hmac_sha256(key: &[u8], parts: &[&[u8]]) -> [u8; TAG] {
    let mut block = [0_u8; BLOCK];
    if key.len() > BLOCK {
        block[..TAG].copy_from_slice(&Sha256::digest(key));
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let mut inner = Sha256::new();
    inner.update(block.map(|byte| byte ^ 0x36));
    for part in parts {
        inner.update(part);
    }
    let mut outer = Sha256::new();
    outer.update(block.map(|byte| byte ^ 0x5c));
    outer.update(inner.finalize());
    outer.finalize().into()
}

/// Whether two MACs are the same, in time that does not depend on where they differ.
fn same(a: &[u8], b: &[u8]) -> bool {
    bool::from(subtle::ConstantTimeEq::ct_eq(a, b))
}

fn nonce() -> io::Result<[u8; NONCE]> {
    let mut bytes = [0_u8; NONCE];
    getrandom::fill(&mut bytes).map_err(|error| io::Error::other(error.to_string()))?;
    Ok(bytes)
}

/// The host's half: sends a nonce, reads what the portal asks for and its proof, checks it against `key` and proves the host's
/// own. Returns the target the portal asked for, and only for a portal that knew the key. `stream` should have a read timeout, so
/// that a connection that says nothing does not hold a thread.
///
/// # Errors
///
/// [`ProofError::Refused`] when the proof is wrong or the target is not one, [`ProofError::Io`] when the stream fails or is cut
/// short. Nothing is sent after a refusal.
pub fn accept<S: Read + Write>(stream: &mut S, key: &Key) -> Result<Target, ProofError> {
    let nonce_h = nonce()?;
    stream.write_all(&nonce_h)?;
    let mut head = [0_u8; NONCE + 1];
    stream.read_exact(&mut head)?;
    let (nonce_p, length) = (&head[..NONCE], usize::from(head[NONCE]));
    if length == 0 || length > MAX_TARGET {
        return Err(ProofError::Refused("the link's target has no sensible length"));
    }
    let mut rest = vec![0_u8; length + TAG];
    stream.read_exact(&mut rest)?;
    let (target, said) = rest.split_at(length);
    let wanted = key.mac(b"portal", &nonce_h, nonce_p, target);
    if !same(&wanted, said) {
        return Err(ProofError::Refused("the link's proof is wrong"));
    }
    let target = core::str::from_utf8(target)
        .ok()
        .and_then(Target::parse)
        .ok_or(ProofError::Refused("the link asks for what is not a target"))?;
    let mine = key.mac(b"host", &nonce_h, nonce_p, target.wire().as_bytes());
    stream.write_all(&mine)?;
    stream.flush()?;
    Ok(target)
}

/// The portal's half: reads the host's nonce, asks for `target` with a proof, and checks the host's. After it `stream` is the
/// target's.
///
/// # Errors
///
/// [`ProofError::Refused`] when the host's proof is wrong (another instance answered, or one that does not hold the key),
/// [`ProofError::Io`] when the stream fails or is cut short.
pub fn open<S: Read + Write>(
    stream: &mut S,
    key: &Key,
    target: &Target,
) -> Result<(), ProofError> {
    let mut nonce_h = [0_u8; NONCE];
    stream.read_exact(&mut nonce_h)?;
    let nonce_p = nonce()?;
    let words = target.wire();
    let words = words.as_bytes();
    let length = u8::try_from(words.len())
        .ok()
        .filter(|length| usize::from(*length) <= MAX_TARGET)
        .ok_or(ProofError::Refused("not a target a link can carry"))?;
    let mut message = Vec::with_capacity(NONCE + 1 + words.len() + TAG);
    message.extend_from_slice(&nonce_p);
    message.push(length);
    message.extend_from_slice(words);
    message.extend_from_slice(&key.mac(b"portal", &nonce_h, &nonce_p, words));
    stream.write_all(&message)?;
    stream.flush()?;
    let mut said = [0_u8; TAG];
    stream.read_exact(&mut said)?;
    let wanted = key.mac(b"host", &nonce_h, &nonce_p, words);
    if same(&wanted, &said) {
        Ok(())
    } else {
        Err(ProofError::Refused("the host did not prove it holds the link's key"))
    }
}

#[cfg(test)]
mod tests {
    use std::net::{TcpListener, TcpStream};
    use std::thread;
    use core::time::Duration;

    use super::*;

    fn key(byte: u8) -> Key {
        Key([byte; KEY_BYTES])
    }

    /// A connected pair of loopback streams, each with a read timeout so that a test that deadlocks fails instead.
    fn pair() -> (TcpStream, TcpStream) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bound");
        let a = TcpStream::connect(listener.local_addr().expect("address")).expect("connected");
        let (b, _) = listener.accept().expect("accepted");
        for stream in [&a, &b] {
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .expect("timeout");
        }
        (a, b)
    }

    #[test]
    fn hmac_sha256_gives_the_results_of_rfc_4231() {
        let key = [0x0b_u8; 20];
        let mac = hmac_sha256(&key, &[b"Hi ", b"There"]);
        assert_eq!(
            data_encoding::HEXLOWER.encode(&mac),
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );
        // A key longer than a block is hashed first (test case 6).
        let long = [0xaa_u8; 131];
        let mac = hmac_sha256(
            &long,
            &[b"Test Using Larger Than Block-Size Key - Hash Key First"],
        );
        assert_eq!(
            data_encoding::HEXLOWER.encode(&mac),
            "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"
        );
    }

    #[test]
    fn a_portal_and_a_host_with_one_key_open_the_target_the_portal_asked_for() {
        for target in [
            Target::Introduction,
            Target::Control,
            Target::Entry("Claude".to_owned()),
            Target::Entry("a_b-9".to_owned()),
        ] {
            let (mut portal, mut host) = pair();
            let secret = key(7);
            let served = thread::spawn(move || accept(&mut host, &secret));
            open(&mut portal, &key(7), &target).expect("the host proved itself");
            assert_eq!(served.join().expect("joined").expect("accepted"), target);
        }
    }

    #[test]
    fn a_portal_with_another_key_is_refused_and_is_sent_nothing_but_the_nonce() {
        let (mut portal, mut host) = pair();
        let served = thread::spawn(move || {
            let result = accept(&mut host, &key(1));
            drop(host);
            result
        });
        let refused = open(&mut portal, &key(2), &Target::Introduction);
        assert!(
            matches!(refused, Err(ProofError::Io(_))),
            "the host closed without proving anything: {refused:?}"
        );
        assert!(matches!(
            served.join().expect("joined"),
            Err(ProofError::Refused("the link's proof is wrong"))
        ));
    }

    #[test]
    fn a_host_that_does_not_hold_the_key_is_refused_by_the_portal() {
        let (mut portal, mut host) = pair();
        // A host that answers whatever it is asked with a MAC of its own made under another key.
        let imposter = thread::spawn(move || {
            let nonce_h = [9_u8; NONCE];
            host.write_all(&nonce_h).expect("sent");
            let mut head = [0_u8; NONCE + 1];
            host.read_exact(&mut head).expect("read");
            let mut rest = vec![0_u8; usize::from(head[NONCE]) + TAG];
            host.read_exact(&mut rest).expect("read");
            let target = &rest[..usize::from(head[NONCE])];
            let fake = key(3).mac(b"host", &nonce_h, &head[..NONCE], target);
            host.write_all(&fake).expect("sent");
        });
        let refused = open(&mut portal, &key(4), &Target::Control);
        assert!(
            matches!(refused, Err(ProofError::Refused(_))),
            "{refused:?}"
        );
        imposter.join().expect("joined");
    }

    #[test]
    fn a_recorded_proof_does_not_open_a_new_connection() {
        // The portal's whole message in one session, held for the next.
        let (mut portal, mut host) = pair();
        let secret = key(5);
        let recorded = thread::spawn(move || {
            let mut nonce_h = [0_u8; NONCE];
            portal.read_exact(&mut nonce_h).expect("read");
            let nonce_p = [1_u8; NONCE];
            let words = b"control";
            let mut message = nonce_p.to_vec();
            message.push(7);
            message.extend_from_slice(words);
            message.extend_from_slice(&key(5).mac(b"portal", &nonce_h, &nonce_p, words));
            portal.write_all(&message).expect("sent");
            message
        });
        let _ = accept(&mut host, &secret);
        let message = recorded.join().expect("joined");
        let (mut again, mut host) = pair();
        let served = thread::spawn(move || accept(&mut host, &key(5)));
        let mut fresh = [0_u8; NONCE];
        again.read_exact(&mut fresh).expect("a new nonce");
        again.write_all(&message).expect("replayed");
        assert!(matches!(
            served.join().expect("joined"),
            Err(ProofError::Refused(_))
        ));
    }

    #[test]
    fn the_proof_names_the_target_so_a_target_changed_on_the_way_is_refused() {
        let (mut portal, mut host) = pair();
        let served = thread::spawn(move || accept(&mut host, &key(6)));
        let mut nonce_h = [0_u8; NONCE];
        portal.read_exact(&mut nonce_h).expect("read");
        let nonce_p = [2_u8; NONCE];
        let mac = key(6).mac(b"portal", &nonce_h, &nonce_p, b"introduction");
        let mut message = nonce_p.to_vec();
        message.push(7);
        message.extend_from_slice(b"control");
        message.extend_from_slice(&mac[..]);
        // The words sent are "control", the MAC covers "introduction".
        portal.write_all(&message).expect("sent");
        assert!(matches!(
            served.join().expect("joined"),
            Err(ProofError::Refused(_))
        ));
    }

    #[test]
    fn the_hosts_own_proof_is_not_a_proof_of_the_portal() {
        // Reflection: the MAC the host would send is not accepted as the portal's, since each carries its role.
        let (mut portal, mut host) = pair();
        let served = thread::spawn(move || accept(&mut host, &key(8)));
        let mut nonce_h = [0_u8; NONCE];
        portal.read_exact(&mut nonce_h).expect("read");
        let nonce_p = [3_u8; NONCE];
        let mut message = nonce_p.to_vec();
        message.push(7);
        message.extend_from_slice(b"control");
        message.extend_from_slice(&key(8).mac(b"host", &nonce_h, &nonce_p, b"control"));
        portal.write_all(&message).expect("sent");
        assert!(matches!(
            served.join().expect("joined"),
            Err(ProofError::Refused("the link's proof is wrong"))
        ));
    }

    #[test]
    fn a_proof_that_stops_short_or_asks_for_a_target_that_is_not_one_ends_the_connection() {
        // Cut off in the middle of the proof: the stream ends, which is an error and no target.
        let (mut portal, mut host) = pair();
        let served = thread::spawn(move || accept(&mut host, &key(1)));
        let mut nonce_h = [0_u8; NONCE];
        portal.read_exact(&mut nonce_h).expect("read");
        portal.write_all(&[0_u8; NONCE + 1 + 3]).expect("sent");
        drop(portal);
        assert!(matches!(
            served.join().expect("joined"),
            Err(ProofError::Io(_) | ProofError::Refused(_))
        ));
        // A length of nothing and one past the longest target are refused before the rest is read.
        for length in [0_u8, 71] {
            let (mut portal, mut host) = pair();
            let served = thread::spawn(move || accept(&mut host, &key(1)));
            let mut nonce_h = [0_u8; NONCE];
            portal.read_exact(&mut nonce_h).expect("read");
            let mut head = [0_u8; NONCE + 1];
            head[NONCE] = length;
            portal.write_all(&head).expect("sent");
            assert!(matches!(
                served.join().expect("joined"),
                Err(ProofError::Refused(_))
            ));
        }
        // A proof that is right for words that are not a target (a path out of the entries' folder) is refused after the MAC.
        for words in ["entry:../control", "entry:", "entry:a/b", "introductions", "entry:a b"] {
            let (mut portal, mut host) = pair();
            let served = thread::spawn(move || accept(&mut host, &key(1)));
            let mut nonce_h = [0_u8; NONCE];
            portal.read_exact(&mut nonce_h).expect("read");
            let nonce_p = [4_u8; NONCE];
            let mut message = nonce_p.to_vec();
            message.push(u8::try_from(words.len()).expect("short"));
            message.extend_from_slice(words.as_bytes());
            message.extend_from_slice(&key(1).mac(b"portal", &nonce_h, &nonce_p, words.as_bytes()));
            portal.write_all(&message).expect("sent");
            assert!(
                matches!(
                    served.join().expect("joined"),
                    Err(ProofError::Refused("the link asks for what is not a target"))
                ),
                "{words}"
            );
        }
    }

    #[test]
    fn a_key_is_64_hex_digits_and_never_shows_in_debug() {
        let made = Key::random().expect("randomness");
        let hex = made.to_hex();
        assert_eq!(hex.len(), 64);
        assert_eq!(Key::from_hex(&hex).expect("read back"), made);
        assert_eq!(Key::from_hex(&format!("{hex}\n")).expect("a line end"), made);
        assert!(!format!("{made:?}").contains(&hex[..8]));
        for bad in ["", "zz", &hex[..62], &format!("{hex}00")] {
            assert!(Key::from_hex(bad).is_err(), "{bad}");
        }
        assert_ne!(Key::random().expect("randomness"), made);
    }
}
