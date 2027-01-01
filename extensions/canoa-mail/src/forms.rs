//! What the mail crate asks of a backend's schema: which settings are secrets, how they are hidden and kept, and whether a setting exists.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "the sets are std's"
)]

use std::collections::BTreeSet;

use canoa::settings_section::SECRET_PLACEHOLDER;
use coqui_acp_api::guatiao::schema::{SchemaRef, UnredactError};
use coqui_acp_api::guatiao::schema::{
    inline_refs, redact as guatiao_redact, unredact as guatiao_unredact,
};
use coqui_acp_api::guatiao::{Alloc, Value as Described};
use serde_json::{Map, Value as JsonValue};

/// The settings a schema marks as secrets: a read never answers them.
pub(crate) fn secrets_of(schema: &Described) -> BTreeSet<String> {
    let inlined = inline_refs(schema).ok();
    SchemaRef::new(inlined.as_ref().unwrap_or(schema))
        .map(|schema| {
            schema
                .fields()
                .filter(|field| field.is_secret())
                .map(|field| field.key().to_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// Whether the schema has a setting called `key`.
pub(crate) fn takes(schema: &Described, key: &str) -> bool {
    SchemaRef::new(schema).is_some_and(|schema| schema.find(key).is_some())
}

/// `settings` with every secret `schema` marks, at any depth, replaced by the placeholder, and a value it does not describe hidden
/// whole.
pub(crate) fn redact(
    schema: &Described,
    settings: &Map<String, JsonValue>,
) -> Result<Map<String, JsonValue>, String> {
    let schema = inline_refs(schema).map_err(|why| why.to_string())?;
    let schema = SchemaRef::new(&schema).ok_or("its schema is not a schema of an object")?;
    let hidden = guatiao_redact(schema, &held(settings)?, SECRET_PLACEHOLDER)
        .map_err(|why| why.to_string())?;
    object(&hidden)
}

/// What `submitted` means once each placeholder at a secret is replaced by what `stored` holds there. A placeholder with nothing
/// stored is refused.
pub(crate) fn unredact(
    schema: &Described,
    submitted: &Map<String, JsonValue>,
    stored: &Map<String, JsonValue>,
) -> Result<Map<String, JsonValue>, String> {
    let schema = inline_refs(schema).map_err(|why| why.to_string())?;
    let schema = SchemaRef::new(&schema).ok_or("its schema is not a schema of an object")?;
    let kept = guatiao_unredact(
        schema,
        &held(submitted)?,
        &held(stored)?,
        SECRET_PLACEHOLDER,
    )
    .map_err(|why| match why {
        UnredactError::Refused(list) if list.iter().all(|bound| bound.by.is_none()) => {
            "a secret was left as it was but none is kept".to_owned()
        }
        other => other.to_string(),
    })?;
    object(&kept)
}

pub(crate) fn expanded(schema: Option<&Described>) -> Result<JsonValue, String> {
    let Some(schema) = schema else {
        return Ok(JsonValue::Null);
    };
    let schema = inline_refs(schema).map_err(|why| why.to_string())?;
    serde_json::to_value(guatiao_serde::Serializable::from(&schema)).map_err(|why| why.to_string())
}

fn held(settings: &Map<String, JsonValue>) -> Result<Described, String> {
    guatiao_serde::adapt::to_value_in(&JsonValue::Object(settings.clone()), Alloc::rust())
        .map_err(|_| "its settings cannot be read".to_owned())
}

fn object(value: &Described) -> Result<Map<String, JsonValue>, String> {
    match serde_json::to_value(guatiao_serde::Serializable::from(value))
        .map_err(|why| why.to_string())?
    {
        JsonValue::Object(object) => Ok(object),
        _ => Err("settings are not an object".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_is_a_field_either_mark_hides_and_a_nested_group_is_none() {
        for mark in ["writeOnly", "x-sensitive"] {
            let schema = guatiao_serde::from_serde(serde_json::json!({
                "type": "object",
                "properties": {
                    "limits": {"$ref": "#/$defs/Limits"},
                    "token": {"anyOf": [{"type": "string", mark: true}, {"type": "null"}]},
                },
                "$defs": {"Limits": {"type": "object", "properties": {"most": {"type": "integer"}}}},
            }))
            .expect("a schema");
            assert_eq!(
                secrets_of(&schema),
                BTreeSet::from(["token".to_owned()]),
                "{mark}"
            );
        }
    }
}
