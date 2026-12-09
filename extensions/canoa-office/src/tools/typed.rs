//! JSON text to and from the derived structs of the tools: arguments are read into a struct, results are written from one, and a
//! tool's input schema is its arguments struct's, so what the agent is told and what is read are one.

use guatiao::schema::SchemaDoc;
use guatiao::{FromValue, Schema, ToValue};

/// Reads `text` (JSON; blank for no arguments) as an `A`.
///
/// # Errors
///
/// Why the text is not JSON, or which member does not fit `A`.
pub fn from_object<A: FromValue>(text: &str) -> Result<A, String> {
    let text = if text.trim().is_empty() { "{}" } else { text };
    let mut reader = serde_json::Deserializer::from_str(text);
    let value = guatiao_serde::from_serde(&mut reader).map_err(|why| format!("not JSON: {why}"))?;
    reader.end().map_err(|why| format!("not JSON: {why}"))?;
    A::from_value(&value).map_err(|why| why.to_string())
}

/// `value` as JSON text.
///
/// # Errors
///
/// When a member has no JSON form.
pub fn to_json<R: ToValue>(value: &R) -> Result<String, String> {
    let value = value.to_value().map_err(|why| why.to_string())?;
    serde_json::to_string(&guatiao_serde::Serializable::from(&value)).map_err(|why| why.to_string())
}

/// The JSON Schema of `A`, as the `inputSchema` of a tool.
///
/// # Errors
///
/// When the schema cannot be written.
// typed-boundary: free-form a JSON Schema is open by definition
pub fn schema_of<A: Schema>() -> Result<serde_json::Value, String> {
    let doc = SchemaDoc::of::<A>().map_err(|why| why.to_string())?;
    let value = doc.to_value().map_err(|why| why.to_string())?;
    serde_json::to_value(guatiao_serde::Serializable::from(&value)).map_err(|why| why.to_string())
}
