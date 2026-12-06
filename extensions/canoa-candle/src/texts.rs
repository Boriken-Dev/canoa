//! What this crate's pages say in Spanish, keyed by the English text (`canoa::texts`). A product name that is the same in every
//! language is listed as itself, so a test can tell it was meant.

/// The Spanish words as `(English, Spanish)` pairs.
pub const SPANISH: &[(&str, &str)] = &[
    ("Whisper (Candle)", "Whisper (Candle)"),
    ("Model", "Modelo"),
    (
        "The model: the id of an installed Whisper model, `base` by default for the speech offer. Its files are in the folder `<model>/`.",
        "El modelo: el id de un modelo Whisper instalado, `base` de forma predeterminada para la oferta de voz. Sus archivos están en la carpeta `<model>/`.",
    ),
    ("Models folder", "Carpeta de modelos"),
    (
        "The folder the model folders are in: the one the host keeps the Whisper models in.",
        "La carpeta donde están las carpetas de los modelos: la misma en la que el host guarda los modelos Whisper.",
    ),
    ("Language", "Idioma"),
    (
        "The language to read the recording in when the person has not said one: a code such as `es`, or none to let the model tell.",
        "El idioma en que se lee la grabación cuando la persona no indicó uno: un código como `es`, o ninguno para que lo determine el modelo.",
    ),
    ("Threads", "Hilos"),
    (
        "How many threads a recording uses; none takes the number of processors, up to eight.",
        "Cuántos hilos usa una grabación; si no se indica ninguno, toma el número de procesadores, hasta ocho.",
    ),
];
