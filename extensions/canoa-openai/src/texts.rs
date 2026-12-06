//! What this crate's pages say in Spanish, keyed by the English text (`canoa::texts`). A product name that is the same in every
//! language is listed as itself, so a test can tell it was meant.

/// The Spanish words as `(English, Spanish)` pairs.
pub const SPANISH: &[(&str, &str)] = &[
    ("OpenAI", "OpenAI"),
    (
        "The API key, sent as `Authorization: Bearer`.",
        "La clave de API, enviada como `Authorization: Bearer`.",
    ),
    (
        "The model used when a request names none; absent is the first of `models`.",
        "El modelo que se usa cuando una petición no nombra ninguno; si falta, el primero de `models`.",
    ),
    (
        "The models the key can call for speech, as OpenAI lists them. The host writes them for an account's offer; none leaves the choice to be typed. A model not in the list is still sent.",
        "Los modelos que la clave puede llamar para voz, tal como los lista OpenAI. El host los escribe para la oferta de una cuenta; si no hay ninguno, la elección se escribe a mano. Un modelo que no está en la lista igual se envía.",
    ),
];
