//! The host's own [`ConfigStore`]: canoa.cfg's layers, as files in TOML, YAML or JSON, the person's own the one written.
//!
//! Every read and write of the configuration the host makes goes through a store; this is the one it is given unless a test or an
//! embedding gives another. A file in TOML is edited in place, so its comments, its order and the way the person spelled their keys
//! stay; YAML and JSON have no layout of their own and are rewritten whole.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "files are std's"
)]

use canoa::brand::CONFIG_FILE;
use canoa::reach::HostReach;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use canoa::config_store::{
    Changed, Changes, ConfigStore, Held, Key, Layer, LayerInfo, LayerRole, Snapshot, StoreInfo,
    path_problem,
};
use canoa::contribution::{conflicts, enforced_paths};
use canoa::status::{bad_value, changed, internal};
use coqui_acp_api::guatiao::library::ProviderError;
use guatiao::{Map, TryAsRef, Value};
use sha2::{Digest as _, Sha256};

use crate::accounts::commands::{Change, check_cfg, edit_cfg, read_cfg};
use crate::cli::Failed;
use crate::config::Layers;
use crate::contributions::{Collected, ExtLayer};
use crate::format::{is_table, unset};

/// Why a change was not made: the refusal to answer with, whether it is the change's own or the file's lock.
struct Stopped(ProviderError);

impl From<anycfg::Error> for Stopped {
    fn from(error: anycfg::Error) -> Self {
        Self(internal(error.to_string()))
    }
}

struct FileLayer {
    id: String,
    label: String,
    path: PathBuf,
}

/// canoa.cfg's files as a [`ConfigStore`].
pub(crate) struct FileStore {
    layers: Vec<FileLayer>,
    own: usize,
}

impl core::fmt::Debug for FileStore {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("FileStore")
            .field("own", &self.layers[self.own].path)
            .finish_non_exhaustive()
    }
}

fn why(failed: &Failed) -> ProviderError {
    if failed.status == 2 {
        bad_value(&failed.why)
    } else {
        internal(&failed.why)
    }
}

impl FileStore {
    /// The one file `path`, which is written.
    pub(crate) fn at(path: &Path) -> Self {
        Self {
            layers: vec![FileLayer {
                id: "own".to_owned(),
                label: format!("{CONFIG_FILE} ({})", path.display()),
                path: path.to_owned(),
            }],
            own: 0,
        }
    }

    /// The files of `layers`, lowest first, of which `layers.own` is written.
    pub(crate) fn of(layers: &Layers) -> Self {
        let own = layers
            .files
            .iter()
            .position(|file| *file == layers.own)
            .unwrap_or(layers.files.len().saturating_sub(1));
        let installed = crate::config::layers::installed_file();
        let system = anycfg::system_config_path(Some(Path::new(crate::config::layers::NAME)));
        let made: Vec<FileLayer> = layers
            .files
            .iter()
            .enumerate()
            .map(|(at, path)| {
                let (id, what) = if at == own {
                    ("own".to_owned(), format!("your {CONFIG_FILE}"))
                } else if installed.as_ref() == Some(path) {
                    (
                        "installed".to_owned(),
                        format!("the installed {CONFIG_FILE}"),
                    )
                } else if *path == system {
                    ("system".to_owned(), format!("the system's {CONFIG_FILE}"))
                } else {
                    (format!("layer-{at}"), CONFIG_FILE.to_owned())
                };
                FileLayer {
                    id,
                    label: format!("{what} ({})", path.display()),
                    path: path.clone(),
                }
            })
            .collect();
        if made.is_empty() {
            return Self::at(&layers.own);
        }
        Self { layers: made, own }
    }

    /// The section `section` of the canoa.cfg at `path`, in whichever format the file is in; none when the file or the section
    /// is not there, and the file's own words when it cannot be read.
    pub(crate) fn section_of(path: &Path, section: &str) -> Result<Option<Map>, String> {
        if !path.exists() {
            return Ok(None);
        }
        let held = Self::at(path)
            .get(Key::new([section]), &crate::reach::host())
            .map_err(|error| format!("{}: {error}", path.display()))?;
        held.value
            .map(|value| {
                Map::try_from(value)
                    .map_err(|_| format!("{}: {section} is not a table", path.display()))
            })
            .transpose()
    }

    /// Whether any layer's file exists.
    pub(crate) fn any_present(&self) -> bool {
        // A path that is there but is no file (a directory) is present: reading it fails, which is not "no canoa.cfg yet".
        self.layers.iter().any(|layer| layer.path.exists())
    }

    fn own(&self) -> &FileLayer {
        &self.layers[self.own]
    }

    fn table(path: &Path) -> Result<Map, ProviderError> {
        Self::table_of(path, &Self::text(path)?)
    }

    fn text(path: &Path) -> Result<String, ProviderError> {
        read_cfg(path).map_err(|failed| why(&failed))
    }

    /// The text of each layer's file, lowest first, read once.
    fn texts(&self) -> Result<Vec<String>, ProviderError> {
        self.layers
            .iter()
            .map(|layer| Self::text(&layer.path))
            .collect()
    }

    /// The tables `text` holds, read as the file at `path` is.
    fn table_of(path: &Path, text: &str) -> Result<Map, ProviderError> {
        if text.trim().is_empty() {
            return Ok(Map::new());
        }
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(CONFIG_FILE);
        let value = crate::format::read(text.as_bytes(), anycfg::Options::new().name(name))
            .map_err(|error| bad_value(format!("{}: {error}", path.display())))?;
        Map::try_from(value).map_err(|_| {
            bad_value(format!(
                "{}: the top level is not a table of settings",
                path.display()
            ))
        })
    }

    /// `changes` made in the person's own file; the caller holds its lock.
    fn apply(&self, changes: &Changes) -> Result<Changed, ProviderError> {
        let path = &self.own().path;
        let mut texts = self.texts()?;
        if let Some(expected) = &changes.expect_revision
            && *expected != self.revision_of(&texts)
        {
            return Err(changed(format!("{CONFIG_FILE} changed since it was read")));
        }
        let mut text = texts[self.own].clone();
        let was = text.clone();
        for op in &changes.ops {
            if let Some(problem) = path_problem(&op.path) {
                return Err(bad_value(problem));
            }
            let keys: Vec<&str> = op.path.iter().map(String::as_str).collect();
            let before = Self::table_of(path, &text)?;
            // A name on the way that holds a value is no table to put anything in.
            let mut at = &before;
            for (depth, key) in op.path.iter().enumerate().take(op.path.len() - 1) {
                match at
                    .get(key)
                    .map(|next| (next, TryAsRef::<Map>::try_as_ref(next)))
                {
                    None => break,
                    Some((_, Some(next))) => at = next,
                    Some((_, None)) => {
                        return Err(bad_value(format!(
                            "{} is a value, not a table",
                            op.path[..=depth].join(".")
                        )));
                    }
                }
            }
            let value;
            let change = match &op.value {
                Some(given) => {
                    value = unset(given).ok_or_else(|| bad_value("a null is no setting"))?;
                    if keys.len() == 1 && !is_table(&value) {
                        return Err(bad_value(format!(
                            "a top-level key of {CONFIG_FILE} is a table"
                        )));
                    }
                    Change::Set(&keys, &value)
                }
                None => {
                    if find(&before, &op.path).is_none() {
                        if let Some(layer) = self.layers[..self.own].iter().rev().find(|layer| {
                            Self::table(&layer.path)
                                .ok()
                                .is_some_and(|table| find(&table, &op.path).is_some())
                        }) {
                            return Err(bad_value(format!(
                                "{} is in {}: remove it there",
                                op.path.join("."),
                                layer.label
                            )));
                        }
                        continue;
                    }
                    Change::Remove(&keys)
                }
            };
            text = edit_cfg(path, &text, &change).map_err(|failed| why(&failed))?;
        }
        check_cfg(path, &text).map_err(|failed| why(&failed))?;
        let document = Value::from(Self::table_of(path, &text)?);
        if !changes.check_only && text != was {
            crate::replace::write_file(path, text.as_bytes(), 0o600)
                .map_err(|error| internal(format!("{}: {error}", path.display())))?;
            crate::setup::changed();
            texts[self.own] = text;
        }
        Ok(Changed::new(self.revision_of(&texts), document))
    }

    /// The revision of the files when they hold `texts`.
    fn revision_of(&self, texts: &[String]) -> String {
        let mut hash = Sha256::new();
        for (layer, text) in self.layers.iter().zip(texts) {
            hash.update(layer.path.as_os_str().as_encoded_bytes());
            hash.update(text.as_bytes());
            hash.update([0]);
        }
        data_encoding::HEXLOWER.encode(&hash.finalize())
    }
}

fn find<'a>(table: &'a Map, path: &[String]) -> Option<&'a Value> {
    let (first, rest) = path.split_first()?;
    let mut here = table.get(first)?;
    for key in rest {
        here = TryAsRef::<Map>::try_as_ref(here)?.get(key)?;
    }
    Some(here)
}

impl ConfigStore for FileStore {
    fn describe(&self) -> Result<StoreInfo, ProviderError> {
        let own = self.own();
        let mut info = StoreInfo::new(
            CONFIG_FILE,
            self.layers
                .iter()
                .map(|layer| {
                    let mut info = LayerInfo::new(&layer.id, &layer.label);
                    info.origin = Some(layer.path.display().to_string());
                    info.writable = layer.id == own.id;
                    info
                })
                .collect(),
        );
        info.base_dir = own.path.parent().map(|dir| dir.display().to_string());
        info.name = own
            .path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned());
        Ok(info)
    }

    fn read(&self, _reach: &dyn HostReach) -> Result<Snapshot, ProviderError> {
        let texts = self.texts()?;
        let layers = self
            .layers
            .iter()
            .zip(&texts)
            .map(|(layer, text)| {
                Ok(Layer::new(
                    &layer.id,
                    Value::from(Self::table_of(&layer.path, text)?),
                ))
            })
            .collect::<Result<_, ProviderError>>()?;
        Ok(Snapshot::new(self.revision_of(&texts), layers))
    }

    fn get(&self, key: Key, _reach: &dyn HostReach) -> Result<Held, ProviderError> {
        if let Some(problem) = path_problem(&key.path) {
            return Err(bad_value(problem));
        }
        for layer in self.layers.iter().rev() {
            let table = Self::table(&layer.path)?;
            if let Some(found) = find(&table, &key.path) {
                return Ok(Held::of(found.clone(), &layer.id));
            }
        }
        Ok(Held::none())
    }

    fn change(&self, changes: Changes, _reach: &dyn HostReach) -> Result<Changed, ProviderError> {
        let update = anycfg::FileUpdate::new(&self.own().path);
        // A check writes nothing, so it leaves no lock file and no folder behind.
        let update = if changes.check_only {
            update.without_lock()
        } else {
            update
        };
        // anycfg's lock is held while the files are read, changed and written, so that no other change, of this process or of
        // another, is undone. The write is `crate::replace`'s, which keeps the file's access list and makes a new file
        // private, so the bytes anycfg hands over are left as they are.
        update
            .run(|_| self.apply(&changes).map_err(Stopped))
            .map_err(|Stopped(error)| error)
    }

    fn revision(&self, _reach: &dyn HostReach) -> Result<String, ProviderError> {
        Ok(self.revision_of(&self.texts()?))
    }
}

/// canoa.cfg's files with the layers the loaded extensions give: each extension's defaults below the files and its enforced values
/// above them, read-only. A change is made in the person's own file, and refused when it touches what an extension enforces.
pub(crate) struct LayeredStore {
    files: Option<FileStore>,
    collected: Arc<Collected>,
}

/// A value an extension gives that `canoa check` reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ContributionNote {
    /// The key, as dotted names from the top.
    pub(crate) path: String,
    /// The extension's id and its title.
    pub(crate) extension: String,
    pub(crate) title: String,
    /// Whether the extension fixes the value (else it is a default the person's file overrides).
    pub(crate) enforced: bool,
    /// For an enforced value: the person's file holds a different one, which is not used.
    pub(crate) file_value_ignored: bool,
}

impl core::fmt::Debug for LayeredStore {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("LayeredStore")
            .field("files", &self.files)
            .finish_non_exhaustive()
    }
}

fn json_at<'a>(document: &'a serde_json::Value, path: &[String]) -> Option<&'a serde_json::Value> {
    path.iter()
        .try_fold(document, |here, key| here.as_object()?.get(key))
}

impl LayeredStore {
    /// `files` with what `collected` gives.
    pub(crate) fn new(files: FileStore, collected: Arc<Collected>) -> Self {
        Self {
            files: Some(files),
            collected,
        }
    }

    /// What the extensions give and no file: it answers `get` and nothing that reads or writes the files.
    pub(crate) fn without_files(collected: Arc<Collected>) -> Self {
        Self {
            files: None,
            collected,
        }
    }

    fn files(&self) -> Result<&FileStore, ProviderError> {
        self.files
            .as_ref()
            .ok_or_else(|| canoa::status::unsupported("this store has no files"))
    }

    /// The files of `layers` with what the extensions loaded in this process give.
    pub(crate) fn of(layers: &Layers) -> Self {
        Self::new(FileStore::of(layers), crate::contributions::current())
    }

    fn below(&self) -> Vec<ExtLayer> {
        self.collected.layers(LayerRole::Defaults)
    }

    fn above(&self) -> Vec<ExtLayer> {
        self.collected.layers(LayerRole::Enforced)
    }

    /// The revision of what the extensions give over the files at the revision `files`.
    fn revision_over(&self, files: &str) -> String {
        let mut hash = Sha256::new();
        hash.update(files.as_bytes());
        hash.update(self.collected.digest().as_bytes());
        data_encoding::HEXLOWER.encode(&hash.finalize())
    }

    fn info_of(layer: &ExtLayer) -> LayerInfo {
        LayerInfo::of_extension(&layer.id, &layer.label, layer.role, &layer.extension)
    }

    /// What the extensions give that shows in the configuration, for `canoa check`: each value an enforced layer fixes, whether the
    /// person's file holds another value that is not used, and each default no file and no enforced layer overrides. The later of two
    /// layers of one role that name a path is the one reported.
    pub(crate) fn contribution_notes(&self, reach: &dyn HostReach) -> Vec<ContributionNote> {
        let title = |layer: &ExtLayer| {
            layer
                .label
                .strip_prefix("set by ")
                .or_else(|| layer.label.strip_prefix("defaults of "))
                .unwrap_or(&layer.label)
                .to_owned()
        };
        let in_file = |path: &[String]| {
            self.files
                .as_ref()
                .and_then(|files| files.get(Key::new(path.iter().cloned()), reach).ok())
                .and_then(|held| held.value)
        };
        let above = self.above();
        let below = self.below();
        let mut notes = Vec::new();
        for (index, layer) in above.iter().enumerate() {
            for path in enforced_paths(&layer.document) {
                if above[index + 1..]
                    .iter()
                    .any(|later| json_at(&later.document, &path).is_some())
                {
                    continue;
                }
                let fixed = layer.value_at(&path);
                let ignored = in_file(&path).is_some_and(|held| Some(&held) != fixed.as_ref());
                notes.push(ContributionNote {
                    path: path.join("."),
                    extension: layer.extension.clone(),
                    title: title(layer),
                    enforced: true,
                    file_value_ignored: ignored,
                });
            }
        }
        for (index, layer) in below.iter().enumerate() {
            for path in enforced_paths(&layer.document) {
                let overridden = in_file(&path).is_some()
                    || below[index + 1..]
                        .iter()
                        .any(|later| json_at(&later.document, &path).is_some())
                    || above
                        .iter()
                        .any(|fixed| conflicts(&path, &enforced_paths(&fixed.document)).is_some());
                if !overridden {
                    notes.push(ContributionNote {
                        path: path.join("."),
                        extension: layer.extension.clone(),
                        title: title(layer),
                        enforced: false,
                        file_value_ignored: false,
                    });
                }
            }
        }
        notes
    }

    /// The enforced layer that fixes a path `path` is on, under or above, and that path.
    fn enforced_against(&self, path: &[String]) -> Option<(ExtLayer, Vec<String>)> {
        self.above().into_iter().rev().find_map(|layer| {
            let fixed = enforced_paths(&layer.document);
            conflicts(path, &fixed).map(|hit| {
                let hit = hit.to_vec();
                (layer, hit)
            })
        })
    }
}

impl ConfigStore for LayeredStore {
    fn describe(&self) -> Result<StoreInfo, ProviderError> {
        let mut info = self.files()?.describe()?;
        let mut layers: Vec<LayerInfo> = self.below().iter().map(Self::info_of).collect();
        layers.append(&mut info.layers);
        layers.extend(self.above().iter().map(Self::info_of));
        info.layers = layers;
        Ok(info)
    }

    fn read(&self, reach: &dyn HostReach) -> Result<Snapshot, ProviderError> {
        let mut snapshot = self.files()?.read(reach)?;
        let mut layers: Vec<Layer> = self
            .below()
            .iter()
            .map(|layer| Layer::new(&layer.id, layer.value()))
            .collect();
        layers.append(&mut snapshot.layers);
        layers.extend(
            self.above()
                .iter()
                .map(|layer| Layer::new(&layer.id, layer.value())),
        );
        snapshot.layers = layers;
        snapshot.revision = self.revision_over(&snapshot.revision);
        Ok(snapshot)
    }

    fn get(&self, key: Key, reach: &dyn HostReach) -> Result<Held, ProviderError> {
        if let Some(problem) = path_problem(&key.path) {
            return Err(bad_value(problem));
        }
        let held = |layer: &ExtLayer| {
            layer
                .value_at(&key.path)
                .map(|found| Held::of(found, &layer.id))
        };
        if let Some(found) = self.above().iter().rev().find_map(held) {
            return Ok(found);
        }
        let own = match &self.files {
            Some(files) => files.get(key.clone(), reach)?,
            None => Held::none(),
        };
        if own.value.is_some() {
            return Ok(own);
        }
        Ok(self
            .below()
            .iter()
            .rev()
            .find_map(held)
            .unwrap_or_else(Held::none))
    }

    fn change(&self, changes: Changes, reach: &dyn HostReach) -> Result<Changed, ProviderError> {
        for op in &changes.ops {
            if let Some((layer, fixed)) = self.enforced_against(&op.path) {
                let title = layer.label.strip_prefix("set by ").unwrap_or(&layer.label);
                return Err(bad_value(format!(
                    "{} is set by {title} and cannot be changed here{}",
                    fixed.join("."),
                    if fixed == op.path {
                        String::new()
                    } else {
                        format!(" ({} would change it)", op.path.join("."))
                    }
                )));
            }
            if op.value.is_none()
                && self
                    .files()?
                    .get(Key::new(op.path.iter().cloned()), reach)?
                    .value
                    .is_none()
                && let Some(layer) = self
                    .below()
                    .into_iter()
                    .rev()
                    .find(|layer| json_at(&layer.document, &op.path).is_some())
            {
                return Err(bad_value(format!(
                    "{} is a default of {}: set a value to override it",
                    op.path.join("."),
                    layer
                        .label
                        .strip_prefix("defaults of ")
                        .unwrap_or(&layer.label)
                )));
            }
        }
        let mut changes = changes;
        // The revision a caller read is the layered view's; the file's store checks its own, which is the one the write is made against.
        if let Some(expected) = changes.expect_revision.take() {
            let files = self.files()?.revision(reach)?;
            if expected != self.revision_over(&files) {
                return Err(changed(format!("{CONFIG_FILE} changed since it was read")));
            }
            changes.expect_revision = Some(files);
        }
        let mut done = self.files()?.change(changes, reach)?;
        done.revision = self.revision_over(&done.revision);
        Ok(done)
    }

    fn revision(&self, reach: &dyn HostReach) -> Result<String, ProviderError> {
        Ok(self.revision_over(&self.files()?.revision(reach)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use canoa::config_store::{Op, contract};

    fn dir(name: &str) -> PathBuf {
        let dir = crate::test_isolation::temp_dir()
            .join(format!("canoa-store-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("directory");
        dir
    }

    #[test]
    fn the_files_meet_the_contract_every_store_meets() {
        let dir = dir("contract");
        let file = dir.join(CONFIG_FILE);
        std::fs::write(&file, "# mine\n[desktop]\nstart_hidden = true\n").expect("write");
        contract::check(&FileStore::at(&file));
        let text = std::fs::read_to_string(&file).expect("read");
        assert!(text.starts_with("# mine\n"), "its comment stays: {text:?}");
        assert!(text.contains("start_hidden = true"));
        assert!(
            !text.contains("contract"),
            "the contract cleaned up: {text:?}"
        );
        // A host over a brand's file reads and writes that file and leaves beside it only the lock of its changes.
        let mut beside: Vec<_> = std::fs::read_dir(&dir)
            .expect("list")
            .map(|entry| entry.expect("entry").file_name())
            .collect();
        beside.sort();
        let lock = format!(".{CONFIG_FILE}.lock");
        assert_eq!(beside, [lock.as_str(), CONFIG_FILE]);
        let label = FileStore::at(&file).describe().expect("describe").layers[0]
            .label
            .clone();
        assert!(label.starts_with(CONFIG_FILE), "{label}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Names the file that the second process of the test below changes.
    const WRITER: &str = "CANOA_TEST_CONFIG_WRITER";
    const CHANGES: i64 = 40;

    /// `CHANGES` settings of `who` in `[ext.who]`, one change each, started when `other` is ready to make its own.
    fn write_beside(file: &Path, who: &str, other: &str) {
        let store = FileStore::at(file);
        let ready = |name: &str| file.with_file_name(format!("{name}.ready"));
        std::fs::write(ready(who), "").expect("ready");
        let began = std::time::Instant::now();
        while !ready(other).exists() {
            assert!(began.elapsed().as_secs() < 60, "{other} never came");
            std::thread::sleep(core::time::Duration::from_millis(1));
        }
        for number in 0..CHANGES {
            let key = format!("k{number}");
            let op = Op::set(["ext", who, key.as_str()], guatiao::Value::from(number));
            store
                .change(Changes::of(vec![op]), &crate::reach::host())
                .expect("changed");
        }
    }

    /// A host and a command are two processes: each change of one is made on the file the other last wrote.
    #[test]
    fn changes_of_two_processes_do_not_undo_one_another() {
        if let Some(file) = std::env::var_os(WRITER) {
            return write_beside(Path::new(&file), "command", "host");
        }
        let dir = dir("two-processes");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("directory");
        let file = dir.join(CONFIG_FILE);
        std::fs::write(&file, "# mine\n[desktop]\nstart_hidden = true\n").expect("write");
        let mut command = crate::spawn::Command::new(std::env::current_exe().expect("this test"))
            .args([
                "--exact",
                "config_store::tests::changes_of_two_processes_do_not_undo_one_another",
            ])
            .env(WRITER, &file)
            .stdout(crate::spawn::Stdio::Null)
            .spawn()
            .expect("the second process");
        write_beside(&file, "host", "command");
        assert!(command.wait().expect("it ends").success());
        let text = std::fs::read_to_string(&file).expect("read");
        assert!(text.starts_with("# mine\n"), "{text}");
        for who in ["host", "command"] {
            let held = FileStore::at(&file)
                .get(Key::new(["ext", who]), &crate::reach::host())
                .expect("get");
            let table = held.value.as_ref().and_then(TryAsRef::<Map>::try_as_ref);
            assert_eq!(table.map(|table| table.iter().count()), Some(40), "{text}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(all(feature = "yaml", feature = "json"))]
    #[test]
    fn a_file_in_yaml_meets_it_too_and_stays_yaml() {
        let dir = dir("yaml");
        let file = dir.join("canoa.cfg");
        std::fs::write(&file, "#!yaml\ndesktop:\n  start_hidden: true\n").expect("write");
        contract::check(&FileStore::at(&file));
        let text = std::fs::read_to_string(&file).expect("read");
        assert!(text.starts_with("#!yaml"), "{text:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_a_lower_layer_holds_is_shown_with_its_file_and_a_removal_names_it() {
        let dir = dir("layers");
        let (low, own) = (dir.join("installed.cfg"), dir.join("canoa.cfg"));
        std::fs::write(&low, "[host.agents.low]\nprogram = \"x\"\n").expect("write");
        std::fs::write(&own, "[desktop]\nstart_hidden = true\n").expect("write");
        let store = FileStore::of(&Layers::from_files(vec![low.clone(), own.clone()]));
        let info = store.describe().expect("describe");
        assert_eq!(info.writable(), Some("own"));
        let held = store
            .get(Key::new(["host", "agents", "low"]), &crate::reach::host())
            .expect("get");
        assert_eq!(held.layer.as_deref(), Some("layer-0"));
        let refused = store
            .change(
                Changes::of(vec![Op::remove(["host", "agents", "low"])]),
                &crate::reach::host(),
            )
            .expect_err("it is the installed copy's");
        assert!(
            refused.to_string().contains("installed.cfg"),
            "the file is named: {refused}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_change_the_host_would_refuse_is_not_written() {
        let dir = dir("refused");
        let file = dir.join("canoa.cfg");
        std::fs::write(&file, "[desktop]\nstart_hidden = true\n").expect("write");
        let store = FileStore::at(&file);
        let bad = Op::set(
            ["host", "web"],
            crate::contributions::fixture(&serde_json::json!({"no_such_key": 1})),
        );
        assert!(
            store
                .change(Changes::of(vec![bad]), &crate::reach::host())
                .is_err()
        );
        assert_eq!(
            std::fs::read_to_string(&file).expect("read"),
            "[desktop]\nstart_hidden = true\n"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_null_is_no_setting_and_one_inside_a_table_is_left_out() {
        let dir = dir("nulls");
        let file = dir.join("canoa.cfg");
        std::fs::write(&file, "[desktop]\nstart_hidden = true\n").expect("write");
        let store = FileStore::at(&file);
        let set = |value: guatiao::Value| {
            store.change(
                Changes::of(vec![Op::set(["desktop", "title"], value)]),
                &crate::reach::host(),
            )
        };
        let refused = set(guatiao::Value::null()).expect_err("a null");
        assert!(
            refused.to_string().contains("a null is no setting"),
            "{refused}"
        );
        let mut table = guatiao::Map::new();
        table.set("kind", "k");
        table.set("gone", guatiao::Value::null());
        set(guatiao::Value::from(table)).expect("the rest is set");
        let text = std::fs::read_to_string(&file).expect("read");
        assert!(
            text.contains("kind = \"k\"") && !text.contains("gone"),
            "{text}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_host_reads_its_configuration_from_any_store_not_only_files() {
        use canoa::config_store::MemoryStore;
        let store = MemoryStore::new().with_lower(
            "installed",
            "the installed canoa.cfg",
            serde_json::json!({"host": {"agents": {"low": {"program": "low-agent"}}}}),
        );
        store
            .change(
                Changes::of(vec![Op::set(
                    ["host", "agents", "mine"],
                    crate::contributions::fixture(&serde_json::json!({"program": "my-agent"})),
                )]),
                &crate::reach::host(),
            )
            .expect("an own entry");
        let config = crate::Config::from_store(&store).expect("the host reads it");
        let names: Vec<&str> = config
            .entries
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();
        assert_eq!(names, ["low", "mine"], "the layers merge, lowest first");

        // A layer of a shape the host refuses is refused by name, wherever it is kept.
        let bad = MemoryStore::new().with_lower(
            "installed",
            "the installed canoa.cfg",
            serde_json::json!({"host": {"web": {"no_such_key": 1}}}),
        );
        let refused = crate::Config::from_store(&bad).expect_err("refused");
        assert!(
            refused.to_string().contains("no_such_key") || refused.to_string().contains("host.web"),
            "{refused}"
        );

        // A gateway's table is read from the same store.
        store
            .change(
                Changes::of(vec![Op::set(
                    ["stand"],
                    crate::contributions::fixture(&serde_json::json!({"windows": {"x": 1}})),
                )]),
                &crate::reach::host(),
            )
            .expect("a table");
        assert_eq!(
            crate::control::table_in(&store, "stand"),
            serde_json::json!({"windows": {"x": 1}})
        );
        assert_eq!(
            crate::control::table_in(&store, "nowhere"),
            serde_json::json!({})
        );
    }

    #[test]
    fn a_missing_own_file_is_the_error_callers_know_and_a_layer_that_is_there_alone_is_read() {
        let dir = dir("load");
        let own = dir.join("canoa.cfg");
        let missing = crate::Config::load(&own).expect_err("no file");
        assert!(
            matches!(&missing, crate::ConfigError::Read { source, .. } if source.kind() == std::io::ErrorKind::NotFound),
            "{missing}"
        );
        std::fs::write(&own, "[host.agents.a]\nprogram = \"x\"\n").expect("write");
        assert_eq!(crate::Config::load(&own).expect("read").entries.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn layered(name: &str, own_text: &str) -> (LayeredStore, PathBuf, PathBuf) {
        let dir = dir(name);
        let file = dir.join("canoa.cfg");
        std::fs::write(&file, own_text).expect("write");
        let collected = Arc::new(crate::contributions::tests::collected(
            &indexmap::IndexMap::new(),
            &indexmap::IndexMap::new(),
        ));
        let store = LayeredStore::new(FileStore::at(&file), collected);
        (store, dir, file)
    }

    #[test]
    fn extension_defaults_sit_below_the_files_and_enforced_values_above_them() {
        let (store, dir, _) = layered(
            "layered-read",
            "[host]\nmax_message_bytes = 9999\n[host.store]\nverify_copies = true\n",
        );
        let reach = crate::reach::host();
        let layer_of = |path: &[&str]| {
            store
                .get(Key::new(path.iter().copied()), &reach)
                .expect("get")
                .layer
        };
        assert_eq!(
            layer_of(&["host", "max_message_bytes"]).as_deref(),
            Some("own")
        );
        assert_eq!(
            layer_of(&["host", "store", "verify_copies"]).as_deref(),
            Some("ext-enforced:beta"),
            "an enforced value is above the file, and the later extension is above the earlier"
        );
        assert_eq!(
            layer_of(&["sessions", "keep"]).as_deref(),
            Some("ext-defaults:beta")
        );
        assert_eq!(
            layer_of(&["ext", "alpha", "endpoint"]).as_deref(),
            Some("ext-defaults:alpha")
        );
        assert_eq!(layer_of(&["nowhere"]), None);

        let config = crate::Config::from_store(&store).expect("the host reads the layers");
        assert_eq!(
            config.max_message_bytes, 9999,
            "the file's value beats the default"
        );
        assert_eq!(
            config.store.verify_copies,
            Some(false),
            "the enforced value beats the file's"
        );
        assert_eq!(
            config.ext["alpha"]["endpoint"], "127.0.0.1:9",
            "a shared value is read through the same layers"
        );

        let info = store.describe().expect("describe");
        assert_eq!(info.problem(), None, "{:?}", info.layers);
        let shown: Vec<(&str, &str, Option<&str>)> = info
            .layers
            .iter()
            .map(|layer| {
                (
                    layer.id.as_str(),
                    layer.role.as_str(),
                    layer.extension.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            shown,
            [
                ("ext-defaults:alpha", "defaults", Some("alpha")),
                ("ext-defaults:beta", "defaults", Some("beta")),
                ("ext-defaults:gamma", "defaults", Some("gamma")),
                ("own", "file", None),
                ("ext-enforced:alpha", "enforced", Some("alpha")),
                ("ext-enforced:beta", "enforced", Some("beta")),
            ]
        );
        assert_eq!(info.writable(), Some("own"));
        assert!(!info.layers[0].writable && !info.layers[5].writable);
        let read = store.read(&reach).expect("read");
        assert_eq!(read.layers.len(), 6);
        assert_eq!(read.revision, store.revision(&reach).expect("revision"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn check_names_the_extension_of_each_enforced_value_and_each_default_nothing_overrides() {
        let (store, dir, _) = layered(
            "layered-notes",
            "[host]
max_message_bytes = 9999
[host.store]
verify_copies = true
",
        );
        let notes = store.contribution_notes(&crate::reach::host());
        let find = |path: &str| notes.iter().find(|note| note.path == path);
        let fixed = find("host.store.verify_copies").expect("the enforced value");
        assert!(fixed.enforced && fixed.extension == "beta" && fixed.title == "Beta");
        assert!(
            fixed.file_value_ignored,
            "the file says true, the later extension says false"
        );
        assert_eq!(
            notes.iter().filter(|note| note.enforced).count(),
            1,
            "the earlier extension's value for the same path is not reported: {notes:?}"
        );
        let kept = find("sessions.keep").expect("a default");
        assert!(!kept.enforced && kept.title == "Beta", "the later default");
        assert_eq!(
            find("ext.alpha.endpoint").map(|note| note.title.as_str()),
            Some("Alpha")
        );
        assert!(
            find("host.max_message_bytes").is_none(),
            "the person's file overrides that default"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_change_on_under_or_above_an_enforced_path_is_refused_naming_the_extension_and_a_sibling_is_made()
     {
        let (store, dir, file) = layered("layered-refuse", "[desktop]\nstart_hidden = true\n");
        let reach = crate::reach::host();
        let set = |path: &[&str], value: serde_json::Value| {
            store.change(
                Changes::of(vec![Op::set(
                    path.iter().copied(),
                    crate::contributions::fixture(&value),
                )]),
                &reach,
            )
        };
        for (path, value) in [
            (
                vec!["host", "store", "verify_copies"],
                serde_json::json!(true),
            ),
            (
                vec!["host", "store"],
                serde_json::json!({"verify_copies": true}),
            ),
            (vec!["host"], serde_json::json!({"max_message_bytes": 7})),
            (
                vec!["host", "store", "verify_copies", "deeper"],
                serde_json::json!(1),
            ),
        ] {
            let refused = set(&path, value).expect_err(&path.join("."));
            let why = refused.to_string();
            assert!(
                why.contains("host.store.verify_copies") && why.contains("Beta"),
                "{path:?}: {why}"
            );
        }
        let removed = store
            .change(Changes::of(vec![Op::remove(["host", "store"])]), &reach)
            .expect_err("a removal above an enforced value");
        assert!(removed.to_string().contains("Beta"), "{removed}");
        let before = std::fs::read_to_string(&file).expect("read");
        assert_eq!(
            before, "[desktop]\nstart_hidden = true\n",
            "nothing was written"
        );

        // What no extension fixes is the person's: a sibling of the enforced key, and a value that overrides a default.
        set(&["host", "max_message_bytes"], serde_json::json!(7)).expect("a sibling");
        set(&["sessions", "keep"], serde_json::json!(3)).expect("override a default");
        let text = std::fs::read_to_string(&file).expect("read");
        assert!(
            text.contains("max_message_bytes = 7") && text.contains("keep = 3"),
            "{text}"
        );
        assert!(!text.contains("verify_copies"));

        // A value only a defaults layer holds is shown, not hidden: taking it out of the person's file leaves it, so it is refused.
        let (store, dir_two, _) = layered("layered-defaults", "[desktop]\nstart_hidden = true\n");
        let hidden = store
            .change(Changes::of(vec![Op::remove(["sessions", "keep"])]), &reach)
            .expect_err("a default cannot be removed");
        assert!(hidden.to_string().contains("default of Beta"), "{hidden}");
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&dir_two);
    }

    #[test]
    fn a_write_is_checked_against_the_revision_the_layered_view_gave() {
        let (store, dir, _) = layered(
            "layered-write-revision",
            "[desktop]
start_hidden = true
",
        );
        let reach = crate::reach::host();
        let read = store.read(&reach).expect("read").revision;
        let mut stale = Changes::of(vec![Op::set(
            ["desktop", "start_hidden"],
            crate::contributions::fixture(&serde_json::json!(false)),
        )]);
        stale.expect_revision = Some("not-the-revision".to_owned());
        assert!(
            store.change(stale, &reach).is_err(),
            "a stale revision is refused"
        );
        let mut fresh = Changes::of(vec![Op::set(
            ["desktop", "start_hidden"],
            crate::contributions::fixture(&serde_json::json!(false)),
        )]);
        fresh.expect_revision = Some(read);
        store
            .change(fresh, &reach)
            .expect("the revision that was read is accepted");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_revision_moves_when_what_the_extensions_give_does() {
        let (store, dir, _) = layered("layered-revision", "[desktop]\nstart_hidden = true\n");
        let reach = crate::reach::host();
        let one = store.revision(&reach).expect("revision");
        let mut settings = indexmap::IndexMap::new();
        settings.insert("alpha".to_owned(), serde_json::json!({"flag": true}));
        let other = LayeredStore::new(
            FileStore::at(&dir.join("canoa.cfg")),
            Arc::new(crate::contributions::tests::collected(
                &settings,
                &indexmap::IndexMap::new(),
            )),
        );
        assert_ne!(one, other.revision(&reach).expect("revision"));
        assert_eq!(one, store.revision(&reach).expect("again"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn why_a_broken_file_is_not_read_never_quotes_it() {
        let dir = dir("broken");
        let secret = "zq9SECRETzq9";
        for (name, text) in [
            ("a.toml", format!("[ext.x]\ntoken = \"{secret}\nnext = 1\n")),
            ("b.toml", format!("[ext.x]\ntoken = {secret}\n")),
            ("c.toml", format!("[ext.x]\n{secret} = 1\n{secret} = 2\n")),
            ("d.toml", format!("[ext.x]\ntoken = \"\\{secret}\"\n")),
            ("e.toml", format!("[host]\n{secret} = 1\n")),
            ("f.yaml", format!("ext: {{x: {{token: \"{secret}\n")),
            ("g.yaml", format!("ext:\n  x: *{secret}\n")),
            ("h.json", format!("{{\"ext\": {{\"x\": {secret}}}}}")),
            ("i.json", format!("{{\"host\": \"{secret}\"}}")),
        ] {
            let file = dir.join(name);
            std::fs::write(&file, text).expect("written");
            let error = crate::Config::from_store(&FileStore::at(&file)).expect_err(name);
            assert!(!error.to_string().contains("SECRET"), "{name}: {error}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_is_read_while_the_file_is_being_saved_has_the_revision_of_that_very_text() {
        use core::sync::atomic::{AtomicBool, Ordering};

        let dir = dir("revision-of-the-text");
        let file = dir.join("canoa.cfg");
        // A save that is under way may leave the file empty for a moment.
        let texts = ["", "[ext.x]\nn = 1\n", "[ext.x]\nn = 2\n"];
        std::fs::write(&file, texts[1]).expect("written");
        let store = FileStore::at(&file);
        let known = texts.map(|text| {
            let read = FileStore::table_of(&file, text).expect("a table");
            (Value::from(read), store.revision_of(&[text.to_owned()]))
        });
        let done = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while !done.load(Ordering::Relaxed) {
                    for text in &texts[1..] {
                        let _ = std::fs::write(&file, text);
                    }
                }
            });
            let wrong = (0..2_000)
                .filter_map(|_| store.read(&crate::reach::host()).ok())
                .filter(|read| {
                    !known.iter().any(|(value, revision)| {
                        read.layers[0].document == *value && read.revision == *revision
                    })
                })
                .count();
            done.store(true, Ordering::Relaxed);
            assert_eq!(wrong, 0, "read under the revision of another text");
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A path that is there and is no file is not "no canoa.cfg yet", which `serve --allow-empty` would excuse.
    #[test]
    fn a_directory_where_the_file_should_be_is_refused_and_is_not_a_missing_file() {
        let dir = dir("directory");
        let refused = crate::Config::load(&dir).expect_err("a directory is no canoa.cfg");
        assert!(
            !matches!(&refused, crate::ConfigError::Read { source, .. } if source.kind() == std::io::ErrorKind::NotFound),
            "{refused}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
