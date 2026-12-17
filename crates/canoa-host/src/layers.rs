//! The connection layers the host's loaded libraries offer (`canoa::connection_layer`): what stands between a client and the agent of
//! each connection, what answers a control method of its own namespace, and what it reaches of this host.
//!
//! Nothing here names a layer: a layer is a provider of the `connection_layer` kind, one the host carries (a bundled library) or one
//! `[host.extensions]` loads, and it is gone with its provider. Each connection gets an id of its own, random, and a layer is handed
//! that connection's messages under it and no other's.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "locks, channels and the clock are std's"
)]

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};
use std::time::{Duration, Instant};

use canoa::connection_layer::{
    Answer, Connection, ConnectionLayer, Context, ControlCall, Frame, Launch, LayerHost, LayerInfo,
    Person, Refusal, Registration, Sealing, Started, Vault,
};
use coqui_acp_api::guatiao::library::Registry;
use coqui_peer_webcrypto::PeerId;
use coqui_transport::{Channel, Failure as LinkFailure};
use serde_json::{Value, json};

mod knowledge;

pub(crate) use self::knowledge::{AssistModels, HostKnowledge};
use crate::delegate::BridgeCommand;
use crate::generation::Generations;
use crate::secrets::Hub;
use crate::secrets::ask::{Asker, METHOD};
use crate::secrets::seam::Seam;
use crate::services::Failure;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// How often a read of the client's stream looks up to send what a layer added.
const POLL: Duration = Duration::from_millis(50);

/// What a layer reaches of this host.
pub(crate) struct HostLayers {
    hub: Arc<Hub>,
    vault: Arc<Seam>,
    /// What runs the stdio bridge, for an agent that takes no HTTP MCP server.
    bridge: BridgeCommand,
    registries: Libraries,
    /// What binds each connection that has an identity of its own, until its layers have opened.
    sealings: Mutex<HashMap<String, Sealing>>,
    /// The people behind the control calls under way, by the token the call carries.
    persons: Mutex<HashMap<String, Arc<dyn Person>>>,
    /// What the host reaches to serve knowledge, once it has made it.
    knowledge: Mutex<Option<Arc<HostKnowledge>>>,
}

impl core::fmt::Debug for HostLayers {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("HostLayers").finish_non_exhaustive()
    }
}

/// Where the layers' libraries come from.
enum Libraries {
    /// These, for as long as the host runs.
    #[cfg(test)]
    Fixed(Vec<Arc<Registry>>),
    /// The libraries of the generation in force.
    Following(Arc<Generations>),
}

impl Libraries {
    /// The generation these libraries are of (0 for a fixed set) and the libraries.
    fn now(&self) -> (u64, Vec<Arc<Registry>>) {
        match self {
            #[cfg(test)]
            Self::Fixed(registries) => (0, registries.clone()),
            Self::Following(generations) => {
                let current = generations.current();
                (current.epoch(), current.plain())
            }
        }
    }

    fn epoch(&self) -> u64 {
        match self {
            #[cfg(test)]
            Self::Fixed(_) => 0,
            Self::Following(generations) => generations.current().epoch(),
        }
    }
}

impl HostLayers {
    #[cfg(test)]
    pub(crate) fn new(
        hub: Arc<Hub>,
        vault: Arc<Seam>,
        bridge: BridgeCommand,
        registries: Vec<Arc<Registry>>,
    ) -> Arc<Self> {
        Self::over(hub, vault, bridge, Libraries::Fixed(registries))
    }

    /// The reach of a host whose layers are the libraries of whatever generation is in force.
    pub(crate) fn following(
        hub: Arc<Hub>,
        vault: Arc<Seam>,
        bridge: BridgeCommand,
        generations: Arc<Generations>,
    ) -> Arc<Self> {
        Self::over(hub, vault, bridge, Libraries::Following(generations))
    }

    fn over(
        hub: Arc<Hub>,
        vault: Arc<Seam>,
        bridge: BridgeCommand,
        registries: Libraries,
    ) -> Arc<Self> {
        Arc::new(Self {
            hub,
            vault,
            bridge,
            registries,
            sealings: Mutex::new(HashMap::new()),
            persons: Mutex::new(HashMap::new()),
            knowledge: Mutex::new(None),
        })
    }

    /// Says what the layers that serve knowledge reach.
    pub(crate) fn serve_knowledge(&self, knowledge: Arc<HostKnowledge>) {
        *lock(&self.knowledge) = Some(knowledge);
    }
}

impl LayerHost for HostLayers {
    fn sealing(&self, connection: &str) -> Option<Sealing> {
        lock(&self.sealings).remove(connection)
    }

    fn mcp_entry(&self, name: &str, url: &str, token: &str, http: bool, acp_version: u64) -> Value {
        crate::loopback::server_entry(
            name,
            url,
            token,
            (!http).then_some(&self.bridge),
            acp_version,
        )
    }

    fn vault(&self) -> Option<Arc<dyn Vault>> {
        Some(Arc::clone(&self.vault) as Arc<dyn Vault>)
    }

    fn person(&self, token: &str) -> Option<Arc<dyn Person>> {
        lock(&self.persons).get(token).cloned()
    }

    fn starts_processes(&self) -> bool {
        cfg!(unix)
    }

    fn start_process(&self, launch: &Launch) -> std::io::Result<Started> {
        #[cfg(unix)]
        {
            crate::spawn::start_for_layer(launch)
        }
        #[cfg(not(unix))]
        {
            let _ = launch;
            Err(std::io::Error::from(std::io::ErrorKind::Unsupported))
        }
    }

    fn knowledge(&self) -> Option<Arc<dyn canoa::connection_layer::knowledge::KnowledgeHost>> {
        let held: Option<Arc<HostKnowledge>> = lock(&self.knowledge).clone();
        held.map(|knowledge| {
            knowledge as Arc<dyn canoa::connection_layer::knowledge::KnowledgeHost>
        })
    }
}

/// One layer a registry offers.
struct Entry {
    /// Keeps the host known to the providers while the layer is held.
    _registration: Arc<Registration>,
    registry: Arc<Registry>,
    key: String,
    info: LayerInfo,
    context: Context,
}

impl Entry {
    fn with<T>(
        &self,
        body: impl FnOnce(
            &dyn ConnectionLayer,
        ) -> Result<T, coqui_acp_api::guatiao::library::ProviderError>,
    ) -> Result<T, String> {
        let offer = self
            .registry
            .offer::<dyn ConnectionLayer>(&self.key)
            .ok_or_else(|| format!("the layer {} is gone", self.info.id))?
            .map_err(|_| format!("{} is not a connection_layer", self.key))?;
        let instance = offer
            .default_instance()
            .ok_or_else(|| format!("the layer {} needs settings", self.info.id))?;
        body(instance).map_err(|error| error.to_string())
    }
}

/// The layers one generation of the libraries offers.
struct LayerSet {
    /// The generation they are of.
    epoch: u64,
    entries: Vec<Arc<Entry>>,
}

/// The layers of one host: what the loaded libraries offer, and what they reach. They follow the generation in force: a connection
/// opened after an extension was installed is offered its layers, and one opened before keeps the layers it started with.
pub(crate) struct Layers {
    set: RwLock<Arc<LayerSet>>,
    /// Keeps the host known to the providers while its layers are held.
    registration: Arc<Registration>,
    host: Arc<HostLayers>,
}

impl core::fmt::Debug for Layers {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_list()
            .entries(self.set().entries.iter().map(|entry| entry.info.id.clone()))
            .finish()
    }
}

impl Layers {
    /// The layers `host`'s registries offer, valid and unique by id and by request prefix, ordered by `order` and then id.
    pub(crate) fn new(host: Arc<HostLayers>) -> Self {
        let registration = Arc::new(canoa::connection_layer::register(
            Arc::clone(&host) as Arc<dyn LayerHost>
        ));
        let (epoch, registries) = host.registries.now();
        Self {
            set: RwLock::new(Arc::new(LayerSet {
                epoch,
                entries: offered(&registration, &registries),
            })),
            registration,
            host,
        }
    }

    /// The layers of the generation in force, made again when it moved on since they were made.
    fn set(&self) -> Arc<LayerSet> {
        let epoch = self.host.registries.epoch();
        {
            let held = self.set.read().unwrap_or_else(PoisonError::into_inner);
            if held.epoch == epoch {
                return Arc::clone(&held);
            }
        }
        let mut held = self.set.write().unwrap_or_else(PoisonError::into_inner);
        let (epoch, registries) = self.host.registries.now();
        if held.epoch != epoch {
            *held = Arc::new(LayerSet {
                epoch,
                entries: offered(&self.registration, &registries),
            });
        }
        Arc::clone(&held)
    }

    /// What the layers reach of this host.
    pub(crate) fn host(&self) -> &Arc<HostLayers> {
        &self.host
    }

    /// Whether any layer is offered.
    #[cfg(test)]
    pub(crate) fn any(&self) -> bool {
        !self.set().entries.is_empty()
    }

    /// The layers that stand on a connection of `peer`: the connection as its layers are handed it, or `None` when none does.
    pub(crate) fn for_connection(
        &self,
        peer: &PeerId,
        in_process: bool,
        task: bool,
    ) -> Option<Arc<Open>> {
        let set = self.set();
        if set.entries.is_empty() {
            return None;
        }
        let mut random = [0_u8; 16];
        getrandom::fill(&mut random).ok()?;
        let id = data_encoding::HEXLOWER.encode(&random);
        if let Some(sealing) = self.host.hub.sealing(peer, in_process, task) {
            lock(&self.host.sealings).insert(id.clone(), sealing);
        }
        let connection = Connection::new(id.clone(), peer.to_string(), in_process, task);
        let standing: Vec<Arc<Entry>> = set
            .entries
            .iter()
            .filter(|entry| {
                entry
                    .with(|layer| {
                        layer.open(
                            entry.context.clone(),
                            connection.clone(),
                            &crate::reach::host(),
                        )
                    })
                    .unwrap_or(false)
            })
            .cloned()
            .collect();
        lock(&self.host.sealings).remove(&id);
        if standing.is_empty() {
            return None;
        }
        Some(Arc::new(Open {
            id,
            knowledge: lock(&self.host.knowledge).clone(),
            layers: standing,
            broken: Mutex::new(HashSet::new()),
            closed: AtomicBool::new(false),
        }))
    }

    fn entry_of<'a>(&self, method: &'a str) -> Option<(Arc<Entry>, &'a str)> {
        let (id, rest) = method.split_once('/')?;
        self.set()
            .entries
            .iter()
            .find(|entry| entry.info.id == id)
            .map(|entry| (Arc::clone(entry), rest))
    }

    /// Whether a layer has the namespace of `method` (`a/b` is `a`'s).
    pub(crate) fn has_namespace(&self, method: &str) -> bool {
        self.entry_of(method).is_some()
    }

    /// The name of the control grant a key needs to call `method`, when its layer names one.
    pub(crate) fn grant_of(&self, method: &str) -> Option<String> {
        self.entry_of(method)
            .and_then(|(entry, _)| entry.info.grant.clone())
    }

    /// Whether `method` puts a form to the person, which takes a link of its own to the person.
    pub(crate) fn is_asking(&self, method: &str) -> bool {
        self.entry_of(method)
            .is_some_and(|(entry, rest)| entry.info.asking.iter().any(|asking| asking == rest))
    }

    /// Answers a control method of a layer's namespace; the key's grant is checked by the caller.
    pub(crate) fn control(&self, method: &str, params: &Value) -> Result<Value, (Failure, String)> {
        self.run(method, params, None)
    }

    fn run(
        &self,
        method: &str,
        params: &Value,
        person: Option<String>,
    ) -> Result<Value, (Failure, String)> {
        let no_method = || (Failure::NoMethod, "this host has no such method".to_owned());
        let (entry, rest) = self.entry_of(method).ok_or_else(no_method)?;
        let _held =
            crate::activity::ledger().hold_for(crate::activity::kind::SERVICE, &entry.info.id);
        let mut call = ControlCall::new(rest, params.to_string());
        call.person = person;
        let reply = entry
            .with(|layer| layer.control(entry.context.clone(), call, &crate::reach::host()))
            .map_err(|why| (Failure::Refused, why))?;
        match (reply.result, reply.refusal) {
            (Some(result), _) => serde_json::from_str(&result)
                .map_err(|_| (Failure::Refused, "the layer answered no JSON".to_owned())),
            (None, refusal) => Err((
                match refusal {
                    Some(Refusal::NoMethod) => Failure::NoMethod,
                    Some(Refusal::BadParams) => Failure::BadParams,
                    Some(Refusal::NotFound) => Failure::NotFound,
                    Some(_) | None => Failure::Refused,
                },
                reply
                    .message
                    .unwrap_or_else(|| "the layer refused".to_owned()),
            )),
        }
    }

    /// A control method that puts a form to the person, on `channel`, which carries the form's request until the answer. The host
    /// asks sealed to the key that asked through `asker`; other requests on the link are answered as they come by `others`. The
    /// line that answers the request.
    pub(crate) fn control_asking<C: Channel>(
        &self,
        request: &Value,
        asker: Option<&Asker>,
        wait: Duration,
        channel: &C,
        others: &dyn Fn(&[u8]) -> Option<Vec<u8>>,
    ) -> Vec<u8> {
        let id = request.get("id").cloned().unwrap_or(Value::Null);
        let method = request.get("method").and_then(Value::as_str).unwrap_or("");
        let params = request.get("params").cloned().unwrap_or(Value::Null);
        let (asks, asked) = channel_of::<Question>();
        let token = self.mint_token();
        let person: Arc<dyn Person> = Arc::new(Asking {
            asks: Mutex::new(asks),
            wait,
        });
        lock(&self.host.persons).insert(token.clone(), person);
        let outcome = std::thread::scope(|scope| {
            let (done, finished) = channel_of::<Result<Value, (Failure, String)>>();
            let (params, named) = (&params, token.clone());
            let running = scope.spawn(move || {
                let outcome = self.run(method, params, Some(named));
                let _ = done.send(outcome);
            });
            let outcome = loop {
                match lock(&asked).recv_timeout(Duration::from_millis(20)) {
                    Ok(question) => {
                        let answer = ask_person(
                            asker,
                            &question.title,
                            &question.schema,
                            question.wait,
                            channel,
                            others,
                        );
                        let _ = question.reply.send(answer);
                    }
                    Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {}
                }
                if let Ok(outcome) = lock(&finished).try_recv() {
                    break outcome;
                }
            };
            let _ = running.join();
            outcome
        });
        lock(&self.host.persons).remove(&token);
        match outcome {
            Ok(result) => {
                serde_json::to_vec(&json!({"jsonrpc": "2.0", "id": id, "result": result}))
                    .unwrap_or_default()
            }
            Err((failure, message)) => {
                let code = match failure {
                    Failure::NoMethod => crate::control::NO_METHOD,
                    Failure::BadParams => crate::control::BAD_PARAMS,
                    Failure::NotFound => crate::control::NOT_FOUND,
                    Failure::Refused => crate::control::REFUSED,
                };
                serde_json::to_vec(
                    &json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}),
                )
                .unwrap_or_default()
            }
        }
    }

    fn mint_token(&self) -> String {
        let mut random = [0_u8; 16];
        let _ = getrandom::fill(&mut random);
        data_encoding::HEXLOWER.encode(&random)
    }
}

/// The layers `registries` offer, valid and unique by id and by request prefix, ordered by `order` and then id.
fn offered(registration: &Arc<Registration>, registries: &[Arc<Registry>]) -> Vec<Arc<Entry>> {
    let mut entries: Vec<Arc<Entry>> = Vec::new();
    for registry in registries {
        let keys: Vec<String> = registry
            .offers::<dyn ConnectionLayer>()
            .filter(|offer| !crate::disabled::off::<dyn ConnectionLayer>(offer.id()))
            .filter_map(|offer| offer.key().map(str::to_owned))
            .collect();
        for key in keys {
            let Some(Ok(offer)) = registry.offer::<dyn ConnectionLayer>(&key) else {
                continue;
            };
            let Some(info) = offer
                .default_instance()
                .and_then(|layer| layer.describe().ok())
            else {
                tracing::warn!(provider = key, "a connection_layer cannot be described");
                continue;
            };
            if let Some(problem) = info.problem() {
                tracing::warn!(
                    provider = key,
                    "a connection_layer is not offered: {problem}"
                );
                continue;
            }
            if entries.iter().any(|each| {
                each.info.id == info.id
                    || each.info.request_prefix.starts_with(&info.request_prefix)
                    || info.request_prefix.starts_with(&each.info.request_prefix)
            }) {
                tracing::warn!(
                    provider = key,
                    "the connection_layer {} is already offered, or its request prefix is another's",
                    info.id
                );
                continue;
            }
            entries.push(Arc::new(Entry {
                _registration: Arc::clone(registration),
                registry: Arc::clone(registry),
                key,
                info,
                context: registration.context(),
            }));
        }
    }
    entries.sort_by(|a, b| {
        (a.info.order, a.info.id.as_str()).cmp(&(b.info.order, b.info.id.as_str()))
    });
    entries
}

/// One end of a channel that is shared between threads.
fn channel_of<T>() -> (Sender<T>, Mutex<Receiver<T>>) {
    let (send, receive) = channel();
    (send, Mutex::new(receive))
}

/// A form the layer's control call has put to the person, and where its answer goes.
struct Question {
    title: String,
    schema: String,
    wait: Duration,
    reply: Sender<Result<Answer, String>>,
}

/// The person behind a control call: a form is put through the thread that serves the request, which holds its link.
struct Asking {
    asks: Mutex<Sender<Question>>,
    wait: Duration,
}

impl Person for Asking {
    fn ask(&self, title: &str, schema: &str, wait: Duration) -> Result<Answer, String> {
        let (reply, answer) = channel();
        lock(&self.asks)
            .send(Question {
                title: title.to_owned(),
                schema: schema.to_owned(),
                wait,
                reply,
            })
            .map_err(|_| "the link ended".to_owned())?;
        answer
            .recv()
            .map_err(|_| "the link ended".to_owned())
            .and_then(|answer| answer)
    }

    fn wait(&self) -> Duration {
        self.wait
    }
}

/// Puts `schema` to the person on `channel`, which carries the form's request until the answer, and waits for it. The host asks
/// sealed to the key that asked. Other requests on the link are answered as they come by `others`.
fn ask_person<C: Channel>(
    asker: Option<&Asker>,
    title: &str,
    schema: &str,
    wait: Duration,
    channel: &C,
    others: &dyn Fn(&[u8]) -> Option<Vec<u8>>,
) -> Result<Answer, String> {
    let asker = asker.ok_or_else(|| {
        "this host has no secret to seal a typed answer with, so it cannot ask".to_owned()
    })?;
    let (asked_params, asked) = asker.ask("secrets", title, schema, wait)?;
    let line = serde_json::to_vec(&json!({
        "jsonrpc": "2.0", "id": asked.request_id(), "method": METHOD, "params": asked_params,
    }))
    .map_err(|_| "the form cannot be put to the person".to_owned())?;
    if channel.send(&line).is_err() {
        return Err("the link ended".to_owned());
    }
    let since = Instant::now();
    let reply = loop {
        if since.elapsed() > wait {
            return Err("the person gave no answer".to_owned());
        }
        match channel.receive(Some(Duration::from_millis(50))) {
            Ok(Some(received)) => {
                let message: Value = serde_json::from_slice(&received).unwrap_or(Value::Null);
                if message.get("method").is_some() {
                    if let Some(answer) = others(&received)
                        && channel.send(&answer).is_err()
                    {
                        return Err("the link ended".to_owned());
                    }
                    continue;
                }
                if message.get("id").and_then(Value::as_str) == Some(asked.request_id()) {
                    break message;
                }
            }
            Err(LinkFailure::Timeout) => {}
            Ok(None) | Err(_) => return Err("the link ended".to_owned()),
        }
    };
    let Some(result) = reply.get("result") else {
        return Err("the person gave no answer".to_owned());
    };
    match asker.open(asked, result) {
        Ok(Some(answer)) => Ok(Answer {
            plain: answer.plain,
            secrets: answer
                .secrets
                .into_iter()
                .collect::<BTreeMap<String, zeroize::Zeroizing<String>>>(),
        }),
        Ok(None) => Err("the person declined".to_owned()),
        Err(why) => Err(why),
    }
}

/// The layers standing on one connection, in order.
pub(crate) struct Open {
    id: String,
    /// Where what the connection's profile applied is put for the layers that serve knowledge.
    knowledge: Option<Arc<HostKnowledge>>,
    layers: Vec<Arc<Entry>>,
    /// The layers a call of which failed: they are asked nothing more of this connection.
    broken: Mutex<HashSet<String>>,
    closed: AtomicBool,
}

impl Open {
    /// Whether the layer `id` stands on this connection.
    pub(crate) fn stands(&self, id: &str) -> bool {
        self.layers.iter().any(|entry| entry.info.id == id)
    }

    /// Gives the layers what this connection's profile applied.
    pub(crate) fn offer_knowledge(&self, knowledge: canoa::connection_layer::knowledge::Knowledge) {
        if let Some(held) = &self.knowledge {
            held.offer(&self.id, knowledge);
        }
    }

    /// Calls `body` on each layer still standing, in order (or the reverse), and gives what each answered to `each`. A call that
    /// fails takes its layer off the connection; the message goes on as it was.
    fn through<T>(
        &self,
        reverse: bool,
        call: impl Fn(
            &dyn ConnectionLayer,
            Context,
        ) -> Result<T, coqui_acp_api::guatiao::library::ProviderError>,
        mut each: impl FnMut(&LayerInfo, T) -> bool,
    ) {
        let mut order: Vec<&Arc<Entry>> = self.layers.iter().collect();
        if reverse {
            order.reverse();
        }
        for entry in order {
            if lock(&self.broken).contains(&entry.info.id) {
                continue;
            }
            match entry.with(|layer| call(layer, entry.context.clone())) {
                Ok(value) => {
                    if !each(&entry.info, value) {
                        break;
                    }
                }
                Err(why) => {
                    tracing::warn!(layer = %entry.info.id, "a connection layer failed and is left off this connection: {why}");
                    lock(&self.broken).insert(entry.info.id.clone());
                }
            }
        }
    }

    /// A message of the client's as it came off the wire, before the scope removes its `_meta`. Whether it was the answer to a
    /// request of a layer's, which then goes no further.
    pub(crate) fn taken_from_client(&self, message: &[u8]) -> bool {
        let Ok(text) = core::str::from_utf8(message) else {
            return false;
        };
        let mut taken = false;
        self.through(
            false,
            |layer, context| {
                layer.client_raw(
                    context,
                    Frame::new(self.id.clone(), text),
                    &crate::reach::host(),
                )
            },
            |_, was| {
                taken = was;
                !was
            },
        );
        taken || self.answers_a_layer(message)
    }

    /// Whether `message` is an answer to a request carrying a layer's prefix: never the agent's, whatever a layer says.
    fn answers_a_layer(&self, message: &[u8]) -> bool {
        let named = self.layers.iter().any(|entry| {
            let prefix = entry.info.request_prefix.as_bytes();
            message.windows(prefix.len()).any(|window| window == prefix)
        });
        if !named {
            return false;
        }
        let Ok(value) = serde_json::from_slice::<Value>(message) else {
            return false;
        };
        value.get("method").is_none()
            && value.get("id").and_then(Value::as_str).is_some_and(|id| {
                self.layers
                    .iter()
                    .any(|entry| id.starts_with(&entry.info.request_prefix))
            })
    }

    /// A message from the client after the scope has checked it: what goes on to the agent.
    pub(crate) fn client_said(&self, message: Vec<u8>) -> Vec<u8> {
        let Ok(text) = core::str::from_utf8(&message) else {
            return message;
        };
        let current = RefCell::new(text.to_owned());
        self.through(
            false,
            |layer, context| {
                let message = current.borrow().clone();
                layer.client_said(
                    context,
                    Frame::new(self.id.clone(), message),
                    &crate::reach::host(),
                )
            },
            |_, next| {
                *current.borrow_mut() = next;
                true
            },
        );
        current.into_inner().into_bytes()
    }

    /// A message from the agent, before it goes to the client.
    pub(crate) fn agent_said(&self, message: &[u8]) {
        let Ok(text) = core::str::from_utf8(message) else {
            return;
        };
        self.through(
            true,
            |layer, context| {
                layer.agent_said(
                    context,
                    Frame::new(self.id.clone(), text),
                    &crate::reach::host(),
                )
            },
            |_, ()| true,
        );
    }

    /// What the layers added to the stream to the client, each message kept to what the layer may say there: a request carries an id
    /// that starts with the layer's prefix, a notification a method of the extension namespace (`_...`).
    pub(crate) fn drain(&self) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        for entry in &self.layers {
            if lock(&self.broken).contains(&entry.info.id) {
                continue;
            }
            let Ok(messages) = entry.with(|layer| {
                layer.outbox(
                    entry.context.clone(),
                    self.id.clone(),
                    &crate::reach::host(),
                )
            }) else {
                lock(&self.broken).insert(entry.info.id.clone());
                continue;
            };
            for message in messages {
                if allowed(&entry.info, &message) {
                    out.push(message.into_bytes());
                } else {
                    tracing::warn!(layer = %entry.info.id, "a message a layer added for the client was dropped: it is not the layer's to say");
                }
            }
        }
        out
    }

    /// The id the host minted for this connection.
    #[cfg(test)]
    pub(crate) fn id_for_test(&self) -> String {
        self.id.clone()
    }

    /// The connection ended: each layer lets go of what it held for it.
    pub(crate) fn close(&self) {
        if self.closed.swap(true, Ordering::SeqCst) {
            return;
        }
        if let Some(held) = &self.knowledge {
            held.forget(&self.id);
        }
        for entry in &self.layers {
            let _ = entry.with(|layer| {
                layer.close(
                    entry.context.clone(),
                    self.id.clone(),
                    &crate::reach::host(),
                )
            });
        }
    }
}

/// Whether a layer may say `message` to the client: a request with its prefix, or a notification of the extension namespace.
fn allowed(info: &LayerInfo, message: &str) -> bool {
    let Ok(value) = serde_json::from_str::<Value>(message) else {
        return false;
    };
    let method = value.get("method").and_then(Value::as_str);
    match (value.get("id"), method) {
        (Some(id), Some(_)) => id
            .as_str()
            .is_some_and(|id| id.starts_with(&info.request_prefix)),
        (None, Some(method)) => method.starts_with('_'),
        _ => false,
    }
}

/// The client's own stream with what the layers add to it sent and what answers them taken out.
pub(crate) struct Raw<'a, C: Channel + ?Sized> {
    inner: &'a C,
    layers: Option<Arc<Open>>,
}

impl<'a, C: Channel + ?Sized> Raw<'a, C> {
    pub(crate) fn new(inner: &'a C, layers: Option<&Arc<Open>>) -> Self {
        Self {
            inner,
            layers: layers.map(Arc::clone),
        }
    }

    /// Sends what the layers added to the client's stream. It goes on the wire as it is: the scope is for what a client and an agent
    /// say to each other, and these are the host's own words.
    fn flush(&self) -> Result<(), LinkFailure> {
        if let Some(layers) = &self.layers {
            for message in layers.drain() {
                self.inner.send(&message)?;
            }
        }
        Ok(())
    }
}

impl<C: Channel + ?Sized> Drop for Raw<'_, C> {
    fn drop(&mut self) {
        if let Some(layers) = &self.layers {
            layers.close();
        }
    }
}

impl<C: Channel + ?Sized> Channel for Raw<'_, C> {
    fn send(&self, message: &[u8]) -> Result<(), LinkFailure> {
        self.inner.send(message)?;
        self.flush()
    }

    fn receive(&self, timeout: Option<Duration>) -> Result<Option<Vec<u8>>, LinkFailure> {
        let Some(layers) = &self.layers else {
            return self.inner.receive(timeout);
        };
        let until = timeout.map(|timeout| Instant::now() + timeout);
        loop {
            self.flush()?;
            let slice = match until {
                Some(until) => {
                    let left = until.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return Err(LinkFailure::Timeout);
                    }
                    left.min(POLL)
                }
                None => POLL,
            };
            match self.inner.receive(Some(slice)) {
                Ok(Some(message)) => {
                    if !layers.taken_from_client(&message) {
                        return Ok(Some(message));
                    }
                }
                Ok(None) => return Ok(None),
                Err(LinkFailure::Timeout) => {}
                Err(failure) => return Err(failure),
            }
        }
    }

    fn close(&self) {
        if let Some(layers) = &self.layers {
            layers.close();
        }
        self.inner.close();
    }

    fn set_max_message(&self, bytes: usize) {
        self.inner.set_max_message(bytes);
    }
}

/// A channel the layers follow what a client and its agent say on, outside the scope and the profile, where a session request has
/// been checked and a layer may add to it.
pub(crate) struct Layer<'a, C: Channel + ?Sized> {
    inner: &'a C,
    layers: Option<Arc<Open>>,
}

impl<'a, C: Channel + ?Sized> Layer<'a, C> {
    pub(crate) fn new(inner: &'a C, layers: Option<&Arc<Open>>) -> Self {
        Self {
            inner,
            layers: layers.map(Arc::clone),
        }
    }
}

impl<C: Channel + ?Sized> Channel for Layer<'_, C> {
    fn send(&self, message: &[u8]) -> Result<(), LinkFailure> {
        if let Some(layers) = &self.layers {
            layers.agent_said(message);
        }
        self.inner.send(message)
    }

    fn receive(&self, timeout: Option<Duration>) -> Result<Option<Vec<u8>>, LinkFailure> {
        let received = self.inner.receive(timeout)?;
        Ok(match (received, &self.layers) {
            (Some(message), Some(layers)) => Some(layers.client_said(message)),
            (received, _) => received,
        })
    }

    fn close(&self) {
        self.inner.close();
    }

    fn set_max_message(&self, bytes: usize) {
        self.inner.set_max_message(bytes);
    }
}
