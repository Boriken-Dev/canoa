//! What the mail crate asks of a backend's schema: which settings are secrets, and whether a setting exists.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "the sets are std's"
)]

use std::collections::BTreeSet;

use coqui_acp_api::guatiao::Value;
use coqui_acp_api::guatiao::schema::SchemaRef;

/// The settings a schema marks as secrets: a read never answers them.
pub(crate) fn secrets_of(schema: &Value) -> BTreeSet<String> {
    SchemaRef::new(schema)
        .map(|schema| {
            schema
                .fields()
                .filter(|field| field.is_sensitive())
                .map(|field| field.key().to_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// Whether the schema has a setting called `key`.
pub(crate) fn takes(schema: &Value, key: &str) -> bool {
    SchemaRef::new(schema).is_some_and(|schema| schema.find(key).is_some())
}
