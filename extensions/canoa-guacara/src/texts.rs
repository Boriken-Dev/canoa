//! What this crate refuses with and its settings say in Spanish, keyed by the English text (`canoa::texts`). A text with a value in it
//! names the value in braces.

/// The Spanish words as `(English, Spanish)` pairs.
pub const SPANISH: &[(&str, &str)] = &[
    // What the adapter and the host refuse with.
    (
        "the setting {name} is true or false",
        "el ajuste {name} es true o false",
    ),
    (
        "an agent started this command, so it does not ask another program for its vaults: turn on ask_for_agents for this vault to let it",
        "un agente inició este comando, así que no pide sus bóvedas a otro programa: activa ask_for_agents en esta bóveda para permitirlo",
    ),
    (
        "{name} did not put that item in the vault, so it does not change it: turn on change_others for this vault to let it",
        "{name} no puso ese elemento en la bóveda, así que no lo cambia: activa change_others en esta bóveda para permitirlo",
    ),
    (
        "the network cannot be used: {error}",
        "no se puede usar la red: {error}",
    ),
    (
        "a name is an item of the vault, or an item, # and one of its fields",
        "un nombre es un elemento de la bóveda, o un elemento, # y uno de sus campos",
    ),
    (
        "it did not answer within {seconds} seconds",
        "no respondió en {seconds} segundos",
    ),
    (
        "it did not answer within {seconds} seconds: it may be waiting for your answer there",
        "no respondió en {seconds} segundos: quizá espera tu respuesta allí",
    ),
    (
        "announcements on the local network cannot be used (UDP port 5353; a firewall may be in the way): {why}",
        "no se pueden usar los anuncios de la red local (puerto UDP 5353; quizá los corta un cortafuegos): {why}",
    ),
    (
        "the setting {setting} is not one that is taken from another secret",
        "el ajuste {setting} no es de los que se toman de otro secreto",
    ),
    (
        "the setting {setting} names a secret through too many vaults",
        "el ajuste {setting} nombra un secreto a través de demasiadas bóvedas",
    ),
    (
        "the setting {setting} is the secret {name} of {entry}, which is not held",
        "el ajuste {setting} es el secreto {name} de {entry}, que no está guardado",
    ),
    (
        "the login needs a second step, which only an unlock with the master password can answer: with an API key (client_id, client_secret) it needs none",
        "el inicio de sesión necesita un segundo paso, que solo se puede dar al desbloquear con la contraseña maestra: con una clave de API (client_id, client_secret) no hace falta",
    ),
    (
        "the vault is locked: the login needs a second step, which only an unlock with the master password can answer: with an API key (client_id, client_secret) it needs none",
        "la bóveda está bloqueada: el inicio de sesión necesita un segundo paso, que solo se puede dar al desbloquear con la contraseña maestra: con una clave de API (client_id, client_secret) no hace falta",
    ),
    (
        "the configured master password does not open the vault: unlock it with the right one, or correct the settings",
        "la contraseña maestra configurada no abre la bóveda: desbloquéala con la correcta o corrige los ajustes",
    ),
    (
        "the vault is locked: the configured master password does not open the vault: unlock it with the right one, or correct the settings",
        "la bóveda está bloqueada: la contraseña maestra configurada no abre la bóveda: desbloquéala con la correcta o corrige los ajustes",
    ),
    (
        "the server refused the API key (client_id, client_secret): correct it in the settings, or unlock with the master password to try it again",
        "el servidor rechazó la clave de API (client_id, client_secret): corrígela en los ajustes o desbloquea con la contraseña maestra para probarla otra vez",
    ),
    (
        "the vault is locked: the server refused the API key (client_id, client_secret): correct it in the settings, or unlock with the master password to try it again",
        "la bóveda está bloqueada: el servidor rechazó la clave de API (client_id, client_secret): corrígela en los ajustes o desbloquea con la contraseña maestra para probarla otra vez",
    ),
    ("the vault is locked", "la bóveda está bloqueada"),
    (
        "there is no vault here yet: the password you give it makes it",
        "aquí no hay bóveda todavía: la contraseña que le des la crea",
    ),
    (
        "the password could not be handed over",
        "no se pudo entregar la contraseña",
    ),
    (
        "the vault is locked: {why}",
        "la bóveda está bloqueada: {why}",
    ),
    (
        "the vault cannot be reached",
        "no se puede llegar a la bóveda",
    ),
    (
        "the vault cannot be reached: {why}",
        "no se puede llegar a la bóveda: {why}",
    ),
    (
        "the vault is not available on this computer",
        "la bóveda no está disponible en este equipo",
    ),
    (
        "the vault is not available on this computer: {why}",
        "la bóveda no está disponible en este equipo: {why}",
    ),
    (
        "the vault waits for an answer",
        "la bóveda espera una respuesta",
    ),
    (
        "the vault waits for an answer: {why}",
        "la bóveda espera una respuesta: {why}",
    ),
    (
        "the vault has no such item",
        "la bóveda no tiene ese elemento",
    ),
    (
        "the vault has no such item: {why}",
        "la bóveda no tiene ese elemento: {why}",
    ),
    (
        "several items of the vault have that name",
        "varios elementos de la bóveda tienen ese nombre",
    ),
    (
        "several items of the vault have that name: {why}",
        "varios elementos de la bóveda tienen ese nombre: {why}",
    ),
    (
        "the item was changed meanwhile",
        "el elemento cambió entretanto",
    ),
    (
        "the item was changed meanwhile: {why}",
        "el elemento cambió entretanto: {why}",
    ),
    (
        "the vault asks for a second step to sign in, which cannot be given here: use a sign-in that needs none, such as an API key",
        "la bóveda pide un segundo paso para iniciar sesión, que aquí no se puede dar: usa un inicio de sesión que no lo necesite, como una clave de API",
    ),
    (
        "the vault asks for a second step to sign in, which cannot be given here: use a sign-in that needs none, such as an API key: {why}",
        "la bóveda pide un segundo paso para iniciar sesión, que aquí no se puede dar: usa un inicio de sesión que no lo necesite, como una clave de API: {why}",
    ),
    ("the vault does not do that", "la bóveda no hace eso"),
    (
        "the vault does not do that: {why}",
        "la bóveda no hace eso: {why}",
    ),
    (
        "the vault does not give that value out",
        "la bóveda no entrega ese valor",
    ),
    (
        "the vault does not give that value out: {why}",
        "la bóveda no entrega ese valor: {why}",
    ),
    ("the vault did not do it", "la bóveda no lo hizo"),
    (
        "the vault did not do it: {why}",
        "la bóveda no lo hizo: {why}",
    ),
    (
        "the vault did not say what the item is",
        "la bóveda no dijo qué es el elemento",
    ),
    (
        "the vault's list does not end",
        "la lista de la bóveda no termina",
    ),
    (
        "that item is a session of the computer that made it, or does not say what it is, so it is not used: turn on use_sessions for this vault to use it",
        "ese elemento es una sesión del equipo que lo hizo, o no dice qué es, así que no se usa: activa use_sessions en esta bóveda para usarlo",
    ),
    (
        "that field holds bytes, not text",
        "ese campo guarda bytes, no texto",
    ),
    (
        "this vault is read and keeps nothing it is given",
        "esta bóveda se lee y no guarda nada de lo que se le da",
    ),
    (
        "a secret is kept as an item, not as one field: turn on change_others for this vault to change a field of an item",
        "un secreto se guarda como un elemento, no como un campo: activa change_others en esta bóveda para cambiar un campo de un elemento",
    ),
    (
        "a secret is forgotten as an item, not as one field",
        "un secreto se olvida como un elemento, no como un campo",
    ),
    (
        "the vault kept the secret under a name of its own, so it is not found by this one",
        "la bóveda guardó el secreto con un nombre propio, así que con este no se encuentra",
    ),
    ("the vault does not answer", "la bóveda no responde"),
    (
        "that does not unlock the vault: it is still locked",
        "eso no desbloquea la bóveda: sigue bloqueada",
    ),
    // A sealed file.
    (
        "Items kept in an encrypted file",
        "Elementos guardados en un archivo cifrado",
    ),
    (
        "What an instance of the file provider is built from.",
        "Con qué se crea una bóveda en un archivo.",
    ),
    ("File", "Archivo"),
    (
        "The encrypted file this vault is kept in.",
        "El archivo cifrado donde se guarda esta bóveda.",
    ),
    ("Offer to make the file", "Ofrecer crear el archivo"),
    (
        "Turn this on for a new vault: when the file is not there you are asked for a password and it is made. With a key below, the first item you save makes it.",
        "Actívalo para una bóveda nueva: si el archivo no existe, se te pide una contraseña y se crea. Con una clave abajo, lo crea el primer elemento que guardes.",
    ),
    ("Lock after", "Bloquear tras"),
    (
        "How many seconds after it was opened this vault locks itself. Leave empty to keep it open.",
        "Cuántos segundos después de abrirse se bloquea sola esta bóveda. Déjalo vacío para que siga abierta.",
    ),
    ("Key", "Clave"),
    (
        "Where a key that opens this file is kept, in another vault: 32 bytes in base64. With it this vault opens itself whenever it is used, until you lock it.",
        "Dónde se guarda, en otra bóveda, una clave que abre este archivo: 32 bytes en base64. Con ella esta bóveda se abre sola cada vez que se usa, hasta que la bloquees.",
    ),
    // The system's store.
    ("System store", "Almacén del sistema"),
    (
        "Items kept in the system's own credential store: Credential Manager, Keychain or Secret Service",
        "Elementos guardados en el almacén de credenciales del sistema: Administrador de credenciales, Llavero o Secret Service",
    ),
    (
        "What an instance of the system provider is built from.",
        "Con qué se crea una bóveda en el almacén del sistema.",
    ),
    (
        "Name in the system's store",
        "Nombre en el almacén del sistema",
    ),
    (
        "The name your entries are filed under in the system's own store. Leave it as it is unless you want a separate set of entries.",
        "El nombre con el que se archivan tus entradas en el almacén del sistema. Déjalo como está, salvo que quieras un grupo de entradas aparte.",
    ),
    (
        "Show what other programs keep there",
        "Mostrar lo que otros programas guardan ahí",
    ),
    (
        "Also lists the entries other programs made in the system's own store. You can read and remove them here, and only change them in the program that made them. The system may ask you before it shows one.",
        "También lista las entradas que otros programas hicieron en el almacén del sistema. Aquí puedes leerlas y quitarlas, y solo se cambian en el programa que las hizo. El sistema puede preguntarte antes de mostrar una.",
    ),
    // A Bitwarden server.
    (
        "Items of a Bitwarden or Vaultwarden vault, read from the server's API and decrypted on this host",
        "Elementos de una bóveda de Bitwarden o Vaultwarden, leídos de la API del servidor y descifrados en este equipo",
    ),
    (
        "What an instance of the Bitwarden provider is built from.",
        "Con qué se crea una bóveda de Bitwarden.",
    ),
    ("Server", "Servidor"),
    (
        "Leave empty for bitwarden.com. For Bitwarden's other service or a server of your own, type its address, for example https://vault.example.com.",
        "Déjalo vacío para bitwarden.com. Para el otro servicio de Bitwarden o un servidor tuyo, escribe su dirección, por ejemplo https://vault.example.com.",
    ),
    ("Identity service", "Servicio de identidad"),
    (
        "Only for a server that keeps its sign-in service at another address. Leave empty to use the server's own.",
        "Solo para un servidor que tiene su inicio de sesión en otra dirección. Déjalo vacío para usar la del servidor.",
    ),
    ("API address", "Dirección de la API"),
    (
        "Only for a server that keeps its API at another address. Leave empty to use the server's own.",
        "Solo para un servidor que tiene su API en otra dirección. Déjalo vacío para usar la del servidor.",
    ),
    (
        "Allow an unencrypted server address",
        "Permitir una dirección sin cifrar",
    ),
    (
        "Lets you use an address that starts with http instead of https. Your vault stays encrypted, but your sign-in details cross the network in the clear. Leave it off unless you know the connection is safe.",
        "Permite usar una dirección que empieza por http en vez de https. Tu bóveda sigue cifrada, pero tus datos de inicio de sesión cruzan la red sin cifrar. Déjalo apagado salvo que sepas que la conexión es segura.",
    ),
    ("E-mail address", "Dirección de correo"),
    (
        "The address you sign in to Bitwarden with.",
        "La dirección con la que inicias sesión en Bitwarden.",
    ),
    ("Master password", "Contraseña maestra"),
    (
        "Where the master password is kept, in another vault, so that this vault unlocks itself. Leave it empty to type the password each time you unlock.",
        "Dónde se guarda, en otra bóveda, la contraseña maestra, para que esta se desbloquee sola. Déjalo vacío para escribir la contraseña cada vez que la desbloquees.",
    ),
    ("API key: client ID", "Clave de la API: ID de cliente"),
    (
        "To sign in with a personal API key instead of your password, which skips the two-step sign-in. It starts with user. and needs the client secret too.",
        "Para iniciar sesión con una clave personal de la API en vez de tu contraseña, sin la verificación en dos pasos. Empieza por user. y también necesita el secreto de cliente.",
    ),
    (
        "API key: client secret",
        "Clave de la API: secreto de cliente",
    ),
    (
        "Where the secret that goes with the client ID is kept, in another vault.",
        "Dónde se guarda, en otra bóveda, el secreto que acompaña al ID de cliente.",
    ),
    ("Device ID", "ID del dispositivo"),
    (
        "How this app names itself to the server. Leave it empty: one is made for you and kept.",
        "Cómo se identifica esta aplicación ante el servidor. Déjalo vacío: se crea uno por ti y se conserva.",
    ),
    ("A call may take", "Una llamada puede tardar"),
    (
        "How long to wait for the server to answer before giving up. The default is 60 seconds.",
        "Cuánto se espera la respuesta del servidor antes de desistir. De entrada, 60 segundos.",
    ),
    ("Keep the vault for", "Conservar la bóveda durante"),
    (
        "How long the downloaded vault is kept before it is fetched again. Leave empty to fetch it every time.",
        "Cuánto se conserva la bóveda descargada antes de volver a pedirla. Déjalo vacío para pedirla cada vez.",
    ),
    // What an entry has besides its provider's own settings.
    (
        "Use browser sessions too",
        "Usar también las sesiones del navegador",
    ),
    (
        "Items of kind session, such as a browser's sign-in, and items that do not say what they are can be used like any other secret of this vault. Whether an agent asks you first is what its permissions say, as for any secret: with full access it does not ask.",
        "Los elementos de tipo sesión, como el inicio de sesión de un navegador, y los que no dicen qué son se pueden usar como cualquier otro secreto de esta bóveda. Si un agente te pregunta antes es lo que dicen sus permisos, como con cualquier secreto: con acceso total no pregunta.",
    ),
    (
        "Change items made elsewhere",
        "Cambiar elementos hechos en otro lugar",
    ),
    (
        "Items Canoa did not make can be replaced and removed from here too. Without it they are only read.",
        "Los elementos que Canoa no hizo también se pueden reemplazar y quitar desde aquí. Sin esto solo se leen.",
    ),
    (
        "Ask for programs an agent starts",
        "Preguntar por los programas que inicia un agente",
    ),
    (
        "A command of Canoa's that an agent started may ask for this vault as well. What then stands between that agent and the vault is the question the other program puts to you, where it puts one.",
        "Un comando de Canoa que inició un agente también puede preguntar por esta bóveda. Lo que queda entonces entre ese agente y la bóveda es la pregunta que te hace el otro programa, donde la hace.",
    ),
    // Another program's or machine's vaults.
    ("Another Guácara", "Otra Guácara"),
    (
        "What a paired machine, or a program of this computer that shares vaults, lets this one use",
        "Lo que una máquina emparejada, o un programa de este equipo que comparte bóvedas, deja usar",
    ),
    (
        "Who to ask. Unknown keys are refused.",
        "A quién preguntar. Se rechazan las claves desconocidas.",
    ),
    ("Address", "Dirección"),
    (
        "Where it listens: `tcp://HOST:PORT`, `ws://`, `wss://` or `webtransport://` with a host, `serial://` with a port of this computer, or on this computer `pipe://NAME` or `pipe:///PATH`. Left out, where vaults are shared on this computer: what the variable `GUACARA_SOCK` names, or else the usual place.",
        "Dónde escucha: `tcp://HOST:PORT`, `ws://`, `wss://` o `webtransport://` con un equipo, `serial://` con un puerto de este equipo, o en este equipo `pipe://NAME` o `pipe:///PATH`. Si no se indica, donde se comparten bóvedas en este equipo: lo que nombra la variable `GUACARA_SOCK` o, si no, el lugar de siempre.",
    ),
    (
        "Its id, `sha256:...`, as pairing with it gave. Another one at that address is not asked. On this computer it can be left out: the system says that what listens there is this user's.",
        "Su id, `sha256:...`, tal como lo dio el emparejamiento. A otro que esté en esa dirección no se le pregunta. En este equipo se puede dejar vacío: el sistema dice que quien escucha ahí es de este usuario.",
    ),
    ("Id", "Identificador"),
    ("Certificate", "Certificado"),
    (
        "The hash of the certificate it has there over `wss` or `webtransport`, `sha256:...`. Left out, the system's authorities say. Its own key is proven besides.",
        "El hash del certificado que tiene ahí por `wss` o `webtransport`, `sha256:...`. Si no se indica, lo dicen las autoridades del sistema. Además se comprueba su propia clave.",
    ),
];
