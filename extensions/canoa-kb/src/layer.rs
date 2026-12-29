//! The `kb` provider of the `connection_layer` kind: what stands between a client and its agent to give the agent's sessions the
//! knowledge tools.
use alloc::sync::Arc;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use canoa::connection_layer::knowledge::KnowledgeHost;
use canoa::connection_layer::{
    Connection, ConnectionLayer, Context, ControlCall, ControlReply, Frame, LayerInfo, Refusal,
    host,
};
use canoa::reach::HostReach;
use coqui_acp_api::guatiao::Provider;
use coqui_acp_api::guatiao::library::ProviderError;

use crate::hub::{Hub, Link, asked_in, is_initialize};

/// The id of the layer, and the namespace of its control methods (it answers none).
pub const ID: &str = "kb";

/// What the ids of its requests to the client start with (it makes none).
const ID_PREFIX: &str = "canoa-kb-";

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the layer holds of one connection it stands on.
pub(crate) struct Standing {
    /// The client's `initialize` came, which is when the layer decides whether it has anything to give the connection.
    pub(crate) initialized: AtomicBool,
    /// The client's `initialize` asked for the tools.
    pub(crate) asked: AtomicBool,
    /// The link, made from what the host knows of the connection once its first message after the scope arrives.
    pub(crate) link: Mutex<Option<Arc<Link>>>,
    /// Whether the link was tried for.
    pub(crate) tried: AtomicBool,
}

/// What one host keeps of the layer: its hub and the connections it stands on.
pub(crate) struct State {
    pub(crate) host: Arc<dyn KnowledgeHost>,
    pub(crate) hub: Arc<Hub>,
    pub(crate) connections: Mutex<HashMap<String, Arc<Standing>>>,
}

/// The state of each host, by its handle: a provider is made again for each call, the connections outlast it.
fn states() -> &'static Mutex<HashMap<String, Arc<State>>> {
    static STATES: OnceLock<Mutex<HashMap<String, Arc<State>>>> = OnceLock::new();
    STATES.get_or_init(Mutex::default)
}

/// The state of the host `context` names, made on first use. The state of a host that is gone is dropped on the way.
fn state_of(context: &Context) -> Option<Arc<State>> {
    let layer_host = host(context)?;
    let mut states = lock(states());
    if let Some(state) = states.get(&context.host) {
        return Some(Arc::clone(state));
    }
    let knowledge = layer_host.knowledge()?;
    let state = Arc::new(State {
        hub: Hub::new(Arc::clone(&knowledge)),
        host: knowledge,
        connections: Mutex::new(HashMap::new()),
    });
    states.insert(context.host.clone(), Arc::clone(&state));
    drop(states);
    let handle = context.host.clone();
    canoa::connection_layer::when_gone(context, move || {
        // Dropped with the lock let go: its server's thread is waited for.
        let gone = lock(self::states()).remove(&handle);
        drop(gone);
    });
    Some(state)
}

fn standing_of(context: &Context, connection: &str) -> Option<(Arc<State>, Arc<Standing>)> {
    let state = state_of(context)?;
    let standing = lock(&state.connections).get(connection).cloned()?;
    Some((state, standing))
}

/// The link of a connection, made when the client's `initialize` reaches the agent: by then the host has what its profile applied.
/// What came before it (the host's own launch line) passes unchanged.
pub(crate) fn link_of(state: &State, standing: &Standing, connection: &str) -> Option<Arc<Link>> {
    if standing.initialized.load(Ordering::SeqCst) && !standing.tried.swap(true, Ordering::SeqCst) {
        let made = state.host.connection(connection).and_then(|knowledge| {
            state
                .hub
                .for_connection(&knowledge, standing.asked.load(Ordering::SeqCst))
        });
        *lock(&standing.link) = made;
    }
    lock(&standing.link).clone()
}

/// The knowledge of the overlays a session has, searched and read by its agent.
#[derive(Default, Debug, Clone, Copy, Provider)]
#[provider(ConnectionLayer, id = "kb", crate = ::coqui_acp_api::guatiao)]
pub struct KbLayer;

impl ConnectionLayer for KbLayer {
    fn describe(&self) -> Result<LayerInfo, ProviderError> {
        let mut info = LayerInfo::new(ID, "Knowledge", ID_PREFIX);
        info.order = 10;
        Ok(info)
    }

    fn open(
        &self,
        context: Context,
        connection: Connection,
        _reach: &dyn HostReach,
    ) -> Result<bool, ProviderError> {
        let Some(state) = state_of(&context) else {
            return Ok(false);
        };
        if !state.hub.is_on() {
            return Ok(false);
        }
        lock(&state.connections).insert(
            connection.id,
            Arc::new(Standing {
                initialized: AtomicBool::new(false),
                asked: AtomicBool::new(false),
                link: Mutex::new(None),
                tried: AtomicBool::new(false),
            }),
        );
        Ok(true)
    }

    fn client_raw(
        &self,
        context: Context,
        frame: Frame,
        _reach: &dyn HostReach,
    ) -> Result<bool, ProviderError> {
        if let Some((_, standing)) = standing_of(&context, &frame.connection)
            && !standing.tried.load(Ordering::SeqCst)
            && is_initialize(frame.message.as_bytes())
        {
            standing
                .asked
                .store(asked_in(frame.message.as_bytes()), Ordering::SeqCst);
            standing.initialized.store(true, Ordering::SeqCst);
        }
        Ok(false)
    }

    fn client_said(
        &self,
        context: Context,
        frame: Frame,
        _reach: &dyn HostReach,
    ) -> Result<String, ProviderError> {
        let Some((state, standing)) = standing_of(&context, &frame.connection) else {
            return Ok(frame.message);
        };
        let Some(link) = link_of(&state, &standing, &frame.connection) else {
            return Ok(frame.message);
        };
        let said = link.client_said(frame.message.clone().into_bytes());
        Ok(String::from_utf8(said).unwrap_or(frame.message))
    }

    fn agent_said(
        &self,
        context: Context,
        frame: Frame,
        _reach: &dyn HostReach,
    ) -> Result<(), ProviderError> {
        if let Some((_, standing)) = standing_of(&context, &frame.connection)
            && let Some(link) = lock(&standing.link).clone()
        {
            link.agent_said(frame.message.as_bytes());
        }
        Ok(())
    }

    fn outbox(
        &self,
        _context: Context,
        _connection: String,
        _reach: &dyn HostReach,
    ) -> Result<Vec<String>, ProviderError> {
        Ok(Vec::new())
    }

    fn close(
        &self,
        context: Context,
        connection: String,
        _reach: &dyn HostReach,
    ) -> Result<(), ProviderError> {
        if let Some(state) = state_of(&context)
            && let Some(standing) = lock(&state.connections).remove(&connection)
            && let Some(link) = lock(&standing.link).take()
        {
            link.close();
        }
        Ok(())
    }

    fn control(
        &self,
        _context: Context,
        call: ControlCall,
        _reach: &dyn HostReach,
    ) -> Result<ControlReply, ProviderError> {
        Ok(ControlReply::refused(
            Refusal::NoMethod,
            format!("the layer {ID} answers no method, not even {}", call.method),
        ))
    }
}
