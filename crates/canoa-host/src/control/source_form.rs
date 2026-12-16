//! `providers/source_settings`: the form of a source file the person is about to add. The settings schema the file declares is read as
//! data (nothing of the file runs), so the application draws the form before the source is added, and the policy in force says,
//! for the values entered so far, which a rule reports and which it refuses.

use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{Map, Value};

use super::params::reply;
use super::{Caller, Control, REFUSED, bad, text_param};

/// One setting a rule of the policy does not accept the value of.
#[derive(Serialize)]
struct SaidRow {
    /// The setting's path in the schema (`isolation`, `limits.memory`).
    path: String,
    /// The rule's words.
    text: String,
    /// Whether the rule refuses the source with this value, and does not only report it.
    refused: bool,
}

/// `{"schema": JSON Schema, "said": [{path, text, refused}]}`.
#[derive(Serialize)]
struct SourceForm {
    schema: Value,
    said: Vec<SaidRow>,
}

impl Control {
    /// `providers/source_settings` `{"file", "settings"?}` -> `{"schema", "said"}`: the settings schema the source file declares and,
    /// for `settings` (the values entered so far, by the schema's names; a setting left out reads as its default), what the policy
    /// says of each setting a rule names. A relative `file` is read from the folder of canoa.cfg. Needs `hosting`, as adding the
    /// source does.
    // typed-boundary: free-form a control method's params
    pub(super) fn r_providers_source_settings(
        &self,
        _: &Caller,
        _: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        let file = text_param(params, "file")?.ok_or_else(|| bad("file is needed"))?;
        let settings = match params.get("settings") {
            None | Some(Value::Null) => Map::new(),
            Some(Value::Object(map)) => map.clone(),
            Some(_) => return Err(bad("settings is an object")),
        };
        let path = self.source_path(file);
        let schema = crate::provider::source_schema(&path).map_err(|why| (REFUSED, why))?;
        let config = self.loaded_config()?;
        let said = crate::source_settings::judge(&config.policy, "this source", &schema, &settings)
            .into_iter()
            .map(|said| SaidRow {
                text: said.text().to_owned(),
                refused: said.verdict.is_refused(),
                path: said.path,
            })
            .collect();
        Ok(reply(&SourceForm { schema, said }))
    }

    /// `file` as a path: a relative one is the folder of canoa.cfg's.
    fn source_path(&self, file: &str) -> PathBuf {
        let path = Path::new(file);
        match self.files.config_file().and_then(Path::parent) {
            Some(base) if path.is_relative() => base.join(path),
            _ => path.to_path_buf(),
        }
    }
}
