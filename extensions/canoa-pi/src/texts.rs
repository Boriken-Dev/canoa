//! What this crate's pages say in Spanish, keyed by the English text (`canoa::texts`). A product name that is the same in every
//! language is listed as itself, so a test can tell it was meant.

/// The Spanish words as `(English, Spanish)` pairs.
pub const SPANISH: &[(&str, &str)] = &[
    ("Pi releases from npm", "Versiones de Pi desde npm"),
    ("Node.js address", "Dirección de Node.js"),
    (
        "Where the Node.js builds Pi runs on are served from: empty is nodejs.org's.",
        "De dónde se sirven las compilaciones de Node.js en las que corre Pi: vacío es la de nodejs.org.",
    ),
];
