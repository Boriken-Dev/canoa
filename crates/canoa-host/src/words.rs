//! What the host answers in the person's language. A description the host answers (a provider's form, a Store type's page, an account
//! kind's sign-in) is written in English by the provider; the application adds `language` to the methods that carry one, and the host
//! swaps each text a person reads for the word the loaded tables have (`canoa::texts`). A text with no word, or a language with no
//! table, stays English, and ids, member names and values are never touched.

use std::sync::OnceLock;

use canoa::texts::{self, Texts};
use serde_json::Value;

mod es;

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
    "speech/offers",
    "speech/providers",
    "notify/notifiers",
    "notify/events",
    "speech/voices",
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

/// Says the texts of `answer` in `language`, as far as the tables have words for them.
pub(crate) fn localize(answer: &mut Value, language: &str) {
    if let Some(table) = texts::table(all(), language) {
        texts::translate(answer, table);
    }
}

#[cfg(test)]
mod sources_tests;
