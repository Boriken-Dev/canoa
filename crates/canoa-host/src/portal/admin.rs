//! The files an administrator reads the portal's `[portal]` table from and writes it to, shared by `canoa portal config` and the
//! control channel's `portal/*` methods.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "files are std's"
)]

use std::path::{Path, PathBuf};

/// The files `[portal]` is read from, lowest first, and the one that is written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Files {
    /// The files read, the last highest.
    pub read: Vec<PathBuf>,
    /// The file a change is written to.
    pub write: PathBuf,
    /// The account's own canoa.cfg when the portal does not read it, so that a `[portal]` in it can be said to be ignored.
    pub ignored: Option<PathBuf>,
}

impl Files {
    /// The files `named` (a list as `serve --config` takes it, every file the administrator's and the last written), or, with none
    /// named, the installed and the system's canoa.cfg, the system's written and the account's own left out.
    ///
    /// # Errors
    ///
    /// Why the list cannot be read.
    pub fn resolve(named: Option<&str>) -> Result<Self, String> {
        use crate::config::Layers;
        let named = named.filter(|value| !value.is_empty());
        let layers = Layers::resolve(named, false)?;
        if named.is_some() {
            return Ok(Self {
                read: layers.files.clone(),
                write: layers.own.clone(),
                ignored: None,
            });
        }
        let system = anycfg::system_config_path(Some(Path::new(crate::config::layers::NAME)));
        let read = layers
            .files
            .iter()
            .filter(|file| **file != layers.own || **file == system)
            .cloned()
            .collect();
        let ignored = (layers.own != system).then(|| layers.own.clone());
        Ok(Self {
            read,
            write: system,
            ignored,
        })
    }

    /// These files and no others: `read` lowest first, `write` the file a change goes to.
    #[must_use]
    pub fn at(read: Vec<PathBuf>, write: PathBuf) -> Self {
        Self {
            read,
            write,
            ignored: None,
        }
    }

    /// The `[portal]` tables of the files merged, the one above replacing the one below key by key.
    ///
    /// # Errors
    ///
    /// The file that cannot be read, and why.
    pub fn table(&self) -> Result<toml::Table, String> {
        let mut merged = guatiao::Value::from(guatiao::Map::new());
        for file in &self.read {
            if let Some(value) = value_of(file)? {
                crate::config::layers::merge_into(&mut merged, value);
            }
        }
        guatiao_serde::adapt::from_value::<toml::Table>(&merged)
            .map_err(|error| format!("[portal]: {error}"))
    }

    /// Whether any of the files holds a `[portal]` table.
    ///
    /// # Errors
    ///
    /// The file that cannot be read, and why.
    pub fn configured(&self) -> Result<bool, String> {
        for file in &self.read {
            if value_of(file)?.is_some() {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// The `[portal]` table of one file; none when the file is not there or has none.
///
/// # Errors
///
/// The file, and why it cannot be read.
pub fn table_of(file: &Path) -> Result<Option<toml::Table>, String> {
    value_of(file)?
        .map(|value| {
            guatiao_serde::adapt::from_value::<toml::Table>(&value)
                .map_err(|error| format!("{}: {error}", file.display()))
        })
        .transpose()
}

/// The `[portal]` table of one file as a guatiao value; none when the file is not there or has none.
fn value_of(file: &Path) -> Result<Option<guatiao::Value>, String> {
    use canoa::config_store::{ConfigStore as _, Key};
    if !file.exists() {
        return Ok(None);
    }
    let held = crate::config_store::FileStore::at(file)
        .get(Key::new(["portal"]), &crate::reach::host())
        .map_err(|error| format!("{}: {error}", file.display()))?;
    Ok(held.value.filter(crate::format::is_table))
}
