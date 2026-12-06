//! What this crate's pages say in Spanish, keyed by the English text (`canoa::texts`). A product name that is the same in every
//! language is listed as itself, so a test can tell it was meant.

/// The Spanish words as `(English, Spanish)` pairs.
pub const SPANISH: &[(&str, &str)] = &[
    ("Foundry Local models", "Modelos de Foundry Local"),
    (
        "Use the Foundry Local catalog API",
        "Usar la API de catálogo de Foundry Local",
    ),
    (
        "Query the Foundry Local catalog API. Leave off for an ordinary JSON listing.",
        "Consulta la API de catálogo de Foundry Local. Déjalo apagado para un listado JSON común.",
    ),
    (
        "A model run by Foundry Local on this computer, served to the agent through a gateway the host runs for each session. No credential is kept: the model's name and where the service is are the account.",
        "Un modelo que ejecuta Foundry Local en este equipo, servido al agente mediante una pasarela que el host ejecuta para cada sesión. No se guarda ninguna credencial: el nombre del modelo y dónde está el servicio son la cuenta.",
    ),
    ("Engine", "Motor"),
    (
        "For the `sdk` engine: the folder or file of Foundry Local's native library, a copy made outside the installed package, which a program cannot load from.",
        "Para el motor `sdk`: la carpeta o el archivo de la biblioteca nativa de Foundry Local, una copia hecha fuera del paquete instalado, del que un programa no puede cargarla.",
    ),
    (
        "Foundry Local's SDK, in the host's own process, which then holds the model.",
        "El SDK de Foundry Local, en el propio proceso del host, que entonces mantiene el modelo.",
    ),
    (
        "How long one answer may take before the request to the service is ended, for the `service` engine. A large prompt on a slow model needs a long time; the default is 1800 (30 minutes), and there is no ceiling.",
        "Cuánto puede tardar una respuesta antes de que se termine la petición al servicio, para el motor `service`. Un prompt grande en un modelo lento necesita mucho tiempo; el valor predeterminado es 1800 (30 minutos) y no hay tope.",
    ),
    ("Longest answer (seconds)", "Respuesta más larga (segundos)"),
    (
        "Names a model Foundry Local serves. It is not loaded or checked here: load it in Foundry Local before a session.",
        "Nombra un modelo que sirve Foundry Local. Aquí no se carga ni se comprueba: cárgalo en Foundry Local antes de una sesión.",
    ),
    (
        "Names a model that Foundry Local runs on this computer. No credential is kept; the host serves the model to the agent through a gateway for each session.",
        "Nombra un modelo que Foundry Local ejecuta en este equipo. No se guarda ninguna credencial; el host sirve el modelo al agente mediante una pasarela en cada sesión.",
    ),
    ("Native library", "Biblioteca nativa"),
    ("Service address", "Dirección del servicio"),
    (
        "The Foundry Local service the person runs, which holds the model.",
        "El servicio de Foundry Local que ejecuta la persona, que mantiene el modelo.",
    ),
    (
        "The Foundry Local service, `http://127.0.0.1:PORT`. The running service is used when this is empty.",
        "El servicio de Foundry Local, `http://127.0.0.1:PORT`. Si se deja vacío, se usa el servicio que está corriendo.",
    ),
    (
        "The model variant to serve, as `foundry model list` shows it (`qwen3-14b-generic-gpu:2`). Load it in Foundry Local first: this never loads one.",
        "La variante del modelo que se sirve, tal como la muestra `foundry model list` (`qwen3-14b-generic-gpu:2`). Cárgala primero en Foundry Local: esto nunca carga una.",
    ),
    (
        "Use a Foundry Local model",
        "Usar un modelo de Foundry Local",
    ),
    (
        "`service` (the default) uses the Foundry Local service you run, which holds the model. `sdk` runs the model inside this program through Foundry Local's SDK, which needs the native library below and loads the model into this program's memory.",
        "`service` (el predeterminado) usa el servicio de Foundry Local que ejecutas, que mantiene el modelo. `sdk` ejecuta el modelo dentro de este programa mediante el SDK de Foundry Local, que necesita la biblioteca nativa de abajo y carga el modelo en la memoria de este programa.",
    ),
    (
        "the agent is told any model name is this model; what the model cannot do (tools, images) is refused with the reason",
        "al agente se le dice que cualquier nombre de modelo es este modelo; lo que el modelo no puede hacer (herramientas, imágenes) se rechaza con el motivo",
    ),
    (
        "the model runs in Foundry Local on this computer: load it there first, and unload it when you are done, since it holds memory other work needs",
        "el modelo corre en Foundry Local en este equipo: cárgalo allí primero y descárgalo al terminar, porque ocupa memoria que necesita otro trabajo",
    ),
    (
        "How many tokens a prompt and its answer may take together. It cannot go above the model's own context length. Empty runs the model with its own window.",
        "Cuántos tokens pueden ocupar juntos un prompt y su respuesta. No puede superar la longitud de contexto propia del modelo. Si se deja vacío, el modelo corre con su propia ventana.",
    ),
    (
        "The window a model is run with: how many tokens a prompt and its answer may take together.",
        "La ventana con la que corre un modelo: cuántos tokens pueden ocupar juntos un prompt y su respuesta.",
    ),
    ("Window", "Ventana"),
    ("the model's own", "el propio del modelo"),
];
