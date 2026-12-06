//! What this crate's pages say in Spanish, keyed by the English text (`canoa::texts`). A product name that is the same in every
//! language is listed as itself, so a test can tell it was meant.

/// The Spanish words as `(English, Spanish)` pairs.
pub const SPANISH: &[(&str, &str)] = &[
    ("Node.js", "Node.js"),
    (
        "Node.js releases from nodejs.org",
        "Versiones de Node.js de nodejs.org",
    ),
    ("Node.js address", "Dirección de Node.js"),
    ("An npm package", "Un paquete de npm"),
    (
        "A JavaScript runtime: what MCP servers and agents written for it start with node, npm or npx.",
        "Un entorno de ejecución de JavaScript: con lo que arrancan los servidores MCP y los agentes escritos para él, con node, npm o npx.",
    ),
];
