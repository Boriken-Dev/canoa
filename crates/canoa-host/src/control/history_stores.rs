//! `history/stores`, `history/sessions`, `history/test`, `history/copy` and `history/delete`: the places sessions are kept, listed,
//! tried, copied between and removed from. The person's alone, over the app's own link, as the other history methods are.

use serde_json::Value;

use super::{REFUSED, bad, text_param};
use crate::history::{Bytes, Conflict, Copy, Place, StoreError};

/// Sessions one `history/copy` or `history/delete` names.
const MAX_SESSIONS: usize = 1000;
/// Sessions one page of `history/sessions` holds.
const MAX_PAGE: u32 = 200;

fn ids(params: &Value, key: &str) -> Result<Option<Vec<String>>, (i32, String)> {
    let Some(value) = params.get(key).filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    let list = value
        .as_array()
        .ok_or_else(|| bad(&format!("{key} is a list of session ids")))?;
    if list.len() > MAX_SESSIONS {
        return Err(bad(&format!("{key} is at most {MAX_SESSIONS} sessions")));
    }
    list.iter()
        .map(|each| {
            each.as_str()
                .map(str::to_owned)
                .ok_or_else(|| bad(&format!("{key} is a list of session ids")))
        })
        .collect::<Result<_, _>>()
        .map(Some)
}

/// A place a request names, owned: a store by name, or a draft (a provider and its settings).
enum Named {
    Store(String),
    Draft { provider: String, settings: String },
}

impl Named {
    fn place(&self) -> Place<'_> {
        match self {
            Self::Store(name) => Place::Named(name),
            Self::Draft { provider, settings } => Place::Draft { provider, settings },
        }
    }
}

/// The settings of a draft: an object, or the text of one; none is no settings.
fn settings_of(value: Option<&Value>) -> Result<String, (i32, String)> {
    match value {
        None | Some(Value::Null) => Ok("{}".to_owned()),
        Some(Value::String(text)) => Ok(text.clone()),
        Some(object @ Value::Object(_)) => Ok(object.to_string()),
        Some(_) => Err(bad("settings is an object")),
    }
}

/// `params[key]` as a place: a store's name, or `{"provider", "settings"?}`.
fn place_param(params: &Value, key: &str) -> Result<Option<Named>, (i32, String)> {
    match params.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(name)) => Ok(Some(Named::Store(name.clone()))),
        Some(Value::Object(draft)) => {
            let provider = draft
                .get("provider")
                .and_then(Value::as_str)
                .ok_or_else(|| bad(&format!("{key} names a provider")))?;
            Ok(Some(Named::Draft {
                provider: provider.to_owned(),
                settings: settings_of(draft.get("settings"))?,
            }))
        }
        Some(_) => Err(bad(&format!(
            "{key} is a store's name, or a provider and its settings"
        ))),
    }
}

impl super::Control {
    pub(super) fn history_places(
        &self,
        method: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        let moves = self
            .history
            .as_ref()
            .ok_or_else(|| (REFUSED, StoreError::Off.to_string()))?;
        let store = &moves.store;
        match method {
            "history/stores" => Ok(store.stores_answer()),
            "history/sessions" => {
                let place = place_param(params, "store")?
                    .unwrap_or_else(|| Named::Store(store.primary_name().to_owned()));
                let limit = match params.get("limit") {
                    None | Some(Value::Null) => 50,
                    Some(value) => value
                        .as_u64()
                        .and_then(|n| u32::try_from(n).ok())
                        .filter(|n| (1..=MAX_PAGE).contains(n))
                        .ok_or_else(|| bad(&format!("limit is 1 to {MAX_PAGE}")))?,
                };
                store
                    .sessions_answer(
                        place.place(),
                        text_param(params, "harness")?,
                        text_param(params, "text")?,
                        limit,
                        text_param(params, "after")?.map(str::to_owned),
                    )
                    .map_err(|why| (REFUSED, why))
            }
            "history/sql" => {
                let place = place_param(params, "store")?
                    .unwrap_or_else(|| Named::Store(store.primary_name().to_owned()));
                let text = text_param(params, "text")?.ok_or_else(|| bad("text is needed"))?;
                let given = match params.get("params") {
                    None | Some(Value::Null) => Vec::new(),
                    Some(Value::Array(list)) => list.clone(),
                    Some(_) => return Err(bad("params is a list")),
                };
                let max_rows = match params.get("max_rows") {
                    None | Some(Value::Null) => 1000,
                    Some(value) => value
                        .as_u64()
                        .and_then(|n| usize::try_from(n).ok())
                        .filter(|n| *n > 0)
                        .ok_or_else(|| bad("max_rows is at least 1"))?,
                };
                store
                    .sql_answer(place.place(), text, &given, max_rows)
                    .map_err(|why| (REFUSED, why))
            }
            "history/test" => {
                // A store of the configuration by its name, or a draft: a provider and its settings.
                let (provider, settings) = if let Some(name) = text_param(params, "name")? {
                    store.place_of(name).map_err(|why| (REFUSED, why))?
                } else {
                    let provider = text_param(params, "provider")?
                        .ok_or_else(|| bad("provider or name is needed"))?;
                    (provider.to_owned(), settings_of(params.get("settings"))?)
                };
                Ok(store.test_answer(&provider, &settings))
            }
            "history/copy" => {
                let from = place_param(params, "from")?.ok_or_else(|| bad("from is needed"))?;
                let to = place_param(params, "to")?.ok_or_else(|| bad("to is needed"))?;
                let on_conflict = match text_param(params, "on_conflict")? {
                    None => Conflict::Skip,
                    Some(name) => Conflict::named(name)
                        .ok_or_else(|| bad("on_conflict is skip, replace or fail"))?,
                };
                let attachments = match text_param(params, "attachments")? {
                    None => Bytes::Embed,
                    Some(name) => Bytes::named(name)
                        .ok_or_else(|| bad("attachments is embed, digest or skip"))?,
                };
                let dry_run = match params.get("dry_run") {
                    None | Some(Value::Null) => false,
                    Some(Value::Bool(flag)) => *flag,
                    Some(_) => return Err(bad("dry_run is true or false")),
                };
                let copy = Copy {
                    from: from.place(),
                    to: to.place(),
                    ids: ids(params, "sessions")?,
                    on_conflict,
                    attachments,
                    dry_run,
                };
                store.copy_answer(&copy).map_err(|why| (REFUSED, why))
            }
            _ => {
                let list = ids(params, "sessions")?.ok_or_else(|| bad("sessions is needed"))?;
                store.delete_answer(&list).map_err(|why| (REFUSED, why))
            }
        }
    }
}
