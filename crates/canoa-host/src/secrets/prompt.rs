//! The forms that put a secret to the person: the value (or the password) they type, and how long the host keeps it. A form is
//! the schema the person's app draws and seals the answer to, so the field that holds the secret is marked as one.
//!
//! The keeps are the vault's, and a host adds or drops one by its settings, so the choice is a list written when the form is asked
//! for, not a fixed set of variants.

use canoa::connection_layer::KEEP_FIELD;
use guatiao::ToValue;
use guatiao::schema::{FieldBuilder, KindBuilder, SchemaBuilder};

/// The keep a form names first when the vault offers none.
const FALLBACK_KEEP: &str = "session";

/// One way to keep a typed value: its id and its name for people.
#[derive(ToValue, Debug, Clone, PartialEq, Eq)]
pub(super) struct KeepChoice {
    #[map(rename = "const")]
    pub(super) id: String,
    pub(super) title: String,
}

/// The form that asks for one secret, by its field's name and title, for the same once more as `again` when it is a new one, and, when
/// `keeps` is given, how long to keep it (the first of them is what the form starts at).
///
/// # Errors
///
/// When the schema cannot be written.
pub(super) fn form(
    secret: (&str, &str),
    again: Option<(&str, &str)>,
    keeps: Option<&[KeepChoice]>,
) -> Result<String, String> {
    let mut schema = SchemaBuilder::new();
    for (field, title) in core::iter::once(secret).chain(again) {
        schema = schema.field(
            FieldBuilder::new(field, KindBuilder::string())
                .title(title)
                .sensitive()
                .required(),
        );
    }
    if let Some(keeps) = keeps {
        let first = keeps.first().map_or(FALLBACK_KEEP, |keep| keep.id.as_str());
        let choices = keeps.to_value().map_err(|why| why.to_string())?;
        schema = schema.field(
            FieldBuilder::new(KEEP_FIELD, KindBuilder::string())
                .title("Keep it")
                .option("oneOf", choices)
                .default(first),
        );
    }
    let schema = schema.finish().map_err(|why| why.to_string())?;
    serde_json::to_string(&guatiao_serde::Serializable::from(&schema))
        .map_err(|why| why.to_string())
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use canoa::connection_layer::{PASSWORD_AGAIN_FIELD, PASSWORD_FIELD, VALUE_FIELD};

    fn keeps() -> Vec<KeepChoice> {
        vec![
            KeepChoice {
                id: "session".to_owned(),
                title: "Until this session ends".to_owned(),
            },
            KeepChoice {
                id: "once".to_owned(),
                title: "Just this once".to_owned(),
            },
        ]
    }

    /// What the hand-written forms said, member for member: the person's app reads these keys.
    #[test]
    fn the_value_form_says_what_the_hand_written_one_did() {
        let text = form((VALUE_FIELD, "Value"), None, Some(&keeps())).expect("writes");
        let schema: Value = serde_json::from_str(&text).expect("JSON");
        assert_eq!(schema["type"], "object");
        assert_eq!(schema["required"], json!(["value"]));
        let value = &schema["properties"]["value"];
        assert_eq!(
            (&value["type"], &value["writeOnly"], &value["title"]),
            (&json!("string"), &json!(true), &json!("Value"))
        );
        let keep = &schema["properties"]["keep"];
        assert_eq!(keep["type"], "string");
        assert_eq!(keep["title"], "Keep it");
        assert_eq!(keep["default"], "session");
        assert_eq!(
            keep["oneOf"],
            json!([
                {"const": "session", "title": "Until this session ends"},
                {"const": "once", "title": "Just this once"},
            ])
        );
    }

    #[test]
    fn a_form_without_keeps_asks_for_the_secret_alone_and_the_password_form_names_its_field() {
        let alone: Value =
            serde_json::from_str(&form((VALUE_FIELD, "Value"), None, None).expect("writes"))
                .expect("JSON");
        assert!(alone["properties"].get("keep").is_none(), "{alone}");
        let password: Value = serde_json::from_str(
            &form((PASSWORD_FIELD, "Password"), None, Some(&keeps())).expect("writes"),
        )
        .expect("JSON");
        assert_eq!(password["required"], json!(["secret"]));
        assert_eq!(password["properties"]["secret"]["title"], "Password");
        assert_eq!(password["properties"]["secret"]["writeOnly"], true);
    }

    /// Every text of the forms the host puts for a value or a password, with each way to keep one it offers, has a Spanish word in
    /// the tables of this build.
    #[test]
    fn every_text_of_the_forms_has_a_spanish_word() {
        use super::super::settings::Keep;
        let keeps: Vec<KeepChoice> = [
            Keep::Once,
            Keep::Session,
            Keep::Close,
            Keep::Store,
            Keep::Ttl(15 * 60),
            Keep::Ttl(60 * 60),
            Keep::Ttl(8 * 60 * 60),
            Keep::Ttl(24 * 60 * 60),
            Keep::Ttl(90),
        ]
        .into_iter()
        .map(|keep| KeepChoice {
            id: keep.id(),
            title: keep.label(),
        })
        .collect();
        let table = crate::words::all().get("es").expect("a Spanish table");
        let again = (PASSWORD_AGAIN_FIELD, "The same password again");
        for (field, title, again) in [
            (VALUE_FIELD, "Value", None),
            (PASSWORD_FIELD, "Password", None),
            (PASSWORD_FIELD, "New password", Some(again)),
        ] {
            let text = form((field, title), again, Some(&keeps)).expect("writes");
            let schema: Value = serde_json::from_str(&text).expect("JSON");
            let unsaid: Vec<String> = canoa::texts::shown(&schema)
                .into_iter()
                .filter(|text| canoa::texts::said(table, text).is_none())
                .collect();
            assert!(unsaid.is_empty(), "{field}: no Spanish word for {unsaid:?}");
        }
    }
    #[test]
    fn a_form_with_an_empty_list_of_keeps_starts_at_the_session() {
        let form: Value =
            serde_json::from_str(&form((VALUE_FIELD, "Value"), None, Some(&[])).expect("writes"))
                .expect("JSON");
        assert_eq!(form["properties"]["keep"]["default"], "session");
        assert_eq!(form["properties"]["keep"]["oneOf"], json!([]));
    }
}
