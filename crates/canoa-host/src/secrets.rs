//! What the host keeps for secrets: its identity as the binding of a connection to its person, the vault accounts keep their credentials
//! in, and the asking of a form of the host's own (an account's sign-in, a Store install) sealed to the person's key.
//!
//! The person's app is the connection's own peer, whose key the host already knows from pairing. The application that hosts the
//! library shares the host's process and identity, so neither's key proves anything to the other: that one link is bound by a secret
//! the host mints when it starts, which no wire carries and the agent never sees (`link-hmac-sha256`). A task's connection, whose
//! peer is also the host's own, has no person at its other end and is given no binding.
//!
//! What an agent may ask the person for, and the person's list of what the host holds, are the `canoa-secrets` extension's: it
//! stands on a connection as a `connection_layer` and reaches the bindings and the vault here through `canoa::connection_layer`.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "locks, sockets and the clock are std's"
)]

pub(crate) mod ask;
pub(crate) mod builtin;
mod bundled;
pub(crate) mod catalog;
mod closed;
#[cfg(test)]
mod guacara_tests;
pub(crate) mod handle;
pub(crate) mod prompt;
pub(crate) mod rests;
#[cfg(test)]
pub(crate) mod safe;
#[cfg(test)]
mod script_tests;
pub(crate) mod seam;
pub(crate) mod settings;
pub(crate) mod spawner;
pub(crate) mod vault;
pub(crate) use canoa::connection_layer::is_bypass;
#[cfg(test)]
mod tests;

use std::sync::{Arc, OnceLock};

use cabuya::auth::Identity;
use canoa::connection_layer::Sealing;
use coqui_acp::secret::{
    BINDING_DH, BINDING_ECDSA, BINDING_LINK, IdentityId, LinkKey, LinkRole, Prover, Verifier,
    unprotected,
};
use coqui_peer_webcrypto::{PeerId, TrustStore};
use zeroize::Zeroizing;

/// How the `SubjectPublicKeyInfo` of an X25519 key, a Noise one, begins (RFC 8410).
const X25519_SPKI: [u8; 12] = [
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x6e, 0x03, 0x21, 0x00,
];

/// What agrees a key with a peer's point.
type Agreement = Box<dyn Fn(&[u8; 32]) -> Result<[u8; 32], coqui_acp::secret::Error> + Send + Sync>;

/// X25519 of `identity`'s private key with a peer's point: the one operation a Noise key does for a binding or a proof, so the
/// key itself never leaves the identity.
///
/// # Errors
///
/// A short reason when `identity` is not of the Noise method or its key cannot be encoded.
pub fn noise_agreement(
    identity: &Identity,
) -> Result<
    impl Fn(&[u8; 32]) -> Result<[u8; 32], coqui_acp::secret::Error> + Send + Sync + use<>,
    &'static str,
> {
    let Identity::Noise(identity) = identity else {
        return Err("an X25519 key");
    };
    let pem = identity
        .to_pkcs8_pem()
        .map_err(|_| "the host's key could not be read")?;
    let der = Zeroizing::new(
        coqui_peer::pem::decode(&pem)
            .ok_or("the host's key is not PEM")?
            .bytes,
    );
    // RFC 8410: the 32 bytes of the key follow a 16-byte header.
    let secret = der
        .get(der.len().saturating_sub(32)..)
        .filter(|_| der.len() == 48)
        .ok_or("an X25519 key")?;
    let (_, agree) = unprotected::x25519_agreement(secret).map_err(|_| "an X25519 key")?;
    // Held apart from `secret`'s borrow, so what is returned owns its key.
    let agree: Agreement = Box::new(agree);
    Ok(move |point: &[u8; 32]| agree(point))
}

/// The secret the host shares with the application in its own process, and what both ends derive from it.
struct ProcessLink {
    secret: Zeroizing<[u8; 32]>,
    key: LinkKey,
}

/// What the host holds for every connection: its identity and the keys it has paired, and the vault of its secrets.
pub(crate) struct Hub {
    identity: Identity,
    /// The home's Noise key, when the native door proves by it and `identity` is not it.
    door: OnceLock<Identity>,
    /// Absent when the system had no randomness to mint the secret from: the application in this process then gets no tools.
    local: Option<ProcessLink>,
    store: Arc<TrustStore>,
    /// The secrets the person has given and the providers that hold more: what an agent's request is answered from.
    vault: Arc<vault::Vault>,
}

/// The identity of the host as a binding method and the keys to make and check one with, for one paired peer.
struct Keys {
    prover: Prover,
    verifier: Verifier,
    binding: &'static str,
}

impl Hub {
    pub(crate) fn new(identity: &Identity, store: &Arc<TrustStore>) -> Arc<Self> {
        let mut secret = Zeroizing::new([0_u8; 32]);
        let local = getrandom::fill(&mut *secret)
            .ok()
            .and_then(|()| LinkKey::derive(&*secret).ok())
            .map(|key| ProcessLink { secret, key });
        Arc::new(Self {
            identity: identity.clone(),
            door: OnceLock::new(),
            local,
            store: Arc::clone(store),
            vault: vault::Vault::new(),
        })
    }

    /// Takes the Noise key the native door proves by: a paired Noise key, which proved that one, is bound with it.
    pub(crate) fn also_prove_with(&self, identity: &Identity) {
        // One home has one Noise key, so a second call brings the same.
        let _ = self.door.set(identity.clone());
    }

    /// The vault of this host's secrets.
    pub(crate) fn vault(&self) -> &Arc<vault::Vault> {
        &self.vault
    }

    /// What binds one connection whose peer proved itself as `peer` to its person, or `None` when it has no identity of its own to
    /// be bound to: the host's own, or a key the trust store does not hold.
    pub(crate) fn sealing_for_peer(&self, peer: &PeerId) -> Option<Sealing> {
        if *peer == self.identity.peer_id() {
            return None;
        }
        let material = self.store.accepted_key(peer)?;
        let owner = IdentityId::of(&material.bytes);
        match self.keys(&material.bytes, owner) {
            Ok(keys) => Some(Sealing {
                prover: keys.prover,
                verifier: keys.verifier,
                owner,
                binding: keys.binding,
            }),
            Err(why) => {
                tracing::info!(%peer, "no secret tools for this connection: {why}");
                None
            }
        }
    }

    /// What binds a connection to its person: the application's in-process link is bound by the link's secret, a task's connection
    /// (which has no person at its other end) gets none, and any other by its proven peer's key.
    pub(crate) fn sealing(&self, peer: &PeerId, in_process: bool, task: bool) -> Option<Sealing> {
        match (in_process, task) {
            (true, false) => self.local_sealing(),
            (true, true) => None,
            (false, _) => self.sealing_for_peer(peer),
        }
    }

    /// The secret of the in-process link, for the application in this process to derive its half from.
    pub(crate) fn link_secret(&self) -> Option<Zeroizing<[u8; 32]>> {
        self.local
            .as_ref()
            .map(|local| Zeroizing::new(*local.secret))
    }

    /// What puts a form of the host's own to the application in this process, sealed under the link's secret; `None` when the
    /// host has no such secret.
    pub(crate) fn asker(&self) -> Option<ask::Asker> {
        ask::Asker::new(&self.local.as_ref()?.key)
    }

    /// The asker for the caller of a control request: the host's own application when `peer` is `None`, else the paired key.
    pub(crate) fn asker_of(&self, peer: Option<&str>) -> Option<ask::Asker> {
        match peer {
            Some(peer) => self.asker_for(peer),
            None => self.asker(),
        }
    }

    /// What puts a form of the host's own to the person behind `peer`, a paired key, sealed to that key: `None` for the host's own
    /// key, a key the trust store does not hold, or a host key secret prompts do not serve.
    pub(crate) fn asker_for(&self, peer: &str) -> Option<ask::Asker> {
        let peer: PeerId = peer.parse().ok()?;
        if peer == self.identity.peer_id() {
            return None;
        }
        let material = self.store.accepted_key(&peer)?;
        let owner = IdentityId::of(&material.bytes);
        let keys = self.keys(&material.bytes, owner).ok()?;
        Some(ask::Asker::bound(keys.prover, keys.verifier, owner))
    }

    /// What binds the connection the application in this process holds, by the link's own secret. Only
    /// [`crate::serve::Local::open`] asks, so a connection with a relay never gets this binding.
    pub(crate) fn local_sealing(&self) -> Option<Sealing> {
        let local = self.local.as_ref()?;
        let host = local.key.identity(LinkRole::Host);
        let verifier = Verifier::builder(host)
            .link(&local.key, LinkRole::Host)
            .ok()?
            .build();
        Some(Sealing {
            prover: Prover::linked(&local.key, LinkRole::Host),
            verifier,
            owner: local.key.identity(LinkRole::App),
            binding: BINDING_LINK,
        })
    }

    /// The host's key as the prover and the verifier of a binding with `owner`, whose `SubjectPublicKeyInfo` is `owner_spki`.
    fn keys(&self, owner_spki: &[u8], owner: IdentityId) -> Result<Keys, &'static str> {
        // A Noise key came through the native door, where the host proved its own Noise key.
        let host = self
            .door
            .get()
            .filter(|_| owner_spki.starts_with(&X25519_SPKI))
            .unwrap_or(&self.identity);
        let pem = match host {
            Identity::WebCrypto(identity) => identity.to_pkcs8_pem().map_err(|_| ()),
            Identity::Noise(identity) => identity.to_pkcs8_pem().map_err(|_| ()),
            _ => return Err("the host's key is of a method secret prompts do not serve"),
        }
        .map_err(|()| "the host's key could not be read")?;
        let der = Zeroizing::new(
            coqui_peer::pem::decode(&pem)
                .ok_or("the host's key is not PEM")?
                .bytes,
        );
        match host {
            Identity::WebCrypto(_) => {
                let prover = unprotected::ecdsa_p256_pkcs8(&der).map_err(|_| "a P-256 key")?;
                let verifier = Verifier::builder(prover.id()).trust(owner).build();
                Ok(Keys {
                    prover,
                    verifier,
                    binding: BINDING_ECDSA,
                })
            }
            _ => {
                let prover =
                    unprotected::x25519_pkcs8(&der, owner_spki).map_err(|_| "an X25519 key")?;
                let agree = noise_agreement(host)?;
                let Identity::Noise(noise) = host else {
                    return Err("an X25519 key");
                };
                let verifier = Verifier::builder(prover.id())
                    .trust(owner)
                    .agreement(noise.spki_der(), agree)
                    .map_err(|_| "an X25519 key")?
                    .build();
                Ok(Keys {
                    prover,
                    verifier,
                    binding: BINDING_DH,
                })
            }
        }
    }
}
