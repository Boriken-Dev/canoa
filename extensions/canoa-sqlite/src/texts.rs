//! What this crate's pages say in Spanish, keyed by the English text (`canoa::texts`). A product name that is the same in every
//! language is listed as itself, so a test can tell it was meant.

/// The Spanish words as `(English, Spanish)` pairs.
pub const SPANISH: &[(&str, &str)] = &[
    ("SQLite", "SQLite"),
    (
        "A file named sessions.sqlite3 in Canoa's home folder, unless you choose another. It holds every conversation in plain text, protected by the folder's permissions, and is not encrypted.",
        "Un archivo llamado sessions.sqlite3 en la carpeta de inicio de Canoa, salvo que elijas otro. Guarda cada conversación en texto plano, protegido por los permisos de la carpeta, y no está cifrado.",
    ),
    ("A rollback journal.", "Un diario de reversión."),
    (
        "A write-ahead log: readers and the writer do not wait for each other.",
        "Un registro de escritura anticipada: quienes leen y quien escribe no se esperan entre sí.",
    ),
    ("After every transaction.", "Después de cada transacción."),
    (
        "At the moments that matter for a write-ahead log.",
        "En los momentos que importan para un registro de escritura anticipada.",
    ),
    ("File", "Archivo"),
    ("Journal", "Diario"),
    (
        "Never: fastest, and a crash of the machine may lose the last writes.",
        "Nunca: lo más rápido, y una caída de la máquina puede perder las últimas escrituras.",
    ),
    (
        "One database file, built into Canoa: nothing to install.",
        "Un archivo de base de datos, incluido en Canoa: no hay nada que instalar.",
    ),
    ("Open read-only", "Abrir en solo lectura"),
    ("Synchronous", "Sincronización"),
    (
        "Wait for another writer (ms)",
        "Esperar a otro proceso que escribe (ms)",
    ),
];
