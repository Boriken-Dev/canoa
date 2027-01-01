//! What the host binds a connection to its person with: the in-process link's own secret, a paired key's, and neither for a task's
//! connection or the host's own key; and the form the host puts to a paired key on its own account.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use std::sync::Arc;

use cabuya::auth::{Identity, Method};
use coqui_peer::storage::Folder;
use coqui_peer_webcrypto::TrustStore;

use super::Hub;

/// A directory of its own for a trust store, removed when dropped.
struct Dir(std::path::PathBuf);

impl Dir {
    fn new(tag: &str) -> Self {
        let dir = crate::test_isolation::temp_dir()
            .join(format!("canoa-secrets-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a directory");
        Self(dir)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A host of `method`, for the in-process link and a paired client's.
fn hub(dir: &Dir, method: Method) -> (Arc<Hub>, Identity) {
    let store = Arc::new(TrustStore::open(Folder::at(&dir.0)));
    let host = Identity::generate(method).expect("a key");
    let hub = Hub::new(&host, &store);
    (hub, host)
}

#[test]
fn the_in_process_link_is_bound_by_the_links_secret_and_a_paired_key_by_its_own() {
    for method in [Method::WebCrypto, Method::Noise] {
        let dir = Dir::new("local");
        let store = Arc::new(TrustStore::open(Folder::at(&dir.0)));
        let host = Identity::generate(method).expect("a key");
        let paired = Identity::generate(method).expect("a key");
        store
            .accept_key(&paired.key_material())
            .expect("the client is paired");
        let hub = Hub::new(&host, &store);

        let local = hub.local_sealing().expect("the in-process link");
        assert_eq!(local.binding, "link-hmac-sha256", "{method:?}");
        // The binding of a paired key is its own method's, never the link's.
        let keyed = hub
            .sealing_for_peer(&paired.peer_id())
            .expect("a paired key");
        assert_ne!(keyed.binding, "link-hmac-sha256", "{method:?}");
        // No peer, the host's own included, is given the in-process link's secret by being asked about its key.
        assert!(hub.sealing_for_peer(&host.peer_id()).is_none());
        // A key the trust store does not hold has no binding.
        let stranger = Identity::generate(method).expect("a key");
        assert!(hub.sealing_for_peer(&stranger.peer_id()).is_none());
    }
}

/// A task's connection is opened by the host for the delegation, in this process, with the host's own identity: nobody answers a
/// prompt there, so whatever it offers, it gets no binding.
#[test]
fn a_task_connection_gets_no_binding() {
    let dir = Dir::new("task");
    let (hub, host) = hub(&dir, Method::WebCrypto);
    assert!(hub.sealing(&host.peer_id(), true, true).is_none());
    // The same process's own link for the application is given one, and a peer with no key the host holds is not.
    assert!(hub.sealing(&host.peer_id(), true, false).is_some());
    assert!(hub.sealing(&host.peer_id(), false, false).is_none());
}

/// The browser extension proves the home's Noise key at the native door whatever the home's own method, so its binding is made
/// with that key, and a WebCrypto key's stays as it was.
#[test]
fn a_noise_key_at_the_door_of_a_webcrypto_host_is_bound_with_the_doors_key() {
    let dir = Dir::new("door");
    let store = Arc::new(TrustStore::open(Folder::at(&dir.0)));
    let host = Identity::generate(Method::WebCrypto).expect("a key");
    let door = Identity::generate(Method::Noise).expect("a key");
    let browser = Identity::generate(Method::Noise).expect("a key");
    let kept = Identity::generate(Method::WebCrypto).expect("a key");
    for paired in [&browser, &kept] {
        store
            .accept_key(&paired.key_material())
            .expect("the client is paired");
    }
    let hub = Hub::new(&host, &store);
    hub.also_prove_with(&door);
    let binding = |peer: &Identity| {
        hub.sealing_for_peer(&peer.peer_id())
            .expect("a paired key")
            .binding
    };
    assert_eq!(binding(&browser), coqui_acp::secret::BINDING_DH);
    assert_eq!(binding(&kept), coqui_acp::secret::BINDING_ECDSA);
}

#[test]
fn each_host_mints_its_own_secret_and_keeps_it_for_its_life() {
    let (dir_a, dir_b) = (Dir::new("secret-a"), Dir::new("secret-b"));
    let (a, _) = hub(&dir_a, Method::WebCrypto);
    let (b, _) = hub(&dir_b, Method::WebCrypto);
    let (first, again) = (a.link_secret().expect("a"), a.link_secret().expect("a"));
    assert_eq!(*first, *again);
    assert_ne!(*first, [0_u8; 32]);
    assert_ne!(*first, *b.link_secret().expect("b"));
}

#[test]
fn the_host_asks_a_paired_key_a_form_of_its_own_and_asks_no_other() {
    for method in [Method::WebCrypto, Method::Noise] {
        let dir = Dir::new("asks");
        let host = Identity::generate(method).expect("a key");
        let store = Arc::new(TrustStore::open(Folder::at(&dir.0)));
        let paired = Identity::generate(method).expect("a key");
        store
            .accept_key(&paired.key_material())
            .expect("the client is paired");
        let hub = Hub::new(&host, &store);
        let asker = hub
            .asker_for(&paired.peer_id().to_string())
            .expect("a paired key is asked");
        let schema = r#"{"type":"object","properties":{"api_key":{"type":"string","writeOnly":true}},"required":["api_key"]}"#;
        let (params, _) = asker
            .ask(
                "accounts",
                "Anthropic API key",
                schema,
                crate::secrets::ask::ASK_WAIT,
            )
            .expect("a form");
        assert!(params.get("recipient").is_some(), "{method:?}: {params}");
        let stranger = Identity::generate(method).expect("a key");
        assert!(
            hub.asker_for(&stranger.peer_id().to_string()).is_none(),
            "{method:?}: a key the trust store does not hold"
        );
        assert!(
            hub.asker_for(&host.peer_id().to_string()).is_none(),
            "{method:?}: the host's own key"
        );
        assert!(hub.asker_for("not a peer").is_none());
    }
}

#[test]
fn a_noise_keys_agreement_is_x25519_with_the_point_and_a_webcrypto_key_has_none() {
    let (Identity::Noise(a), Identity::Noise(b)) = (
        Identity::generate(Method::Noise).expect("a key"),
        Identity::generate(Method::Noise).expect("a key"),
    ) else {
        panic!("Noise keys");
    };
    let agree_a = super::noise_agreement(&Identity::Noise(a.clone())).expect("a Noise key agrees");
    let agree_b = super::noise_agreement(&Identity::Noise(b.clone())).expect("a Noise key agrees");
    let one = agree_a(b.public_key()).expect("a point");
    assert_eq!(one, agree_b(a.public_key()).expect("a point"));
    assert_ne!(one, [0_u8; 32]);
    let web = Identity::generate(Method::WebCrypto).expect("a key");
    assert!(super::noise_agreement(&web).is_err());
}
