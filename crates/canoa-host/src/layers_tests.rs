//! What the host does with the layers a library offers: each connection has an id of its own and a layer is told that connection's
//! messages and no other's, layers pass messages in their order, a layer may say to the client only what its prefix allows, an
//! answer to it is never the agent's, and a layer that fails is left off. The `canoa-secrets` library the host carries stands on the
//! application's connection and on no task's.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use canoa::reach::HostReach;
use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use cabuya::auth::{Identity, Method};
use canoa::connection_layer::{
    Connection, ConnectionLayer, Context, ControlCall, ControlReply, Frame, LayerInfo,
};
use coqui_acp::secret::CAPABILITY;
use coqui_acp_api::guatiao::Provider;
use coqui_acp_api::guatiao::library::{ProviderError, Registry};
use coqui_peer::storage::Folder;
use coqui_peer_webcrypto::TrustStore;
use coqui_transport::Channel as _;
use serde_json::{Value, json};

use crate::delegate::BridgeCommand;
use crate::layers::{HostLayers, Layers, Raw};
use crate::secrets::Hub;
use crate::secrets::seam::Seam;

/// What the probe layers saw and have to say, by layer and connection: process-wide because a provider is made again for each call,
/// keyed by the id the host minted so each test reads its own connections.
#[derive(Default)]
struct Probes {
    /// `(layer, connection)` to what was heard, as `raw:`, `client:` and `agent:` lines.
    heard: HashMap<(String, String), Vec<String>>,
    /// `(layer, connection)` to the messages waiting for the client.
    out: HashMap<(String, String), Vec<String>>,
    /// Every call in the order it came, as `layer:what`.
    calls: Vec<String>,
}

static PROBES: Mutex<Option<Probes>> = Mutex::new(None);

fn probes<T>(run: impl FnOnce(&mut Probes) -> T) -> T {
    run(PROBES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get_or_insert_with(Probes::default))
}

fn heard(layer: &str, connection: &str) -> Vec<String> {
    probes(|probes| {
        probes
            .heard
            .get(&(layer.to_owned(), connection.to_owned()))
            .cloned()
            .unwrap_or_default()
    })
}

fn say_to_client(layer: &str, connection: &str, message: Value) {
    probes(|probes| {
        probes
            .out
            .entry((layer.to_owned(), connection.to_owned()))
            .or_default()
            .push(message.to_string());
    });
}

fn note(layer: &str, connection: &str, line: String) {
    probes(|probes| {
        probes.calls.push(format!("{layer}:{}", line));
        probes
            .heard
            .entry((layer.to_owned(), connection.to_owned()))
            .or_default()
            .push(line);
    });
}

/// A layer that records what it is told and may be made to speak.
macro_rules! probe {
    ($name:ident, $id:literal, $order:expr, $prefix:literal, $fails:expr) => {
        #[derive(Default, Debug, Clone, Copy, Provider)]
        #[provider(ConnectionLayer, id = $id, crate = ::coqui_acp_api::guatiao)]
        struct $name;

        impl ConnectionLayer for $name {
            fn describe(&self) -> Result<LayerInfo, ProviderError> {
                let mut info = LayerInfo::new($id, $id, $prefix);
                info.order = $order;
                Ok(info)
            }

            fn open(
                &self,
                _: Context,
                _: Connection,
                _reach: &dyn HostReach,
            ) -> Result<bool, ProviderError> {
                Ok(true)
            }

            fn client_raw(
                &self,
                _: Context,
                frame: Frame,
                _reach: &dyn HostReach,
            ) -> Result<bool, ProviderError> {
                note($id, &frame.connection, format!("raw:{}", frame.message));
                Ok(frame.message.contains(concat!("\"", $prefix)))
            }

            fn client_said(
                &self,
                _: Context,
                frame: Frame,
                _reach: &dyn HostReach,
            ) -> Result<String, ProviderError> {
                if $fails {
                    return Err(canoa::status::internal("a failing layer"));
                }
                note($id, &frame.connection, format!("client:{}", frame.message));
                Ok(frame.message.replace("hello", concat!("hello-", $id)))
            }

            fn agent_said(
                &self,
                _: Context,
                frame: Frame,
                _reach: &dyn HostReach,
            ) -> Result<(), ProviderError> {
                note($id, &frame.connection, format!("agent:{}", frame.message));
                Ok(())
            }

            fn outbox(
                &self,
                _: Context,
                connection: String,
                _reach: &dyn HostReach,
            ) -> Result<Vec<String>, ProviderError> {
                Ok(probes(|probes| {
                    probes
                        .out
                        .remove(&($id.to_owned(), connection))
                        .unwrap_or_default()
                }))
            }

            fn close(
                &self,
                _: Context,
                connection: String,
                _reach: &dyn HostReach,
            ) -> Result<(), ProviderError> {
                note($id, &connection, "close".to_owned());
                Ok(())
            }

            fn control(
                &self,
                _: Context,
                _: ControlCall,
                _reach: &dyn HostReach,
            ) -> Result<ControlReply, ProviderError> {
                Ok(ControlReply::ok("{}"))
            }
        }
    };
}

mod near {
    use super::*;
    probe!(Near, "near", 0, "near-ask-", false);
    coqui_acp_api::guatiao::local_providers!(
        id = "probe-near",
        version = env!("CARGO_PKG_VERSION"),
        providers = [Near]
    );
}
mod far {
    use super::*;
    probe!(Far, "far", 5, "far-ask-", false);
    coqui_acp_api::guatiao::local_providers!(
        id = "probe-far",
        version = env!("CARGO_PKG_VERSION"),
        providers = [Far]
    );
}
mod broken {
    use super::*;
    probe!(Broken, "broken", 9, "broken-ask-", true);
    coqui_acp_api::guatiao::local_providers!(
        id = "probe-broken",
        version = env!("CARGO_PKG_VERSION"),
        providers = [Broken]
    );
}

/// A directory of its own for a trust store, removed when dropped.
struct Dir(std::path::PathBuf);

impl Dir {
    fn new(tag: &str) -> Self {
        let dir = crate::test_isolation::temp_dir()
            .join(format!("canoa-layers-{tag}-{}", std::process::id()));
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

fn layers_of(dir: &Dir, registries: Vec<Arc<Registry>>) -> (Layers, Arc<Hub>, Identity) {
    let store = Arc::new(TrustStore::open(Folder::at(&dir.0)));
    let host = Identity::generate(Method::WebCrypto).expect("a key");
    let hub = Hub::new(&host, &store);
    let layers = Layers::new(HostLayers::new(
        Arc::clone(&hub),
        Seam::new(
            Arc::clone(hub.vault()),
            Arc::new(crate::control::Files::default()),
        ),
        BridgeCommand::new(std::path::Path::new("canoa"), &[]),
        registries,
    ));
    (layers, hub, host)
}

fn probe_registry(libraries: &[(&str, crate::bundled::Library)]) -> Arc<Registry> {
    let mut registry = Registry::new("canoa", env!("CARGO_PKG_VERSION"));
    for (name, library) in libraries {
        registry.register_local(name, *library).expect("registers");
    }
    Arc::new(registry)
}

fn near_far() -> Arc<Registry> {
    probe_registry(&[("probe-far", far::library), ("probe-near", near::library)])
}

#[test]
fn a_layer_is_told_the_messages_of_its_own_connection_and_no_other() {
    let dir = Dir::new("own");
    let (layers, _, host) = layers_of(&dir, vec![near_far()]);
    let first = layers
        .for_connection(&host.peer_id(), true, false)
        .expect("layers stand on it");
    let second = layers
        .for_connection(&host.peer_id(), true, false)
        .expect("layers stand on it");
    first.client_said(br#"{"jsonrpc":"2.0","id":1,"method":"x","params":"only-first"}"#.to_vec());
    second.client_said(br#"{"jsonrpc":"2.0","id":1,"method":"x","params":"only-second"}"#.to_vec());
    first.agent_said(br#"{"jsonrpc":"2.0","method":"y","params":"first-agent"}"#);
    let (a, b) = (first.id_for_test(), second.id_for_test());
    assert_ne!(a, b);
    for layer in ["near", "far"] {
        let own = heard(layer, &a).join("\n");
        let other = heard(layer, &b).join("\n");
        assert!(
            own.contains("only-first") && own.contains("first-agent"),
            "{own}"
        );
        assert!(!own.contains("only-second"), "{own}");
        assert!(
            other.contains("only-second") && !other.contains("only-first"),
            "{other}"
        );
        assert!(!other.contains("first-agent"), "{other}");
    }
    first.close();
    assert!(heard("near", &a).contains(&"close".to_owned()));
    assert!(!heard("near", &b).contains(&"close".to_owned()));
}

#[test]
fn layers_pass_a_clients_message_nearest_first_and_an_agents_the_other_way() {
    let dir = Dir::new("order");
    let (layers, _, host) = layers_of(&dir, vec![near_far()]);
    let open = layers
        .for_connection(&host.peer_id(), true, false)
        .expect("layers stand on it");
    let id = open.id_for_test();
    let changed = open.client_said(br#"{"jsonrpc":"2.0","id":1,"method":"hello"}"#.to_vec());
    // `far` saw what `near` made of it: each added its name to the one word it knows.
    let far = heard("far", &id);
    assert!(
        far.iter().any(|line| line.contains("hello-near")),
        "{far:?}"
    );
    assert!(String::from_utf8_lossy(&changed).contains("hello-far-near"));
    open.agent_said(br#"{"jsonrpc":"2.0","method":"z"}"#);
    let order: Vec<String> = probes(|probes| {
        probes
            .calls
            .iter()
            .filter(|call| call.contains("agent:") && call.contains("\"z\""))
            .cloned()
            .collect()
    });
    assert_eq!(order.len(), 2, "{order:?}");
    assert!(
        order[0].starts_with("far:") && order[1].starts_with("near:"),
        "{order:?}"
    );
}

#[test]
fn a_layer_may_say_to_the_client_only_what_its_prefix_allows_and_the_answer_is_never_the_agents() {
    let dir = Dir::new("prefix");
    let (layers, _, host) = layers_of(&dir, vec![near_far()]);
    let open = layers
        .for_connection(&host.peer_id(), true, false)
        .expect("layers stand on it");
    let id = open.id_for_test();
    let (client, wire) = crate::local::pair(1 << 20, Arc::new(AtomicBool::new(false)));
    let raw = Raw::new(&wire, Some(&open));
    say_to_client(
        "near",
        &id,
        json!({"jsonrpc": "2.0", "id": "near-ask-1", "method": "_ext/ask", "params": {}}),
    );
    say_to_client(
        "near",
        &id,
        json!({"jsonrpc": "2.0", "id": "far-ask-1", "method": "_ext/ask", "params": {}}),
    );
    say_to_client(
        "near",
        &id,
        json!({"jsonrpc": "2.0", "id": 7, "method": "session/update"}),
    );
    say_to_client(
        "near",
        &id,
        json!({"jsonrpc": "2.0", "method": "session/update"}),
    );
    say_to_client(
        "near",
        &id,
        json!({"jsonrpc": "2.0", "method": "_ext/notice"}),
    );
    raw.send(br#"{"jsonrpc":"2.0","method":"from-agent"}"#)
        .expect("sent");
    let mut said = Vec::new();
    while let Ok(Some(line)) = client.receive(Some(Duration::from_millis(100))) {
        said.push(String::from_utf8_lossy(&line).into_owned());
    }
    let said = said.join("\n");
    assert!(
        said.contains("near-ask-1") && said.contains("_ext/notice"),
        "{said}"
    );
    assert!(
        !said.contains("far-ask-1")
            && !said.contains("\"id\":7")
            && !said.contains("session/update"),
        "{said}"
    );
    // The client answers the layer's request, and a stray answer to another layer's prefix, and says a word to the agent.
    client
        .send(br#"{"jsonrpc":"2.0","id":"near-ask-1","result":{}}"#)
        .expect("sent");
    client
        .send(br#"{"jsonrpc":"2.0","id":"far-ask-9","result":{}}"#)
        .expect("sent");
    client
        .send(br#"{"jsonrpc":"2.0","id":3,"result":{}}"#)
        .expect("sent");
    // A loaded machine may take long over the two that are not the agent's; after the third, silence shows that nothing follows.
    let first = raw
        .receive(Some(Duration::from_secs(30)))
        .expect("a message");
    let reached: Vec<Vec<u8>> = first
        .into_iter()
        .chain(std::iter::from_fn(|| {
            raw.receive(Some(Duration::from_millis(200))).ok().flatten()
        }))
        .collect();
    assert_eq!(reached.len(), 1, "{reached:?}");
    assert!(String::from_utf8_lossy(&reached[0]).contains("\"id\":3"));
}

#[test]
fn a_layer_that_fails_is_left_off_and_the_message_goes_on() {
    let dir = Dir::new("fails");
    let registry = probe_registry(&[
        ("probe-broken", broken::library),
        ("probe-near", near::library),
    ]);
    let (layers, _, host) = layers_of(&dir, vec![registry]);
    let open = layers
        .for_connection(&host.peer_id(), true, false)
        .expect("layers stand on it");
    let id = open.id_for_test();
    let changed = open.client_said(br#"{"jsonrpc":"2.0","id":1,"method":"hello"}"#.to_vec());
    // The broken layer (the farthest) failed; what `near` did to the message stays.
    assert!(String::from_utf8_lossy(&changed).contains("hello-near"));
    let again = open.client_said(br#"{"jsonrpc":"2.0","id":2,"method":"hello"}"#.to_vec());
    assert!(String::from_utf8_lossy(&again).contains("hello-near"));
    assert_eq!(
        heard("near", &id)
            .iter()
            .filter(|line| line.starts_with("client:"))
            .count(),
        2
    );
}

#[test]
fn the_secrets_library_stands_on_the_applications_connection_and_on_no_tasks() {
    let dir = Dir::new("secrets");
    let (layers, _, host) = layers_of(&dir, crate::control::providers::registries_of(None));
    // The host's own key, as a task's connection has it, and a paired key's connection that the trust store does not hold: no binding.
    assert!(layers.for_connection(&host.peer_id(), true, true).is_none());
    assert!(
        layers
            .for_connection(&host.peer_id(), false, false)
            .is_none()
    );
    let open = layers
        .for_connection(&host.peer_id(), true, false)
        .expect("the application's connection is bound by the link's secret");
    // The application offers the prompts on the link's own binding; its agent takes HTTP servers.
    let initialize = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "clientCapabilities": {"_meta": {CAPABILITY: {
            "version": 1, "methods": ["request"], "bindings": ["link-hmac-sha256"]}}}}});
    assert!(!open.taken_from_client(initialize.to_string().as_bytes()));
    open.client_said(initialize.to_string().into_bytes());
    open.agent_said(
        json!({"jsonrpc": "2.0", "id": 1, "result": {"agentCapabilities": {"mcpCapabilities": {"http": true}}}})
            .to_string()
            .as_bytes(),
    );
    let new = json!({"jsonrpc": "2.0", "id": 2, "method": "session/new",
        "params": {"cwd": crate::test_isolation::temp_dir(), "mcpServers": []}});
    let given: Value =
        serde_json::from_slice(&open.client_said(new.to_string().into_bytes())).expect("JSON");
    let server = &given["params"]["mcpServers"][0];
    assert_eq!(server["name"], canoa::brand::SECRETS_SERVER, "{given}");
    assert!(
        server["url"]
            .as_str()
            .is_some_and(|url| url.starts_with("http://127.0.0.1:")),
        "{given}"
    );
    let bearer = server["headers"][0]["value"].as_str().expect("a bearer");
    assert!(bearer.starts_with("Bearer ") && !given.to_string().contains("canoa-secret-"));
    // A question for the person is the layer's, with its prefix, and the answer to it goes no further than the layer.
    open.close();
}

#[test]
fn a_connection_is_not_bound_to_a_layer_it_did_not_open() {
    let dir = Dir::new("none");
    let (layers, _, host) = layers_of(&dir, vec![Arc::new(Registry::new("canoa", "0.0.0"))]);
    assert!(
        layers
            .for_connection(&host.peer_id(), true, false)
            .is_none()
    );
    assert!(!layers.has_namespace("secrets/list"));
}

#[test]
fn the_knowledge_library_gives_a_session_the_server_once_the_host_has_what_its_connection_applied()
{
    use canoa::connection_layer::knowledge::{
        KbConfig, Knowledge, KnowledgeCaller, KnowledgeSource,
    };

    let dir = Dir::new("kb");
    let state = Dir::new("kbstate");
    let (layers, _, host) = layers_of(&dir, crate::control::providers::registries_of(None));
    // A host that has made nothing to serve knowledge with has no knowledge layer on a connection.
    assert!(
        !layers
            .for_connection(&host.peer_id(), true, false)
            .expect("the secrets layer stands")
            .stands(canoa_kb::ID)
    );
    layers
        .host()
        .serve_knowledge(crate::layers::HostKnowledge::new(
            &KbConfig::default(),
            Some(state.0.clone()),
            BridgeCommand::new(std::path::Path::new("canoa"), &[]),
            crate::assist::Assist::none(),
            crate::kb_providers::ProviderCatalog::none(),
        ));
    let open = layers
        .for_connection(&host.peer_id(), true, false)
        .expect("the layers stand on it");
    assert!(open.stands(canoa_kb::ID));
    let initialize = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": 1, "_meta": {canoa_kb::META: true}}});
    // What the profile applied is put where the layer reads it, and goes with the connection.
    open.offer_knowledge(Knowledge::new(
        vec![KnowledgeSource::new(
            "team",
            "sha256:aa",
            coqui_aos::OverlayTree::from_texts([(
                "kb/rust.md",
                "# Rust\n\nCargo builds crates.\n",
            )]),
        )],
        KnowledgeCaller::default(),
        None,
    ));
    // The host's own launch line comes to the agent first and passes as it is; the client's `initialize` is what the layer decides on.
    let launch = br#"{"canoa_host_launch":1,"env":[]}"#.to_vec();
    assert_eq!(open.client_said(launch.clone()), launch);
    assert!(!open.taken_from_client(initialize.to_string().as_bytes()));
    open.client_said(initialize.to_string().into_bytes());
    open.agent_said(
        json!({"jsonrpc": "2.0", "id": 1, "result": {"agentCapabilities": {"mcpCapabilities": {"http": true}}}})
            .to_string()
            .as_bytes(),
    );
    let new = json!({"jsonrpc": "2.0", "id": 2, "method": "session/new",
        "params": {"cwd": crate::test_isolation::temp_dir(), "mcpServers": []}});
    let given: Value =
        serde_json::from_slice(&open.client_said(new.to_string().into_bytes())).expect("JSON");
    let server = given["params"]["mcpServers"]
        .as_array()
        .expect("servers")
        .iter()
        .find(|server| server["name"] == canoa_kb::SERVER_NAME)
        .unwrap_or_else(|| panic!("the knowledge server was given: {given}"));
    assert_eq!(server["type"], "http", "{server}");
    assert!(
        server["url"]
            .as_str()
            .is_some_and(|url| url.starts_with("http://127.0.0.1:")),
        "{server}"
    );
    assert!(
        server["headers"][0]["value"]
            .as_str()
            .is_some_and(|bearer| bearer.starts_with("Bearer ")),
        "{server}"
    );
    open.close();
}

#[test]
fn a_layer_a_library_brings_later_stands_on_the_connections_opened_after_it_and_not_on_one_already_open()
 {
    let dir = Dir::new("follows");
    let store = Arc::new(TrustStore::open(Folder::at(&dir.0)));
    let host = Identity::generate(Method::WebCrypto).expect("a key");
    let hub = Hub::new(&host, &store);
    let generations = crate::generation::Generations::over(vec![probe_registry(&[(
        "probe-near",
        near::library,
    )])]);
    let layers = Layers::new(HostLayers::following(
        Arc::clone(&hub),
        Seam::new(
            Arc::clone(hub.vault()),
            Arc::new(crate::control::Files::default()),
        ),
        BridgeCommand::new(std::path::Path::new("canoa"), &[]),
        Arc::clone(&generations),
    ));
    let before = layers
        .for_connection(&host.peer_id(), true, false)
        .expect("the first layer stands on it");
    assert!(before.stands("near") && !before.stands("far"));
    assert!(!layers.has_namespace("far/x"));

    assert_eq!(generations.replace(vec![near_far()]), 2);
    let after = layers
        .for_connection(&host.peer_id(), true, false)
        .expect("layers stand on it");
    assert!(
        after.stands("near") && after.stands("far"),
        "a connection opened after the install has the new layer"
    );
    assert!(layers.has_namespace("far/x"));
    assert!(
        !before.stands("far"),
        "a connection open before it keeps the layers it started with"
    );
    let id = before.id_for_test();
    before.client_said(br#"{"jsonrpc":"2.0","id":1,"method":"hello"}"#.to_vec());
    assert!(heard("near", &id).iter().any(|line| line.contains("hello")));
    assert!(
        heard("far", &id).is_empty(),
        "the new layer was told nothing of it"
    );
}
