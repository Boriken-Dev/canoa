//! Forms a provider describes with a guatiao schema and a guatiao-intake form: the speech providers' settings, a profile item's
//! values, a catalog source's fields. One description, one renderer in the application; what each kind does with the values differs.
#![allow(clippy::std_instead_of_alloc, reason = "the host is std's")]

use std::collections::BTreeSet;

use coqui_acp_api::guatiao::schema::{
    SchemaDoc, SchemaRef, UnredactError, destinations_changed, inline_refs, redact, unredact,
    validate_map,
};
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

    /// `whole` with every secret the schema marks, at any depth, replaced by the placeholder: what an answer may carry. A value the
    /// schema does not describe is hidden whole.
    pub(crate) fn redact(&self, whole: &Map<String, Value>) -> Result<Map<String, Value>, String> {
        // A section that describes no values (a page of rows kept by a service) has none to show.
        if self == &Self::default() {
            return Ok(Map::new());
        }
        let schema = self.inlined()?;
        let schema = SchemaRef::new(&schema).ok_or("its schema is not a schema of an object")?;
        let hidden = redact(
            schema,
            &Described::from(members_in(whole)?),
            canoa::settings_section::SECRET_PLACEHOLDER,
        )
        .map_err(|why| why.to_string())?;
        match json_of(&hidden)? {
            Value::Object(object) => Ok(object),
            _ => Err("settings are not an object".to_owned()),
        }
    }

    /// The public addresses marked by this form.
    pub(crate) fn destination(
        &self,
        provider: &str,
        values: &Map<String, Value>,
    ) -> Result<canoa::destination::Destination, String> {
        let schema = if self == &Self::default() {
            Value::Null
        } else {
            json_of(&self.inlined()?)?
        };
        Ok(canoa::destination::destination(provider, &schema, values))
    }

    /// Checks the settings while each saved secret still has its placeholder.
    pub(crate) fn check_kept(
        &self,
        rule: canoa::destination::Keep,
        submitted: &Map<String, Value>,
        stored: &Map<String, Value>,
    ) -> Result<(), canoa::destination::Refused> {
        let described = self.inlined().unwrap_or_default();
        let schema = json_of(&described).unwrap_or(Value::Null);
        canoa::destination::check_kept(rule, &schema, stored, submitted)?;
        if rule == canoa::destination::Keep::Settings
            && let Some(schema) = SchemaRef::new(&described)
        {
            let names: BTreeSet<_> = schema
                .fields()
                .filter(|field| field.is_secret_name())
                .map(|field| field.key())
                .collect();
            if let Some(first) = names.first() {
                let refuse = |key: &str, by: &str| canoa::destination::Refused {
                    secret: key.to_owned(),
                    setting: by.to_owned(),
                    why: canoa::destination::Why::Named,
                };
                let submitted = members_in(submitted).map_err(|_| refuse(first, first))?;
                let stored = members_in(stored).map_err(|_| refuse(first, first))?;
                let changed = destinations_changed(
                    schema,
                    &Described::from(submitted),
                    &Described::from(stored),
                    canoa::settings_section::SECRET_PLACEHOLDER,
                )
                .map_err(|_| refuse(first, first))?;
                if let Some(bound) = changed
                    .iter()
                    .find(|bound| names.contains(bound.key.as_str()))
                {
                    return Err(refuse(
                        &bound.key,
                        bound.by.as_deref().unwrap_or(&bound.key),
                    ));
                }
            }
        }
        Ok(())
    }

    /// Resolves each placeholder against the settings the form showed.
    pub(crate) fn unredact(
        &self,
        submitted: &Map<String, Value>,
        stored: &Map<String, Value>,
    ) -> Result<Map<String, Value>, String> {
        let schema = self.inlined()?;
        let schema = SchemaRef::new(&schema).ok_or("its schema is not a schema of an object")?;
        let kept = unredact(
            schema,
            &Described::from(members_in(submitted)?),
            &Described::from(members_in(stored)?),
            canoa::settings_section::SECRET_PLACEHOLDER,
        )
        .map_err(|why| match why {
            UnredactError::Refused(list) if list.iter().all(|bound| bound.by.is_none()) => {
                "a secret was left as it was but none is kept".to_owned()
            }
            other => other.to_string(),
        })?;
        match json_of(&kept)? {
            Value::Object(object) => Ok(object),
            _ => Err("settings are not an object".to_owned()),
        }
    }

    /// The schema with every `$ref` replaced by what it points to, so a mark on a definition is seen.
    fn inlined(&self) -> Result<Described, String> {
        inline_refs(&self.0).map_err(|why| why.to_string())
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

    fn object(value: Value) -> Map<String, Value> {
        value.as_object().expect("an object").clone()
    }

    #[test]
    fn redacting_then_unredacting_an_unchanged_form_gives_the_stored_values_back() {
        let doc = Doc::from_json(&schema());
        let stored = object(json!({"host": "h", "token": "t0", "key": "k0"}));
        let shown = doc.redact(&stored).expect("redacted");
        let shown_text = serde_json::to_string(&shown).expect("JSON");
        assert!(
            !shown_text.contains("t0") && !shown_text.contains("k0"),
            "{shown_text}"
        );
        assert_eq!(shown["token"], "[redacted]");
        assert_eq!(shown["host"], "h");
        assert_eq!(doc.unredact(&shown, &stored).expect("kept"), stored);
        // Text replaces, and a secret left out stays out.
        let sent = object(json!({"host": "h", "token": "new"}));
        assert_eq!(
            doc.unredact(&sent, &stored).expect("kept"),
            object(json!({"host": "h", "token": "new"}))
        );
        // A placeholder where nothing is stored cannot be meant.
        let error = doc
            .unredact(&shown, &object(json!({"host": "h"})))
            .expect_err("unpaired");
        assert!(
            !error.contains("[redacted]") && error.contains("none is kept"),
            "{error}"
        );
    }

    #[test]
    fn a_description_with_no_schema_shows_no_values() {
        let stored = object(json!({"host": "h"}));
        assert_eq!(Doc::default().redact(&stored), Ok(Map::new()));
        assert!(
            Doc::from_json(&json!("no schema")).redact(&stored).is_err(),
            "a schema that is not one is still refused"
        );
    }

    #[test]
    fn a_ref_schema_hides_only_the_member_its_definition_marks() {
        let doc = Doc::from_json(&json!({
            "type": "object",
            "properties": {
                "name": {"type": "string"},
                "login": {"$ref": "#/$defs/login"},
            },
            "$defs": {"login": {
                "type": "object",
                "properties": {
                    "user": {"type": "string"},
                    "password": {"type": "string", "writeOnly": true},
                },
            }},
        }));
        let stored = object(json!({"name": "n", "login": {"user": "u", "password": "pw"}}));
        let shown = doc.redact(&stored).expect("redacted");
        assert_eq!(
            Value::Object(shown),
            json!({"name": "n", "login": {"user": "u", "password": "[redacted]"}})
        );
    }
}
