//! Canonical JSON and the fence a result is sent in.
//!
//! A result is one JSON value written with no whitespace, its members in the order the contract lists them, and every `<` as
//! `<`, so nothing a memory holds can close the element it is fenced in.

use serde_json::Value;

/// A JSON value whose object members keep the order they were given in.
#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    /// `null`.
    Null,
    /// `true` or `false`.
    Bool(bool),
    /// A whole number.
    Int(u64),
    /// A string.
    Str(String),
    /// An array.
    Array(Vec<Json>),
    /// An object, its members in order.
    Object(Vec<(&'static str, Json)>),
}

impl Json {
    /// A string value.
    #[must_use]
    pub fn str(text: impl Into<String>) -> Self {
        Self::Str(text.into())
    }

    /// A string, or `null` for none.
    #[must_use]
    pub fn opt(text: Option<&str>) -> Self {
        text.map_or(Self::Null, |text| Self::Str(text.to_owned()))
    }

    /// An array of strings.
    #[must_use]
    pub fn strings(items: &[String]) -> Self {
        Self::Array(items.iter().map(|item| Self::Str(item.clone())).collect())
    }

    /// This value as plain JSON (object members in the order of `serde_json`'s map, which is not the order written here).
    #[must_use]
    // typed-boundary: free-form the conformance tests compare a result with the contract's vectors as parsed JSON
    pub fn to_value(&self) -> Value {
        match self {
            Self::Null => Value::Null,
            Self::Bool(b) => Value::Bool(*b),
            Self::Int(n) => Value::from(*n),
            Self::Str(s) => Value::String(s.clone()),
            Self::Array(items) => Value::Array(items.iter().map(Self::to_value).collect()),
            Self::Object(members) => Value::Object(
                members
                    .iter()
                    .map(|(key, value)| ((*key).to_owned(), value.to_value()))
                    .collect(),
            ),
        }
    }

    /// The canonical text of this value.
    #[must_use]
    pub fn canonical(&self) -> String {
        let mut out = String::new();
        self.write(&mut out);
        out
    }

    fn write(&self, out: &mut String) {
        match self {
            Self::Null => out.push_str("null"),
            Self::Bool(true) => out.push_str("true"),
            Self::Bool(false) => out.push_str("false"),
            Self::Int(n) => out.push_str(&n.to_string()),
            Self::Str(text) => write_string(text, out),
            Self::Array(items) => {
                out.push('[');
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    item.write(out);
                }
                out.push(']');
            }
            Self::Object(members) => {
                out.push('{');
                for (index, (key, value)) in members.iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    write_string(key, out);
                    out.push(':');
                    value.write(out);
                }
                out.push('}');
            }
        }
    }
}

fn write_string(text: &str, out: &mut String) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            '<' => out.push_str("\\u003c"),
            c if u32::from(c) < 0x20 => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// What a result longer than `result_chars` ends with.
const CUT_NOTE: &str = "\n... (cut: the result was longer; narrow the request)";

/// `value` as the fenced text of the result of `tool`: `<NAME tool="TOOL">`, the canonical JSON and `</NAME>`, each on a line of its
/// own. A JSON longer than `result_chars` characters is cut to them and followed by a note.
#[must_use]
pub fn fence(name: &str, tool: &str, value: &Json, result_chars: Option<usize>) -> String {
    let mut body = value.canonical();
    if let Some(limit) = result_chars
        && body.chars().count() > limit
    {
        body = body.chars().take(limit).collect();
        body.push_str(CUT_NOTE);
    }
    format!("<{name} tool=\"{tool}\">\n{body}\n</{name}>")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_escape_what_the_contract_says_and_nothing_else() {
        let text = Json::str("a\"b\\c\u{8}\t\n\u{c}\r\u{1}<\u{7f}é");
        assert_eq!(
            text.canonical(),
            "\"a\\\"b\\\\c\\b\\t\\n\\f\\r\\u0001\\u003c\u{7f}é\""
        );
    }

    #[test]
    fn an_object_keeps_the_order_it_was_given() {
        let value = Json::Object(vec![
            ("z", Json::Int(1)),
            ("a", Json::Array(vec![Json::Null, Json::Bool(true)])),
        ]);
        assert_eq!(value.canonical(), r#"{"z":1,"a":[null,true]}"#);
    }
}
