//! What this crate's pages say in Spanish, keyed by the English text (`canoa::texts`). A product name that is the same in every
//! language is listed as itself, so a test can tell it was meant.

/// The Spanish words as `(English, Spanish)` pairs.
pub const SPANISH: &[(&str, &str)] = &[
    (
        "Bitwarden command line releases on GitHub",
        "Versiones de la línea de comandos de Bitwarden en GitHub",
    ),
    ("Secret providers", "Proveedores de secretos"),
    (
        "Bitwarden's command line, which the Bitwarden secret provider runs to read your vault. Installing it reads nothing: you sign in and unlock it yourself.",
        "La línea de comandos de Bitwarden, que el proveedor de secretos de Bitwarden ejecuta para leer tu bóveda. Instalarla no lee nada: tú inicias sesión y la desbloqueas.",
    ),
];
