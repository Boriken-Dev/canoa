//! What this crate refuses with and its settings say in Spanish, keyed by the English text (`canoa::texts`). A text with a value in it
//! names the value in braces.

/// The Spanish words as `(English, Spanish)` pairs.
pub const SPANISH: &[(&str, &str)] = &[
    // What the adapter refuses with.
    (
        "a name is an item of the vault, or an item, # and one of its fields",
        "un nombre es un elemento de la bóveda, o un elemento, # y uno de sus campos",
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
        "The sealed file the items are kept in.",
        "El archivo sellado donde se guardan los elementos.",
    ),
    ("Offer to make the file", "Ofrecer crear el archivo"),
    (
        "Whether the instance offers `set_up` to make the file when it is not there. Default false: a missing file makes the instance unavailable.",
        "Si se ofrece crear el archivo cuando no existe. De entrada, no: si falta el archivo, la bóveda no está disponible.",
    ),
    ("Lock after", "Bloquear tras"),
    (
        "How many seconds after it was opened the instance locks itself; never when absent.",
        "Cuántos segundos después de abrirse se bloquea sola; nunca si no se indica.",
    ),
    ("Key", "Clave"),
    (
        "A 32-byte key in base64 that opens a key slot of the file, a secret, typically a reference to another instance. With it the instance opens itself whenever it is used, until it is locked by hand.",
        "Una clave de 32 bytes en base64 que abre una ranura del archivo; es un secreto, normalmente una referencia a otra bóveda. Con ella se abre sola cada vez que se usa, hasta que se bloquea a mano.",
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
        "The name every entry of this instance lives under in the system's store, so another program's entries and these never meet, and two installations with different names never share an entry. Default `guacara`.",
        "El nombre bajo el que está cada entrada de esta bóveda en el almacén del sistema, para que las de otro programa y estas nunca se mezclen, y dos instalaciones con nombres distintos no compartan ninguna. De entrada, `guacara`.",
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
        "The vault's address: `https://vault.bitwarden.com` (the default), `https://vault.bitwarden.eu`, or a self-hosted server's or a Vaultwarden's. `https` unless `allow_http` is set.",
        "La dirección de la bóveda: `https://vault.bitwarden.com` (la de entrada), `https://vault.bitwarden.eu`, o la de un servidor propio o un Vaultwarden. `https`, salvo que se active `allow_http`.",
    ),
    ("Identity service", "Servicio de identidad"),
    (
        "The identity service's address, for a server that keeps it apart; `<server>/identity` when absent (Bitwarden's own clouds have theirs built in).",
        "La dirección del servicio de identidad, para un servidor que lo tiene aparte; `<server>/identity` si no se indica (las nubes de Bitwarden ya se conocen).",
    ),
    ("API address", "Dirección de la API"),
    (
        "The API's address, for a server that keeps it apart; `<server>/api` when absent.",
        "La dirección de la API, para un servidor que la tiene aparte; `<server>/api` si no se indica.",
    ),
    (
        "Allow an unencrypted server address",
        "Permitir una dirección sin cifrar",
    ),
    (
        "Whether `http` addresses are accepted for this server. With it the vault is still encrypted, but the API key, the proof of the master password and the access token cross the network in the clear. Default false.",
        "Si se aceptan direcciones `http` para este servidor. La bóveda sigue cifrada, pero la clave de la API, la prueba de la contraseña maestra y el token de acceso cruzan la red a la vista. De entrada, no.",
    ),
    ("E-mail address", "Dirección de correo"),
    (
        "The account's e-mail address: the master key is salted with it, and a password login names it.",
        "La dirección de correo de la cuenta: la clave maestra se deriva con ella y un inicio de sesión con contraseña la nombra.",
    ),
    ("Master password", "Contraseña maestra"),
    (
        "The master password the instance unlocks the vault with when it is first needed, a secret. Without it the instance starts locked and a caller unlocks it with the master password.",
        "La contraseña maestra con que se desbloquea la bóveda cuando hace falta por primera vez; es un secreto. Sin ella empieza bloqueada y se desbloquea con la contraseña maestra.",
    ),
    ("API key: client ID", "Clave de la API: ID de cliente"),
    (
        "The personal API key's `client_id` (`user.<uuid>`): logs in without two-step login. Needs `client_secret`.",
        "El `client_id` de la clave personal de la API (`user.<uuid>`): inicia sesión sin verificación en dos pasos. Necesita `client_secret`.",
    ),
    (
        "API key: client secret",
        "Clave de la API: secreto de cliente",
    ),
    (
        "The personal API key's `client_secret`, a secret. Needs `client_id`.",
        "El `client_secret` de la clave personal de la API; es un secreto. Necesita `client_id`.",
    ),
    ("Device ID", "ID del dispositivo"),
    (
        "The identifier this instance gives the server as its device: a UUID. Not a secret. One is made when the instance is built if absent; keep it in the configuration, or the server sees a new device every time.",
        "El identificador que se le da al servidor como dispositivo: un UUID. No es un secreto. Si falta se crea uno cada vez; guárdalo en la configuración, o el servidor verá un dispositivo nuevo en cada ocasión.",
    ),
    ("A call may take", "Una llamada puede tardar"),
    (
        "How many seconds one exchange with the server may take. Default 60.",
        "Cuántos segundos puede tardar un intercambio con el servidor. De entrada, 60.",
    ),
    ("Keep the vault for", "Conservar la bóveda durante"),
    (
        "How many seconds the encrypted vault is kept in memory before it is fetched again, and how long a host may keep what it read (`Read::ask_again_in`). Absent: fetched for every call, and no `ask_again_in`.",
        "Cuántos segundos se guarda en memoria la bóveda cifrada antes de volver a pedirla, y cuánto se puede conservar lo leído (`Read::ask_again_in`). Si no se indica, se pide en cada llamada y no hay `ask_again_in`.",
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
        "Where it listens: `tcp://HOST:PORT`, or on this computer `pipe://NAME` or `pipe:///PATH`. Left out, where vaults are shared on this computer: what the variable `GUACARA_SOCK` names, or else the usual place.",
        "Dónde escucha: `tcp://HOST:PORT`, o en este equipo `pipe://NAME` o `pipe:///PATH`. Si no se indica, donde se comparten bóvedas en este equipo: lo que nombra la variable `GUACARA_SOCK` o, si no, el lugar de siempre.",
    ),
    (
        "Its id, `sha256:...`, as pairing with it gave. Another one at that address is not asked. On this computer it can be left out: the system says that what listens there is this user's.",
        "Su id, `sha256:...`, tal como lo dio el emparejamiento. A otro que esté en esa dirección no se le pregunta. En este equipo se puede dejar vacío: el sistema dice que quien escucha ahí es de este usuario.",
    ),
    ("This machine's identity", "Identidad de esta máquina"),
];
