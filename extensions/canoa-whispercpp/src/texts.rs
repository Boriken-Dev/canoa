//! What this crate's pages say in Spanish, keyed by the English text (`canoa::texts`). A product name that is the same in every
//! language is listed as itself, so a test can tell it was meant.

/// The Spanish words as `(English, Spanish)` pairs.
pub const SPANISH: &[(&str, &str)] = &[
    ("Model", "Modelo"),
    (
        "The model: the id of an installed Whisper model, `base` by default for the speech offer. Its file is `<model>/ggml.bin` in the folder.",
        "El modelo: el id de un modelo Whisper instalado, `base` de forma predeterminada para la oferta de voz. Su archivo es `<model>/ggml.bin` en la carpeta.",
    ),
    ("Models folder", "Carpeta de modelos"),
    (
        "The folder the model files are in: the one the host keeps the Whisper models in.",
        "La carpeta donde están los archivos del modelo: la misma en la que el host guarda los modelos Whisper.",
    ),
    ("Threads", "Hilos"),
    (
        "How many threads a recording uses; none takes the number of processors, up to eight.",
        "Cuántos hilos usa una grabación; si no se indica ninguno, toma el número de procesadores, hasta ocho.",
    ),
    ("Search width", "Amplitud de búsqueda"),
    (
        "How many candidates the search keeps for each word; 1 is the fastest and 5 is what whisper.cpp's own program does.",
        "Cuántos candidatos conserva la búsqueda para cada palabra; 1 es lo más rápido y 5 es lo que hace el programa propio de whisper.cpp.",
    ),
    ("Flash attention", "Atención flash"),
    (
        "Whether attention is computed in one fused step, as whisper.cpp's own program does by default: on the processor it is a third faster for the same text.",
        "Si la atención se calcula en un solo paso fusionado, como hace de forma predeterminada el programa propio de whisper.cpp: en el procesador es un tercio más rápido para el mismo texto.",
    ),
];
