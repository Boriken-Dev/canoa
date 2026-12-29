//! The libraries a host has opened, and the generations of what it offers from them.
//!
//! A library is opened once per process: a native library is mapped once whatever registries load it, with the host and allocator of
//! the registry that loaded it first, which answers its lookups only while that registry lives. So the registries made here are kept
//! for the life of the process, and every reader of canoa.cfg gets the same one for the same library.
//!
//! A [`Generation`] is one immutable, numbered snapshot of the libraries a host serves and the configuration they were read from.
//! A control call reads one, a connection keeps the one it started with, and installing an extension publishes the next
//! ([`Generations::extend`]). Nothing is unloaded: a removed extension leaves the next generation, and a native library it held
//! stays mapped until the host starts again.
//!
//! A package of scripts whose files changed is another library: it gets a registry of its own, the next generation lists it in
//! place of the old one, and the old one stops answering the lookups other libraries make through their host. A call that started on
//! the old build finishes on it. A Python package is reloaded by its module, not isolated: see `AGENTS.md`.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "locks, files and the clock are std's"
)]

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, RwLock};

use canoa::connection_layer::ConnectionLayer;
use canoa::session_service::SessionService;
use canoa::store::extension::StoreExtension;
use coqui_acp_api::guatiao::library::{ImportSearch, LoadError, Registry};
use coqui_acp_api::guatiao::{List, TryAsRef, Value};

use crate::config::{Config, Extension, ExtensionCheck, Origin, Settings};
use crate::control::providers::LoadedRegistries;
use crate::provider::{ExtensionProof, ProviderError};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What names one opened library: where it comes from, and what its bytes were when it was opened.
#[derive(Clone, PartialEq, Eq)]
struct Key {
    /// The origin of a library or source; none for a package an overlay carries, which `id` names.
    origin: Option<Origin>,
    id: String,
    /// The digest the host recorded for it, and what its files look like on disk.
    stamp: String,
}

/// One library's place in the cache: filled by the first caller to open it, awaited by the others.
type Slot = Arc<OnceLock<Result<Arc<Registry>, OpenError>>>;

/// Every library this process opened, in the order they were. Append-only: a native image cannot be unmapped safely, and its
/// first registry owns the host it keeps.
static LIBRARIES: Mutex<Vec<(Key, Slot)>> = Mutex::new(Vec::new());

/// An installed library refused because its bytes are no longer the ones the host recorded when it installed it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Tampered {
    /// The extension's name.
    pub(crate) name: String,
    /// The library or folder that changed.
    pub(crate) library: String,
    /// What the check found.
    pub(crate) why: String,
}

impl core::fmt::Display for Tampered {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "the extension {} ({}) changed after it was installed, so it is not loaded: {}",
            self.name, self.library, self.why
        )
    }
}

/// Why a library was not opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum OpenError {
    /// The library changed after it was installed.
    Tampered(Tampered),
    /// The loader's words.
    Load(String),
    /// The source's words.
    Source(String),
}

impl core::fmt::Display for OpenError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Tampered(tampered) => tampered.fmt(f),
            Self::Load(why) | Self::Source(why) => f.write_str(why),
        }
    }
}

impl From<OpenError> for String {
    fn from(error: OpenError) -> Self {
        error.to_string()
    }
}

impl From<OpenError> for ProviderError {
    fn from(error: OpenError) -> Self {
        match error {
            OpenError::Tampered(Tampered { name, library, why }) => {
                Self::Tampered { name, library, why }
            }
            OpenError::Load(why) => Self::Load(why),
            OpenError::Source(why) => Self::Source(why),
        }
    }
}

/// The only thing [`open`] takes: an origin together with what the host knows of its bytes. An extension the Store installed is
/// made with [`Checked::extension`], which carries the digest recorded at install, and [`open`] checks it before it looks in its
/// cache or asks the loader, whichever thread or path got there; an origin the person named by hand is made with
/// [`Checked::named`], which says out loud that nothing was recorded for it.
pub(crate) struct Checked {
    origin: Origin,
    /// The installed extensions whose recorded bytes the origin takes code from; none for one the person named. A library is
    /// at most one, a source may read the folders of several.
    extensions: Vec<Extension>,
}

impl Checked {
    /// An entry that takes code from an installed extension uses that extension's check, however it writes the path: a
    /// library by the same file or a member of a recorded tree, a source by any file or folder it reads inside one.
    pub(crate) fn configured(origin: &Origin, extensions: &[Extension]) -> Self {
        let recorded = extensions
            .iter()
            .filter(|each| each.check.is_some())
            .find(|each| {
                &each.origin == origin
                    || matches!((&each.origin, origin), (Origin::Library(a), Origin::Library(b))
                        if same_file::is_same_file(a, b).unwrap_or(false))
            });
        match origin {
            Origin::Library(path) => {
                if let Some(recorded) = recorded {
                    return Self::extension(recorded);
                }
                for extension in extensions {
                    let Some(ExtensionCheck::Tree { root, .. }) = &extension.check else {
                        continue;
                    };
                    if let Some(path) = in_tree(path, root) {
                        let mut member = extension.clone();
                        member.origin = Origin::Library(path);
                        return Self::extension(&member);
                    }
                }
                Self::named(origin)
            }
            // A source takes code from its file and from the folders its settings name, whatever else they say.
            Origin::Source { file, settings, .. } => {
                let mut read =
                    named_paths(settings, &["dirs", "manifests", "paths", "import_dirs"]);
                if file != Path::new(crate::provider::BUNDLED_JS) {
                    read.push(file);
                }
                let inside = extensions.iter().filter(|each| {
                    !recorded.is_some_and(|recorded| core::ptr::eq(recorded, *each))
                        && matches!(&each.check, Some(ExtensionCheck::Tree { root, .. })
                            if read.iter().any(|path| in_tree(path, root).is_some()))
                });
                Self {
                    origin: origin.clone(),
                    extensions: recorded
                        .into_iter()
                        .chain(inside)
                        .map(|each| Extension {
                            origin: origin.clone(),
                            ..each.clone()
                        })
                        .collect(),
                }
            }
        }
    }

    pub(crate) fn origin(&self) -> &Origin {
        &self.origin
    }

    /// What is carried to another process for it to check the same bytes: see [`Self::proven`].
    pub(crate) fn proofs(&self) -> Vec<ExtensionProof> {
        self.extensions
            .iter()
            .filter_map(|extension| {
                Some(ExtensionProof {
                    name: extension.name.clone(),
                    check: extension.check.clone()?,
                })
            })
            .collect()
    }

    /// `origin` as the process that started this one found it: checked against `proofs`, the person's own when there are none.
    pub(crate) fn proven(origin: &Origin, provider: &str, proofs: &[ExtensionProof]) -> Self {
        Self {
            origin: origin.clone(),
            extensions: proofs
                .iter()
                .map(|proof| Extension {
                    name: proof.name.clone(),
                    origin: origin.clone(),
                    provider: provider.to_owned(),
                    check: Some(proof.check.clone()),
                })
                .collect(),
        }
    }

    /// The library of `extension`, to be checked against what the host recorded for it.
    pub(crate) fn extension(extension: &crate::config::Extension) -> Self {
        Self {
            origin: extension.origin.clone(),
            extensions: vec![extension.clone()],
        }
    }

    /// An origin canoa.cfg names by hand: the host recorded no digest for it.
    pub(crate) fn named(origin: &Origin) -> Self {
        Self {
            origin: origin.clone(),
            extensions: Vec::new(),
        }
    }

    /// Checks the bytes against every recorded digest, and answers the tree of the first.
    fn verify(&self) -> Result<Option<coqui_aos::TreeDigest>, Tampered> {
        let mut first = None;
        for (at, extension) in self.extensions.iter().enumerate() {
            let tree = Self::verified(extension)?;
            if at == 0 {
                first = tree;
            }
        }
        Ok(first)
    }

    fn verified(extension: &Extension) -> Result<Option<coqui_aos::TreeDigest>, Tampered> {
        let tree = crate::control::stores::checked_extension(extension)
            .map_err(|why| Self::refused(extension, why))?;
        if let (Some(ExtensionCheck::Tree { root, .. }), Some(tree), Origin::Library(path)) =
            (&extension.check, &tree, &extension.origin)
            && tree_member(path, root).is_none_or(|member| !tree.files.contains_key(&member))
        {
            return Err(Self::refused(
                extension,
                "the library is not a member of the recorded tree".to_owned(),
            ));
        }
        Ok(tree)
    }

    fn refused(extension: &Extension, why: String) -> Tampered {
        Tampered {
            name: extension.name.clone(),
            library: match &extension.origin {
                Origin::Library(path) => path.display().to_string(),
                Origin::Source { file, .. } => file.display().to_string(),
            },
            why,
        }
    }

    fn digest(&self) -> String {
        self.extensions
            .iter()
            .map(crate::control::providers::extension_digest)
            .collect::<Vec<_>>()
            .join(",")
    }
}

/// The member path under the installed root, spelled as the file system spells it, including when the entry names it through
/// an alias to that directory or in another case. A path written under the root stays there when it resolves to elsewhere.
fn in_tree(path: &Path, root: &Path) -> Option<std::path::PathBuf> {
    if let (Ok(resolved), Ok(canonical_root)) = (path.canonicalize(), root.canonicalize())
        && let Ok(member) = resolved.strip_prefix(canonical_root)
    {
        return Some(root.join(member));
    }
    (path.starts_with(root)
        && !path
            .components()
            .any(|part| part == std::path::Component::ParentDir))
    .then(|| path.to_path_buf())
}

/// The registry of the library or source `checked` names, opened the first time it is asked for and kept for the process. What
/// the host recorded for its bytes is checked on every call, before the cache or the loader is reached; a library whose digest or
/// files differ from what was opened is another library and gets a registry of its own.
///
/// # Errors
///
/// [`OpenError::Tampered`] when the bytes are not the recorded ones, else the loader's words. A failure is not kept: the next call
/// tries again.
pub(crate) fn open(checked: &Checked) -> Result<Arc<Registry>, OpenError> {
    let tree = checked.verify().map_err(OpenError::Tampered)?;
    let origin = &checked.origin;
    let key = Key {
        origin: Some(origin.clone()),
        id: String::new(),
        stamp: format!("{}|{}", checked.digest(), fingerprint(origin)),
    };
    cached(key, || {
        let mut registry = Registry::new(canoa::brand::PROGRAM, env!("CARGO_PKG_VERSION"));
        if let Some(bundled) = crate::vendors::bundled_providers_arc() {
            registry.add_peer(&bundled);
        }
        match origin {
            Origin::Library(path) => load_library(&mut registry, path, checked, tree)?,
            Origin::Source { .. } => crate::provider::add_source(&mut registry, origin, true)
                .map_err(|error| match error {
                    ProviderError::Source(why) => OpenError::Source(why),
                    error => OpenError::Source(error.to_string()),
                })?,
        }
        crate::vendors::note(&registry);
        Ok(registry)
    })
}

fn load_library(
    registry: &mut Registry,
    path: &Path,
    checked: &Checked,
    tree: Option<coqui_aos::TreeDigest>,
) -> Result<(), OpenError> {
    registry.set_import_search(ImportSearch::Library);
    // Held loading keeps native imports beside their library on Windows and Linux. On other
    // platforms guatiao's held placement is unavailable and a copy can break relative imports.
    #[cfg(any(windows, target_os = "linux"))]
    if let Some(extension) = checked.extensions.first() {
        use coqui_acp_api::guatiao::library::{Checked as File, Placement, Role, Verify};

        let check = match (&extension.check, tree) {
            (Some(ExtensionCheck::File { sha256 }), _) => {
                let sha256 =
                    coqui_aos::Digest::parse(&format!("sha256:{sha256}")).map_err(|error| {
                        OpenError::Tampered(Checked::refused(extension, error.to_string()))
                    })?;
                Some(Verify::new(Placement::Held, move |file: &File<'_>| {
                    if file.role == Role::Library && file.sha256 != sha256.bytes() {
                        return Err(
                            "the library no longer has the SHA-256 the Store recorded for it"
                                .to_owned(),
                        );
                    }
                    Ok(())
                }))
            }
            (Some(ExtensionCheck::Tree { root, .. }), Some(tree)) => {
                let root = root.clone();
                let member = tree_member(path, &root)
                    .and_then(|member| tree.files.get(&member).copied())
                    .ok_or_else(|| {
                        OpenError::Tampered(Checked::refused(
                            extension,
                            "the library is not a member of the recorded tree".to_owned(),
                        ))
                    })?;
                Some(Verify::new(Placement::Held, move |file: &File<'_>| {
                    let wanted = if file.role == Role::Library {
                        Some(&member)
                    } else if file.path.starts_with(&root) {
                        let name = tree_member(file.path, &root)
                            .ok_or("the import has no tree member path")?;
                        Some(
                            tree.files
                                .get(&name)
                                .ok_or("the import is not a member of the recorded tree")?,
                        )
                    } else {
                        None
                    };
                    if wanted.is_some_and(|wanted| file.sha256 != wanted.bytes()) {
                        return Err(format!(
                            "{} changed after the tree check",
                            file.path.display()
                        ));
                    }
                    Ok(())
                }))
            }
            _ => None,
        };
        if let Some(check) = check {
            registry
                .set_verify(Some(check))
                .map_err(|error| OpenError::Load(error.to_string()))?;
        }
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    let _ = tree;
    let loaded = registry.load_file(path).map(|_| ());
    let _ = registry.set_verify(None);
    loaded.map_err(|error| match (checked.extensions.first(), error) {
        (Some(extension), LoadError::Refused { reason, .. }) => {
            OpenError::Tampered(Checked::refused(extension, reason))
        }
        (_, error) => OpenError::Load(error.to_string()),
    })
}

fn tree_member(path: &Path, root: &Path) -> Option<String> {
    let relative = path.strip_prefix(root).ok()?;
    let parts: Option<Vec<&str>> = relative.iter().map(|part| part.to_str()).collect();
    Some(parts?.join("/"))
}

/// The registry of the package `id` (an overlay's script package) at `digest`, made by `make` the first time.
///
/// # Errors
///
/// What `make` answered. A failure is not kept.
pub(crate) fn open_package(
    id: &str,
    digest: &str,
    make: impl FnOnce() -> Result<Registry, String>,
) -> Result<Arc<Registry>, String> {
    cached(
        Key {
            origin: None,
            id: id.to_owned(),
            stamp: digest.to_owned(),
        },
        || make().map_err(OpenError::Load),
    )
    .map_err(String::from)
}

fn cached(
    key: Key,
    make: impl FnOnce() -> Result<Registry, OpenError>,
) -> Result<Arc<Registry>, OpenError> {
    let slot = {
        let mut held = lock(&LIBRARIES);
        if let Some((_, slot)) = held.iter().find(|(each, _)| *each == key) {
            Arc::clone(slot)
        } else {
            let slot = Slot::default();
            held.push((key, Arc::clone(&slot)));
            slot
        }
    };
    // The lock is not held while the library loads: another library may be opened meanwhile, and a second caller of this one waits
    // here for the first to finish.
    let made = slot.get_or_init(|| make().map(Arc::new));
    match made {
        Ok(registry) => Ok(Arc::clone(registry)),
        Err(why) => {
            lock(&LIBRARIES).retain(|(_, each)| !Arc::ptr_eq(each, &slot));
            Err(why.clone())
        }
    }
}

/// The most files of one script folder that are looked at to tell whether it changed.
const FINGERPRINT_FILES: usize = 4096;

/// What the files of `origin` look like: the library or source file, and the files of the folders a source is given to read
/// (`dirs`, `manifests`, `paths`). Their sizes and times, never their bytes: a changed script is another library, a file that is
/// read again each time would cost a hash at every control call.
fn fingerprint(origin: &Origin) -> String {
    let mut text = String::new();
    match origin {
        Origin::Library(file) => stat(file, &mut text),
        Origin::Source { file, settings, .. } => {
            if file != Path::new(crate::provider::BUNDLED_JS) {
                stat(file, &mut text);
            }
            let mut seen = 0_usize;
            for path in named_paths(settings, &["dirs", "manifests", "paths"]) {
                walk(path, 0, &mut seen, &mut text);
            }
        }
    }
    text
}

/// The paths the settings `keys` of a source name, each a text or a list of them.
fn named_paths<'a>(settings: &'a Settings, keys: &[&str]) -> Vec<&'a Path> {
    let mut paths = Vec::new();
    for value in keys.iter().filter_map(|key| settings.as_map().get(key)) {
        match <Value as TryAsRef<str>>::try_as_ref(value) {
            Some(name) => paths.push(Path::new(name)),
            None => {
                if let Some(list) = <Value as TryAsRef<List>>::try_as_ref(value) {
                    paths.extend(
                        list.iter()
                            .filter_map(<Value as TryAsRef<str>>::try_as_ref)
                            .map(Path::new),
                    );
                }
            }
        }
    }
    paths
}

fn stat(path: &Path, into: &mut String) {
    if let Ok(meta) = std::fs::metadata(path) {
        let stamp = meta
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |since| since.as_nanos());
        let _ = write!(into, "{}:{}:{stamp};", path.display(), meta.len());
    }
}

fn walk(path: &Path, depth: usize, seen: &mut usize, into: &mut String) {
    if *seen >= FINGERPRINT_FILES {
        return;
    }
    let Ok(meta) = std::fs::metadata(path) else {
        return;
    };
    if meta.is_file() {
        *seen += 1;
        stat(path, into);
        return;
    }
    if depth >= 6 {
        return;
    }
    let Ok(read) = std::fs::read_dir(path) else {
        return;
    };
    let mut children: Vec<_> = read
        .filter_map(Result::ok)
        .map(|each| each.path())
        .collect();
    children.sort();
    for child in children {
        walk(&child, depth + 1, seen, into);
    }
}

/// One immutable, numbered view of what a host serves: the libraries and the configuration they were read from.
#[derive(Debug)]
pub(crate) struct Generation {
    epoch: u64,
    config: Arc<Config>,
    registries: LoadedRegistries,
}

impl Generation {
    /// Which generation this is: 1 at the start, one more for each change published.
    pub(crate) const fn epoch(&self) -> u64 {
        self.epoch
    }

    /// The configuration this generation was read from.
    pub(crate) fn config(&self) -> &Config {
        &self.config
    }

    /// The libraries, each with the name of what loads it (`bundled`, an entry's or an extension's name), bundled first.
    pub(crate) fn libraries(&self) -> &LoadedRegistries {
        &self.registries
    }

    /// The registries alone, in the same order.
    pub(crate) fn plain(&self) -> Vec<Arc<Registry>> {
        self.registries
            .iter()
            .map(|(_, registry)| Arc::clone(registry))
            .collect()
    }

    /// Whether the library of the extension `name` is in this generation.
    pub(crate) fn holds(&self, name: &str) -> bool {
        self.registries.iter().any(|(each, _)| each == name)
    }
}

/// What a change of generation did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Published {
    /// The generation now current.
    pub(crate) epoch: u64,
    /// The libraries it holds that the one before did not.
    pub(crate) added: Vec<String>,
    /// The libraries the one before held that it does not.
    pub(crate) removed: Vec<String>,
}

impl Published {
    /// Whether a new generation was made.
    pub(crate) fn changed(&self) -> bool {
        !self.added.is_empty() || !self.removed.is_empty()
    }
}

/// Why a library cannot be added to a host that is running: what it offers is taken by something it serves already.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Refusal(pub(crate) String);

impl core::fmt::Display for Refusal {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(&self.0)
    }
}

/// The current generation of one host, and the one writer that publishes the next.
#[derive(Debug)]
pub(crate) struct Generations {
    current: RwLock<Arc<Generation>>,
    /// One change at a time, so two installs never publish from the same base.
    writer: Mutex<()>,
}

impl Generations {
    /// The first generation, over what `config` names.
    pub(crate) fn new(config: &Config) -> Arc<Self> {
        let registries = crate::control::providers::loaded(config);
        Arc::new(Self {
            current: RwLock::new(Arc::new(Generation {
                epoch: 1,
                config: Arc::new(config.clone()),
                registries,
            })),
            writer: Mutex::new(()),
        })
    }

    /// A first generation over these libraries, for a test that has no canoa.cfg to name them.
    #[cfg(test)]
    pub(crate) fn over(registries: Vec<Arc<Registry>>) -> Arc<Self> {
        Arc::new(Self {
            current: RwLock::new(Arc::new(Generation {
                epoch: 1,
                config: Arc::new(Config::default()),
                registries: registries
                    .into_iter()
                    .map(|registry| ("test".to_owned(), registry))
                    .collect(),
            })),
            writer: Mutex::new(()),
        })
    }

    /// Publishes these libraries as the next generation, for a test; the number of it.
    #[cfg(test)]
    pub(crate) fn replace(&self, registries: Vec<Arc<Registry>>) -> u64 {
        let _one = lock(&self.writer);
        let before = self.current();
        let epoch = before.epoch + 1;
        *self.current.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(Generation {
            epoch,
            config: Arc::clone(&before.config),
            registries: registries
                .into_iter()
                .map(|registry| ("test".to_owned(), registry))
                .collect(),
        });
        epoch
    }

    /// The generation now in force. A caller keeps the one it got for as long as it works from it.
    pub(crate) fn current(&self) -> Arc<Generation> {
        Arc::clone(&self.current.read().unwrap_or_else(PoisonError::into_inner))
    }

    /// Makes the libraries and `[host.disabled]` of `config` the next generation, when they differ from the current one's. The
    /// libraries are opened and checked before anything is published: a refusal leaves the current generation as it is.
    ///
    /// # Errors
    ///
    /// [`Refusal`] when a library `config` adds offers a layer, a service or a Store type whose id another library serves.
    pub(crate) fn extend(&self, config: &Config) -> Result<Published, Refusal> {
        let _one = lock(&self.writer);
        let before = self.current();
        let registries = crate::control::providers::loaded(config);
        let same = |a: &(String, Arc<Registry>), b: &(String, Arc<Registry>)| {
            a.0 == b.0 && Arc::ptr_eq(&a.1, &b.1)
        };
        let added: Vec<&(String, Arc<Registry>)> = registries
            .iter()
            .filter(|new| !before.registries.iter().any(|old| same(old, new)))
            .collect();
        let removed: Vec<String> = before
            .registries
            .iter()
            .filter(|old| !registries.iter().any(|new| same(old, new)))
            .map(|(name, _)| name.clone())
            .collect();
        let turned = before.config.disabled != config.disabled;
        if added.is_empty() && removed.is_empty() && !turned {
            return Ok(Published {
                epoch: before.epoch,
                added: Vec::new(),
                removed: Vec::new(),
            });
        }
        let kept: Vec<&Arc<Registry>> = registries
            .iter()
            .filter(|new| !added.iter().any(|each| same(each, new)))
            .map(|(_, registry)| registry)
            .collect();
        for (name, registry) in &added {
            if let Some(why) = collision(registry, &kept) {
                // The library was peered with the others when it was opened: it is not part of what is served, so no script finds it.
                for (_, unpublished) in &added {
                    if !before
                        .registries
                        .iter()
                        .any(|(_, held)| Arc::ptr_eq(held, unpublished))
                    {
                        unpeer(unpublished, &registries);
                    }
                }
                return Err(Refusal(format!("{name}: {why}")));
            }
        }
        let epoch = before.epoch + 1;
        let added_names: Vec<String> = added.iter().map(|(name, _)| name.clone()).collect();
        let next = Arc::new(Generation {
            epoch,
            config: Arc::new(config.clone()),
            registries,
        });
        // What is off follows the generation it is published with.
        crate::disabled::install(config.disabled.clone());
        *self.current.write().unwrap_or_else(PoisonError::into_inner) = Arc::clone(&next);
        retire_peers(&before, &next);
        // What the extensions contribute and need follows the libraries.
        let _ = crate::contributions::ensure(config);
        tracing::debug!(
            generation = epoch,
            alive = Arc::strong_count(&before),
            "a generation was published"
        );
        Ok(Published {
            epoch,
            added: added_names,
            removed,
        })
    }
}

/// Where a holder of providers reads its libraries from: a fixed set, or whatever generation is in force when it is asked.
pub(crate) enum Libraries {
    /// These, for as long as the holder lives.
    Fixed(Vec<Arc<Registry>>),
    /// The libraries of the generation in force.
    Following(Arc<Generations>),
}

impl Libraries {
    /// The libraries now.
    pub(crate) fn now(&self) -> Vec<Arc<Registry>> {
        match self {
            Self::Fixed(registries) => registries.clone(),
            Self::Following(generations) => generations.current().plain(),
        }
    }
}

/// How a [`Following`] value is made from a generation.
type Make<T> = Box<dyn Fn(&Generation) -> Arc<T> + Send + Sync>;

/// A value made from the libraries of a generation, made again at the first read after the generation moved on. A reader keeps the
/// value it got: what it started with does not change under it.
pub(crate) struct Following<T> {
    generations: Arc<Generations>,
    make: Make<T>,
    made: Mutex<Option<(u64, Arc<T>)>>,
}

impl<T> core::fmt::Debug for Following<T> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Following").finish_non_exhaustive()
    }
}

impl<T> Following<T> {
    /// A value made by `make` from each generation `generations` publishes, from the one in force now.
    pub(crate) fn new(
        generations: Arc<Generations>,
        make: impl Fn(&Generation) -> Arc<T> + Send + Sync + 'static,
    ) -> Self {
        Self {
            generations,
            make: Box::new(make),
            made: Mutex::new(None),
        }
    }

    /// The value of the generation in force.
    pub(crate) fn get(&self) -> Arc<T> {
        let current = self.generations.current();
        let mut made = lock(&self.made);
        match made.as_ref() {
            Some((epoch, value)) if *epoch >= current.epoch() => Arc::clone(value),
            _ => {
                let value = (self.make)(&current);
                *made = Some((current.epoch(), Arc::clone(&value)));
                value
            }
        }
    }
}

/// Takes each registry `before` held and `next` does not out of the peers of every registry `next` holds, so a script that asks its
/// host for a provider no longer finds one of the build that was replaced or removed, and a build of the same name made after it is
/// not shadowed by it (an earlier peer answers first). What was answered already, and a call running on the old build, are
/// untouched: the registry stays alive for as long as a generation, a lease or the process list holds it.
fn retire_peers(before: &Generation, next: &Generation) {
    for (_, old) in before.registries.iter() {
        if next
            .registries
            .iter()
            .any(|(_, kept)| Arc::ptr_eq(kept, old))
        {
            continue;
        }
        unpeer(old, &next.registries);
    }
}

/// Takes `old` out of the peers of each of `from`.
fn unpeer(old: &Registry, from: &[(String, Arc<Registry>)]) {
    for (_, registry) in from {
        registry.remove_peer(old);
    }
}

/// What a registry offers that a host requires to be unique.
#[derive(Default)]
struct Claims {
    /// A connection layer's id and its request prefix.
    layers: Vec<(String, String)>,
    services: BTreeSet<String>,
    types: BTreeSet<String>,
}

fn claims_of(registry: &Registry) -> Claims {
    let mut claims = Claims::default();
    for offer in registry.offers::<dyn ConnectionLayer>() {
        if crate::disabled::off::<dyn ConnectionLayer>(offer.id()) {
            continue;
        }
        if let Some(info) = offer
            .default_instance()
            .and_then(|layer| layer.describe().ok())
        {
            claims.layers.push((info.id, info.request_prefix));
        }
    }
    for offer in registry.offers::<dyn SessionService>() {
        if crate::disabled::off::<dyn SessionService>(offer.id()) {
            continue;
        }
        if let Some(info) = offer
            .default_instance()
            .and_then(|service| service.describe().ok())
        {
            claims.services.insert(info.id);
        }
    }
    for offer in registry.offers::<dyn StoreExtension>() {
        if crate::disabled::off::<dyn StoreExtension>(offer.id()) {
            continue;
        }
        if let Some(info) = offer
            .default_instance()
            .and_then(|extension| extension.describe().ok())
        {
            claims
                .types
                .extend(info.types.into_iter().map(|kind| kind.id));
        }
    }
    claims
}

/// Why `added` cannot join a host that serves `others`, when it cannot.
fn collision(added: &Registry, others: &[&Arc<Registry>]) -> Option<String> {
    let new = claims_of(added);
    if new.layers.is_empty() && new.services.is_empty() && new.types.is_empty() {
        return None;
    }
    for other in others {
        let held = claims_of(other);
        for (id, prefix) in &new.layers {
            if held.layers.iter().any(|(each, taken)| {
                each == id
                    || taken.starts_with(prefix.as_str())
                    || prefix.starts_with(taken.as_str())
            }) {
                return Some(format!(
                    "the connection layer {id} is already offered, or its request prefix is another's"
                ));
            }
        }
        if let Some(id) = new.services.iter().find(|id| held.services.contains(*id)) {
            return Some(format!("the session service {id} is already offered"));
        }
        if let Some(id) = new.types.iter().find(|id| held.types.contains(*id)) {
            return Some(format!("the Store type {id} is already offered"));
        }
    }
    None
}

#[cfg(test)]
pub(crate) mod tests;
