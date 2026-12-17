//! What the host answers in the person's language. A description the host answers (a provider's form, a Store type's page, an account
//! kind's sign-in) is written in English by the provider; the application adds `language` to the methods that carry one, and the host
//! swaps each text a person reads for the word the loaded tables have (`canoa::texts`). A text with no word, or a language with no
//! table, stays English, and ids, member names and values are never touched. The texts are written for the default brand, so a build
//! of another brand has the names they carry (its name, its program and its configuration file) said in its own words.

use std::sync::OnceLock;

use canoa::texts::{self, Texts};
use serde_json::Value;

mod es;
mod es_store;

pub(crate) use es::power;

/// The control methods whose answer carries descriptions a person reads, and so take `language` (`words_language` for
/// `speech/voices`). `settings/sections` is not listed:
/// it replaces the texts of each section's own table.
pub(crate) const DESCRIBED: &[&str] = &[
    "providers/list",
    "profile_items/list",
    "content/schemes",
    "store/catalogs",
    "store/list",
    "store/overview",
    "store/extensions",
    "store/models",
    "telemetry/catalog",
    "history/stores",
    "accounts/providers",
    "accounts/catalog",
    "routes/list",
    "routes/offers",
    "environments/offers",
    "speech/offers",
    "speech/providers",
    "notify/notifiers",
    "notify/events",
    "speech/voices",
    "kb/offers",
];

/// The member of a call that names the language, which is `language` except where the method already uses that name for something
/// else: the voices a call lists are those that speak `language`, so the words of their forms are asked for in `words_language`.
fn parameter(method: &str) -> &'static str {
    if method == "speech/voices" {
        "words_language"
    } else {
        "language"
    }
}

/// Whether `method` answers in the person's language when its call names one.
pub(crate) fn is_described(method: &str) -> bool {
    DESCRIBED.contains(&method)
}

/// Takes the language out of `params`, so the method that reads them never sees a member it does not know. `None` when the call names
/// none, or the method has no descriptions.
pub(crate) fn take_language(method: &str, params: &mut Value) -> Option<String> {
    if !is_described(method) {
        return None;
    }
    match params.as_object_mut()?.remove(parameter(method))? {
        Value::String(tag) if !tag.trim().is_empty() => Some(tag),
        _ => None,
    }
}

/// What a call names beside its own parameters.
#[derive(serde::Deserialize, Default)]
struct Asked {
    language: Option<String>,
}

/// The language a call to a namespaced method names, which the method keeps among its own parameters.
pub(crate) fn asked_language(params: &Value) -> Option<String> {
    // typed-boundary: free-form the parameters belong to a method of a library this host does not know; only `language` is read
    let asked: Asked = serde_json::from_value(params.clone()).unwrap_or_default();
    asked.language.filter(|tag| !tag.trim().is_empty())
}

/// Each table of this build, apart: the host's own and every bundled library's.
pub(crate) fn tables() -> Vec<Texts> {
    let mut every = crate::bundled::tables();
    every.insert(0, es::host());
    every
}

/// The words of this build, merged.
pub(crate) fn all() -> &'static Texts {
    static ALL: OnceLock<Texts> = OnceLock::new();
    ALL.get_or_init(|| texts::merge(tables()))
}

/// How an answer holds texts beside the ones `canoa::texts` shows.
#[derive(Clone, Copy)]
enum Shape {
    /// The rows of a Store type's models: a fact's label (and its value, where the answer is translated: most are names, sizes and
    /// versions the tables hold no word for), an action's button and what it asks, a section's paragraphs, what a speech use says,
    /// the tags and the state words.
    Rows { values: bool },
    /// What a layer or a service answers (and `kb/offers`): a label, a note, and what is wrong or why something is as it is.
    Carried,
}

/// What a Store type's rows hold that is not a text: the values canoa.cfg keeps, the catalogs' own names, the files, the pills of the
/// engines, the type's settings (a description `canoa::texts` walks) and the program.
const NOT_TEXT: &[&str] = &[
    "values", "catalog", "sources", "files", "engines", "program", "settings",
];

/// The members of an answer that hold one text each.
const ROW_TEXTS: &[&str] = &["missing", "unavailable", "state"];

/// The members of a Store row that hold a list of texts.
const ROW_LISTS: &[&str] = &["paragraphs", "tags"];

fn shape_of(method: &str) -> Option<Shape> {
    if method == "store/models" {
        Some(Shape::Rows { values: true })
    } else if method != "kb/offers" && is_described(method) {
        None
    } else {
        // `language` is taken only for a described method or one of a namespace the host carries.
        Some(Shape::Carried)
    }
}

/// Calls `each` with the text of `member` when it is one, the texts of its list, or those `named` of an object.
fn texts_of(member: &mut Value, named: &[&str], each: &mut dyn FnMut(&mut String)) {
    match member {
        Value::String(text) => each(text),
        Value::Array(items) => {
            for item in items {
                texts_of(item, named, each);
            }
        }
        Value::Object(map) => {
            for name in named {
                if let Some(Value::String(text)) = map.get_mut(*name) {
                    each(text);
                }
            }
        }
        _ => {}
    }
}

/// Calls `each` with every text of `value` the `shape` says it holds, beside what `canoa::texts` shows of a description.
fn visit(value: &mut Value, shape: Shape, each: &mut dyn FnMut(&mut String)) {
    match value {
        Value::Object(map) => {
            for (key, member) in map.iter_mut() {
                let key = key.as_str();
                match shape {
                    Shape::Rows { .. } if NOT_TEXT.contains(&key) => {}
                    Shape::Rows { values } if key == "facts" => {
                        texts_of(
                            member,
                            if values {
                                &["label", "value"]
                            } else {
                                &["label"]
                            },
                            each,
                        );
                    }
                    Shape::Rows { .. } if key == "actions" => {
                        texts_of(member, &["confirm", "label"], each);
                    }
                    Shape::Rows { .. } if key == "speech" => {
                        texts_of(member, &["text", "caution"], each);
                    }
                    Shape::Rows { .. } if ROW_TEXTS.contains(&key) || ROW_LISTS.contains(&key) => {
                        texts_of(member, &[], each);
                    }
                    Shape::Carried if matches!(key, "label" | "note" | "why" | "problem") => {
                        texts_of(member, &[], each);
                    }
                    _ => visit(member, shape, each),
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                visit(item, shape, each);
            }
        }
        _ => {}
    }
}

/// Every text of the answer to `method` beside the ones `canoa::texts::shown` finds, which `localize` would also replace.
#[cfg(test)]
pub(crate) fn more_shown(method: &str, answer: &Value) -> alloc::collections::BTreeSet<String> {
    let mut found = alloc::collections::BTreeSet::new();
    if let Some(shape) = shape_of(method) {
        let shape = match shape {
            Shape::Rows { .. } => Shape::Rows { values: false },
            other => other,
        };
        visit(&mut answer.clone(), shape, &mut |text| {
            if !text.trim().is_empty() {
                found.insert(text.clone());
            }
        });
    }
    found
}

/// The names the texts of this host's sources and tables are written with, and the ones a build says in their place.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Names<'a> {
    /// What the product is called: `Canoa`.
    pub name: &'a str,
    /// The command line's name: `canoa`.
    pub program: &'a str,
    /// The configuration file's name: `canoa.cfg`.
    pub config_file: &'a str,
}

/// The names the texts are written with: the default brand's.
pub(crate) const WRITTEN: Names<'static> = Names {
    name: "Canoa",
    program: "canoa",
    config_file: "canoa.cfg",
};

impl Names<'static> {
    /// The names of this build.
    pub(crate) const fn of_build() -> Self {
        Names {
            name: canoa::brand::NAME,
            program: canoa::brand::PROGRAM,
            config_file: canoa::brand::CONFIG_FILE,
        }
    }
}

/// Whether `before` and `after` are characters that end a word `canoa`, so the name is the program's and not a part of a longer one
/// (`canoa-kb`, `dev.boriken.canoa`, `~/.canoa`, `/canoa/`, `canoa.cfg`).
fn program_stands_alone(before: Option<char>, after: &str) -> bool {
    let opens =
        before.is_none_or(|c| c.is_whitespace() || matches!(c, '`' | '"' | '\'' | '(' | '['));
    let mut next = after.chars();
    let closes = match next.next() {
        None => true,
        Some(c)
            if c.is_whitespace() || matches!(c, '`' | '"' | '\'' | ')' | ']' | ',' | ';' | ':') =>
        {
            true
        }
        Some('.') => next.next().is_none_or(char::is_whitespace),
        Some(_) => false,
    };
    opens && closes
}

/// `text` with the names it is written with said as `to` says them, so that a text of the default brand's words names the build's
/// own name, program and configuration file. The configuration file is replaced where it is spelled; the name where it is a word
/// of its own (not `Canoa-` or `Canoa_`); the program where it is the command line (`canoa serve`), not where it is part of another
/// name.
pub(crate) fn branded(text: &str, to: Names<'_>) -> String {
    if to == WRITTEN {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut before: Option<char> = None;
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let (replacement, length) = if rest.starts_with(WRITTEN.config_file) {
            (Some(to.config_file), WRITTEN.config_file.len())
        } else if rest.starts_with(WRITTEN.name)
            && !before.is_some_and(|b| b.is_alphanumeric() || matches!(b, '_' | '-' | '.' | '/'))
            && !rest[WRITTEN.name.len()..]
                .chars()
                .next()
                .is_some_and(|a| a.is_alphanumeric() || matches!(a, '_' | '-'))
        {
            (Some(to.name), WRITTEN.name.len())
        } else if rest.starts_with(WRITTEN.program)
            && program_stands_alone(before, &rest[WRITTEN.program.len()..])
        {
            (Some(to.program), WRITTEN.program.len())
        } else {
            (None, c.len_utf8())
        };
        match replacement {
            Some(word) => out.push_str(word),
            None => out.push_str(&rest[..length]),
        }
        before = rest[..length].chars().next_back();
        rest = &rest[length..];
    }
    out
}

/// Says the texts of the answer to `method` in `language`, as far as the tables have words for them, in the names of this build.
pub(crate) fn localize(method: &str, answer: &mut Value, language: &str) {
    localize_as(method, answer, language, Names::of_build());
}

/// [`localize`] for a build that calls itself `to`.
pub(crate) fn localize_as(method: &str, answer: &mut Value, language: &str, to: Names<'_>) {
    if let Some(table) = texts::table(all(), language) {
        texts::translate(answer, table);
        if let Some(shape) = shape_of(method) {
            visit(answer, shape, &mut |text| {
                if let Some(said) = texts::said(table, text) {
                    *text = said;
                }
            });
        }
    }
    if to != WRITTEN {
        let mut brand = |text: &mut String| *text = branded(text, to);
        texts::for_each_shown(answer, &mut brand);
        if let Some(shape) = shape_of(method) {
            visit(answer, shape, &mut brand);
        }
    }
}

/// Says a refusal's words in `language`, when the tables have them, in the names of this build.
pub(crate) fn localize_message(message: &str, language: &str) -> String {
    localize_message_as(message, language, Names::of_build())
}

/// [`localize_message`] for a build that calls itself `to`.
pub(crate) fn localize_message_as(message: &str, language: &str, to: Names<'_>) -> String {
    let said = texts::table(all(), language)
        .and_then(|table| texts::said(table, message))
        .unwrap_or_else(|| message.to_owned());
    branded(&said, to)
}

#[cfg(test)]
mod sources_tests;

/// The texts of the answer to `method` the tables have no Spanish word for, ignoring the names and examples nobody translates
/// (`names`): what a test of a page holds empty.
#[cfg(test)]
pub(crate) fn unsaid(method: &str, answer: &Value, names: &[&str]) -> Vec<String> {
    let table = all().get("es").expect("a Spanish table");
    let mut found = texts::shown(answer);
    found.extend(more_shown(method, answer));
    found
        .into_iter()
        .filter(|text| {
            texts::said(table, text).is_none()
                && !texts::is_literal(text)
                && !names.contains(&text.as_str())
        })
        .collect()
}
