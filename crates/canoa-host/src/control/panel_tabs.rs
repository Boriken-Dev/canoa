//! Control methods for the panel tabs this host offers.

use canoa::panel_tab::{MAX_SURFACE_BYTES, RenderRequest, SurfaceAction};
use coqui_acp_api::guatiao::{Alloc, Value as ProviderValue};
use serde_json::{Value, json};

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

fn object(params: &Value, field: &str) -> Result<ProviderValue, (i32, String)> {
    let empty = json!({});
    let value = params.get(field).unwrap_or(&empty);
    if !value.is_object() {
        return Err(bad(&format!("{field} must be an object")));
    }
    guatiao_serde::adapt::to_value_in(value, Alloc::rust())
        .map_err(|_| bad(&format!("{field} could not be read")))
}

pub(crate) fn surface(catalog: &TabCatalog, method: &str, params: &Value) -> Outcome {
    let id = text_param(params, "id")?.ok_or_else(|| bad("id is needed"))?;
    if catalog.info(id).is_none() {
        return Err((NOT_FOUND, format!("this host has no panel tab {id}")));
    }
    let reply = if method == "panel_tabs/render" {
        let folder = text_param(params, "folder")?.map(str::to_owned);
        let state = object(params, "state")?;
        catalog.surface(id, |tab, info, reach| {
            tab.render(
                RenderRequest::new(id.to_owned(), folder, info.place, state),
                reach,
            )
        })
    } else {
        let name = text_param(params, "name")?
            .filter(|name| !name.is_empty())
            .ok_or_else(|| bad("name is needed"))?;
        let surface_id = text_param(params, "surfaceId")?
            .filter(|id| !id.is_empty())
            .ok_or_else(|| bad("surfaceId is needed"))?;
        let action = SurfaceAction::new(
            name.to_owned(),
            surface_id.to_owned(),
            object(params, "context")?,
        );
        catalog.surface(id, |tab, _, reach| tab.act(action, reach))
    }
    .map_err(|why| (REFUSED, why))?;
    if reply.len() > MAX_SURFACE_BYTES {
        return Err((
            REFUSED,
            format!("the panel tab reply exceeds {MAX_SURFACE_BYTES} bytes"),
        ));
    }
    let messages =
        serde_json::from_str::<Vec<serde_json::Map<String, Value>>>(&reply).map_err(|_| {
            (
                REFUSED,
                "the panel tab reply is not a JSON array of messages".to_owned(),
            )
        })?;
    Ok(json!({"id": id, "messages": messages}))
}

#[cfg(test)]
mod tests;
