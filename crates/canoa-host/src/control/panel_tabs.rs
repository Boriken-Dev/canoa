//! Control methods for the panel tabs this host offers.

use std::collections::BTreeMap;

use canoa::panel_tab::{MAX_SURFACE_BYTES, RenderRequest, SurfaceAction};
use coqui_acp_api::guatiao::{Alloc, FromValue, ToValue, Value as ProviderValue};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::params::read;
use super::{NOT_FOUND, REFUSED, bad, text_param};
use crate::panel_tabs::TabCatalog;

type Outcome = Result<Value, (i32, String)>;

/// The most lines `panel_tabs/tail` answers when the request names none.
const DEFAULT_LINES: u64 = 500;

/// `{"tabs": [...]}`, see [`TabCatalog::list`].
pub(crate) fn list(catalog: &TabCatalog) -> Value {
    catalog.list()
}

/// `{"id", "text"}`: the latest `lines` lines of the log kind `id`.
pub(crate) fn tail(catalog: &TabCatalog, params: &Value) -> Outcome {
    let id = text_param(params, "id")?.ok_or_else(|| bad("id is needed"))?;
    let lines = match params.get("lines") {
        None | Some(Value::Null) => DEFAULT_LINES,
        Some(value) => value
            .as_u64()
            .ok_or_else(|| bad("lines is a whole number"))?,
    };
    let lines = u32::try_from(lines).unwrap_or(u32::MAX);
    if catalog.info(id).is_none() {
        return Err((NOT_FOUND, format!("this host has no panel tab {id}")));
    }
    let text = catalog.tail(id, lines).map_err(|why| (REFUSED, why))?;
    Ok(json!({"id": id, "text": text}))
}

/// What `panel_tabs/render` takes.
#[derive(FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct RenderParams {
    /// The panel tab.
    id: String,
    /// The conversation's working folder, when it has one.
    folder: Option<String>,
    /// The data models of the surfaces drawn now, by surface id.
    state: Option<BTreeMap<String, ProviderValue>>,
}

/// What `panel_tabs/act` takes.
#[derive(FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct ActParams {
    /// The panel tab.
    id: String,
    /// The event name the button declares.
    name: String,
    /// The surface that raised the event.
    #[map(rename = "surfaceId")]
    surface_id: String,
    /// The event's context after the application reads its bindings.
    context: Option<BTreeMap<String, ProviderValue>>,
}

/// One A2UI message: an object whose members the provider chose and the application draws.
#[derive(Serialize, Deserialize)]
#[serde(transparent)]
struct Message(serde_json::Map<String, Value>);

/// The answer of `panel_tabs/render` and `panel_tabs/act`.
#[derive(Serialize)]
struct Surface {
    /// The panel tab.
    id: String,
    /// The provider's messages.
    messages: Vec<Message>,
}

fn data(
    map: Option<BTreeMap<String, ProviderValue>>,
    field: &str,
) -> Result<ProviderValue, (i32, String)> {
    map.unwrap_or_default()
        .to_value_in(Alloc::rust())
        .map_err(|_| bad(&format!("{field} could not be read")))
}

/// `panel_tabs/render` and `panel_tabs/act`.
// typed-boundary: free-form a control method's parameters and answer are the JSON-RPC envelope, read into a struct on the first line
pub(crate) fn surface(catalog: &TabCatalog, method: &str, params: &Value) -> Outcome {
    let (id, reply) = if method == "panel_tabs/render" {
        let asked: RenderParams = read(method, params)?;
        let state = data(asked.state, "state")?;
        let id = asked.id;
        ensure_known(catalog, &id)?;
        let reply = catalog.surface(&id, |tab, info, reach| {
            tab.render(
                RenderRequest::new(id.clone(), asked.folder, info.place, state),
                reach,
            )
        });
        (id, reply)
    } else {
        let asked: ActParams = read(method, params)?;
        if asked.name.is_empty() {
            return Err(bad("name is needed"));
        }
        if asked.surface_id.is_empty() {
            return Err(bad("surfaceId is needed"));
        }
        let context = data(asked.context, "context")?;
        let id = asked.id;
        ensure_known(catalog, &id)?;
        let action = SurfaceAction::new(asked.name, asked.surface_id, context);
        let reply = catalog.surface(&id, |tab, _, reach| tab.act(action, reach));
        (id, reply)
    };
    let reply = reply.map_err(|why| (REFUSED, why))?;
    if reply.len() > MAX_SURFACE_BYTES {
        return Err((
            REFUSED,
            format!("the panel tab reply exceeds {MAX_SURFACE_BYTES} bytes"),
        ));
    }
    let messages = serde_json::from_str::<Vec<Message>>(&reply).map_err(|_| {
        (
            REFUSED,
            "the panel tab reply is not a JSON array of messages".to_owned(),
        )
    })?;
    Ok(super::params::reply(&Surface { id, messages }))
}

fn ensure_known(catalog: &TabCatalog, id: &str) -> Result<(), (i32, String)> {
    if catalog.info(id).is_none() {
        return Err((NOT_FOUND, format!("this host has no panel tab {id}")));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
