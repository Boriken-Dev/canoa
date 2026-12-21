//! The formats canoa.cfg may be written in, registered with anycfg over guatiao's value: TOML always, YAML and JSON behind
//! the `yaml` and `json` features. A file's first line (`#!yaml`, `#!json`, `#!toml`) names its format, and none means TOML.
//!
//! YAML and JSON have a null that TOML lacks: a key holding one is left out, which reads as not set, and one in a list is
//! refused. [`read`] applies that rule to what a codec returns.

use alloc::string::String;
use std::sync::OnceLock;

use anycfg::Formats;
use canoa::brand::CONFIG_FILE;
use guatiao::{List, Map, Tag, TryAsMut, TryAsRef, Value};
use guatiao_serde::Presentation;

/// The registry for canoa.cfg's formats.
pub(crate) fn formats() -> &'static Formats<Value> {
    static FORMATS: OnceLock<Formats<Value>> = OnceLock::new();
    FORMATS.get_or_init(|| {
        let mut formats = Formats::new();
        let registered = guatiao_serde::anycfg::register(&mut formats, Presentation::new())
            .and_then(|()| formats.register_auto(["cfg"], "toml"));
        assert!(
            registered.is_ok(),
            "the configuration file's formats register"
        );
        formats
    })
}

/// A document of canoa.cfg's, in whichever format its name or first line gives, as a table of settings.
pub(crate) fn read(bytes: &[u8], options: anycfg::Options<'_>) -> Result<Value, anycfg::Error> {
    // guatiao-serde registers every format any crate of the build asked it for, so this build's own features say which are read.
    let format = formats().detect(bytes, options)?.format;
    if !READ.contains(&format) {
        return Err(anycfg::Error::UnsupportedFormat {
            registered: READ.iter().map(|name| (*name).to_owned()).collect(),
        });
    }
    settle(formats().from_slice(bytes, options)?)
}

/// The formats this build reads, sorted.
const READ: &[&str] = &[
    #[cfg(feature = "json")]
    "json",
    "toml",
    #[cfg(feature = "yaml")]
    "yaml",
];

/// What a null means here: a key holding one is not set, a null in a list is refused, a null document is an empty table, and
/// the top level is a table.
fn settle(mut value: Value) -> Result<Value, anycfg::Error> {
    if is_null(&value) {
        return Ok(Value::from(Map::new()));
    }
    if TryAsMut::<Map>::try_as_mut(&mut value).is_none() {
        return Err(refused(
            "the top level is not a table of settings".to_owned(),
        ));
    }
    drop_nulls(&mut value)?;
    Ok(value)
}

fn is_null(value: &Value) -> bool {
    value.tag() == Ok(Tag::GUATIAO_NULL)
}

fn drop_nulls(value: &mut Value) -> Result<(), anycfg::Error> {
    if let Some(map) = TryAsMut::<Map>::try_as_mut(value) {
        let unset: alloc::vec::Vec<String> = map
            .iter()
            .filter(|entry| is_null(entry.value()))
            .map(|entry| entry.key().to_owned())
            .collect();
        for key in unset {
            map.discard(&key);
        }
        for (_, member) in map.iter_mut() {
            drop_nulls(member)?;
        }
    } else if let Some(list) = TryAsMut::<List>::try_as_mut(value) {
        for item in list.iter_mut() {
            if is_null(item) {
                return Err(refused(format!(
                    "a list holds a null, which has no place in {CONFIG_FILE}"
                )));
            }
            drop_nulls(item)?;
        }
    }
    Ok(())
}

fn refused(message: String) -> anycfg::Error {
    anycfg::Error::Conversion {
        path: None,
        message: Some(message),
    }
}

/// Whether `value` is a table.
pub(crate) fn is_table(value: &Value) -> bool {
    TryAsRef::<Map>::try_as_ref(value).is_some()
}

/// `value` as a setting: a null is no setting, so a key holding one and an item of a list that is one are left out, and a
/// null itself is `None`.
pub(crate) fn unset(value: &Value) -> Option<Value> {
    if let Some(map) = TryAsRef::<Map>::try_as_ref(value) {
        let kept: Map = map
            .iter()
            .filter_map(|entry| Some((entry.key(), unset(entry.value())?)))
            .collect();
        return Some(Value::from(kept));
    }
    if let Some(list) = TryAsRef::<List>::try_as_ref(value) {
        let kept: List = list.iter().filter_map(unset).collect();
        return Some(Value::from(kept));
    }
    (!is_null(value)).then(|| value.clone())
}
