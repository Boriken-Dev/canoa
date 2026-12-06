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
    (
        "Nothing is listed yet: check the connection to Hugging Face.",
        "Todavía no hay nada listado: revisa la conexión con Hugging Face.",
    ),
    (
        "Speech to text on this host's own processor, in the languages the model knows, with OpenAI's Whisper. A model is downloaded once, checked against its publisher's checksums, and runs inside the host with Candle or whisper.cpp.",
        "Voz a texto en el propio procesador de este host, en los idiomas que conoce el modelo, con Whisper de OpenAI. Un modelo se descarga una vez, se comprueba con las sumas de verificación de su publicador y corre dentro del host con Candle o whisper.cpp.",
    ),
    (
        "The audio goes to your host and is turned into text there, inside the host itself: nothing is sent to another service.",
        "El audio llega a tu host y se convierte en texto allí, dentro del propio host: no se envía nada a otro servicio.",
    ),
    ("Every language", "Todos los idiomas"),
    ("English only", "Solo inglés"),
    ("Size", "Tamaño"),
    ("Repository", "Repositorio"),
    ("Revision", "Revisión"),
];

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::SPANISH;
    use crate::catalog::{Check, File, Model};

    #[test]
    fn every_fact_label_and_tag_of_a_model_has_a_spanish_word() {
        let model = |id: &str| Model {
            id: id.to_owned(),
            label: format!("Whisper {id}"),
            repository: format!("openai/whisper-{id}"),
            revision: "0a1b2c".to_owned(),
            license: Some("MIT".to_owned()),
            files: vec![File {
                name: "config.json".to_owned(),
                bytes: 2_000_000,
                check: Check::Sha256("0".repeat(64)),
            }],
        };
        let catalog =
            crate::catalog_of("0a1b2c", &[model("tiny"), model("tiny.en")]).expect("a catalog");
        let mut missing = Vec::new();
        for item in &catalog.items {
            // A tag of one lower-case word (`speech-to-text`) is a name of a kind, the same in every language.
            let tags = item.tags.iter().filter(|tag| {
                tag.contains(char::is_whitespace) || tag.starts_with(char::is_uppercase)
            });
            let labels = item.facts.iter().map(|(label, _)| label);
            for text in labels.chain(tags) {
                if !SPANISH.iter().any(|(english, _)| english == text) {
                    missing.push(text.clone());
                }
            }
        }
        assert!(missing.is_empty(), "no Spanish word for {missing:?}");
    }
}
