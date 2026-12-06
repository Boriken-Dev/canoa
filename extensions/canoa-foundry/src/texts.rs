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
    ("Foundry models", "Modelos de Foundry"),
    (
        "Foundry Local's program (`foundry`) is not installed, and it is what lists these models and downloads them: the Store only shows its answers. Install it from the Store's Programs list and the models are listed here.",
        "El programa de Foundry Local (`foundry`) no está instalado, y es el que lista estos modelos y los descarga: la Tienda solo muestra sus respuestas. Instálalo desde la lista de Programas de la Tienda y aquí se listarán los modelos.",
    ),
    (
        "Runs language models on this computer, for the agents that use a Foundry Local account.",
        "Ejecuta modelos de lenguaje en este equipo, para los agentes que usan una cuenta de Foundry Local.",
    ),
    (
        "Speech to text by a Whisper model that Foundry Local runs on this computer. Load the model on the Foundry models page first: Canoa never loads one for you.",
        "Voz a texto con un modelo Whisper que Foundry Local ejecuta en este equipo. Primero carga el modelo en la página de Modelos de Foundry: Canoa nunca carga uno por ti.",
    ),
    (
        "The audio is written to a temporary file on this computer, handed to Foundry Local's service on a loopback address and removed afterwards: nothing is sent to another service.",
        "El audio se escribe en un archivo temporal en este equipo, se entrega al servicio de Foundry Local en una dirección de loopback y se borra después: no se envía nada a otro servicio.",
    ),
    ("Loaded", "Cargado"),
    ("Downloaded", "Descargado"),
    ("Not downloaded", "No descargado"),
    ("Loaded · {details}", "Cargado · {details}"),
    ("Downloaded · {details}", "Descargado · {details}"),
    ("Not downloaded · {details}", "No descargado · {details}"),
    ("Task", "Tarea"),
    ("Hardware", "Hardware"),
    ("Runtime", "Motor de ejecución"),
    ("Name", "Nombre"),
    ("Size", "Tamaño"),
    ("Builds", "Compilaciones"),
    ("Install {model}", "Instalar {model}"),
    ("Install", "Instalar"),
    ("Remove {model}", "Quitar {model}"),
    ("Remove", "Quitar"),
    ("Load {model}", "Cargar {model}"),
    ("Load", "Cargar"),
    ("Unload {model}", "Descargar de memoria {model}"),
    ("Unload", "Descargar de memoria"),
    (
        "Foundry Local takes {model} out of its cache (`foundry cache rm`).",
        "Foundry Local saca {model} de su caché (`foundry cache rm`).",
    ),
    (
        "Foundry Local downloads {model} ({size}) into its cache, choosing the build that suits this computer.",
        "Foundry Local descarga {model} ({size}) en su caché, eligiendo la compilación que conviene a este equipo.",
    ),
    (
        "Foundry Local downloads {model} into its cache, choosing the build that suits this computer.",
        "Foundry Local descarga {model} en su caché, eligiendo la compilación que conviene a este equipo.",
    ),
    (
        "Foundry Local downloads {model} ({size}) into its cache.",
        "Foundry Local descarga {model} ({size}) en su caché.",
    ),
    (
        "Foundry Local downloads {model} into its cache.",
        "Foundry Local descarga {model} en su caché.",
    ),
    (
        "The download is Foundry Local's own and Canoa checks nothing of it, so it is shown as not verified.",
        "La descarga es propia de Foundry Local y Canoa no comprueba nada de ella, por eso se muestra como no verificada.",
    ),
    ("It can take long.", "Puede tardar mucho."),
    (
        "Foundry Local loads {model}.",
        "Foundry Local carga {model}.",
    ),
    (
        "A loaded model stays in memory until Foundry Local's service is stopped (`foundry server stop`), and takes about as much as its download.",
        "Un modelo cargado sigue en memoria hasta que se detiene el servicio de Foundry Local (`foundry server stop`) y ocupa más o menos lo mismo que su descarga.",
    ),
    (
        "Foundry Local takes the model out of memory. The service may keep what it reserved until it is stopped.",
        "Foundry Local saca el modelo de la memoria. El servicio puede conservar lo que reservó hasta que se detenga.",
    ),
    (
        "Most the model takes (context length)",
        "Lo máximo que admite el modelo (longitud de contexto)",
    ),
    (
        "Prompt and answer together, as cached (max length)",
        "Prompt y respuesta juntos, como están en la caché (longitud máxima)",
    ),
    (
        "The model's own files did not say.",
        "Los archivos del propio modelo no lo dicen.",
    ),
    (
        "Not downloaded: its own window is read once it is.",
        "No descargado: su propia ventana se lee cuando se descargue.",
    ),
    (
        "A longer window lets a longer prompt through and keeps more memory for the text so far; a shorter one keeps less. It cannot go above the model's context length.",
        "Una ventana más larga deja pasar un prompt más largo y guarda más memoria del texto hasta ahora; una más corta guarda menos. No puede superar la longitud de contexto del modelo.",
    ),
    (
        "It applies when an account runs this model with the sdk engine: Canoa then makes a folder of its own for the model, with links to Foundry Local's files and its own configuration, and runs the model in a models folder of its own as well, so Foundry Local's cache and its catalog file are not changed (only when Canoa's folder is on another drive than Foundry Local's cache does it use Foundry Local's folder and put its catalog file back afterwards). It takes effect the next time the account's gateway starts. The Foundry Local service engine runs the model as it is cached and does not use this setting.",
        "Se aplica cuando una cuenta ejecuta este modelo con el motor sdk: Canoa hace entonces una carpeta propia para el modelo, con enlaces a los archivos de Foundry Local y a su propia configuración, y ejecuta el modelo también en una carpeta de modelos propia, de modo que la caché de Foundry Local y su archivo de catálogo no cambian (solo cuando la carpeta de Canoa está en otra unidad que la caché de Foundry Local usa la carpeta de Foundry Local y después vuelve a poner su archivo de catálogo). Surte efecto la próxima vez que arranque la pasarela de la cuenta. El motor de servicio de Foundry Local ejecuta el modelo tal como está en la caché y no usa este ajuste.",
    ),
    (
        "Dictation can send its audio to this model through the Foundry Local service on the host: the audio is written to a temporary file there, handed to the service and removed afterwards, and nothing is sent to another service. Canoa never loads a model for you, so load it on this page first.",
        "El dictado puede enviar su audio a este modelo mediante el servicio de Foundry Local en el host: el audio se escribe allí en un archivo temporal, se entrega al servicio y se borra después, y no se envía nada a otro servicio. Canoa nunca carga un modelo por ti, así que cárgalo primero en esta página.",
    ),
    ("It is not loaded now.", "Ahora no está cargado."),
];
