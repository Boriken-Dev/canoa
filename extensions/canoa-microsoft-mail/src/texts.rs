//! What the three backends' forms and state words say in Spanish, keyed by the English text (`canoa::texts`). A placeholder that is
//! an example address (`ana@example.com`, a URL) is the same in every language and has no entry.

use canoa::texts::{self, Texts};

/// The backends' texts by language: one table, shared by `ews`, `graph` and `outlook`, since a text the three have in common (the
/// email address field) is said once.
pub(crate) fn all() -> Texts {
    let mut every = Texts::new();
    every.insert(
        "es".to_owned(),
        texts::language(&[
            (
                "Connect to Exchange Web Services (EWS) with Basic sign-in or the Windows logon.",
                "Conecta con Exchange Web Services (EWS) con inicio de sesión básico o con la sesión de Windows.",
            ),
            (
                "signs in with the Windows logon",
                "inicia sesión con la sesión de Windows",
            ),
            ("Server", "Servidor"),
            ("Email address", "Correo electrónico"),
            ("User name", "Nombre de usuario"),
            ("Password", "Contraseña"),
            ("Autodiscover address", "Dirección de Autodiscover"),
            ("Sign-in", "Inicio de sesión"),
            (
                "HTTP Basic authentication using `user` and a stored secret or `password_env`.",
                "Autenticación básica HTTP con `user` y un secreto guardado o `password_env`.",
            ),
            (
                "The signed-in Windows logon session (Negotiate / NTLM).",
                "La sesión de Windows iniciada (Negotiate / NTLM).",
            ),
            (
                "Connect to Microsoft 365 using Microsoft Graph and Windows Web Account Manager.",
                "Conecta con Microsoft 365 mediante Microsoft Graph y el Administrador de cuentas web de Windows.",
            ),
            ("signed in by Microsoft", "sesión iniciada por Microsoft"),
            ("Application (client) ID", "ID de la aplicación (cliente)"),
            ("Tenant", "Inquilino"),
            ("Allow sending", "Permitir el envío"),
            (
                "Also ask Microsoft for the permission to send, so the Mail notifier can send from this account. Agents' tools never send.",
                "Pide también a Microsoft el permiso de enviar, para que el notificador de correo pueda enviar desde esta cuenta. Las herramientas de los agentes nunca envían.",
            ),
            ("Graph service address", "Dirección del servicio Graph"),
            ("Sign-in helper command", "Comando auxiliar de inicio de sesión"),
            (
                "Connect to classic Outlook for Windows using your Outlook profile.",
                "Conecta con Outlook clásico para Windows con tu perfil de Outlook.",
            ),
            ("signed in by Outlook", "sesión iniciada por Outlook"),
            ("Outlook profile", "Perfil de Outlook"),
            (
                "current Outlook profile when empty",
                "el perfil actual de Outlook si se deja vacío",
            ),
            ("Outlook helper command", "Comando auxiliar de Outlook"),
        ]),
    );
    every
}

#[cfg(test)]
#[allow(
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]
mod tests {
    use super::*;
    use crate::providers::{EwsBackend, GraphBackend, OutlookBackend};
    use canoa_mail::mail_backend::MailBackend;
    use std::collections::BTreeSet;

    /// Product names and example values are the same in every language.
    const NAMES: [&str; 3] = ["Exchange Server", "Microsoft Graph", "Outlook"];
    const EXAMPLES: [&str; 4] = ["example", "EXAMPLE", "http", "1111"];

    /// Every text of a description that a person reads.
    fn shown(value: &serde_json::Value, found: &mut BTreeSet<String>) {
        let mut copy = value.clone();
        let mut every: BTreeSet<String> = BTreeSet::new();
        // A table that says every text as itself marks which strings `translate` visits.
        fn collect(value: &serde_json::Value, every: &mut BTreeSet<String>) {
            match value {
                serde_json::Value::String(text) => {
                    every.insert(text.clone());
                }
                serde_json::Value::Array(items) => {
                    items.iter().for_each(|item| collect(item, every))
                }
                serde_json::Value::Object(members) => {
                    members.values().for_each(|member| collect(member, every));
                }
                _ => {}
            }
        }
        collect(&copy, &mut every);
        let marked: std::collections::BTreeMap<String, String> = every
            .iter()
            .map(|text| (text.clone(), format!("\u{1}{text}")))
            .collect();
        texts::translate(&mut copy, &marked);
        let mut changed = BTreeSet::new();
        collect(&copy, &mut changed);
        found.extend(
            changed
                .iter()
                .filter_map(|text| text.strip_prefix('\u{1}').map(str::to_owned)),
        );
    }

    fn descriptions() -> Vec<canoa_mail::mail_backend::BackendInfo> {
        vec![
            EwsBackend.describe().unwrap(),
            GraphBackend.describe().unwrap(),
            OutlookBackend.describe().unwrap(),
        ]
    }

    fn described(info: &canoa_mail::mail_backend::BackendInfo) -> serde_json::Value {
        let json = |part: &Option<guatiao::Value>| {
            part.as_ref().map_or(serde_json::Value::Null, |part| {
                serde_json::to_value(guatiao_serde::Serializable::from(part)).unwrap()
            })
        };
        serde_json::json!({
            "title": info.title,
            "description": info.description,
            "schema": json(&info.schema),
            "form": json(&info.form),
        })
    }

    #[test]
    fn spanish_says_every_text_of_the_forms_but_the_examples_and_names_nobody_translates() {
        let table = all().remove("es").unwrap();
        let mut missing = BTreeSet::new();
        let mut used = BTreeSet::new();
        for info in descriptions() {
            let mut texts = BTreeSet::new();
            shown(&described(&info), &mut texts);
            for text in texts {
                if table.contains_key(&text) {
                    used.insert(text);
                } else if !EXAMPLES.iter().any(|each| text.contains(each))
                    && !NAMES.contains(&text.as_str())
                {
                    missing.insert(text);
                }
            }
        }
        assert_eq!(missing, BTreeSet::new(), "texts with no Spanish");
        let unused: Vec<_> = table
            .keys()
            .filter(|key| {
                !used.contains(*key) && !key.starts_with("signs") && !key.starts_with("signed")
            })
            .collect();
        assert!(unused.is_empty(), "entries no description uses: {unused:?}");
    }
}
