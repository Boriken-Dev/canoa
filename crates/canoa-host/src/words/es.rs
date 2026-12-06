//! The host's own descriptions in Spanish: the forms and pages the host itself offers, keyed by the English text.

use canoa::texts::{self, Texts};

pub(super) fn spanish(pairs: &[(&str, &str)]) -> Texts {
    let mut every = Texts::new();
    every.insert("es".to_owned(), texts::language(pairs));
    every
}

/// The Power group of General.
pub(crate) fn power() -> Texts {
    spanish(&[
        ("Power", "Energía"),
        (
            crate::settings_sections::POWER_KEYWORDS,
            "dormir suspender inactivo despierto energía batería suspensión",
        ),
        (
            "Keep this computer awake while a turn runs",
            "Mantener este equipo despierto mientras corre un turno",
        ),
        (
            "Stops this computer from idling to sleep while an agent turn runs, and lets it sleep again when the turn ends. Takes effect when the host starts.",
            "Evita que este equipo se suspenda por inactividad mientras corre el turno de un agente, y lo deja suspenderse de nuevo cuando el turno termina. Se aplica cuando el host arranca.",
        ),
    ])
}

/// What the host describes itself beyond its sections: its network routes, content generators, profile items and the like.
pub(super) fn host() -> Texts {
    texts::merge([power(), pages(), super::es_store::words()])
}

/// The pages the host answers from its own descriptions: Store catalog types and generators, content schemes, profile items,
/// agent entries, the telemetry signals and the speech providers.
pub(crate) fn pages() -> Texts {
    spanish(&[
        // Content schemes and catalog generators.
        ("This computer", "Este equipo"),
        ("A web address", "Una dirección web"),
        (
            "A web address on this computer",
            "Una dirección web en este equipo",
        ),
        (
            "A git repository on this computer",
            "Un repositorio git en este equipo",
        ),
        (
            "A git repository over https",
            "Un repositorio git por https",
        ),
        (
            "A git repository over plain http",
            "Un repositorio git por http sin cifrar",
        ),
        ("A git repository over ssh", "Un repositorio git por ssh"),
        ("An npm package", "Un paquete de npm"),
        ("The URI itself", "La propia URI"),
        ("Run a program", "Ejecutar un programa"),
        ("Program and arguments", "Programa y argumentos"),
        (
            "The program first, then each argument.",
            "Primero el programa y luego cada argumento.",
        ),
        (
            "A program and its arguments, run each time the catalog is refreshed, as you, with your environment. What it prints is the catalog, in the form the type reads.",
            "Un programa y sus argumentos, que se ejecuta cada vez que se actualiza el catálogo, como tú y con tu entorno. Lo que imprime es el catálogo, en la forma que lee el tipo.",
        ),
        ("Folder", "Carpeta"),
        (
            "Where it runs; the host's own folder when empty.",
            "Dónde se ejecuta; la carpeta del propio host si se deja vacío.",
        ),
        ("Seconds it may run", "Segundos que puede correr"),
        ("How long it may run.", "Cuánto tiempo puede correr."),
        ("Output file", "Archivo de salida"),
        (
            "A file it writes, in its folder, to take instead of what it prints.",
            "Un archivo que escribe, en su carpeta, para tomarlo en lugar de lo que imprime.",
        ),
        ("Overlays", "Overlays"),
        ("Skills", "Skills"),
        ("MCP servers", "Servidores MCP"),
        ("Extensions", "Extensiones"),
        ("Listing", "Listado"),
        // Profile items.
        ("Access", "Acceso"),
        ("Sandbox", "Entorno aislado"),
        ("Approvals", "Aprobaciones"),
        ("Network", "Red"),
        (
            "What a command the agent runs may reach, whether it may use the network, and what is asked first: the same for every agent.",
            "Hasta dónde puede llegar un comando que ejecuta el agente, si puede usar la red y qué se pregunta antes: igual para todos los agentes.",
        ),
        (
            "none: the person's own reach. workspace: write only in the session's folders. read-only: change nothing.",
            "none: el alcance propio de la persona. workspace: escribir solo en las carpetas de la sesión. read-only: no cambiar nada.",
        ),
        (
            "The person's own reach.",
            "El alcance propio de la persona.",
        ),
        (
            "Write only in the session's folders.",
            "Escribir solo en las carpetas de la sesión.",
        ),
        ("Change nothing.", "No cambiar nada."),
        (
            "ask: everything first. edits: ask before changes. never: ask nothing.",
            "ask: preguntar todo primero. edits: preguntar antes de los cambios. never: no preguntar nada.",
        ),
        ("Everything first.", "Todo primero."),
        ("Before changes.", "Antes de los cambios."),
        ("Nothing.", "Nada."),
        (
            "Whether the agent's commands may use the network.",
            "Si los comandos del agente pueden usar la red.",
        ),
        ("Account label", "Etiqueta de la cuenta"),
        ("Identity", "Identidad"),
        ("Email address", "Correo electrónico"),
        ("Other variables", "Otras variables"),
        ("One NAME=value per line.", "Un NOMBRE=valor por línea."),
        (
            "The name git commits under.",
            "El nombre con el que git hace los commits.",
        ),
        (
            "The address git commits under.",
            "La dirección con la que git hace los commits.",
        ),
        (
            "The name and address git commits under, the account label the session reports, and any other variable that says who is working.",
            "El nombre y la dirección con los que git hace los commits, la etiqueta de cuenta que informa la sesión y cualquier otra variable que diga quién trabaja.",
        ),
        (
            "What AGENTS_ACCOUNT says to the session's programs.",
            "Lo que AGENTS_ACCOUNT les dice a los programas de la sesión.",
        ),
        ("Starting instructions", "Instrucciones iniciales"),
        (
            "Text added to the session's initial context after every other layer's.",
            "Texto que se añade al contexto inicial de la sesión después del de cualquier otra capa.",
        ),
        ("Mode", "Modo"),
        (
            "The mode the agent starts in.",
            "El modo con el que arranca el agente.",
        ),
        ("Model", "Modelo"),
        (
            "The model the agent starts with; the agent's own when empty.",
            "El modelo con el que arranca el agente; el propio del agente si se deja vacío.",
        ),
        ("Effort", "Esfuerzo"),
        (
            "The effort, or thought level, the agent starts with.",
            "El esfuerzo, o nivel de razonamiento, con el que arranca el agente.",
        ),
        ("Name", "Nombre"),
        ("Route", "Ruta"),
        ("Routes", "Rutas"),
        (
            "The routes this session's programs leave by. A route is one of the host's (Settings, Network, Proxy): the system's own, direct, a proxy, a PAC script or a program, each set once on the host. With none named, the host's own route carries them.",
            "Las rutas por las que salen los programas de esta sesión. Una ruta es una del host (Ajustes, Red, Proxy): la del sistema, directa, un proxy, un script PAC o un programa, cada una configurada una vez en el host. Si no se nombra ninguna, las lleva la ruta del propio host.",
        ),
        (
            "The name of a route the host has. A route the host lacks, or one that does not open, refuses the session.",
            "El nombre de una ruta que tiene el host. Si el host no tiene la ruta, o esta no abre, se rechaza la sesión.",
        ),
        (
            "In order: the first route with destinations that matches decides; then the route of the account the session runs on for the account's own addresses; then the route with no destinations; then the host's route.",
            "En orden: decide la primera ruta con destinos que coincida; luego la ruta de la cuenta en la que corre la sesión para las direcciones de esa cuenta; luego la ruta sin destinos; luego la ruta del host.",
        ),
        ("Destinations", "Destinos"),
        (
            "The destinations this route is for: a host name, *.name for a name and what is under it, an address, or a regular expression matched against the whole host. Empty: every destination no other route names.",
            "Los destinos para los que es esta ruta: un nombre de host, *.nombre para un nombre y lo que hay debajo, una dirección o una expresión regular que se compara con el host completo. Vacío: todos los destinos que ninguna otra ruta nombra.",
        ),
        (
            "A host name (`api.example.com`), a name and everything under it (`*.example.com`), an address, or any other regular expression, matched whole and without regard to case against the destination as the program names it (a name, or an address): `.*` matches every destination, `(api|auth)[.]example[.]com` two.",
            "Un nombre de host (`api.example.com`), un nombre y todo lo que hay debajo (`*.example.com`), una dirección o cualquier otra expresión regular, comparada completa y sin distinguir mayúsculas con el destino como lo nombra el programa (un nombre o una dirección): `.*` coincide con todos los destinos, `(api|auth)[.]example[.]com` con dos.",
        ),
        ("Hosts", "Hosts"),
        ("Hosts that go direct", "Hosts que van directo"),
        (
            "In the NO_PROXY form. Empty keeps what the routes choose.",
            "En la forma de NO_PROXY. Vacío deja lo que eligen las rutas.",
        ),
        ("Certificate", "Certificado"),
        (
            "Hosts that get a client certificate",
            "Hosts que reciben un certificado de cliente",
        ),
        (
            "Each entry is a pattern for hosts (a host name, *.name for a name and what is under it, an address, or any regular expression matched against the whole host: .* is every host) and the certificate to present to them: system (what your keystores choose by the authorities the server names, as a browser would) or one of the certificates this computer lists. The first entry that matches a host decides. For these hosts alone the host's proxy for the session ends the program's TLS with a certificate made on demand by an authority this host process makes in memory (never written to disk; limited to exactly these hosts when every pattern is a plain host, *.name or address) that the session's programs alone are told to trust, and makes its own TLS to the host, presenting the certificate. A program that pins the certificates it trusts, or reads no CA file variable (Windows' own tools), fails for them. Empty ends no TLS.",
            "Cada entrada es un patrón de hosts (un nombre de host, *.nombre para un nombre y lo que hay debajo, una dirección o cualquier expresión regular que se compara con el host completo: .* es todo host) y el certificado que se les presenta: system (lo que eligen tus almacenes de claves según las autoridades que nombra el servidor, como haría un navegador) o uno de los certificados que lista este equipo. Decide la primera entrada que coincida con un host. Solo para esos hosts, el proxy del host para la sesión termina el TLS del programa con un certificado hecho a pedido por una autoridad que este proceso del host crea en memoria (nunca se escribe en disco; limitada exactamente a esos hosts cuando cada patrón es un host simple, *.nombre o una dirección) y en la que solo confían los programas de la sesión, y hace su propio TLS hacia el host presentando el certificado. Un programa que fija los certificados en los que confía, o que no lee ninguna variable de archivo de CA (las herramientas propias de Windows), falla con ellos. Vacío no termina ningún TLS.",
        ),
        (
            "`system` presents what the operating system's keystores choose by the authorities the server names, as a browser would; or the thumbprint (SHA-256, in hex) of one certificate the host lists as available.",
            "`system` presenta lo que eligen los almacenes de claves del sistema operativo según las autoridades que nombra el servidor, como haría un navegador; o la huella (SHA-256, en hexadecimal) de un certificado que el host lista como disponible.",
        ),
        // Agent entries.
        ("Accounts", "Cuentas"),
        ("Profiles", "Perfiles"),
        ("Accounts and profiles", "Cuentas y perfiles"),
        (
            "Only in these workspaces",
            "Solo en estos espacios de trabajo",
        ),
        ("Where it works", "Dónde trabaja"),
        ("What it runs", "Qué ejecuta"),
        ("Harness", "Harness"),
        ("Library", "Biblioteca"),
        ("Source", "Fuente"),
        ("Executable", "Ejecutable"),
        ("Program", "Programa"),
        ("Arguments", "Argumentos"),
        ("Title", "Título"),
        ("Read its quota with", "Leer su cuota con"),
        (
            "One session for every client",
            "Una sesión para todos los clientes",
        ),
        ("Works in a worktree", "Trabaja en un worktree"),
        ("Auto", "Automático"),
        (
            "A harness's library file, which provides it.",
            "El archivo de biblioteca de un harness, que lo provee.",
        ),
        (
            "A harness's source file, a script that provides it.",
            "El archivo fuente de un harness, un script que lo provee.",
        ),
        (
            "The harness a library provides, which the host runs in place of a program. Name this or a program.",
            "El harness que provee una biblioteca, que el host ejecuta en lugar de un programa. Indica este o un programa.",
        ),
        (
            "The harness's own executable, when it is not the one it finds.",
            "El ejecutable propio del harness, cuando no es el que encuentra.",
        ),
        (
            "A program that speaks ACP on its standard streams, a name found on the search path or a path.",
            "Un programa que habla ACP por sus flujos estándar, un nombre que se halla en la ruta de búsqueda o una ruta.",
        ),
        (
            "A program that speaks ACP on its standard streams, a name found on the search path or a path. Name this or a harness.",
            "Un programa que habla ACP por sus flujos estándar, un nombre que se halla en la ruta de búsqueda o una ruta. Indica este o un harness.",
        ),
        (
            "The program's arguments, one per line.",
            "Los argumentos del programa, uno por línea.",
        ),
        (
            "What the entry is called, which a client names it by.",
            "Cómo se llama la entrada, con el nombre por el que la pide un cliente.",
        ),
        (
            "What the agent is called in the list of sources.",
            "Cómo se llama el agente en la lista de fuentes.",
        ),
        (
            "What a client is shown for the entry in place of its name.",
            "Lo que se le muestra a un cliente de la entrada en lugar de su nombre.",
        ),
        (
            "The accounts, by name, that a client may start a session on.",
            "Las cuentas, por nombre, en las que un cliente puede iniciar una sesión.",
        ),
        (
            "The profiles, by name, that a client may start a session with.",
            "Los perfiles, por nombre, con los que un cliente puede iniciar una sesión.",
        ),
        (
            "The folders a session of this entry may be given, each a whole path. Without one it works wherever the client asks.",
            "Las carpetas que se le pueden dar a una sesión de esta entrada, cada una una ruta completa. Sin ninguna, trabaja donde lo pida el cliente.",
        ),
        (
            "Whether a session works in a worktree of its folder.",
            "Si una sesión trabaja en un worktree de su carpeta.",
        ),
        (
            "Whether one session serves every client of the entry, which can then watch and answer in it together.",
            "Si una sola sesión atiende a todos los clientes de la entrada, que entonces pueden verla y responder en ella juntos.",
        ),
        (
            "How the quota of a program is read; the program's own command decides when none is chosen.",
            "Cómo se lee la cuota de un programa; si no se elige ninguna forma, decide el propio comando del programa.",
        ),
        // Telemetry.
        (
            "A session, from its start to its end.",
            "Una sesión, desde que empieza hasta que termina.",
        ),
        (
            "One turn of a session: how it ended, the model, and the tokens and cost the agent reported.",
            "Un turno de una sesión: cómo terminó, el modelo, y los tokens y el costo que informó el agente.",
        ),
        (
            "A tool call: its kind, the tool's name (never its input or output) and how it ended.",
            "Una llamada a una herramienta: su tipo, el nombre de la herramienta (nunca su entrada ni su salida) y cómo terminó.",
        ),
        (
            "A request for permission: the kind of tool it was for, the outcome and who decided.",
            "Una solicitud de permiso: el tipo de herramienta, el resultado y quién decidió.",
        ),
        (
            "A session could not start or ended badly, and the kind of reason.",
            "Una sesión no pudo empezar o terminó mal, y el tipo de motivo.",
        ),
        (
            "An update could not be made, and the kind of reason.",
            "No se pudo hacer una actualización, y el tipo de motivo.",
        ),
        (
            "An exporter could not deliver a batch, and the kind of reason.",
            "Un exportador no pudo entregar un lote, y el tipo de motivo.",
        ),
        (
            "A spending limit stopped new turns.",
            "Un límite de gasto detuvo los turnos nuevos.",
        ),
        (
            "A spending limit's warning line was reached.",
            "Se alcanzó la línea de aviso de un límite de gasto.",
        ),
        (
            "The host started, and its version.",
            "El host arrancó, y su versión.",
        ),
        (
            "The host restarted, and why.",
            "El host volvió a arrancar, y por qué.",
        ),
        ("The host stopped.", "El host se detuvo."),
        (
            "The one record the Test button of an exporter sends.",
            "El único registro que envía el botón de prueba de un exportador.",
        ),
        (
            "Sessions open now, by agent.",
            "Sesiones abiertas ahora, por agente.",
        ),
        (
            "Turns, by agent and how they ended.",
            "Turnos, por agente y cómo terminaron.",
        ),
        (
            "How long turns took, by agent.",
            "Cuánto tardaron los turnos, por agente.",
        ),
        (
            "Tokens the agents reported, by agent, model and kind of token.",
            "Tokens que informaron los agentes, por agente, modelo y tipo de token.",
        ),
        (
            "What the agents reported spending, in millionths of a US dollar, by agent and model.",
            "Lo que informaron gastar los agentes, en millonésimas de dólar estadounidense, por agente y modelo.",
        ),
        (
            "Tool calls, by kind and how they ended.",
            "Llamadas a herramientas, por tipo y cómo terminaron.",
        ),
        (
            "Requests for permission, by outcome and who decided.",
            "Solicitudes de permiso, por resultado y quién decidió.",
        ),
        (
            "How much of an allowance an agent has used, in thousandths, by agent and allowance.",
            "Cuánto de una cuota ha usado un agente, en milésimas, por agente y cuota.",
        ),
        (
            "Notices the host sent, by event, notifier and result.",
            "Avisos que envió el host, por evento, notificador y resultado.",
        ),
        (
            "Signals an exporter's queue let go of because it was full, by exporter.",
            "Señales que la cola de un exportador soltó por estar llena, por exportador.",
        ),
        (
            "A notice in the windows open on this host.",
            "Un aviso en las ventanas abiertas en este host.",
        ),
        ("Desktop", "Escritorio"),
        ("Files", "Archivos"),
        (
            "How many days of files are kept, at least 1; 14 when none is named.",
            "Cuántos días de archivos se conservan, al menos 1; 14 si no se indica.",
        ),
        ("Keep days", "Días que se conservan"),
        (
            "The folder the files are written in; `telemetry` in the host's home when none is named.",
            "La carpeta donde se escriben los archivos; `telemetry` en la carpeta de inicio del host si no se indica.",
        ),
        (
            "Writes what is recorded to files in a folder on this computer, as OTLP JSON lines.",
            "Escribe lo que se registra en archivos de una carpeta de este equipo, como líneas JSON de OTLP.",
        ),
        (
            "A file for each secret in a folder of this computer, sealed to a key beside it: for a computer with no credential store.",
            "Un archivo por cada secreto en una carpeta de este equipo, sellado con una clave que está al lado: para un equipo sin almacén de credenciales.",
        ),
        (
            "A login for every proxy that names none of its own.",
            "Un inicio de sesión para todo proxy que no nombre uno propio.",
        ),
        (
            "A login for every proxy the script names that names none of its own.",
            "Un inicio de sesión para todo proxy que nombra el script y que no nombra uno propio.",
        ),
        (
            "A program of yours that listens as a proxy: it is started when the route is used and stopped after.",
            "Un programa tuyo que escucha como proxy: se inicia cuando se usa la ruta y se detiene después.",
        ),
        (
            "A proxy auto-config script chooses the proxy of each destination.",
            "Un script de configuración automática de proxy elige el proxy de cada destino.",
        ),
        (
            "Answer Negotiate login",
            "Responder al inicio de sesión Negotiate",
        ),
        (
            "Answer a proxy's Negotiate login",
            "Responder al inicio de sesión Negotiate de un proxy",
        ),
        ("Any other proxy", "Cualquier otro proxy"),
        (
            "Asks you in the app, and keeps the value as long as you choose: once, for the session, until Canoa closes or for a time.",
            "Te lo pregunta en la aplicación y guarda el valor el tiempo que elijas: una vez, durante la sesión, hasta que Canoa se cierre o por un tiempo.",
        ),
        ("Certificates", "Certificados"),
        ("Client certificate", "Certificado de cliente"),
        ("Direct", "Directa"),
        ("Form", "Formulario"),
        ("Git's TLS library", "Biblioteca TLS de git"),
        ("HTTP proxy", "Proxy HTTP"),
        ("HTTPS proxy", "Proxy HTTPS"),
        (
            "How many seconds the program has to start listening (default 10).",
            "Cuántos segundos tiene el programa para empezar a escuchar (10 de forma predeterminada).",
        ),
        ("Login", "Inicio de sesión"),
        ("Manual proxy", "Proxy manual"),
        (
            "No proxy: every connection goes straight to its destination.",
            "Sin proxy: cada conexión va directo a su destino.",
        ),
        ("PAC script", "Script PAC"),
        ("PROXY_PASSWORD", "PROXY_PASSWORD"),
        ("Password secret", "Secreto de la contraseña"),
        ("Password variable", "Variable de la contraseña"),
        ("Proxy", "Proxy"),
        ("Script", "Script"),
        ("Script location", "Ubicación del script"),
        ("Sealed files", "Archivos sellados"),
        ("Service", "Servicio"),
        (
            "Share one program between sessions",
            "Compartir un programa entre sesiones",
        ),
        ("Start within", "Plazo para empezar"),
        ("System", "Sistema"),
        ("System store", "Almacén del sistema"),
        (
            "The folder the files are kept in, with the key that seals them. The host's own folder for secrets when this is left out.",
            "La carpeta donde se guardan los archivos, con la clave que los sella. Si se omite, la carpeta propia del host para secretos.",
        ),
        (
            "The hosts that go direct, in `NO_PROXY` form, replacing the system's list.",
            "Los hosts que van directo, en la forma de `NO_PROXY`, en lugar de la lista del sistema.",
        ),
        (
            "The hosts that go direct, in `NO_PROXY` form, replacing the system's list: names (a name covers its subdomains), `*.suffix`, networks (`10.0.0.0/8`), `host:port`, `<-loopback>` to send loopback through the proxy too.",
            "Los hosts que van directo, en la forma de `NO_PROXY`, en lugar de la lista del sistema: nombres (un nombre cubre sus subdominios), `*.suffix`, redes (`10.0.0.0/8`), `host:port`, `<-loopback>` para enviar también el loopback por el proxy.",
        ),
        (
            "The hosts that go direct, in `NO_PROXY` form.",
            "Los hosts que van directo, en la forma de `NO_PROXY`.",
        ),
        (
            "The hosts that go direct, in `NO_PROXY` form: names (a name covers its subdomains), `*.suffix`, networks (`10.0.0.0/8`), `host:port`, `<-loopback>` to send loopback through the proxy too.",
            "Los hosts que van directo, en la forma de `NO_PROXY`: nombres (un nombre cubre sus subdominios), `*.suffix`, redes (`10.0.0.0/8`), `host:port`, `<-loopback>` para enviar también el loopback por el proxy.",
        ),
        (
            "The id of the secret of the host's store that holds that login's password: the password itself is never in canoa.cfg, and an extension that runs the proxy names the secret it made.",
            "El id del secreto del almacén del host que guarda la contraseña de ese inicio de sesión: la contraseña nunca está en canoa.cfg, y una extensión que ejecuta el proxy nombra el secreto que creó.",
        ),
        (
            "The name of the host variable that holds that login's password.",
            "El nombre de la variable del host que guarda la contraseña de ese inicio de sesión.",
        ),
        (
            "The name of the host variable that holds that login's password: the password itself is never in canoa.cfg.",
            "El nombre de la variable del host que guarda la contraseña de ese inicio de sesión: la contraseña nunca está en canoa.cfg.",
        ),
        (
            "The name the entries are kept under in the operating system's store, so two hosts of one user never share a secret.",
            "El nombre bajo el que se guardan las entradas en el almacén del sistema operativo, para que dos hosts de una misma persona nunca compartan un secreto.",
        ),
        (
            "The program and its arguments, one per line; `{listen}` stands for the `host:port` it must listen on, which is on loopback.",
            "El programa y sus argumentos, uno por línea; `{listen}` representa el `host:port` en el que debe escuchar, que está en loopback.",
        ),
        (
            "The proxy of `http` addresses: `[scheme://][user[:password]@]host[:port]`.",
            "El proxy de las direcciones `http`: `[esquema://][usuario[:contraseña]@]host[:puerto]`.",
        ),
        (
            "The proxy of `https` addresses.",
            "El proxy de las direcciones `https`.",
        ),
        (
            "The proxy of every address the two above do not cover: an HTTP proxy, or `socks5://host:port`.",
            "El proxy de toda dirección que las dos de arriba no cubren: un proxy HTTP o `socks5://host:port`.",
        ),
        (
            "The proxy you type, as HTTP_PROXY, HTTPS_PROXY, ALL_PROXY and NO_PROXY say it.",
            "El proxy que escribes, como lo dicen HTTP_PROXY, HTTPS_PROXY, ALL_PROXY y NO_PROXY.",
        ),
        (
            "Trust exactly the certificates of this PEM file, replacing the system's trust.",
            "Confiar exactamente en los certificados de este archivo PEM, en lugar de la confianza del sistema.",
        ),
        ("Trust only this file", "Confiar solo en este archivo"),
        ("User name", "Nombre de usuario"),
        (
            "What the system says: the proxy variables, else the operating system's proxy settings, PAC and WPAD included.",
            "Lo que dice el sistema: las variables de proxy y, si no, los ajustes de proxy del sistema operativo, con PAC y WPAD incluidos.",
        ),
        (
            "Where the script is: a URL, a `file:` URL or a path.",
            "Dónde está el script: una URL, una URL `file:` o una ruta.",
        ),
        (
            "Whether a proxy that asks for Negotiate or NTLM is answered with the logon session (default true where this build can).",
            "Si a un proxy que pide Negotiate o NTLM se le responde con la sesión de Windows (verdadero de forma predeterminada donde esta compilación puede).",
        ),
        (
            "Whether a proxy that asks for Negotiate or NTLM is answered with the logon session.",
            "Si a un proxy que pide Negotiate o NTLM se le responde con la sesión de Windows.",
        ),
        (
            "Whether sessions whose settings are equal share one running program (default: each session has its own).",
            "Si las sesiones con los mismos ajustes comparten un solo programa en ejecución (de forma predeterminada, cada sesión tiene el suyo).",
        ),
        (
            "`system` (Schannel on Windows, so git uses the system's certificate store) or `git` (git's own and the person's git configuration).",
            "`system` (Schannel en Windows, de modo que git use el almacén de certificados del sistema) o `git` (el propio de git y la configuración de git de la persona).",
        ),
        (
            "`system` (what a browser here would send, from the operating system's keystores), `none`, or the path of a PEM file holding a certificate chain and its unencrypted private key.",
            "`system` (lo que enviaría un navegador aquí, de los almacenes de claves del sistema operativo), `none` o la ruta de un archivo PEM con una cadena de certificados y su clave privada sin cifrar.",
        ),
        ("`system` or `git`.", "`system` o `git`."),
        (
            "`system`, `none`, or the path of a PEM file holding a certificate chain and its unencrypted private key.",
            "`system`, `none` o la ruta de un archivo PEM con una cadena de certificados y su clave privada sin cifrar.",
        ),
        ("my-proxy --listen {listen}", "my-proxy --listen {listen}"),
    ])
}
