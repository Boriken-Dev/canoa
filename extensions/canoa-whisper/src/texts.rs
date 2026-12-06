//! What this crate's pages say in Spanish, keyed by the English text (`canoa::texts`). A product name that is the same in every
//! language is listed as itself, so a test can tell it was meant.

/// The Spanish words as `(English, Spanish)` pairs.
pub const SPANISH: &[(&str, &str)] = &[
    ("Whisper on Hugging Face", "Whisper en Hugging Face"),
    ("Hugging Face publisher", "Publicador de Hugging Face"),
    ("Repositories listed", "Repositorios listados"),
    (
        "The repositories listed, by name after the owner: a name may hold `*` for any characters. None lists every one the search finds.",
        "Los repositorios listados, por el nombre que sigue al propietario: un nombre puede llevar `*` para cualquier carácter. Si no hay ninguno, se listan todos los que halla la búsqueda.",
    ),
    ("Repositories left out", "Repositorios excluidos"),
    (
        "Repositories left out, by the same patterns.",
        "Repositorios excluidos, con los mismos patrones.",
    ),
];
