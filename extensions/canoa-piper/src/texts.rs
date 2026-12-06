//! What this crate's pages say in Spanish, keyed by the English text (`canoa::texts`). A product name that is the same in every
//! language is listed as itself, so a test can tell it was meant.

/// The Spanish words as `(English, Spanish)` pairs.
pub const SPANISH: &[(&str, &str)] = &[
    (
        "Piper voices on Hugging Face",
        "Voces de Piper en Hugging Face",
    ),
    ("Hugging Face repository", "Repositorio de Hugging Face"),
    ("Voices listed", "Voces listadas"),
    (
        "The voices listed, by key (`en_US-ljspeech-medium`): a key may hold `*` for any characters. None lists every voice the languages below allow.",
        "Las voces listadas, por clave (`en_US-ljspeech-medium`): una clave puede llevar `*` para cualquier carácter. Si no hay ninguna, se listan todas las voces que permiten los idiomas de abajo.",
    ),
    ("Languages", "Idiomas"),
    (
        "The languages listed, by family (`en`, `es`). None lists every language.",
        "Los idiomas listados, por familia (`en`, `es`). Si no hay ninguno, se listan todos los idiomas.",
    ),
    ("Piper", "Piper"),
    (
        "The Piper program: a path, or a name found on the search path.",
        "El programa Piper: una ruta, o un nombre que se halla en la ruta de búsqueda.",
    ),
    ("Voices folders", "Carpetas de voces"),
    (
        "The folders of voices, separated as the system's search path is: each `NAME.onnx` with its `NAME.onnx.json`. A voice found in two is the first one's.",
        "Las carpetas de voces, separadas como la ruta de búsqueda del sistema: cada `NAME.onnx` con su `NAME.onnx.json`. Una voz que está en dos es la de la primera.",
    ),
    (
        "The voice used when a request names none; absent is the first voice, in the request's language when it has one.",
        "La voz que se usa cuando una petición no nombra ninguna; si falta, la primera voz, en el idioma de la petición cuando lo tiene.",
    ),
    ("Piper voices", "Voces de Piper"),
    ("Piper's voices", "Voces de Piper"),
    (
        "Install Piper from the Store to read replies aloud.",
        "Instala Piper desde la Tienda para leer las respuestas en voz alta.",
    ),
    (
        "A local neural voice that reads replies aloud on this computer; the text is sent nowhere. Its voices are installed from the Models page.",
        "Una voz neuronal local que lee las respuestas en voz alta en este equipo; el texto no se envía a ninguna parte. Sus voces se instalan desde la página de Modelos.",
    ),
    ("Language", "Idioma"),
    ("Quality", "Calidad"),
    ("Size", "Tamaño"),
    ("Speakers", "Hablantes"),
    ("SHA-256", "SHA-256"),
];
