//! `extension/plan`, `extension/apply` and `extension/remove`: an extension a catalog lists, put in the host's home and named in
//! canoa.cfg, and taken out again.
//!
//! An extension is code the host loads into its own process, so nothing of it is kept before the digest its catalog gave
//! has been computed over what was fetched, and nothing is fetched before the person confirmed a plan that shows the source, the
//! digest and the provider. The host reads the entry from its own index of the catalogs it was told to use: a client names the
//! catalog and the extension, never the source or the digest. The key needs the `hosting` grant, which already names the libraries
//! the host loads through `[host.extensions]`.
//!
//! An extension is a native library (one per platform, named by `load`) or a package of scripts (`runtime = "js"`: a folder with a
//! manifest, the same on every platform, run by the QuickJS the host carries). Both are pinned by the digest of the folder, kept in
//! `<home>/extensions/<name>/`, and checked against it each time the host loads them.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "files, locks and the clock are std's"
)]

use canoa::brand::CONFIG_FILE;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use canoa::store::extension::{KIND, KIND_VERSIONS};
use canoa::store::{Check, FetchRequest, InstallTools};
use serde::Serialize;
use serde_json::{Map, Value, json};
use sha2::{Digest as _, Sha256};

use super::overlays::{OverlayLimits, Trust};
use super::params::reply;
use super::{Caller, Control, DENIED, Grant, REFUSED, bad};
use crate::store::extension_catalog::{Digest, Entry, Runtime, Source, Unfit};
use crate::store::index::{Answer, Row, parse_extension_sources};
use crate::store::tools::{HttpTransport, LocalTools, Transport};

type Outcome = Result<Value, (i32, String)>;

/// What `extension/apply` answers.
#[derive(Serialize)]
struct Applied {
    installed: bool,
    name: String,
    path: String,
    /// Whether the host must start again before the extension works: false when it is already serving it.
    restart: bool,
    /// The generation of the host's libraries the extension is part of, when it was added to the running host.
    #[serde(skip_serializing_if = "Option::is_none")]
    generation: Option<u64>,
    /// Why the host must start again, when it must.
    #[serde(skip_serializing_if = "Option::is_none")]
    why: Option<String>,
}

/// What `extension/remove` answers.
#[derive(Serialize)]
struct Removed {
    removed: bool,
    files_removed: bool,
    restart: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    generation: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    why: Option<String>,
}

/// The line a window reads when the libraries the host serves changed (`extensions/changed`): it reads its lists again.
#[derive(Serialize)]
struct ChangedLine<'a> {
    jsonrpc: &'static str,
    method: &'static str,
    params: Changed<'a>,
}

#[derive(Serialize)]
struct Changed<'a> {
    generation: u64,
    added: &'a [String],
    removed: &'a [String],
}

/// The largest file an extension's URL may serve, in bytes.
const MAX_DOWNLOAD: u64 = 256 * 1024 * 1024;

/// What a tree extension may hold: it is a native library, often far over what an overlay may, so its files and the tree
/// each go up to what a URL extension may serve.
pub(super) fn tree_limits() -> OverlayLimits {
    OverlayLimits {
        bytes: MAX_DOWNLOAD,
        ..OverlayLimits::default()
    }
}

/// The same limits for reading a folder on disk, as the check at load time does.
pub(super) fn tree_settings() -> coqui_aos::Settings {
    coqui_aos::Settings::default()
        .tree_bytes(coqui_aos::Limit::at(MAX_DOWNLOAD))
        .file_bytes(coqui_aos::Limit::at(MAX_DOWNLOAD))
}

/// Where the host keeps the extensions it installed, and how it reaches the network to fetch one.
#[derive(Clone)]
pub(crate) struct ExtensionInstall {
    /// The folder each extension gets a folder of its own in; none when the host has no home.
    home: Option<PathBuf>,
    transport: Arc<dyn Transport>,
    loopback_http: bool,
    /// One install or removal at a time.
    working: Arc<Mutex<()>>,
}

impl Default for ExtensionInstall {
    fn default() -> Self {
        Self::new(None)
    }
}

impl core::fmt::Debug for ExtensionInstall {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("ExtensionInstall")
            .field("home", &self.home)
            .finish_non_exhaustive()
    }
}

impl ExtensionInstall {
    /// Installs into folders of `home`, fetching files over HTTP and HTTPS.
    pub(crate) fn new(home: Option<PathBuf>) -> Self {
        Self {
            home,
            transport: Arc::new(HttpTransport::default()),
            loopback_http: false,
            working: Arc::new(Mutex::new(())),
        }
    }

    /// Fetches over `transport` instead, and lets `http` reach a loopback address when `loopback_http`: a test's setting.
    #[cfg(test)]
    pub(crate) fn with_transport(
        mut self,
        transport: Arc<dyn Transport>,
        loopback_http: bool,
    ) -> Self {
        self.transport = transport;
        self.loopback_http = loopback_http;
        self
    }
}

/// What the host holds of one extension a catalog lists, read again from its own index.
struct Wanted {
    catalog: String,
    name: String,
    entry: Entry,
    /// Whether the source is in the repository of the catalog the person added, which is fetched as that catalog is.
    own: bool,
    /// The text that stands for the plan: the source, the digest, the provider and the file loaded.
    token: String,
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

/// A source as the person is shown it: the git URI of a tree, or the URL of a file.
fn source_shown(source: &Source) -> String {
    match source {
        Source::Git {
            repo,
            reference,
            path,
        } => crate::content::tree::TreeSource {
            repo: repo.clone(),
            reference: reference.clone(),
            path: path.clone().unwrap_or_default(),
        }
        .uri(),
        Source::Url(url) => url.clone(),
    }
}

/// A file name for the URL's file: the last segment of its path, which is kept as a name only when it is a plain one.
fn file_name_of(url: &str) -> Result<String, (i32, String)> {
    let after = url.split_once("://").map_or(url, |(_, rest)| rest);
    let path = after.split(['?', '#']).next().unwrap_or_default();
    let name = path.rsplit('/').next().unwrap_or_default();
    let plain = !name.is_empty()
        && name.len() <= 128
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-' | b'+'));
    if plain {
        Ok(name.to_owned())
    } else {
        Err((
            REFUSED,
            "the URL does not end in a plain file name (letters, digits, `.`, `_`, `-` and `+`)"
                .to_owned(),
        ))
    }
}

impl Control {
    /// The extension catalogs `[store.extensions.catalogs]` names, each answered from the index: none until the table names one.
    pub(super) fn extension_rows(&self) -> Vec<Row> {
        let store = self.store_section();
        parse_extension_sources(crate::store::catalogs::table_of(&store, "extensions"))
    }

    fn extension_answers(&self, refresh: bool) -> Vec<Answer> {
        self.index.use_sources(self.content_sources());
        self.index.catalogs_spaced(
            &self.overlays,
            &self.extension_rows(),
            refresh,
            Duration::ZERO,
        )
    }

    /// `extension/catalogs` `{"refresh"?: bool}` -> `{"schema": 1, "sources": [...], "entries": [...]}`: the extensions catalogs of
    /// `[store.extensions.catalogs]`, shaped as `store/index` answers for `[store.overlays.catalogs]`, with each entry's `extension` (provider,
    /// digest, `load` and `needs`). A key reads them with `overlay.read`, and `refresh`, which fetches, takes `overlay.write`.
    pub(super) fn extension_catalogs(&self, caller: &Caller, params: &Value) -> Outcome {
        if !caller.may(Grant::OverlayRead) {
            return Err((
                DENIED,
                "this key does not hold the overlay.read grant".to_owned(),
            ));
        }
        let refresh = match params.get("refresh") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(value)) => *value,
            Some(_) => return Err(bad("refresh is true or false")),
        };
        if refresh && !caller.may(Grant::OverlayWrite) {
            return Err((
                DENIED,
                "refresh fetches sources, which takes the overlay.write grant".to_owned(),
            ));
        }
        let (mut sources, mut entries) = (Vec::new(), Vec::new());
        for mut answer in self.extension_answers(refresh) {
            answer.source.counted(answer.entries.len());
            sources.push(answer.source);
            entries.extend(
                answer
                    .entries
                    .into_iter()
                    .map(|entry| super::index_rows::Entry::Catalog(Box::new(entry))),
            );
        }
        Ok(reply(&super::index_rows::IndexReply {
            schema: 1,
            sources,
            entries,
        }))
    }

    /// The extension `name` of the catalog labelled `catalog`, as the host's index holds it, read again with every rule of
    /// the format and checked against what this host offers. A catalog the host was not told to use, a name it does not list
    /// or an entry it refused is refused here, so a client cannot name a source of its own.
    fn extension_wanted(&self, catalog: &str, name: &str) -> Result<Wanted, (i32, String)> {
        let found = self
            .extension_answers(false)
            .into_iter()
            .flat_map(|answer| answer.entries)
            .find(|entry| {
                entry.kind == "extension" && entry.catalog == catalog && entry.name == name
            })
            .ok_or_else(|| {
                (
                    REFUSED,
                    format!("no extensions catalog of this host lists {name} in {catalog}: refresh the Store"),
                )
            })?;
        if let Some(problem) = &found.problem {
            return Err((REFUSED, problem.clone()));
        }
        // The entry as the index writes it, read again by the rules of the format.
        let written = serde_json::to_value(&found).unwrap_or(Value::Null);
        let entry = Entry::from_index(name, &written).map_err(|why| {
            (
                REFUSED,
                format!("the entry is not one this host reads ({})", why.as_str()),
            )
        })?;
        let kinds: &[(&str, &[&str])] = &[(KIND, &KIND_VERSIONS)];
        if let Err(unfit) = entry
            .needs
            .fits(kinds, std::env::consts::OS, std::env::consts::ARCH)
        {
            return Err((
                REFUSED,
                match unfit {
                    Unfit::Kind => "this host does not load that kind of extension".to_owned(),
                    Unfit::Version => {
                        "this host does not offer the version of the extension kind it needs"
                            .to_owned()
                    }
                    Unfit::Platform => format!(
                        "it does not run on {}-{}",
                        std::env::consts::OS,
                        std::env::consts::ARCH
                    ),
                },
            ));
        }
        if entry.runtime == Some(Runtime::Python) {
            return Err((
                REFUSED,
                format!(
                    "this package is written in Python, and the host carries no Python of its own: name its folder in {CONFIG_FILE} under a source of Python you have set up, or use a package written in JavaScript"
                ),
            ));
        }
        if matches!(entry.digest, Digest::Tree(_))
            && entry.load.is_none()
            && entry.runtime.is_none()
        {
            return Err((
                REFUSED,
                "this host loads an extension from one library file: the entry names none (`load`)"
                    .to_owned(),
            ));
        }
        crate::config::check_name(name).map_err(|error| (REFUSED, error.to_string()))?;
        let digest = match &entry.digest {
            Digest::Tree(pin) => pin.to_ascii_lowercase(),
            Digest::File(sha256) => sha256.to_ascii_lowercase(),
        };
        let token = data_encoding::HEXLOWER.encode(&Sha256::digest(
            format!(
                "{catalog}\n{name}\n{}\n{}\n{digest}\n{}\n{}",
                entry.provider,
                source_shown(&entry.source),
                entry.load.as_deref().unwrap_or_default(),
                entry.runtime.map_or("", Runtime::as_str)
            )
            .as_bytes(),
        ));
        let own = match &entry.source {
            Source::Git { repo, .. } => self
                .extension_rows()
                .into_iter()
                .flatten()
                .any(|row| row.label == catalog && &row.repo == repo),
            Source::Url(_) => false,
        };
        Ok(Wanted {
            catalog: catalog.to_owned(),
            name: name.to_owned(),
            entry,
            own,
            token,
        })
    }

    fn extension_names(params: &Value) -> Result<(String, String), (i32, String)> {
        let take = |key: &str| {
            params
                .get(key)
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
                .ok_or_else(|| bad(&format!("{key} is text")))
        };
        Ok((take("catalog")?, take("name")?))
    }

    /// `extension/plan` `{"catalog", "name"}` -> a plan the person reads before anything is fetched, shaped as `store/plan`'s so
    /// one dialog shows both: `{"action": "install", "downloads", "steps", "changes", "notices", "token", "extension"}`.
    pub(super) fn extension_plan(&self, params: &Value) -> Outcome {
        let (catalog, name) = Self::extension_names(params)?;
        let wanted = self.extension_wanted(&catalog, &name)?;
        let entry = &wanted.entry;
        let home = self.extensions.home.as_ref().ok_or_else(|| {
            (
                REFUSED,
                "this host has no home to keep an extension in".to_owned(),
            )
        })?;
        let (check, digest_text) = match &entry.digest {
            Digest::Tree(pin) => (
                pin.strip_prefix("sha256:").unwrap_or(pin).to_owned(),
                format!("the tree digest {pin}"),
            ),
            Digest::File(sha256) => (sha256.clone(), format!("the SHA-256 {sha256}")),
        };
        let folder = home.join(&name);
        let mut notices = vec![
            if entry.runtime.is_some() {
                format!(
                    "A package of scripts is code the host runs in its own process, in the JavaScript engine it carries: its providers answer for you whenever the host asks, and may be handed a way to run a program or read a file. Install one only when you trust where it comes from. It needs no build and is the same on every platform. This one asks to be loaded as provider {}.",
                    entry.provider
                )
            } else {
                format!(
                    "An extension is code the host loads into its own process: it runs with your access, as the host does. Install one only when you trust where it comes from. This one asks to be loaded as provider {}.",
                    entry.provider
                )
            },
            format!(
                "Nothing is kept unless what is fetched has {digest_text}, the digest the catalog {catalog} gave. A tree's digest is the one Canoa uses for an overlay's pin, over the files of the folder."
            ),
            "The host starts again to load it.".to_owned(),
        ];
        if matches!(entry.source, Source::Git { .. }) {
            notices.push(
                if wanted.own {
                    "It is in the repository of the catalog you added, so it is fetched as that catalog is, with your own git settings."
                } else {
                    "It is fetched with none of your git settings, credentials or keys, since the catalog's author, not you, chose where it points."
                }
                .to_owned(),
            );
        }
        if folder.exists() {
            notices.push(
                if entry.runtime.is_some() {
                    "An extension of this name is installed: its files are replaced. A package of scripts is loaded again without the host starting again; a call running on the old copy finishes on it."
                } else {
                    "An extension of this name is installed: its files are replaced. If the running host has them loaded, remove it in Settings first and restart."
                }
                .to_owned(),
            );
        }
        if let Some(old) = self
            .files
            .host_get()
            .ok()
            .and_then(|host| host.pointer(&format!("/value/extensions/{name}")).cloned())
        {
            let from = old
                .get("library")
                .or_else(|| old.get("source"))
                .and_then(Value::as_str)
                .map_or_else(String::new, |from| format!(" (loaded from {from})"));
            notices.push(format!(
                "{CONFIG_FILE} already names an extension {name}{from}: this replaces it."
            ));
        }
        Ok(json!({
            "action": "install",
            "version": Value::Null,
            "downloads": [{
                "url": source_shown(&entry.source),
                "bytes": Value::Null,
                "check": {"kind": "sha256", "value": check},
            }],
            "steps": [],
            "changes": [
                {
                    "kind": "extension_files",
                    "target": folder.display().to_string(),
                    "detail": "The extension's files are kept here.",
                    "undone_by_uninstall": true,
                },
                {
                    "kind": "canoa_cfg",
                    "target": format!("[host.extensions.{name}]"),
                    "detail": if entry.runtime.is_some() {
                        "Names the package's folder, its provider and the digest the host checks each time it loads it."
                    } else {
                        "Names the library, its provider and the digest the host checks each time it loads it."
                    },
                    "undone_by_uninstall": true,
                },
            ],
            "bytes": Value::Null,
            "notices": notices,
            "token": wanted.token,
            "extension": {"catalog": wanted.catalog, "name": wanted.name, "provider": entry.provider},
        }))
    }

    /// Makes the extensions canoa.cfg names now the libraries the host serves, when this host keeps a generation of them, and tells
    /// every window. `None` when it keeps none.
    pub(super) fn publish_extensions(
        &self,
    ) -> Option<Result<crate::generation::Published, String>> {
        let generations = self.generations()?;
        let config = match self.loaded_config() {
            Ok(config) => config,
            Err((_, why)) => return Some(Err(why)),
        };
        let published = match generations.extend(&config) {
            Ok(published) => published,
            Err(refusal) => return Some(Err(refusal.to_string())),
        };
        if published.changed()
            && let Some(hub) = &self.notices
        {
            let line = serde_json::to_vec(&ChangedLine {
                jsonrpc: "2.0",
                method: "extensions/changed",
                params: Changed {
                    generation: published.epoch,
                    added: &published.added,
                    removed: &published.removed,
                },
            })
            .unwrap_or_default();
            hub.push_to_windows(&line);
        }
        Some(Ok(published))
    }

    /// `extension/apply` `{"plan"}`: fetches what the plan names, computes its digest, and only when that is the catalog's keeps
    /// the files in `<home>/extensions/<name>/` and names the library in `[host.extensions.<name>]`. A host that keeps a generation
    /// of its libraries adds a new extension to it at once (`restart: false`, with the `generation`) and tells every window with
    /// `extensions/changed`. A package of scripts that replaces a package of scripts of the same name is loaded again as a library
    /// of its own and takes the old one's place in the next generation (`restart: false`): a call running on the old copy finishes
    /// on it, and every lookup after the swap finds the new copy. The answer is `restart: true`, with `why`, for a native library
    /// of that name already loaded (its new files load when the host starts), for one that does not load or offers what another
    /// library serves, and for a host that keeps no generation.
    pub(super) fn extension_apply(&self, params: &Value) -> Outcome {
        let plan = params
            .get("plan")
            .filter(|plan| plan.is_object())
            .ok_or_else(|| bad("plan is the plan extension/plan answered"))?;
        let given = plan.get("extension").unwrap_or(&Value::Null);
        let (catalog, name) = Self::extension_names(given)?;
        let wanted = self.extension_wanted(&catalog, &name)?;
        if text(plan, "token") != Some(wanted.token.as_str()) {
            return Err((
                REFUSED,
                "the catalog's entry changed since that plan was made: plan again".to_owned(),
            ));
        }
        let _one = self
            .extensions
            .working
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let home = self.extensions.home.clone().ok_or_else(|| {
            (
                REFUSED,
                "this host has no home to keep an extension in".to_owned(),
            )
        })?;
        fs::create_dir_all(&home)
            .map_err(|error| (REFUSED, format!("{}: {error}", home.display())))?;
        let mut random = [0_u8; 8];
        getrandom::fill(&mut random)
            .map_err(|_| (REFUSED, "no randomness to name the install".to_owned()))?;
        let staging = home.join(format!(
            ".install-{}",
            data_encoding::HEXLOWER.encode(&random)
        ));
        super::private_dir(&staging)
            .map_err(|error| (REFUSED, format!("{}: {error}", staging.display())))?;
        let made = self.stage_extension(&wanted, &staging);
        let library_name = match made {
            Ok(library) => library,
            Err(error) => {
                let _ = fs::remove_dir_all(&staging);
                return Err(error);
            }
        };
        // An extension of this name that canoa.cfg already names is loaded, or was: its files are replaced, and the host has
        // them mapped.
        let before = self.files.host_get().ok().and_then(|host| {
            host.pointer(&format!("/value/extensions/{}", wanted.name))
                .cloned()
        });
        let replaces = before.is_some();
        // A package of scripts replaced by another is loaded again as a library of its own; a native library stays mapped.
        let reloads = before
            .as_ref()
            .is_some_and(|table| table.get("library").is_none())
            && wanted.entry.runtime.is_some();
        let target = home.join(&wanted.name);
        if target.exists()
            && let Err(error) = fs::remove_dir_all(&target)
        {
            let _ = fs::remove_dir_all(&staging);
            return Err((
                REFUSED,
                format!(
                    "the files of the extension installed before cannot be replaced ({error}): if the running host has them loaded, remove the extension in Settings, restart the host and install again"
                ),
            ));
        }
        if let Err(error) = fs::rename(&staging, &target) {
            let _ = fs::remove_dir_all(&staging);
            return Err((REFUSED, format!("{}: {error}", target.display())));
        }
        let library = target.join(&library_name);
        let table = match &wanted.entry.digest {
            // A package of scripts is a folder QuickJS, built into the host, reads libraries from.
            Digest::Tree(pin) if wanted.entry.runtime.is_some() => json!({
                "source": crate::provider::BUNDLED_JS,
                "source_settings": {"dirs": [target.display().to_string()]},
                "provider": wanted.entry.provider,
                "pin": pin,
                "root": target.display().to_string(),
            }),
            Digest::Tree(pin) => json!({
                "library": library.display().to_string(),
                "provider": wanted.entry.provider,
                "pin": pin,
                "root": target.display().to_string(),
            }),
            Digest::File(sha256) => json!({
                "library": library.display().to_string(),
                "provider": wanted.entry.provider,
                "sha256": sha256,
            }),
        };
        if let Err(error) = self.change_extensions(|extensions| {
            extensions.insert(wanted.name.clone(), table);
            Ok(())
        }) {
            let _ = fs::remove_dir_all(&target);
            return Err(error);
        }
        let (restart, generation, why) = if replaces && !reloads {
            (
                true,
                None,
                Some(
                    "an extension of this name is loaded: its new files are loaded when the host starts again"
                        .to_owned(),
                ),
            )
        } else {
            match self.publish_extensions() {
                None => (
                    true,
                    None,
                    Some("this host reads its extensions when it starts".to_owned()),
                ),
                Some(Err(why)) => (true, None, Some(why)),
                Some(Ok(published)) => {
                    if self
                        .generations()
                        .is_some_and(|generations| generations.current().holds(&wanted.name))
                    {
                        (false, Some(published.epoch), None)
                    } else {
                        (
                            true,
                            None,
                            Some("the host could not load it now: see its log".to_owned()),
                        )
                    }
                }
            }
        };
        Ok(reply(&Applied {
            installed: true,
            name: wanted.name,
            path: library.display().to_string(),
            restart,
            generation,
            why,
        }))
    }

    /// Fetches the extension into `staging` and checks it; the library's name inside it.
    fn stage_extension(&self, wanted: &Wanted, staging: &Path) -> Result<String, (i32, String)> {
        match (&wanted.entry.source, &wanted.entry.digest) {
            (Source::Url(url), Digest::File(sha256)) => {
                let name = file_name_of(url)?;
                let mut tools = LocalTools::new(Arc::clone(&self.extensions.transport), Vec::new())
                    .granted(staging)
                    .anywhere(true)
                    .loopback_http(self.extensions.loopback_http);
                // Beside the extensions' folder, not in it: what is in it is what is installed.
                if let Some(parent) = self.extensions.home.as_ref().and_then(|home| home.parent()) {
                    tools = tools.resume_in(parent.join(".partial"));
                }
                // The schemes the host's extensions register serve the download as they serve a catalog.
                if let Some(Ok(stores)) = self.stores.get() {
                    tools = tools.through(stores.sources().content().clone());
                }
                tools
                    .fetch(FetchRequest::new(
                        url.clone(),
                        name.clone(),
                        Check::Sha256 {
                            value: sha256.clone(),
                        },
                        MAX_DOWNLOAD,
                    ))
                    .map_err(|error| {
                        (REFUSED, format!("the download failed: {}", error.message()))
                    })?;
                Ok(name)
            }
            (
                Source::Git {
                    repo,
                    reference,
                    path,
                },
                Digest::Tree(pin),
            ) => {
                let load = wanted.entry.load.clone().unwrap_or_default();
                let tree = self.overlays.fetch_tree(
                    &self.tree_content(),
                    repo,
                    reference.as_deref(),
                    path.as_deref().unwrap_or(""),
                    if wanted.own {
                        Trust::Own
                    } else {
                        Trust::Isolated
                    },
                    &tree_limits(),
                )?;
                if !tree.digest.eq_ignore_ascii_case(pin) {
                    return Err((
                        REFUSED,
                        format!(
                            "the files the source holds do not have the tree digest the catalog gave: they have {}, the catalog gave {pin}",
                            tree.digest,
                        ),
                    ));
                }
                if wanted.entry.runtime.is_some() {
                    // The source of scripts reads manifests: a folder with none holds no library.
                    if !tree
                        .files
                        .keys()
                        .any(|path| !path.contains('/') && path.ends_with(".guatiao"))
                    {
                        return Err((
                            REFUSED,
                            "the package holds no manifest (a file ending in .guatiao) at its root"
                                .to_owned(),
                        ));
                    }
                } else if !tree.files.contains_key(&load) {
                    return Err((REFUSED, format!("the source holds no file {load} to load")));
                }
                for (path, bytes) in &tree.files {
                    if !coqui_aos::valid_relative_path(path) {
                        return Err((
                            REFUSED,
                            "the source holds a name that is not a plain path".to_owned(),
                        ));
                    }
                    let file = staging.join(path);
                    if let Some(parent) = file.parent() {
                        fs::create_dir_all(parent)
                            .map_err(|error| (REFUSED, format!("{}: {error}", parent.display())))?;
                    }
                    fs::write(&file, bytes)
                        .map_err(|error| (REFUSED, format!("{}: {error}", file.display())))?;
                }
                Ok(load)
            }
            _ => Err((
                REFUSED,
                "the entry's digest is not the kind its source takes".to_owned(),
            )),
        }
    }

    /// Rewrites `[host.extensions]` through `[host]`'s own check and write, so canoa.cfg is changed only to a file the host
    /// accepts and another page's change to the table in between is refused, not overwritten.
    fn change_extensions(
        &self,
        edit: impl FnOnce(&mut Map<String, Value>) -> Result<(), (i32, String)>,
    ) -> Result<(), (i32, String)> {
        let current = self.files.host_get()?;
        let digest = current.get("digest").cloned().unwrap_or(Value::Null);
        let mut host = current
            .get("value")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let mut extensions = host
            .get("extensions")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        edit(&mut extensions)?;
        if extensions.is_empty() {
            host.remove("extensions");
        } else {
            host.insert("extensions".into(), Value::Object(extensions));
        }
        let value = if host.is_empty() {
            Value::Null
        } else {
            Value::Object(host)
        };
        let request = json!({"value": value, "digest": digest});
        self.files.host_set(&request, false)?;
        self.files.host_set(&request, true)?;
        Ok(())
    }

    /// `extension/remove` `{"name"}`: takes `[host.extensions.<name>]` out of canoa.cfg and, when its library is in the folder this
    /// host made for it, that folder. Files the running host has loaded may stay until it restarts (`files_removed` false). A host
    /// that keeps a generation of its libraries stops offering the extension at once, to lists and to new connections: a package of
    /// scripts needs no restart (`restart: false`), a native library stays mapped until the host starts again (`restart: true`).
    pub(super) fn extension_remove(&self, params: &Value) -> Outcome {
        let name = params
            .get("name")
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty())
            .ok_or_else(|| bad("name is text"))?
            .to_owned();
        let _one = self
            .extensions
            .working
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let current = self.files.host_get()?;
        let table = current
            .pointer("/value/extensions")
            .and_then(|table| table.get(&name))
            .ok_or_else(|| {
                (
                    REFUSED,
                    format!("there is no extension {name} in {CONFIG_FILE}"),
                )
            })?;
        // A native library cannot be unmapped from a running process; a package of scripts is code the host holds, not a mapping.
        let native = table.get("library").is_some();
        // A library is a file in its folder, a package of scripts is its folder.
        let library = table
            .get("library")
            .or_else(|| table.get("root"))
            .and_then(Value::as_str)
            .map(PathBuf::from);
        self.change_extensions(|extensions| {
            extensions.remove(&name);
            Ok(())
        })?;
        // Only a folder this host made, and only by the name it was made under.
        let mut removed = false;
        if let (Some(home), Some(library)) = (&self.extensions.home, library) {
            let folder = home.join(&name);
            if crate::config::check_name(&name).is_ok() && library.starts_with(&folder) {
                removed = fs::remove_dir_all(&folder).is_ok();
            }
        }
        let (restart, generation, why) = match self.publish_extensions() {
            None => (
                true,
                None,
                Some("this host reads its extensions when it starts".to_owned()),
            ),
            Some(Err(why)) => (true, None, Some(why)),
            Some(Ok(published)) if native => (
                true,
                Some(published.epoch),
                Some(
                    "its code stays loaded until the host starts again; it is no longer offered"
                        .to_owned(),
                ),
            ),
            Some(Ok(published)) => (false, Some(published.epoch), None),
        };
        Ok(reply(&Removed {
            removed: true,
            files_removed: removed,
            restart,
            generation,
            why,
        }))
    }
}
