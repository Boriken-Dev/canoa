//! A provider's own words in the person's language.
//!
//! A description (a section's title and help, a form's titles, placeholders and choices) is written in English. A provider that
//! also speaks another language ships a [`Texts`] table beside it: for each language, the English text and what replaces it. The
//! host asks for the person's language and [`translate`] swaps the matching texts in the description it answers with, so the table
//! needs no key and no new field type: what the table does not hold stays English.

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString as _};
use alloc::vec::Vec;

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

/// One piece of a text with values in it.
enum Piece<'a> {
    Words(&'a str),
    Value(&'a str),
}

/// A key that names its values in braces (`Remove {model}`), as the words and values it is made of. `None` for a key with no value in
/// it, one that is only a value, and a brace that names no value (`{secret:ID}` is words).
fn pieces(key: &str) -> Option<Vec<Piece<'_>>> {
    let mut found = Vec::new();
    let mut rest = key;
    let mut words = false;
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        let named = after.find('}').filter(|close| {
            *close > 0
                && after[..*close]
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
        });
        let Some(close) = named else {
            let skip = open + 1;
            found.push(Piece::Words(&rest[..skip]));
            rest = &rest[skip..];
            words = true;
            continue;
        };
        if open > 0 {
            found.push(Piece::Words(&rest[..open]));
            words = true;
        }
        found.push(Piece::Value(&after[..close]));
        rest = &after[close + 1..];
    }
    if !rest.is_empty() {
        found.push(Piece::Words(rest));
        words = true;
    }
    let has_value = found.iter().any(|piece| matches!(piece, Piece::Value(_)));
    (has_value && words).then_some(found)
}

/// The values of `text` where `pieces` has them, when `text` is made of the same words.
fn values_of<'a>(pieces: &[Piece<'_>], text: &'a str) -> Option<Vec<(String, &'a str)>> {
    let mut at = 0;
    let mut found = Vec::new();
    let mut index = 0;
    while index < pieces.len() {
        match &pieces[index] {
            Piece::Words(words) => {
                text[at..].starts_with(words).then_some(())?;
                at += words.len();
            }
            Piece::Value(name) => {
                let end = match pieces.get(index + 1) {
                    Some(Piece::Words(next)) if index + 2 == pieces.len() => {
                        text[at..].ends_with(next).then_some(())?;
                        text.len() - next.len()
                    }
                    Some(Piece::Words(next)) => at + text[at..].find(next)?,
                    _ => text.len(),
                };
                (end > at).then_some(())?;
                found.push(((*name).to_string(), &text[at..end]));
                at = end;
            }
        }
        index += 1;
    }
    (at == text.len()).then_some(found)
}

/// `text` said by a table key that names its values: `Remove {model}` says `Remove Whisper tiny` by what its word for it makes of the
/// value. A value named `why` is a message of its own, so it is said in the table's words too when it has any.
fn by_template(table: &BTreeMap<String, String>, text: &str) -> Option<String> {
    // The key with the most words of its own is the one that says what the text is: `there is no entry {name} to remove` before
    // `there is no entry {name}`.
    table
        .iter()
        .filter(|(key, _)| key.contains('{'))
        .filter_map(|(key, said)| {
            let pieces = pieces(key)?;
            let values = values_of(&pieces, text)?;
            let own: usize = pieces
                .iter()
                .map(|piece| match piece {
                    Piece::Words(words) => words.len(),
                    Piece::Value(_) => 0,
                })
                .sum();
            Some((own, said, values))
        })
        .max_by_key(|(own, _, _)| *own)
        .map(|(_, said, values)| {
            let mut out = said.clone();
            for (name, value) in values {
                let mut hole = String::from("{");
                hole.push_str(&name);
                hole.push('}');
                // Shorter than the whole, so a key that is only `{why}` ends here.
                let why = (name == "why" && value.len() < text.len())
                    .then(|| self::said(table, value))
                    .flatten();
                out = out.replace(&hole, why.as_deref().unwrap_or(value));
            }
            out
        })
}

/// `text` in the table's words: the word the table holds for it, or the one a key that names its values holds, or each sentence of it
/// said so. `None` when some part has no word, which [`translate`] leaves as it is.
#[must_use]
pub fn said(table: &BTreeMap<String, String>, text: &str) -> Option<String> {
    if let Some(word) = table.get(text) {
        return Some(word.clone());
    }
    if let Some(word) = by_template(table, text) {
        return Some(word);
    }
    if !text.contains(". ") {
        return None;
    }
    let mut out = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let end = rest.find(". ").map_or(rest.len(), |at| at + 1);
        let (sentence, after) = rest.split_at(end);
        out.push(
            table
                .get(sentence)
                .cloned()
                .or_else(|| by_template(table, sentence))?,
        );
        rest = after.trim_start();
    }
    Some(out.join(" "))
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
    for_each_shown(description, &mut |text| {
        if let Some(said) = said(table, text) {
            *text = said;
        }
    });
}

/// Calls `each` with every text a person reads in a description as JSON, the ones [`translate`] would replace, and keeps what it
/// leaves in the text.
// typed-boundary: free-form a description's schema and form are Guatiao documents of any shape, walked for the texts a person reads
pub fn for_each_shown(description: &mut Value, each: &mut dyn FnMut(&mut String)) {
    walk(description, each, false);
}

// typed-boundary: free-form a description's schema and form are Guatiao documents of any shape, walked for the texts a person reads
fn walk(value: &mut Value, each: &mut dyn FnMut(&mut String), shown: bool) {
    match value {
        Value::String(text) if shown => each(text),
        Value::Object(members) => {
            for (key, member) in members.iter_mut() {
                let here = shown || SHOWN_UNDER.contains(&key.as_str());
                let leaf = SHOWN.contains(&key.as_str()) && member.is_string();
                walk(member, each, here || leaf);
            }
        }
        Value::Array(items) => {
            for item in items {
                walk(item, each, shown);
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
    fn the_reason_inside_a_message_is_said_in_the_tables_words_and_other_values_are_left() {
        let words = language(&[
            ("in the vault {entry}: {why}", "en la bóveda {entry}: {why}"),
            ("it is locked", "está bloqueada"),
            ("{why}", "{why}"),
        ]);
        for (text, wanted) in [
            (
                "in the vault work: it is locked",
                "en la bóveda work: está bloqueada",
            ),
            (
                "in the vault it is locked: no answer",
                "en la bóveda it is locked: no answer",
            ),
        ] {
            assert_eq!(said(&words, text).as_deref(), Some(wanted));
        }
    }

    #[test]
    fn every_shown_text_is_handed_over_to_be_kept_or_changed_and_nothing_else_is() {
        let mut description = json!({
            "title": "Mail",
            "properties": {"Server": {"title": "Server", "default": "Server"}},
            "x-enum-labels": {"basic": "basic"},
            "id": "Mail",
        });
        let mut seen = Vec::new();
        for_each_shown(&mut description, &mut |text| {
            seen.push(text.clone());
            text.push('!');
        });
        seen.sort();
        assert_eq!(seen, ["Mail", "Server", "basic"]);
        assert_eq!(description["title"], "Mail!");
        assert_eq!(description["properties"]["Server"]["title"], "Server!");
        assert_eq!(description["properties"]["Server"]["default"], "Server");
        assert_eq!(description["x-enum-labels"]["basic"], "basic!");
        assert_eq!(description["id"], "Mail");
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
    fn a_text_with_a_value_in_it_is_said_by_the_key_that_names_the_value_and_a_text_of_sentences_by_each()
     {
        let table = language(&[
            ("Remove {model}", "Quitar {model}"),
            (
                "{catalog} lists no file.",
                "{catalog} no lista ningún archivo.",
            ),
            ("Loaded · {details}", "Cargado · {details}"),
            ("The files are downloaded.", "Los archivos se descargan."),
            ("Then {engine} reads them.", "Luego {engine} los lee."),
            ("{call}", "no"),
            ("There is no entry {name}", "No hay ninguna entrada {name}"),
            (
                "There is no entry {name} to remove",
                "No hay ninguna entrada {name} que quitar",
            ),
            ("Words with {secret:ID}.", "Palabras con {secret:ID}."),
        ]);
        let said = |text: &str| said(&table, text);
        assert_eq!(
            said("Remove Whisper tiny").as_deref(),
            Some("Quitar Whisper tiny")
        );
        assert_eq!(
            said("Hugging Face lists no file.").as_deref(),
            Some("Hugging Face no lista ningún archivo.")
        );
        assert_eq!(
            said("Loaded · LLM, GPU").as_deref(),
            Some("Cargado · LLM, GPU")
        );
        assert_eq!(
            said("The files are downloaded. Then Candle reads them.").as_deref(),
            Some("Los archivos se descargan. Luego Candle los lee.")
        );
        assert_eq!(said("The files are downloaded. Something else."), None);
        assert_eq!(said("Remove "), None, "a value is never empty");
        assert_eq!(
            said("There is no entry work to remove").as_deref(),
            Some("No hay ninguna entrada work que quitar"),
            "the key with the most words of its own says it"
        );
        assert_eq!(
            said("There is no entry work").as_deref(),
            Some("No hay ninguna entrada work")
        );
        assert_eq!(
            said("anything"),
            None,
            "a key that is only a value says nothing"
        );
        assert_eq!(
            said("Words with {secret:ID}.").as_deref(),
            Some("Palabras con {secret:ID}.")
        );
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
