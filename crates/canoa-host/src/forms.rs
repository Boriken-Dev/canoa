//! Forms a provider describes with a guatiao schema and a guatiao-intake form: the speech providers' settings, a profile item's
//! values, a catalog source's fields. One description, one renderer in the application; what each kind does with the values differs.
#![allow(clippy::std_instead_of_alloc, reason = "the host is std's")]

use std::collections::BTreeSet;

use coqui_acp_api::guatiao::schema::{SchemaDoc, SchemaRef, validate_map};
use coqui_acp_api::guatiao::{Alloc, FromValue, Map as Members, Schema, Value as Described};
use guatiao_intake::Screen;
use serde_json::{Map, Value};

/// The JSON a described `value` (a schema, a form) is answered as.
pub(crate) fn json_of(value: &Described) -> Result<Value, String> {
    serde_json::to_value(guatiao_serde::Serializable::from(value)).map_err(|why| why.to_string())
}

/// The members of a provider's settings (a guatiao map) as the JSON object a table or an answer holds.
pub(crate) fn object_of(members: &Members) -> Result<Map<String, Value>, String> {
    match json_of(&Described::from(members.clone()))? {
        Value::Object(object) => Ok(object),
        _ => Err("settings are not an object".to_owned()),
    }
}

/// The members a JSON object holds, as the guatiao map a provider's kind takes.
pub(crate) fn members_in(object: &Map<String, Value>) -> Result<Members, String> {
    let held = guatiao_serde::adapt::to_value_in(&Value::Object(object.clone()), Alloc::rust())
        .map_err(|_| "its values cannot be read".to_owned())?;
    Members::try_from(held).map_err(|_| "its values are not an object".to_owned())
}

/// The schema of the settings `S`.
pub(crate) fn schema_of<S: Schema>() -> Result<Value, String> {
    let value = S::schema().map_err(|error| error.to_string())?;
    json_of(&value)
}

/// The form of the settings `S`.
pub(crate) fn form_of<S: Screen>() -> Result<Value, String> {
    let value = S::form(Alloc::rust()).map_err(|error| error.to_string())?;
    json_of(&value)
}

/// `schema`, the JSON a provider's description is answered as, as an editable guatiao schema; none when it is not one.
fn doc_of(schema: &Value) -> Option<SchemaDoc> {
    let held = guatiao_serde::adapt::to_value_in(schema, Alloc::rust()).ok()?;
    SchemaDoc::from_value(&held).ok()
}

/// The settings a schema marks as secrets: a read never answers them.
pub(crate) fn secrets_of(schema: &Value) -> BTreeSet<String> {
    doc_of(schema)
        .map(|doc| {
            doc.properties()
                .filter(|(_, field)| field.write_only() || field.sensitive())
                .map(|(key, _)| key.to_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// The names of the members a schema declares.
pub(crate) fn members_of(schema: &Value) -> BTreeSet<String> {
    doc_of(schema)
        .map(|doc| doc.properties().map(|(key, _)| key.to_owned()).collect())
        .unwrap_or_default()
}

/// The settings a schema marks with the annotation `note` set to true (`x-from-secret`).
pub(crate) fn marked(schema: &Value, note: &str) -> BTreeSet<String> {
    doc_of(schema)
        .map(|doc| {
            doc.properties()
                .filter(|(_, field)| {
                    field
                        .extra(note)
                        .is_some_and(|mark| bool::from_value(mark) == Ok(true))
                })
                .map(|(key, _)| key.to_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// Whether `values` fit `schema`: every key a member, every value of its member's type, every required member there.
pub(crate) fn check(schema: Option<&Described>, values: &Map<String, Value>) -> Result<(), String> {
    let Some(schema) = schema else {
        return match values.keys().next() {
            Some(name) => Err(format!("{name} is not a setting here")),
            None => Ok(()),
        };
    };
    let schema = SchemaRef::new(schema).ok_or("its schema is not a schema of an object")?;
    let held = guatiao_serde::adapt::to_value_in(&Value::Object(values.clone()), Alloc::rust())
        .map_err(|_| "its values cannot be read".to_owned())?;
    validate_map(schema, &held).map_err(|why| why.to_string())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "host": {"type": "string"},
                "token": {"type": "string", "writeOnly": true},
                "key": {"type": "string", "x-sensitive": true},
                "other": {"type": "string", "x-from-secret": true},
                "off": {"type": "string", "x-from-secret": false},
            },
        })
    }

    #[test]
    fn a_schema_is_read_for_its_members_its_secrets_and_a_mark_without_indexing_it() {
        let members = members_of(&schema());
        assert_eq!(members.len(), 5);
        assert!(members.contains("host"));
        let secrets: Vec<String> = secrets_of(&schema()).into_iter().collect();
        assert_eq!(secrets, ["key", "token"], "either mark is a secret");
        let marked = marked(&schema(), "x-from-secret");
        assert_eq!(marked.into_iter().collect::<Vec<_>>(), ["other"]);
        assert!(members_of(&json!("no schema")).is_empty());
        assert!(secrets_of(&Value::Null).is_empty());
    }
}
