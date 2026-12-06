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

/// A provider's schema as guatiao's own value, kept whole until it is answered: a read goes through [`SchemaDoc`], and only the
/// control wire turns it into JSON (a `null` when none was described).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Doc(Described);

impl Doc {
    /// What a provider described, as it described it.
    pub(crate) fn new(schema: Described) -> Self {
        Self(schema)
    }

    /// What a provider described, or the null a provider that described nothing is answered with.
    pub(crate) fn maybe(schema: Option<&Described>) -> Self {
        schema.map_or_else(Self::default, |schema| Self(schema.clone()))
    }

    /// A schema written as JSON, for a test or a description that arrives as JSON.
    pub(crate) fn from_json(schema: &Value) -> Self {
        Self(guatiao_serde::adapt::to_value_in(schema, Alloc::rust()).unwrap_or_default())
    }

    /// The schema the settings `S` derive.
    pub(crate) fn of<S: Schema>() -> Result<Self, String> {
        S::schema().map(Self).map_err(|error| error.to_string())
    }

    /// The schema as an editable document; none when it is not a schema.
    pub(crate) fn doc(&self) -> Option<SchemaDoc> {
        SchemaDoc::from_value(&self.0).ok()
    }

    /// The settings it marks as secrets: a read never answers them.
    pub(crate) fn secrets(&self) -> BTreeSet<String> {
        self.doc()
            .map(|doc| {
                doc.properties()
                    .filter(|(_, field)| field.write_only() || field.sensitive())
                    .map(|(key, _)| key.to_owned())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The names of the members it declares.
    pub(crate) fn members(&self) -> BTreeSet<String> {
        self.doc()
            .map(|doc| doc.properties().map(|(key, _)| key.to_owned()).collect())
            .unwrap_or_default()
    }

    /// The settings it marks with the annotation `note` set to true (`x-from-secret`).
    pub(crate) fn marked(&self, note: &str) -> BTreeSet<String> {
        self.doc()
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
}

impl serde::Serialize for Doc {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        guatiao_serde::Serializable::from(&self.0).serialize(serializer)
    }
}

impl<'de> serde::Deserialize<'de> for Doc {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        <Value as serde::Deserialize>::deserialize(deserializer).map(|json| Self::from_json(&json))
    }
}

/// A provider's form (a guatiao-intake form document) as guatiao's own value, kept whole until the control wire answers (a `null`
/// when none was described).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Form(Described);

impl Form {
    /// What a provider described, as it described it.
    pub(crate) fn new(form: Described) -> Self {
        Self(form)
    }

    /// What a provider described, or the null a provider that described nothing is answered with.
    pub(crate) fn maybe(form: Option<&Described>) -> Self {
        form.map_or_else(Self::default, |form| Self(form.clone()))
    }

    /// A form written as JSON, for a test or a description that arrives as JSON.
    pub(crate) fn from_json(form: &Value) -> Self {
        Self(guatiao_serde::adapt::to_value_in(form, Alloc::rust()).unwrap_or_default())
    }

    /// The form of the settings `S`.
    pub(crate) fn of<S: Screen>() -> Result<Self, String> {
        S::form(Alloc::rust())
            .map(Self)
            .map_err(|error| error.to_string())
    }

    /// The form as the JSON the wire carries, for a test.
    #[cfg(test)]
    pub(crate) fn json(&self) -> Value {
        json_of(&self.0).unwrap_or(Value::Null)
    }
}

impl serde::Serialize for Form {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        guatiao_serde::Serializable::from(&self.0).serialize(serializer)
    }
}

impl<'de> serde::Deserialize<'de> for Form {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        <Value as serde::Deserialize>::deserialize(deserializer).map(|json| Self::from_json(&json))
    }
}

/// The schema of the settings `S`.
pub(crate) fn schema_of<S: Schema>() -> Result<Doc, String> {
    Doc::of::<S>()
}

/// The form of the settings `S`.
pub(crate) fn form_of<S: Screen>() -> Result<Form, String> {
    Form::of::<S>()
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
        let doc = Doc::from_json(&schema());
        let members = doc.members();
        assert_eq!(members.len(), 5);
        assert!(members.contains("host"));
        let secrets: Vec<String> = doc.secrets().into_iter().collect();
        assert_eq!(secrets, ["key", "token"], "either mark is a secret");
        let marked = doc.marked("x-from-secret");
        assert_eq!(marked.into_iter().collect::<Vec<_>>(), ["other"]);
        assert!(Doc::from_json(&json!("no schema")).members().is_empty());
        assert!(Doc::default().secrets().is_empty());
        assert_eq!(
            serde_json::to_value(&doc).expect("JSON"),
            schema(),
            "the wire is the schema it was read from"
        );
    }
}
