//! What the ntfy notifier's page says in Spanish, keyed by the English text (`canoa::texts`). The product name needs none.

use canoa::texts::{self, Texts};

/// The notifier's texts by language.
pub fn texts() -> Texts {
    let mut every = Texts::new();
    every.insert(
        "es".to_owned(),
        texts::language(&[
            ("Phone (ntfy)", "Teléfono (ntfy)"),
            (
                "Pushes each notice to a phone through a ntfy server. The notice passes through that server and anyone who knows the topic can read it; an access token and a topic nobody guesses keep it yours, and Redact sends only the event's name. An approval adds Allow and Refuse buttons whose answer comes back through a topic made for that one request.",
                "Envía cada aviso a un teléfono mediante un servidor ntfy. El aviso pasa por ese servidor y cualquiera que conozca el tema puede leerlo; un token de acceso y un tema que nadie adivine lo mantienen tuyo, y «Ocultar detalles» envía solo el nombre del evento. Una aprobación añade los botones Permitir y Rechazar, cuya respuesta vuelve por un tema hecho para esa sola petición.",
            ),
            ("Server", "Servidor"),
            (
                "The server notices are posted to; empty is ntfy.sh.",
                "El servidor al que se envían los avisos; vacío es ntfy.sh.",
            ),
            ("Topic", "Tema"),
            (
                "The topic the phone subscribes to: 1 to 64 letters, digits, `-` and `_`. Anyone who knows it can read what is posted to it.",
                "El tema al que se suscribe el teléfono: de 1 a 64 letras, dígitos, `-` y `_`. Cualquiera que lo conozca puede leer lo que se publica en él.",
            ),
            ("Token", "Token"),
            (
                "The access token the server asks for, sent as `Authorization: Bearer`; none posts without one.",
                "El token de acceso que pide el servidor, enviado como `Authorization: Bearer`; sin token se publica sin él.",
            ),
            ("Web page", "Página web"),
            (
                "The address of the host's web page as the phone reaches it: a notice about something on that page opens it there when tapped. The address passes through the server.",
                "La dirección de la página web del servidor tal como la alcanza el teléfono: al tocar un aviso sobre algo de esa página, se abre allí. La dirección pasa por el servidor.",
            ),
            ("Redact", "Ocultar detalles"),
            (
                "Send only the event's name and no session title or agent: the notice passes through the server.",
                "Enviar solo el nombre del evento, sin el título de la sesión ni el agente: el aviso pasa por el servidor.",
            ),
            ("Time to answer", "Tiempo de respuesta"),
            (
                "How long the server may take to answer, in seconds; 10 when empty.",
                "Cuánto puede tardar el servidor en responder, en segundos; 10 si se deja vacío.",
            ),
        ]),
    );
    every
}

#[cfg(test)]
mod tests {
    use super::*;
    use canoa::notifier::Notifier as _;

    /// Product names and units are the same in every language.
    const NAMES: [&str; 3] = ["ntfy", "s", "Token"];

    #[test]
    fn spanish_says_every_text_of_the_notifier() {
        let info = crate::Ntfy.describe().expect("described");
        let table = texts().remove("es").expect("a Spanish table");
        let shown = texts::of_description(
            &info.title,
            info.help.as_deref(),
            info.schema.as_ref(),
            info.form.as_ref(),
        );
        let missing: Vec<&String> = shown
            .iter()
            .filter(|text| !table.contains_key(*text) && !NAMES.contains(&text.as_str()))
            .collect();
        assert!(missing.is_empty(), "no Spanish word for {missing:?}");
        let used: Vec<&String> = table.keys().filter(|text| !shown.contains(*text)).collect();
        assert!(
            used.is_empty(),
            "words for texts the notifier no longer says: {used:?}"
        );
    }
}
