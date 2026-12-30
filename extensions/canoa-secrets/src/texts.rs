//! The words of this library the person reads, in the languages it speaks, keyed by the English text (`canoa::texts`): what
//! `secrets/*` refuses with, the forms it puts to the person (their titles, fields and the choices of how long to keep a value) and
//! the card that asks to use a secret. A text with a value in it names the value in braces; a language with no table, and a text
//! with no word, read as English.
//!
//! The host says the refusal of a call that names a language by the word it finds here too. The forms are said here, where the
//! layer makes them, because a form's text is covered by the digest the person's app seals its answer to and so cannot be changed
//! after it is asked.

use std::sync::OnceLock;

use canoa::texts::{self, Texts};
use serde_json::Value;

/// The Spanish words as `(English, Spanish)` pairs.
pub const SPANISH: &[(&str, &str)] = &[
    ("{name} is text", "{name} debe ser un texto"),
    ("always is true or false", "always es true o false"),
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
    // The forms of `secrets/set` and `secrets/unlock`.
    (
        "Set the secret {name} in {provider}",
        "Definir el secreto {name} en {provider}",
    ),
    ("Unlock {provider}", "Desbloquear {provider}"),
    ("Make the vault {provider}", "Crear la bóveda {provider}"),
    (
        "the two passwords are not the same, so nothing was made",
        "las dos contraseñas no son iguales, así que no se creó nada",
    ),
    ("New password", "Contraseña nueva"),
    ("The same password again", "La misma contraseña otra vez"),
    ("Value", "Valor"),
    ("Password", "Contraseña"),
    ("Keep it", "Conservarlo"),
    // How long a typed value is kept.
    ("This once", "Solo esta vez"),
    ("This session", "Esta sesión"),
    ("Until Canoa closes", "Hasta que Canoa se cierre"),
    ("Remember", "Recordar"),
    ("15 minutes", "15 minutos"),
    ("1 hour", "1 hora"),
    ("8 hours", "8 horas"),
    ("1 day", "1 día"),
    ("{seconds} seconds", "{seconds} segundos"),
    // The card that asks to use a secret.
    (
        "Write the secret {secret} to a file",
        "Escribir el secreto {secret} en un archivo",
    ),
    (
        "Run a command with the secret {secret}",
        "Ejecutar un comando con el secreto {secret}",
    ),
    (
        "Show the output of a command as the secret {secret}",
        "Mostrar la salida de un comando como el secreto {secret}",
    ),
    (
        "Show an environment variable as the secret {secret}",
        "Mostrar una variable de entorno como el secreto {secret}",
    ),
    ("Use the secret {secret}", "Usar el secreto {secret}"),
    ("File: {path}", "Archivo: {path}"),
    ("Mode: {mode}", "Modo: {mode}"),
    (
        "Mode: {mode} (not applied on this system)",
        "Modo: {mode} (no se aplica en este sistema)",
    ),
    (
        "An existing file is replaced.",
        "Un archivo existente se reemplaza.",
    ),
    (
        "The file is in the agent's working folder: its own tools can read it back.",
        "El archivo está en la carpeta de trabajo del agente: sus propias herramientas pueden volver a leerlo.",
    ),
    ("Command: {command}", "Comando: {command}"),
    (
        "The secret is in ${variable}.",
        "El secreto está en ${variable}.",
    ),
    ("Program: {program}", "Programa: {program}"),
    ("A link to: {target}", "Un enlace a: {target}"),
    ("Folder: {folder}", "Carpeta: {folder}"),
    (
        "The scripts, hooks and configuration in this folder belong to the agent, which can change them: whatever this command runs from there can read the secret.",
        "Los scripts, ganchos y la configuración de esta carpeta son del agente, que puede cambiarlos: lo que este comando ejecute desde allí puede leer el secreto.",
    ),
    ("Allow once", "Permitir una vez"),
    ("Allow for this session", "Permitir en esta sesión"),
    ("Reject", "Rechazar"),
];

fn all() -> &'static Texts {
    static ALL: OnceLock<Texts> = OnceLock::new();
    ALL.get_or_init(|| texts::in_language("es", SPANISH))
}

/// `english` (values filled in) in `language`, or as it is when the table has no word for it or no table speaks `language`.
pub(crate) fn say(language: &str, english: &str) -> String {
    texts::table(all(), language)
        .and_then(|table| texts::said(table, english))
        .unwrap_or_else(|| english.to_owned())
}

/// The form `schema` (JSON text) with every text a person reads said in `language`. As it is when no table speaks `language`.
// typed-boundary: free-form a form's schema is a Guatiao document of any shape, walked for the texts a person reads
pub(crate) fn say_schema(language: &str, schema: &str) -> String {
    let Some(table) = texts::table(all(), language) else {
        return schema.to_owned();
    };
    let Ok(mut form) = serde_json::from_str::<Value>(schema) else {
        return schema.to_owned();
    };
    texts::translate(&mut form, table);
    form.to_string()
}

/// The language a call or a connection named, trimmed; empty when it named none.
pub(crate) fn language_of(named: Option<&str>) -> &str {
    named.map_or("", str::trim)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_text_is_said_in_spanish_with_its_values_and_stays_english_otherwise() {
        assert_eq!(say("es", "Unlock work"), "Desbloquear work");
        assert_eq!(say("es-PR", "Unlock work"), "Desbloquear work");
        assert_eq!(say("en", "Unlock work"), "Unlock work");
        assert_eq!(say("xx", "Unlock work"), "Unlock work");
        assert_eq!(say("", "Unlock work"), "Unlock work");
        assert_eq!(say("es", "A text nobody wrote"), "A text nobody wrote");
        assert_eq!(
            say("es", "Set the secret api in vault"),
            "Definir el secreto api en vault"
        );
    }

    #[test]
    fn a_form_is_said_by_its_shown_texts_and_never_by_its_ids() {
        let form = json!({
            "type": "object",
            "properties": {
                "value": {"type": "string", "title": "Value"},
                "keep": {"type": "string", "title": "Keep it", "default": "session",
                    "oneOf": [{"const": "session", "title": "This session"}]},
            },
        })
        .to_string();
        let said: Value = serde_json::from_str(&say_schema("es", &form)).expect("JSON");
        assert_eq!(said["properties"]["value"]["title"], "Valor");
        assert_eq!(said["properties"]["keep"]["title"], "Conservarlo");
        assert_eq!(
            said["properties"]["keep"]["oneOf"][0]["title"],
            "Esta sesión"
        );
        assert_eq!(said["properties"]["keep"]["oneOf"][0]["const"], "session");
        assert_eq!(say_schema("en", &form), form);
        assert_eq!(say_schema("es", "not JSON"), "not JSON");
    }

    #[test]
    fn the_library_notice_of_a_folder_has_its_word() {
        assert_ne!(
            say("es", coqui_acp_secrets::FOLDER_NOTICE),
            coqui_acp_secrets::FOLDER_NOTICE
        );
    }

    #[test]
    fn every_english_text_of_the_table_is_said_once_and_in_other_words() {
        let mut seen = alloc::collections::BTreeSet::new();
        for (english, spanish) in SPANISH {
            assert!(seen.insert(*english), "{english} is said twice");
            assert!(!spanish.is_empty(), "{english}");
        }
    }
}
