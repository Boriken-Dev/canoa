//! JSON text to and from the derived structs of a kind's slots.
//!
//! A slot that carries a provider's settings, a control method's parameters, a tool's arguments or a form's values holds JSON
//! text. These functions are the one place that text becomes a struct (`FromValue`) and a struct becomes text (`ToValue`), so a
//! provider never indexes a JSON value by key. A refusal names the member that did not fit, with the path of a nested one.

use alloc::string::{String, ToString};

use guatiao::{FromValue, Schema, ToValue};

/// Reads `text`, the text of a JSON value, as a `T`.
///
/// # Errors
///
/// Why `text` is not JSON, or which member does not fit `T` and how (`topic: no value`, `retries is a string where an integer was
/// needed`).
pub fn from_json<T: FromValue>(text: &str) -> Result<T, String> {
    let mut reader = serde_json::Deserializer::from_str(text);
    let value =
        guatiao_serde::from_serde(&mut reader).map_err(|why| alloc::format!("not JSON: {why}"))?;
    reader
        .end()
        .map_err(|why| alloc::format!("not JSON: {why}"))?;
    T::from_value(&value).map_err(|why| why.to_string())
}

/// [`from_json`] where blank text stands for an object with no members, which is what a slot holds when the caller sent nothing.
///
/// # Errors
///
/// As [`from_json`].
pub fn from_object<T: FromValue>(text: &str) -> Result<T, String> {
    from_json(if text.trim().is_empty() { "{}" } else { text })
}

/// `value` as JSON text.
///
/// # Errors
///
/// When `value` has a member that has no JSON form.
pub fn to_json<T: ToValue>(value: &T) -> Result<String, String> {
    let value = value.to_value().map_err(|why| why.to_string())?;
    serde_json::to_string(&guatiao_serde::Serializable::from(&value)).map_err(|why| why.to_string())
}

/// The JSON Schema of `T`, as JSON text: what a tool's `input_schema` and an API's body description hold.
///
/// # Errors
///
/// When `T`'s schema cannot be written.
pub fn schema_json<T: Schema>() -> Result<String, String> {
    let schema = T::schema().map_err(|why| why.to_string())?;
    serde_json::to_string(&guatiao_serde::Serializable::from(&schema))
        .map_err(|why| why.to_string())
}

#[cfg(test)]
mod tests {
    use guatiao::{FromValue, Schema, ToValue};

    use super::*;

    #[derive(ToValue, FromValue, Schema, Debug, PartialEq)]
    struct Sample {
        /// The name.
        name: String,
        /// How many.
        count: Option<u64>,
        #[map(default)]
        tags: Vec<String>,
    }

    #[test]
    fn a_struct_reads_from_text_and_back() {
        let sample: Sample = from_json(r#"{"name":"a","count":7,"tags":["x"],"other":1}"#).unwrap();
        assert_eq!(
            sample,
            Sample {
                name: "a".into(),
                count: Some(7),
                tags: vec!["x".into()],
            }
        );
        let again: Sample = from_json(&to_json(&sample).unwrap()).unwrap();
        assert_eq!(again, sample);
    }

    #[test]
    fn a_wrong_type_names_the_member() {
        let why = from_json::<Sample>(r#"{"name":"a","count":"many"}"#).unwrap_err();
        assert!(why.contains("count"), "{why}");
        let why = from_json::<Sample>(r"{}").unwrap_err();
        assert!(why.contains("name"), "{why}");
    }

    #[test]
    fn text_that_is_not_json_is_refused() {
        assert!(
            from_json::<Sample>("{")
                .unwrap_err()
                .starts_with("not JSON")
        );
        assert!(
            from_json::<Sample>(r#"{"name":"a"} x"#)
                .unwrap_err()
                .starts_with("not JSON")
        );
    }

    #[test]
    fn blank_text_is_an_empty_object() {
        assert!(from_object::<Sample>("  ").unwrap_err().contains("name"));
        assert_eq!(
            from_object::<Vec<String>>("[]").unwrap(),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_schema_is_a_json_schema_of_an_object() {
        let schema: serde_json::Value =
            serde_json::from_str(&schema_json::<Sample>().unwrap()).unwrap();
        assert_eq!(schema["type"], "object");
        assert!(schema["properties"]["name"].is_object());
    }
}
