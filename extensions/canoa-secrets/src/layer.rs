//! The `secrets` provider of the `connection_layer` kind: what stands between a client and its agent to give the agent's sessions the
//! secret tools, and answers the `secrets/*` control methods.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "locks are std's"
)]

use canoa::reach::HostReach;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use canoa::connection_layer::{
    Connection, ConnectionLayer, Context, ControlCall, ControlReply, Frame, LayerHost, LayerInfo,
    Refusal, host,
};
use coqui_acp_api::guatiao::Provider;
use coqui_acp_api::guatiao::library::ProviderError;
use coqui_acp_secrets::Secrets;
use serde_json::Value;

use crate::control;
use crate::link::{ID_PREFIX, Link, observe};
use crate::tools::{Shared, lock};

/// The id of the layer, and the namespace of its control methods.
pub const ID: &str = "secrets";

/// The control grant a key needs to call its methods.
pub const GRANT: &str = "secrets";

/// What one host keeps of the layer: the bearers and the server they open, and the connections it stands on.
struct State {
    shared: Arc<Shared>,
    links: Mutex<HashMap<String, Arc<Link>>>,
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
    // A host that is gone leaves its state behind until another is made.
    states.retain(|handle, _| host(&Context::new(handle.clone())).is_some());
    let vault = layer_host.vault()?;
    let state = Arc::new(State {
        shared: Shared::new(layer_host, vault),
        links: Mutex::new(HashMap::new()),
    });
    states.insert(context.host.clone(), Arc::clone(&state));
    Some(state)
}

fn link_of(context: &Context, connection: &str) -> Option<Arc<Link>> {
    let state = state_of(context)?;
    lock(&state.links).get(connection).cloned()
}

/// The secrets a session's agent may ask the person for, kept apart from its transcript and its model.
#[derive(Default, Debug, Clone, Copy, Provider)]
#[provider(ConnectionLayer, id = "secrets", crate = ::coqui_acp_api::guatiao)]
pub struct SecretsLayer;

/// Has the commands the secret tools run start through the host's process starter.
fn use_host_starter(layer_host: &Arc<dyn LayerHost>) {
    crate::starter::use_host(layer_host);
}

impl ConnectionLayer for SecretsLayer {
    fn describe(&self) -> Result<LayerInfo, ProviderError> {
        let mut info = LayerInfo::new(ID, "Secrets", ID_PREFIX);
        info.grant = Some(GRANT.to_owned());
        info.asking = control::ASKING
            .iter()
            .map(|name| (*name).to_owned())
            .collect();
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
        let Some(sealing) = state.shared.host.sealing(&connection.id) else {
            return Ok(false);
        };
        use_host_starter(&state.shared.host);
        let secrets = Secrets::builder(sealing.prover, sealing.verifier)
            .observer(observe)
            .build();
        let link = Link::new(
            Arc::clone(&state.shared),
            secrets,
            sealing.owner,
            sealing.binding,
        );
        lock(&state.links).insert(connection.id, link);
        Ok(true)
    }

    fn client_raw(
        &self,
        context: Context,
        frame: Frame,
        _reach: &dyn HostReach,
    ) -> Result<bool, ProviderError> {
        Ok(link_of(&context, &frame.connection)
            .is_some_and(|link| link.taken_from_client(frame.message.as_bytes())))
    }

    fn client_said(
        &self,
        context: Context,
        frame: Frame,
        _reach: &dyn HostReach,
    ) -> Result<String, ProviderError> {
        let Some(link) = link_of(&context, &frame.connection) else {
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
        if let Some(link) = link_of(&context, &frame.connection) {
            link.agent_said(frame.message.as_bytes());
        }
        Ok(())
    }

    fn outbox(
        &self,
        context: Context,
        connection: String,
        _reach: &dyn HostReach,
    ) -> Result<Vec<String>, ProviderError> {
        Ok(link_of(&context, &connection)
            .map(|link| {
                link.drain()
                    .into_iter()
                    .filter_map(|message| String::from_utf8(message).ok())
                    .collect()
            })
            .unwrap_or_default())
    }

    fn close(
        &self,
        context: Context,
        connection: String,
        _reach: &dyn HostReach,
    ) -> Result<(), ProviderError> {
        if let Some(state) = state_of(&context)
            && let Some(link) = lock(&state.links).remove(&connection)
        {
            link.close();
        }
        Ok(())
    }

    fn control(
        &self,
        context: Context,
        call: ControlCall,
        _reach: &dyn HostReach,
    ) -> Result<ControlReply, ProviderError> {
        let params: Value = if call.params.trim().is_empty() {
            Value::Null
        } else {
            match serde_json::from_str(&call.params) {
                Ok(params) => params,
                Err(_) => {
                    return Ok(ControlReply::refused(
                        Refusal::BadParams,
                        "the parameters are not JSON",
                    ));
                }
            }
        };
        let Some(layer_host) = host(&context) else {
            return Ok(ControlReply::refused(Refusal::Refused, "this host is gone"));
        };
        let Some(vault) = layer_host.vault() else {
            return Ok(ControlReply::refused(
                Refusal::Refused,
                "this host keeps no secrets",
            ));
        };
        let person = call
            .person
            .as_deref()
            .and_then(|token| layer_host.person(token));
        Ok(
            match control::run(&vault, person.as_deref(), &call.method, &params) {
                Ok(result) => ControlReply::ok(result.to_string()),
                Err((why, message)) => ControlReply::refused(why, message),
            },
        )
    }
}
