//! The host's own words in Spanish for what the Store's model pages say of a catalog's rows, for `kb/offers`, and for what the
//! host answers of its secrets, keyed by the English text (`canoa::texts`). A text with a value in it names the value in braces.

use canoa::texts::Texts;

use super::es::spanish;

/// The rows the host makes from a catalog's items (what installing one asks, which catalog listed it), the model operations of
/// `kb/offers`, the ways to keep a secret and the host's refusals of `secrets/*`.
pub(super) fn words() -> Texts {
    spanish(&[
        // The rows of a catalog's items.
        ("Catalog", "Catálogo"),
        ("License", "Licencia"),
        ("Not installable", "No instalable"),
        (
            "its files are checked in a way this host does not know",
            "sus archivos se comprueban de una forma que este host no conoce",
        ),
        ("installed", "instalado"),
        ("not installable", "no instalable"),
        ("Remove {model}", "Quitar {model}"),
        ("Remove", "Quitar"),
        (
            "The files of this model are deleted from this computer.",
            "Los archivos de este modelo se borran de este equipo.",
        ),
        ("Add {engine} to {model}", "Agregar {engine} a {model}"),
        ("Write", "Escribir"),
        (
            "The file {engine} reads is written from the files already downloaded.",
            "El archivo que lee {engine} se escribe a partir de los archivos ya descargados.",
        ),
        ("Install {model}", "Instalar {model}"),
        ("Install", "Instalar"),
        (
            "The files are downloaded and checked against the {algorithm} digest {catalog} gives.",
            "Los archivos se descargan y se comprueban con el resumen {algorithm} que da {catalog}.",
        ),
        (
            "{catalog} lists no file for this model: the type's program downloads and keeps it, and Canoa does not check what it fetches.",
            "{catalog} no lista ningún archivo para este modelo: el programa del tipo lo descarga y lo guarda, y Canoa no comprueba lo que trae.",
        ),
        (
            "{catalog} gives no checksum for these files, so nothing says they are the ones meant.",
            "{catalog} no da ninguna suma de verificación para estos archivos, así que nada dice que sean los que se buscan.",
        ),
        (
            "Then the file {engine} reads is written from them.",
            "Luego el archivo que lee {engine} se escribe a partir de ellos.",
        ),
        // The operations of the host's model work.
        ("Answer a prompt", "Responder a un prompt"),
        ("Match by meaning", "Comparar por significado"),
        ("Put the best first", "Poner lo mejor primero"),
        ("Turn speech into text", "Convertir la voz en texto"),
        ("Read text aloud", "Leer el texto en voz alta"),
        (
            "no backend is set up to {operation}: add an account with an API key, or a server in [sdk.NAME]",
            "no hay ningún backend configurado para {operation}: agrega una cuenta con una clave de API o un servidor en [sdk.NAME]",
        ),
        // The ways to keep what is typed, and what the host refuses of `secrets/*`.
        ("This once", "Solo esta vez"),
        ("This session", "Esta sesión"),
        ("Until Canoa closes", "Hasta que Canoa se cierre"),
        ("Remember", "Recordar"),
        ("15 minutes", "15 minutos"),
        ("1 hour", "1 hora"),
        ("8 hours", "8 horas"),
        ("1 day", "1 día"),
        ("{seconds} seconds", "{seconds} segundos"),
        (
            "there is no provider entry {provider}",
            "no hay ninguna entrada de proveedor {provider}",
        ),
        (
            "there is no provider entry {name} to remove",
            "no hay ninguna entrada de proveedor {name} que quitar",
        ),
        (
            "{provider} is not a provider entry that can be locked",
            "{provider} no es una entrada de proveedor que se pueda bloquear",
        ),
        (
            "those settings cannot be used: {why}",
            "esos ajustes no se pueden usar: {why}",
        ),
        (
            "On this host `auto` keeps accounts and remembered secrets here, because {why}.",
            "En este host, `auto` guarda aquí las cuentas y los secretos recordados, porque {why}.",
        ),
        (
            "this host has no such method",
            "este host no tiene ese método",
        ),
        // The portal's administrator's methods (`portal/*`).
        (
            "this host runs no portal",
            "este host no ejecuta ningún portal",
        ),
        (
            "this host serves a person of a portal, and only the portal's administrator manages the portal",
            "este host sirve a una persona de un portal, y solo el administrador del portal gestiona el portal",
        ),
        (
            "{name} has no instance",
            "{name} no tiene ninguna instancia",
        ),
        (
            "the portal's settings are not a table",
            "los ajustes del portal no son una tabla",
        ),
        ("not taken: {why}", "no se aceptó: {why}"),
        ("[portal] {why}", "[portal] {why}"),
    ])
}
