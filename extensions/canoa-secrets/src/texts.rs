//! What `secrets/*` refuses with, in Spanish, keyed by the English text (`canoa::texts`). A text with a value in it names the value
//! in braces; the host says the refusal of a call that names a language by the word it finds here.

/// The Spanish words as `(English, Spanish)` pairs.
pub const SPANISH: &[(&str, &str)] = &[
    ("{name} is text", "{name} debe ser un texto"),
    (
        "{provider} holds no secret called {name}",
        "{provider} no guarda ningún secreto llamado {name}",
    ),
    (
        "this host has no secret to seal a typed answer with, so it cannot ask",
        "este host no tiene con qué sellar una respuesta escrita, así que no puede preguntar",
    ),
    (
        "the form came back with no value",
        "el formulario volvió sin ningún valor",
    ),
    (
        "the form came back with no password",
        "el formulario volvió sin ninguna contraseña",
    ),
    ("this host is gone", "este host ya no está"),
];
