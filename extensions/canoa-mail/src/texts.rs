//! The words of this library the person reads, in the languages it speaks: English, written where each is used, and Spanish here.
//!
//! The table is keyed by the English text (`canoa::texts`), so a language this has no table for, and a text it has no word for,
//! read as English. A text with a value in it names the value in braces (`{count}`), and [`said`] fills it in either language.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "the table is built once, in a std lock"
)]

use std::collections::BTreeMap;
use std::sync::OnceLock;

use canoa::texts::{self, Texts};

/// What `{count}` and the like stand for in a text.
pub(crate) type Values<'a> = &'a [(&'a str, &'a str)];

/// The section's English help, which names the configuration file.
pub(crate) fn help() -> String {
    format!(
        "An agent can search, read and draft in these mailboxes, and asks you before it moves or changes a message. An agent never sends; only the Mail notifier of Notifications does. Passwords stay in this computer's credential store, never in {}.",
        canoa::brand::CONFIG_FILE
    )
}

/// What taking a mailbox away does, in English.
pub(crate) fn remove_note() -> String {
    format!(
        "Takes the mailbox out of {} and forgets any saved password. Nothing in the mailbox itself changes.",
        canoa::brand::CONFIG_FILE
    )
}

/// The English search words of the section.
pub(crate) const KEYWORDS: &str =
    "email exchange outlook ews mailbox inbox messages password account add remove test sign in";

/// The words of the Mail page and of what its methods answer, by language.
pub(crate) fn all() -> &'static Texts {
    static TEXTS: OnceLock<Texts> = OnceLock::new();
    TEXTS.get_or_init(|| {
        let pairs = [
            ("Mail", "Correo"),
            ("Mail account", "Cuenta de correo"),
            ("A name in `[host.services.mail.accounts]`.", "Un nombre de `[host.services.mail.accounts]`."),
            ("Send to", "Enviar a"),
            ("Where notices go, as addresses.", "Adónde van los avisos, como direcciones."),
            ("Sends each notice by mail from one of your mail accounts to the addresses you list. A notice names the session and says what happened, never a command or a path; the mail passes through your mail provider.", "Envía cada aviso por correo desde una de tus cuentas de correo a las direcciones que indiques. Un aviso nombra la sesión y dice qué ocurrió, nunca un comando ni una ruta; el correo pasa por tu proveedor de correo."),
            (
                KEYWORDS,
                "correo email exchange outlook ews buzón bandeja mensajes contraseña cuenta agregar quitar probar iniciar sesión",
            ),
            ("Add mailbox", "Agregar buzón"),
            ("No mailbox", "Ningún buzón"),
            (
                "Agents have no mail to use until one is added.",
                "Los agentes no tienen correo que usar hasta que agregues un buzón.",
            ),
            ("Backend", "Conexión"),
            ("Test sign-in", "Probar el inicio de sesión"),
            ("Signed in. 1 folder.", "Sesión iniciada. 1 carpeta."),
            (
                "Signed in. {count} folders.",
                "Sesión iniciada. {count} carpetas.",
            ),
            ("password stored", "contraseña guardada"),
            ("needs a password", "necesita una contraseña"),
            ("ready", "lista"),
            (
                "the account store could not be read",
                "no se pudo leer el almacén de cuentas",
            ),
            ("password from {variable}", "contraseña de {variable}"),
            (
                "needs {variable} set",
                "necesita que se defina {variable}",
            ),
            (
                "the name is 1 to 32 lower-case letters, digits, - and _",
                "el nombre lleva de 1 a 32 letras minúsculas, dígitos, - y _",
            ),
            (
                "a mail account called {name} exists",
                "ya existe una cuenta de correo llamada {name}",
            ),
            (
                "no mail account is called {name}",
                "no hay ninguna cuenta de correo llamada {name}",
            ),
            (
                "a user name needs a password",
                "un nombre de usuario necesita una contraseña",
            ),
            (
                "the backend {backend} needs no permission to send: it sends as it signs in",
                "la conexión {backend} no necesita permiso para enviar: envía al iniciar sesión",
            ),
        ];
        let help = help();
        let note = remove_note();
        let mut table = texts::language(&pairs);
        table.insert(
            help,
            format!(
                "Un agente puede buscar, leer y redactar borradores en estos buzones, y te pregunta antes de mover o cambiar un mensaje. Un agente nunca envía; solo lo hace el notificador de correo de Notificaciones. Las contraseñas quedan en el almacén de credenciales de este equipo, nunca en {}.",
                canoa::brand::CONFIG_FILE
            ),
        );
        table.insert(
            note,
            format!(
                "Quita el buzón de {} y olvida la contraseña guardada. No cambia nada en el buzón mismo.",
                canoa::brand::CONFIG_FILE
            ),
        );
        let mut every = Texts::new();
        every.insert("es".to_owned(), table);
        every
    })
}

/// `english` in `language`, with each `{name}` of it replaced by its value; English when there is no word for it.
pub(crate) fn said(language: &str, english: &str, values: Values<'_>) -> String {
    let mut text = texts::say(Some(all()), language, english);
    for (name, value) in values {
        text = text.replace(&["{", name, "}"].concat(), value);
    }
    text
}

/// A state word of an account, as `state_of` writes it, in `language`: the words above, and the two that name a variable.
pub(crate) fn state(language: &str, english: &str) -> String {
    for (start, end, template) in [
        ("password from ", "", "password from {variable}"),
        ("needs ", " set", "needs {variable} set"),
    ] {
        if let Some(variable) = english
            .strip_prefix(start)
            .and_then(|rest| rest.strip_suffix(end))
            .filter(|variable| !variable.is_empty() && !variable.contains(' '))
        {
            return said(language, template, &[("variable", variable)]);
        }
    }
    said(language, english, &[])
}

/// The table of `language` and what a backend's table says of the same text, for an object that carries its own `texts`.
// typed-boundary: free-form a backend's schema and form are Guatiao documents of any shape, walked for the texts a person reads
pub(crate) fn backend_table(
    language: &str,
    object: &mut serde_json::Value,
) -> BTreeMap<String, String> {
    let own: Option<Texts> = object
        .as_object_mut()
        .and_then(|members| members.remove("texts"))
        .and_then(|texts| serde_json::from_value(texts).ok());
    own.as_ref()
        .and_then(|own| texts::table(own, language))
        .cloned()
        .unwrap_or_default()
}

/// What `mail/accounts` and `mail/add` answered, as JSON text, said in `language`: each backend's title, description, state word,
/// schema and form by its own table (`texts`, which is then left out), and each account's backend and state.
// typed-boundary: free-form a backend's schema and form are Guatiao documents of any shape, walked for the texts a person reads
pub(crate) fn localize(result: &str, language: &str) -> String {
    let Ok(mut answer) = serde_json::from_str::<serde_json::Value>(result) else {
        return result.to_owned();
    };
    let mut tables: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    if let Some(backends) = answer
        .get_mut("backends")
        .and_then(serde_json::Value::as_array_mut)
    {
        for backend in backends {
            let table = backend_table(language, backend);
            let id = backend
                .get("id")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned();
            for key in ["title", "description", "no_secret_state"] {
                swap(backend.get_mut(key), &table);
            }
            for key in ["schema", "form"] {
                if let Some(part) = backend.get_mut(key) {
                    texts::translate(part, &table);
                }
            }
            tables.insert(id, table);
        }
    }
    if let Some(accounts) = answer
        .get_mut("accounts")
        .and_then(serde_json::Value::as_array_mut)
    {
        for row in accounts {
            say_row(row, &tables, language);
        }
    }
    if let Some(account) = answer.get_mut("account") {
        say_row(account, &tables, language);
    }
    answer.to_string()
}

/// Replaces the text of `value` by what `table` says of it, when it says anything.
// typed-boundary: free-form a backend's schema and form are Guatiao documents of any shape, walked for the texts a person reads
fn swap(value: Option<&mut serde_json::Value>, table: &BTreeMap<String, String>) {
    if let Some(value) = value
        && let Some(said) = value.as_str().and_then(|english| table.get(english))
    {
        *value = serde_json::Value::String(said.clone());
    }
}

/// One account's backend name and state, said by its backend's table and then by this library's.
// typed-boundary: free-form a backend's schema and form are Guatiao documents of any shape, walked for the texts a person reads
fn say_row(
    row: &mut serde_json::Value,
    tables: &BTreeMap<String, BTreeMap<String, String>>,
    language: &str,
) {
    let table = row
        .get("backend")
        .and_then(serde_json::Value::as_str)
        .and_then(|id| tables.get(id))
        .cloned()
        .unwrap_or_default();
    swap(row.get_mut("backend_title"), &table);
    if let Some(state) = row.get_mut("state") {
        swap(Some(&mut *state), &table);
        if let Some(english) = state.as_str() {
            *state = serde_json::Value::String(self::state(language, english));
        }
    }
}
