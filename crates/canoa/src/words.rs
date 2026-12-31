//! The Spanish words for the descriptions this crate's own providers offer: the speech-to-text and text-to-speech built-ins, keyed by
//! the English text (`crate::texts`). A product name or an example value is the same in every language and has no entry.

use crate::texts::{self, Texts};

/// This crate's table by language.
#[must_use]
pub fn texts() -> Texts {
    texts::in_language(
        "es",
        &[
            ("Command", "Comando"),
            ("Endpoint", "Endpoint"),
            (
                "Runs a program that reads audio and writes text",
                "Ejecuta un programa que lee audio y escribe texto",
            ),
            (
                "Sends the audio to a speech-to-text address and model you name",
                "Envía el audio a una dirección de voz a texto y a un modelo que indiques",
            ),
            ("Program", "Programa"),
            (
                "The program to run: a name found on the search path, or a path.",
                "El programa que se ejecuta: un nombre que se halla en la ruta de búsqueda, o una ruta.",
            ),
            ("Arguments", "Argumentos"),
            (
                "Its arguments, one per entry.",
                "Sus argumentos, uno por entrada.",
            ),
            ("How it wants the audio.", "Cómo quiere el audio."),
            ("Audio on standard input", "Audio por la entrada estándar"),
            (
                "A WAV stream: a header whose sizes say \"until the end\" and then the samples. What `ffmpeg -i -` and most command line recognizers read.",
                "Un flujo WAV: un encabezado cuyos tamaños dicen «hasta el final» y luego las muestras. Lo que leen `ffmpeg -i -` y la mayoría de los reconocedores de línea de comandos.",
            ),
            (
                "The samples alone, 16-bit little-endian, at the rate and channels the recording opened with.",
                "Solo las muestras, de 16 bits little-endian, con la frecuencia y los canales con que se abrió la grabación.",
            ),
            (
                "Show text while speaking",
                "Mostrar el texto mientras se habla",
            ),
            (
                "Whether each change in its output while the person speaks is shown as it appears; off, the text comes when they stop.",
                "Si cada cambio en su salida mientras la persona habla se muestra al aparecer; si está apagado, el texto llega cuando termina de hablar.",
            ),
            ("Time to finish", "Tiempo para terminar"),
            (
                "How long it may take after the audio ends, in seconds, before it is stopped.",
                "Cuánto puede tardar después de que termine el audio, en segundos, antes de detenerlo.",
            ),
            ("Address", "Dirección"),
            (
                "The address the audio is posted to, such as `https://speech.example.test/v1/audio/transcriptions`.",
                "La dirección a la que se envía el audio, como `https://speech.example.test/v1/audio/transcriptions`.",
            ),
            ("Model", "Modelo"),
            (
                "The model to ask for, when the endpoint takes one.",
                "El modelo que se pide, cuando el endpoint admite uno.",
            ),
            ("Key", "Clave"),
            (
                "A key sent as `Authorization: Bearer`, when the endpoint asks for one.",
                "Una clave que se envía como `Authorization: Bearer`, cuando el endpoint la pide.",
            ),
            ("Request", "Petición"),
            (
                "How the recording is handed over: as a multipart upload, or as the path of a file on this computer.",
                "Cómo se entrega la grabación: como una carga multipart o como la ruta de un archivo en este equipo.",
            ),
            (
                "`multipart/form-data` with the audio as a WAV `file`: what OpenAI-compatible servers read.",
                "`multipart/form-data` con el audio como un `file` WAV: lo que leen los servidores compatibles con OpenAI.",
            ),
            (
                "JSON `{\"model\", \"filename\"}` naming a WAV file this host wrote for the call: for a server on this computer that opens the recording itself. The file is private to the person and removed when the call ends, whatever the answer.",
                "JSON `{\"model\", \"filename\"}` que nombra un archivo WAV que este host escribió para la llamada: para un servidor de este equipo que abre la grabación por sí mismo. El archivo es privado de la persona y se borra cuando termina la llamada, sea cual sea la respuesta.",
            ),
            ("Longest recording", "Grabación más larga"),
            (
                "The longest recording kept, in seconds; a longer one is refused rather than held.",
                "La grabación más larga que se conserva, en segundos; una más larga se rechaza en lugar de guardarse.",
            ),
            (
                "How long the call may take, in seconds.",
                "Cuánto puede tardar la llamada, en segundos.",
            ),
            ("Time to answer", "Tiempo de respuesta"),
            ("Language", "Idioma"),
            (
                "A WAV stream of 16-bit mono samples, read from its `data` chunk on; its header's rate is not read, so `rate` says it.",
                "Un flujo WAV de muestras mono de 16 bits, leído desde su fragmento `data`; no se lee la frecuencia de su encabezado, así que la indica `rate`.",
            ),
            ("Audio on standard output", "Audio por la salida estándar"),
            ("Default voice", "Voz predeterminada"),
            (
                "How long it may go without a sound before it is stopped, in seconds.",
                "Cuánto puede pasar sin emitir sonido antes de detenerlo, en segundos.",
            ),
            (
                "How long the program may go without a sound before it is stopped, in seconds.",
                "Cuánto puede pasar el programa sin emitir sonido antes de detenerlo, en segundos.",
            ),
            (
                "How long the server may take to start answering, and then to go without a sound, in seconds.",
                "Cuánto puede tardar el servidor en empezar a responder y luego en pasar sin sonido, en segundos.",
            ),
            ("Hz", "Hz"),
            ("Longest text", "Texto más largo"),
            ("Models", "Modelos"),
            ("Models offered", "Modelos ofrecidos"),
            (
                "Raw 16-bit little-endian mono samples at the setting's `rate`.",
                "Muestras mono crudas de 16 bits little-endian con la frecuencia `rate` del ajuste.",
            ),
            (
                "Runs a program that reads text and writes audio",
                "Ejecuta un programa que lee texto y escribe audio",
            ),
            ("Sample rate", "Frecuencia de muestreo"),
            (
                "Sends the text to a text-to-speech address and model you name",
                "Envía el texto a una dirección de texto a voz y a un modelo que indiques",
            ),
            ("Styles", "Estilos"),
            ("Styles offered", "Estilos ofrecidos"),
            ("System voices", "Voces del sistema"),
            ("Takes a speed", "Admite velocidad"),
            ("Text", "Texto"),
            (
                "The address the text is posted to, such as `https://speech.example.test/v1/audio/speech`.",
                "La dirección a la que se envía el texto, como `https://speech.example.test/v1/audio/speech`.",
            ),
            (
                "The argument that names `{text}`, the whole text in one.",
                "El argumento que nombra `{text}`, todo el texto de una vez.",
            ),
            (
                "The model used when a request names none.",
                "El modelo que se usa cuando una petición no nombra ninguno.",
            ),
            ("The models it has.", "Los modelos que tiene."),
            ("The models to offer.", "Los modelos que se ofrecen."),
            (
                "The most characters sent in one call.",
                "La mayor cantidad de caracteres que se envía en una llamada.",
            ),
            (
                "The operating system's own speech synthesizer on the host's computer speaks it; the text is sent nowhere.",
                "Lo dice el sintetizador de voz del propio sistema operativo en el equipo del host; el texto no se envía a ningún lado.",
            ),
            (
                "The program that speaks, when not the one the system gives: Windows PowerShell, `say` or `espeak-ng`.",
                "El programa que habla, cuando no es el que da el sistema: Windows PowerShell, `say` o `espeak-ng`.",
            ),
            (
                "The program's standard input, a sentence a line.",
                "La entrada estándar del programa, una oración por línea.",
            ),
            (
                "The samples a second of the audio it answers.",
                "Las muestras por segundo del audio que responde.",
            ),
            (
                "The samples a second of the audio it writes.",
                "Las muestras por segundo del audio que escribe.",
            ),
            ("The styles it has.", "Los estilos que tiene."),
            (
                "The styles to offer, each `name=what to ask the voice to sound like`, sent as the call's `instructions`.",
                "Los estilos que se ofrecen, cada uno `nombre=cómo se le pide a la voz que suene`, enviados como las `instructions` de la llamada.",
            ),
            (
                "The voice used when a request names none.",
                "La voz que se usa cuando una petición no nombra ninguna.",
            ),
            (
                "The voices it has, as the names it takes.",
                "Las voces que tiene, con los nombres que acepta.",
            ),
            (
                "The voices of the computer the host runs on",
                "Las voces del equipo en el que corre el host",
            ),
            (
                "The voices of the computer this host runs on",
                "Las voces del equipo en el que corre este host",
            ),
            ("The voices to offer.", "Las voces que se ofrecen."),
            ("Time to start", "Tiempo para empezar"),
            ("Voice", "Voz"),
            ("Voices", "Voces"),
            ("Voices offered", "Voces ofrecidas"),
            ("What it writes.", "Lo que escribe."),
            ("Where it wants the text.", "Dónde quiere el texto."),
            (
                "Whether it takes a speed, as `{speed}` or the variable `SAY_SPEED` (with the build's variable prefix).",
                "Si admite velocidad, como `{speed}` o la variable `SAY_SPEED` (con el prefijo de variables de la compilación).",
            ),
            ("the system's own", "el del sistema"),
            (
                "the service's model name",
                "el nombre del modelo del servicio",
            ),
            (
                "A folder of .jsonl files in the standard session-history format, one per session. Copy it to back up or to hand sessions to someone else; the layout older versions kept under the home folder is read as it is.",
                "Una carpeta de archivos .jsonl en el formato estándar del historial de sesiones, uno por sesión. Cópiala para hacer una copia de seguridad o para pasarle sesiones a otra persona; el formato que guardaban las versiones anteriores en la carpeta de inicio se lee tal cual.",
            ),
            (
                "A folder of .jsonl files, each one a table.",
                "Una carpeta de archivos .jsonl, cada uno una tabla.",
            ),
            (
                "A folder of .jsonl files: each file is a table, each line a row, each top-level key a column. Read a log or an export as a table, and add rows to it; nothing about sessions is kept in it.",
                "Una carpeta de archivos .jsonl: cada archivo es una tabla, cada línea una fila y cada clave de primer nivel una columna. Lee un registro o una exportación como una tabla y añádele filas; no se guarda nada de las sesiones en ella.",
            ),
            (
                "A folder of session-history files, one per session.",
                "Una carpeta de archivos de historial de sesiones, uno por sesión.",
            ),
            (
                "A gateway's address and key",
                "La dirección y la clave de una pasarela",
            ),
            (
                "Give the gateway's address and what it speaks, then paste its API key. The key is kept encrypted.",
                "Indica la dirección de la pasarela y lo que habla, y pega su clave de API. La clave se guarda cifrada.",
            ),
            ("API gateway", "Pasarela de API"),
            (
                "Accounts that name an address and a key and the standards the address speaks, for any gateway or proxy.",
                "Cuentas que nombran una dirección, una clave y los estándares que habla la dirección, para cualquier pasarela o proxy.",
            ),
            (
                "Address and key form for each standard",
                "Dirección y forma de la clave para cada estándar",
            ),
            ("Address for a standard", "Dirección para un estándar"),
            (
                "An address that speaks one or several of the APIs agents use, and a key for it (a gateway or proxy in front of many models). Every program that takes one of the standards you name runs on it.",
                "Una dirección que habla una o varias de las API que usan los agentes, y una clave para ella (una pasarela o un proxy delante de muchos modelos). Todo programa que acepte uno de los estándares que nombres corre sobre ella.",
            ),
            ("Columns", "Columnas"),
            (
                "For a standard the address speaks: `base_url`, where a program that applies the account as that standard is sent in place of the address above (`https://llm.example.com/v1`), and `credential`, the key the account's key is given under for it (`auth_token` sends it as a bearer token where the standard takes one, `api_key` as a key).",
                "Para un estándar que habla la dirección: `base_url`, adonde se envía un programa que aplica la cuenta como ese estándar en lugar de la dirección de arriba (`https://llm.example.com/v1`), y `credential`, la clave bajo la que se entrega la clave de la cuenta para él (`auth_token` la envía como token de portador cuando el estándar lo admite, `api_key` como clave).",
            ),
            (
                "For each table, its columns and their types (text, int, real, bool, json); a table named here exists before its file does.",
                "Para cada tabla, sus columnas y sus tipos (text, int, real, bool, json); una tabla nombrada aquí existe antes que su archivo.",
            ),
            (
                "How the key is sent for a standard",
                "Cómo se envía la clave para un estándar",
            ),
            (
                "Ids separated by commas, such as `openai-api, anthropic-api`. Every program that takes one of them runs on this account.",
                "Ids separados por comas, como `openai-api, anthropic-api`. Todo programa que acepte uno de ellos corre sobre esta cuenta.",
            ),
            ("JSON lines tables", "Tablas de líneas JSON"),
            (
                "Lines read to find the columns",
                "Líneas leídas para hallar las columnas",
            ),
            (
                "Names an address, the standards it speaks and a key for it. The key is asked in the form only your application reads and kept as a secret.",
                "Nombra una dirección, los estándares que habla y una clave para ella. La clave se pide en el formulario que solo lee tu aplicación y se guarda como secreto.",
            ),
            ("Open read-only", "Abrir en solo lectura"),
            ("Session files", "Archivos de sesión"),
            ("Standards it speaks", "Estándares que habla"),
            (
                "The address for this standard, in place of the account's own.",
                "La dirección para este estándar, en lugar de la propia de la cuenta.",
            ),
            (
                "The credential standards the address accepts a key for, such as `openai-api` and `anthropic-api`. Every program that takes one of them runs on this account.",
                "Los estándares de credenciales para los que la dirección acepta una clave, como `openai-api` y `anthropic-api`. Todo programa que acepte uno de ellos corre sobre esta cuenta.",
            ),
            (
                "The key the account's credential is given under for this standard (`auth_token` for a bearer token).",
                "La clave bajo la que se entrega la credencial de la cuenta para este estándar (`auth_token` para un token de portador).",
            ),
            (
                "The key the gateway gave you.",
                "La clave que te dio la pasarela.",
            ),
            (
                "Where the gateway is, as each program that runs on the account takes it: `https://llm.example.com`. A program adds its own path to it, and some expect it to end in `/v1` where others do not: name the address of a standard that differs in `by_standard`.",
                "Dónde está la pasarela, tal como la toma cada programa que corre en la cuenta: `https://llm.example.com`. Un programa le añade su propia ruta, y algunos esperan que termine en `/v1` y otros no: nombra la dirección de un estándar que difiera en `by_standard`.",
            ),
            (
                "Where the gateway is: `https://llm.example.com`.",
                "Dónde está la pasarela: `https://llm.example.com`.",
            ),
            (
                "`standard=address` pairs, separated by commas, for a standard the address above does not serve: `openai-api=https://llm.example.com/v1`. Optional.",
                "Pares `estándar=dirección`, separados por comas, para un estándar que la dirección de arriba no sirve: `openai-api=https://llm.example.com/v1`. Opcional.",
            ),
            (
                "`standard=credential` pairs, separated by commas, for a standard that takes its key another way than `api_key`: `anthropic-api=auth_token` sends it as a bearer token. Optional.",
                "Pares `estándar=credencial`, separados por comas, para un estándar que toma su clave de otra forma que `api_key`: `anthropic-api=auth_token` la envía como token de portador. Opcional.",
            ),
            (
                "the key is sent to the address you gave, by each program that runs on the account",
                "la clave se envía a la dirección que diste, por cada programa que corre en la cuenta",
            ),
        ],
    )
}

#[cfg(all(test, feature = "speech-builtin"))]
mod tests {
    use super::*;
    use crate::speech::builtin::{
        CommandSaySettings, EndpointSaySettings, EndpointSettings, SystemSettings,
    };
    use alloc::collections::BTreeSet;

    /// Product names and units that read the same in every language.
    const NAMES: &[&str] = &["Hz"];

    #[test]
    fn spanish_says_every_text_of_the_built_in_speech_settings() {
        let table = texts().remove("es").expect("a Spanish table");
        let mut shown = BTreeSet::new();
        shown.extend(texts::of_settings::<EndpointSettings>());
        shown.extend(texts::of_settings::<CommandSaySettings>());
        shown.extend(texts::of_settings::<EndpointSaySettings>());
        shown.extend(texts::of_settings::<SystemSettings>());
        let missing: Vec<&String> = shown
            .iter()
            .filter(|text| {
                !table.contains_key(*text)
                    && !texts::is_literal(text)
                    && !NAMES.contains(&text.as_str())
            })
            .collect();
        assert!(missing.is_empty(), "no Spanish word for {missing:#?}");
    }
}
