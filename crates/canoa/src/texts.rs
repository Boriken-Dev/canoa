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
/// `unit`, a `help`, `summary`, `location` or `words` line, a section's `title` and `description`. The text of a choice is under
/// `x-enum-labels`, all of it, and so is each of a kind's `notices`.
const SHOWN: [&str; 8] = [
    "title",
    "description",
    "placeholder",
    "unit",
    "help",
    "summary",
    "location",
    "words",
];

/// The members whose every text, at any depth, is shown.
const SHOWN_UNDER: [&str; 2] = ["x-enum-labels", "notices"];

/// A table of one language's texts from `(english, translated)` pairs.
#[must_use]
pub fn language(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(english, translated)| ((*english).to_string(), (*translated).to_string()))
        .collect()
}

/// A [`Texts`] of one language from `(english, translated)` pairs.
#[must_use]
pub fn in_language(tag: &str, pairs: &[(&str, &str)]) -> Texts {
    let mut every = Texts::new();
    every.insert(tag.to_string(), language(pairs));
    every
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

/// Several providers' tables as one: for each language, every text any of them says. A text two tables say differently keeps the
/// first word, so the providers of one build agree on the words they share.
#[must_use]
pub fn merge<I: IntoIterator<Item = Texts>>(tables: I) -> Texts {
    let mut every = Texts::new();
    for texts in tables {
        for (tag, words) in texts {
            let held = every.entry(tag).or_default();
            for (english, said) in words {
                held.entry(english).or_insert(said);
            }
        }
    }
    every
}

/// Every text a person reads in a description as JSON: the ones [`translate`] would replace. A provider's test holds that each has a
/// word in each language it ships.
#[must_use]
// typed-boundary: free-form a description's schema and form are Guatiao documents of any shape, walked for the texts a person reads
pub fn shown(description: &Value) -> alloc::collections::BTreeSet<String> {
    let mut found = alloc::collections::BTreeSet::new();
    collect(description, false, &mut found);
    found
}

/// What a person reads in a provider's description: its title and help, and the shown texts of its schema and form. A provider's
/// test holds that each has a word in each language it ships.
#[must_use]
// typed-boundary: free-form a provider's schema and form are Guatiao documents of any shape, walked for the texts a person reads
pub fn of_description(
    title: &str,
    help: Option<&str>,
    schema: Option<&guatiao::Value>,
    form: Option<&guatiao::Value>,
) -> alloc::collections::BTreeSet<String> {
    let json = |part: Option<&guatiao::Value>| {
        part.and_then(|part| serde_json::to_value(guatiao_serde::Serializable::from(part)).ok())
            .unwrap_or(Value::Null)
    };
    // typed-boundary: free-form the two documents are joined to be walked for their shown texts
    let mut found = shown(&serde_json::json!({"schema": json(schema), "form": json(form)}));
    found.insert(title.to_string());
    found.extend(help.map(str::to_string));
    found
}

/// What a person reads in the settings `S` describes: the shown texts of its schema and its form.
#[must_use]
pub fn of_settings<S: guatiao::Schema + guatiao_intake::Screen>()
-> alloc::collections::BTreeSet<String> {
    let schema = S::schema().ok();
    let form = S::form(guatiao::Alloc::rust()).ok();
    of_description("", None, schema.as_ref(), form.as_ref())
        .into_iter()
        .filter(|text| !text.is_empty())
        .collect()
}

/// Whether `text` is the same in every language: a placeholder (`{call}`), an address, or one lower-case token such as an example
/// value (`whisper-cli`, `.*`) or a unit.
#[must_use]
pub fn is_literal(text: &str) -> bool {
    let text = text.trim();
    (text.starts_with('{') && text.ends_with('}'))
        || text.starts_with("http://")
        || text.starts_with("https://")
        || (!text.contains(char::is_whitespace) && !text.starts_with(char::is_uppercase))
}

// typed-boundary: free-form a description's schema and form are Guatiao documents of any shape, walked for the texts a person reads
fn collect(value: &Value, shown: bool, found: &mut alloc::collections::BTreeSet<String>) {
    match value {
        Value::String(text) if shown => {
            if !text.trim().is_empty() {
                found.insert(text.clone());
            }
        }
        Value::Object(members) => {
            for (key, member) in members {
                let here = shown || SHOWN_UNDER.contains(&key.as_str());
                let leaf = SHOWN.contains(&key.as_str()) && member.is_string();
                collect(member, here || leaf, found);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect(item, shown, found);
            }
        }
        _ => {}
    }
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

    #[test]
    fn the_shown_texts_are_those_translate_would_replace() {
        let description = json!({
            "title": "Mail",
            "properties": {"Server": {"title": "Server", "default": "x"}, "title": {"x-enum-labels": {"basic": "Basic"}}},
            "form": {"fields": {"Server": {"placeholder": "host", "unit": ""}}},
            "id": "Mail",
        });
        let found: Vec<String> = shown(&description).into_iter().collect();
        assert_eq!(found, ["Basic", "Mail", "Server", "host"]);
    }

    #[test]
    fn merged_tables_keep_the_first_word_of_a_text_two_say() {
        let mut first = Texts::new();
        first.insert("es".into(), language(&[("Server", "Servidor")]));
        let mut second = Texts::new();
        second.insert(
            "es".into(),
            language(&[("Server", "Host"), ("Mail", "Correo")]),
        );
        let every = merge([first, second]);
        assert_eq!(every["es"]["Server"], "Servidor");
        assert_eq!(every["es"]["Mail"], "Correo");
    }
}
