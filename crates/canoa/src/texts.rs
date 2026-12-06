//! A provider's own words in the person's language.
//!
//! A description (a section's title and help, a form's titles, placeholders and choices) is written in English. A provider that
//! also speaks another language ships a [`Texts`] table beside it: for each language, the English text and what replaces it. The
//! host asks for the person's language and [`translate`] swaps the matching texts in the description it answers with, so the table
//! needs no key and no new field type: what the table does not hold stays English.

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString as _};

use serde_json::Value;

/// For each language (`es`, `pt-BR`), the English texts of a description and what says each in that language.
pub type Texts = BTreeMap<String, BTreeMap<String, String>>;

/// The members of a description whose text is shown to the person: a schema's `title` and `description`, a form's `placeholder` and
/// `unit`, a section's `title` and `description`. The text of a choice is under `x-enum-labels`, all of it.
const SHOWN: [&str; 4] = ["title", "description", "placeholder", "unit"];

/// The members whose every text, at any depth, is shown.
const SHOWN_UNDER: [&str; 1] = ["x-enum-labels"];

/// A table of one language's texts from `(english, translated)` pairs.
#[must_use]
pub fn language(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(english, translated)| ((*english).to_string(), (*translated).to_string()))
        .collect()
}

/// The table of `wanted`, a language tag as `es`, `es-PR` or `es_PR`: the tag as given, then its language alone. `None` for English,
/// for a language the table has none of, and for a blank tag.
#[must_use]
pub fn table<'a>(texts: &'a Texts, wanted: &str) -> Option<&'a BTreeMap<String, String>> {
    let wanted = wanted.trim().replace('_', "-").to_ascii_lowercase();
    let lower = |tag: &str| tag.replace('_', "-").to_ascii_lowercase();
    let found = |tag: &str| {
        texts
            .iter()
            .find(|(each, _)| lower(each) == tag)
            .map(|(_, table)| table)
    };
    if wanted.is_empty() || wanted == "en" || wanted.starts_with("en-") {
        return None;
    }
    found(&wanted).or_else(|| wanted.split_once('-').and_then(|(base, _)| found(base)))
}

/// `english` said in `wanted`, or `english` itself when the table has no word for it.
#[must_use]
pub fn say(texts: Option<&Texts>, wanted: &str, english: &str) -> String {
    texts
        .and_then(|texts| table(texts, wanted))
        .and_then(|table| table.get(english))
        .map_or_else(|| english.to_string(), Clone::clone)
}

/// Replaces, in a description as JSON, each shown text the `table` has a word for.
// typed-boundary: free-form a description's schema and form are Guatiao documents of any shape, walked for the texts a person reads
pub fn translate(description: &mut Value, table: &BTreeMap<String, String>) {
    walk(description, table, false);
}

// typed-boundary: free-form a description's schema and form are Guatiao documents of any shape, walked for the texts a person reads
fn walk(value: &mut Value, table: &BTreeMap<String, String>, shown: bool) {
    match value {
        Value::String(text) if shown => {
            if let Some(said) = table.get(text.as_str()) {
                text.clone_from(said);
            }
        }
        Value::Object(members) => {
            for (key, member) in members.iter_mut() {
                let here = shown || SHOWN_UNDER.contains(&key.as_str());
                let leaf = SHOWN.contains(&key.as_str()) && member.is_string();
                walk(member, table, here || leaf);
            }
        }
        Value::Array(items) => {
            for item in items {
                walk(item, table, shown);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn spanish() -> Texts {
        let mut texts = Texts::new();
        texts.insert(
            "es".into(),
            language(&[("Server", "Servidor"), ("Mail", "Correo"), ("basic", "no")]),
        );
        texts
    }

    #[test]
    fn a_language_is_found_by_its_tag_then_by_its_base_and_english_has_no_table() {
        let texts = spanish();
        for tag in ["es", "es-PR", "es_PR", "ES"] {
            assert!(table(&texts, tag).is_some(), "{tag}");
        }
        for tag in ["en", "en-US", "fr", ""] {
            assert!(table(&texts, tag).is_none(), "{tag}");
        }
    }

    #[test]
    fn a_text_is_said_in_the_language_or_stays_english() {
        let texts = spanish();
        assert_eq!(say(Some(&texts), "es", "Mail"), "Correo");
        assert_eq!(say(Some(&texts), "es", "Nothing"), "Nothing");
        assert_eq!(say(Some(&texts), "fr", "Mail"), "Mail");
        assert_eq!(say(None, "es", "Mail"), "Mail");
    }

    #[test]
    fn only_the_shown_texts_of_a_description_change() {
        let texts = spanish();
        let mut description = json!({
            "title": "Mail",
            "properties": {
                "Server": {"type": "string", "title": "Server", "default": "Server"},
                "title": {"type": "object", "x-enum-labels": {"basic": "basic"}},
            },
            "form": {"fields": {"Server": {"placeholder": "Server"}}},
            "id": "Mail",
        });
        translate(&mut description, table(&texts, "es").unwrap());
        assert_eq!(description["title"], "Correo");
        assert_eq!(description["properties"]["Server"]["title"], "Servidor");
        assert_eq!(description["properties"]["Server"]["default"], "Server");
        assert!(description["properties"].get("Server").is_some());
        assert_eq!(
            description["properties"]["title"]["x-enum-labels"]["basic"],
            "no"
        );
        assert_eq!(
            description["form"]["fields"]["Server"]["placeholder"],
            "Servidor"
        );
        assert_eq!(description["id"], "Mail", "an id is never a shown text");
    }
}
