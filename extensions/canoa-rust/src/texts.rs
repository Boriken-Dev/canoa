//! What this crate's pages say in Spanish, keyed by the English text (`canoa::texts`). A product name that is the same in every
//! language is listed as itself, so a test can tell it was meant.

/// The Spanish words as `(English, Spanish)` pairs.
pub const SPANISH: &[(&str, &str)] = &[
    ("Rust", "Rust"),
    ("The Rust Project", "El proyecto Rust"),
    (
        "Rust releases from the Rust project",
        "Versiones de Rust del proyecto Rust",
    ),
    ("Releases", "Versiones"),
    ("More versions", "Más versiones"),
    (
        "Versions to list besides the ones the channels are at, separated by spaces or commas: each is read from the manifest `channel-rust-<version>.toml` of the same folder.",
        "Versiones que se listan además de las que tienen los canales, separadas por espacios o comas: cada una se lee del manifiesto `channel-rust-<version>.toml` de la misma carpeta.",
    ),
    (
        "A Rust toolchain of your own: the compiler and Cargo, put in a folder only you own, with no rustup and nothing outside it.",
        "Una cadena de herramientas de Rust propia: el compilador y Cargo, en una carpeta que solo es tuya, sin rustup y sin nada fuera de ella.",
    ),
];
