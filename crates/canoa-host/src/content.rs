//! The content registry: the providers of the `content_source` kind (`file`, `https`, `data` and `git` ship in the host; a library
//! adds more) and of the `catalog_generator` kind, and the one table of URI schemes they serve.
//!
//! A URI is read through the provider that serves its scheme. A string with no scheme is a path on this computer. Two providers
//! claiming a scheme never both load: the first stays, the second is listed as refused with the reason, and the library's other
//! providers load. `[host.disabled]` takes a provider and all its schemes away, by the provider's id.
//!
//! A catalog generator is handed a [`HostReach`](reading::HostReach): the registry, limited to the entry's `source` and the
//! places the generator declares, so a generator never opens a connection of its own.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "files and processes are std's"
)]

mod cache;
mod command;
mod data;
mod file;
mod git;
mod https;
mod reading;
pub(crate) mod tree;

use std::path::Path;
use std::sync::Arc;

use canoa::content::{
    CatalogGeneratorProvider, ContentHost, ContentInfo, ContentSourceProvider, GENERATOR_KIND,
    GenerateRequest, GeneratorInfo, ListRequest, Listing, OpenRequest, Refusal, RefusalKind,
    Resolved, SOURCE_KIND, Stat, Target,
};
use coqui_acp_api::ProcessSpawner as _;
use coqui_acp_api::guatiao::Status;
use coqui_acp_api::guatiao::library::{Object, ProviderError, Registry};
use coqui_acp_harness::LocalSpawner;

use crate::store::sources::{Fetching, Reach};

/// The most a document read through the registry may hold unless the caller names less: what `[host.content] document_bytes`
/// defaults to.
pub(crate) const DOCUMENT_BYTES: u64 = 8 << 20;

/// Where a provider's code lives.
enum Backend<K: ?Sized> {
    /// Written in the host.
    Native(Arc<K>),
    /// Offered by a library's registry.
    Loaded { registry: Arc<Registry>, id: String },
}

impl<K: ?Sized> Clone for Backend<K> {
    fn clone(&self) -> Self {
        match self {
            Self::Native(provider) => Self::Native(Arc::clone(provider)),
            Self::Loaded { registry, id } => Self::Loaded {
                registry: Arc::clone(registry),
                id: id.clone(),
            },
        }
    }
}

/// One content source provider this host offers.
#[derive(Clone)]
struct SourceHeld {
    backend: Backend<dyn ContentSourceProvider>,
    /// The library's extension that brought it, none for one built in.
    extension: Option<String>,
    info: ContentInfo,
}

/// One catalog generator this host offers.
#[derive(Clone)]
struct GeneratorHeld {
    backend: Backend<dyn CatalogGeneratorProvider>,
    extension: Option<String>,
    info: GeneratorInfo,
}

/// A provider a library offered that this host does not run, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Refused {
    /// `content_source` or `catalog_generator`.
    pub(crate) kind: &'static str,
    /// The provider's id.
    pub(crate) id: String,
    /// The extension that brought it.
    pub(crate) extension: Option<String>,
    /// Why it is not offered.
    pub(crate) why: String,
}

/// One scheme of the table, as the Content page and `content/schemes` list it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SchemeRow {
    pub(crate) scheme: String,
    pub(crate) grammar: String,
    pub(crate) title: String,
    pub(crate) provider: String,
    pub(crate) extension: Option<String>,
    pub(crate) lists: bool,
    pub(crate) resolves: bool,
    /// Whether `[host.disabled] content_source` takes its provider away.
    pub(crate) on: bool,
}

/// What the built-in providers are made from.
#[derive(Clone, Debug, Default)]
struct Built {
    fetching: Fetching,
    /// The folder fetched repositories are kept in; none leaves the `git+` schemes refusing.
    git_root: Option<std::path::PathBuf>,
    /// The overlay store whose git settings and cache the `git+` schemes use, in place of a store of their own over `git_root`.
    git_overlays: Option<Arc<crate::control::Overlays>>,
}

/// Every content source and catalog generator this host offers.
#[derive(Clone)]
pub(crate) struct Content {
    sources: Vec<SourceHeld>,
    generators: Vec<GeneratorHeld>,
    refused: Vec<Refused>,
    built: Built,
    /// The most a document read without a limit of its own may hold.
    document_bytes: Option<u64>,
    /// Where documents are kept for a reader that asks for caching, and how long they stay fresh.
    cache: Option<cache::ContentCache>,
    ttl: core::time::Duration,
}

/// The most a download asks a provider to hand over at once: a larger file comes by its address or a part at a time.
const DOWNLOAD_INLINE: u64 = 1 << 20;

/// How the content of a file reaches a reader that writes it to disk.
#[derive(Debug)]
pub(crate) enum Body {
    /// All of it, in hand.
    Inline(Vec<u8>),
    /// An address the reader fetches with its own client, and the places the provider says it may lead to: the reader allows those
    /// besides its own, and a redirect to anywhere else is refused.
    Locator { url: String, places: Vec<String> },
    /// The provider hands it over a part at a time ([`Content::open_part`]).
    Ranged,
}

/// What [`Content::download`] answers.
#[derive(Debug)]
pub(crate) struct Download {
    /// What the provider knew of the file: its size and the digests it states.
    pub(crate) stat: Stat,
    pub(crate) body: Body,
}

/// The places a `locator` of `held` may lead to: the provider's `endpoints` and, when the locator is the address the reader named, its
/// own origin.
fn reachable(held: &SourceHeld, uri: &str, locator: &str) -> Vec<String> {
    let mut places = held.info.endpoints.clone();
    if locator == uri
        && let Some(origin) = https::origin_of(locator)
    {
        places.push(origin);
    }
    places
}

/// A document read through [`Content::read_cached`].
#[derive(Clone, Debug)]
pub(crate) struct Read {
    pub(crate) bytes: Vec<u8>,
    /// `cache` or `fetched`.
    pub(crate) from: &'static str,
    /// What the provider knew of the file when it was read; none when the answer came from the cache.
    pub(crate) stat: Option<Stat>,
}

impl Default for Content {
    fn default() -> Self {
        Self::built_in(Fetching::default(), None)
    }
}

impl core::fmt::Debug for Content {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Content")
            .field(
                "sources",
                &self
                    .sources
                    .iter()
                    .map(|each| &each.info.id)
                    .collect::<Vec<_>>(),
            )
            .field(
                "generators",
                &self
                    .generators
                    .iter()
                    .map(|each| &each.info.id)
                    .collect::<Vec<_>>(),
            )
            .finish_non_exhaustive()
    }
}

fn failed(status: Status, why: impl AsRef<str>) -> ProviderError {
    ProviderError::new(status, why.as_ref())
}

/// A provider's own failure, worded as a refusal of the place it was asked about.
fn refusal_of(id: &str, error: &ProviderError) -> Refusal {
    let kind = if error.status == Status::GUATIAO_ERR_NOT_FOUND {
        RefusalKind::NotFound
    } else {
        RefusalKind::BadReply
    };
    Refusal::new(kind, format!("{id}: {}", error.message()))
}

fn too_large(max: u64, uri: &str) -> Refusal {
    Refusal::new(
        RefusalKind::TooLarge,
        format!("{} holds more than {max} bytes", shown(uri)),
    )
}

/// `uri` as it is shown in a refusal: no userinfo, no query token.
pub(crate) fn shown(uri: &str) -> String {
    struct AnyHost;
    impl guamo::Dialect for AnyHost {
        fn host(&self) -> guamo::dialect::HostRule {
            guamo::dialect::HostRule::Optional
        }
    }
    match guamo::ConnectionString::parse(uri, &AnyHost) {
        Ok(parsed) if parsed.has_authority() => {
            let host = parsed.host().map_or("", |host| host.as_written());
            format!("{}://{host}{}", parsed.scheme(), parsed.path_as_written())
        }
        Ok(parsed) => format!("{}:{}", parsed.scheme(), parsed.path_as_written()),
        Err(_) => match guamo::scheme_of(uri) {
            Some(scheme) => format!("{scheme} address"),
            None => uri.split(['?', '#']).next().unwrap_or(uri).to_owned(),
        },
    }
}

impl SourceHeld {
    /// Runs `call` on the provider.
    fn with<R>(&self, call: impl FnOnce(&dyn ContentSourceProvider) -> R) -> Result<R, String> {
        match &self.backend {
            Backend::Native(provider) => Ok(call(provider.as_ref())),
            Backend::Loaded { registry, id } => {
                let offer = registry
                    .offer::<dyn ContentSourceProvider>(id)
                    .ok_or_else(|| format!("no provider {id}"))?
                    .map_err(|_| format!("{id} is not a content_source"))?;
                let provider = offer
                    .default_instance()
                    .ok_or_else(|| format!("{id} needs settings"))?;
                Ok(call(provider))
            }
        }
    }

    fn off(&self) -> bool {
        crate::disabled::is_off(SOURCE_KIND, &self.info.id)
    }
}

impl GeneratorHeld {
    fn with<R>(&self, call: impl FnOnce(&dyn CatalogGeneratorProvider) -> R) -> Result<R, String> {
        match &self.backend {
            Backend::Native(provider) => Ok(call(provider.as_ref())),
            Backend::Loaded { registry, id } => {
                let offer = registry
                    .offer::<dyn CatalogGeneratorProvider>(id)
                    .ok_or_else(|| format!("no provider {id}"))?
                    .map_err(|_| format!("{id} is not a catalog_generator"))?;
                let provider = offer
                    .default_instance()
                    .ok_or_else(|| format!("{id} needs settings"))?;
                Ok(call(provider))
            }
        }
    }

    fn off(&self) -> bool {
        crate::disabled::is_off(GENERATOR_KIND, &self.info.id)
    }
}

impl Content {
    #[cfg(test)]
    pub(crate) fn test_source(mut self, provider: impl ContentSourceProvider + 'static) -> Self {
        let source = native_source(provider);
        self.sources.retain(|existing| {
            !existing.info.schemes.iter().any(|scheme| {
                source
                    .info
                    .schemes
                    .iter()
                    .any(|offered| offered.name == scheme.name)
            })
        });
        self.sources.push(source);
        self
    }

    /// The providers that ship with the host, reading over `fetching` and keeping fetched repositories in `git_root`.
    pub(crate) fn built_in(fetching: Fetching, git_root: Option<&Path>) -> Self {
        let mut content = Self {
            sources: Vec::new(),
            generators: Vec::new(),
            refused: Vec::new(),
            built: Built::default(),
            document_bytes: None,
            cache: None,
            ttl: core::time::Duration::from_secs(3600),
        };
        content.build(Built {
            fetching,
            git_root: git_root.map(Path::to_path_buf),
            git_overlays: None,
        });
        content
    }

    /// Makes the built-in providers again from `built`, keeping what libraries added.
    fn build(&mut self, built: Built) {
        self.sources
            .retain(|each| matches!(each.backend, Backend::Loaded { .. }));
        self.generators
            .retain(|each| matches!(each.backend, Backend::Loaded { .. }));
        let mut sources = vec![
            native_source(file::FileSource),
            native_source(https::HttpsSource),
            native_source(data::DataSource),
            native_source(git::GitSource::new(
                built.git_root.as_deref(),
                built.git_overlays.clone(),
            )),
        ];
        sources.append(&mut self.sources);
        self.sources = sources;
        match command::CommandGenerator::held() {
            Ok(held) => self.generators.insert(0, held),
            Err(why) => tracing::warn!("the built-in command generator is not offered: {why}"),
        }
        self.built = built;
    }

    /// These providers reading over `fetching`.
    pub(crate) fn fetching(mut self, fetching: Fetching) -> Self {
        let built = Built {
            fetching,
            ..self.built.clone()
        };
        self.build(built);
        self
    }

    /// These providers keeping fetched repositories in `folder`.
    pub(crate) fn keeping_in(mut self, folder: Option<&Path>) -> Self {
        let built = Built {
            git_root: folder.map(Path::to_path_buf),
            ..self.built.clone()
        };
        self.build(built);
        self
    }

    /// These providers fetching repositories as `overlays` does: with its git settings, into its folder.
    pub(crate) fn git_through(mut self, overlays: &Arc<crate::control::Overlays>) -> Self {
        let built = Built {
            git_overlays: Some(Arc::clone(overlays)),
            ..self.built.clone()
        };
        self.build(built);
        self
    }

    /// These providers reading documents of at most `bytes` when the caller names no limit.
    pub(crate) const fn document_bytes(mut self, bytes: Option<u64>) -> Self {
        self.document_bytes = bytes;
        self
    }

    /// These providers keeping documents in `folder` (at most `bytes` of them, 512 MiB unless named) for `ttl`.
    pub(crate) fn caching_in(
        mut self,
        folder: Option<&Path>,
        bytes: Option<u64>,
        ttl: core::time::Duration,
    ) -> Self {
        self.cache = folder.map(|folder| {
            cache::ContentCache::new(folder.to_path_buf(), bytes.unwrap_or(cache::CACHE_BYTES))
        });
        self.ttl = ttl;
        self
    }

    /// How many documents the cache keeps, the bytes they take and the most it may hold; none when nothing is kept.
    pub(crate) fn cache_stats(&self) -> Option<(usize, u64, u64)> {
        self.cache.as_ref().map(|cache| {
            let (entries, bytes) = cache.stats();
            (entries, bytes, cache.max_bytes())
        })
    }

    /// Forgets every kept document; how many there were.
    pub(crate) fn clear_cache(&self) -> usize {
        self.cache.as_ref().map_or(0, cache::ContentCache::clear)
    }

    /// The most a document read without a limit of its own may hold.
    pub(crate) fn most_bytes(&self) -> u64 {
        self.document_bytes.unwrap_or(DOCUMENT_BYTES)
    }

    /// Takes every `content_source` and `catalog_generator` provider of `registry`, brought by `extension` or built in. A provider
    /// that is refused (a scheme or an id another already has, a description that is no description) is listed with the reason and
    /// the library's other providers still load.
    pub(crate) fn add(&mut self, extension: Option<&str>, registry: &Arc<Registry>) {
        for provider in registry.providers(SOURCE_KIND) {
            let id = provider.id().to_owned();
            if let Err(why) = self.add_source(extension, registry, &id) {
                self.refuse(SOURCE_KIND, &id, extension, why);
            }
        }
        for provider in registry.providers(GENERATOR_KIND) {
            let id = provider.id().to_owned();
            if let Err(why) = self.add_generator(extension, registry, &id) {
                self.refuse(GENERATOR_KIND, &id, extension, why);
            }
        }
    }

    fn refuse(&mut self, kind: &'static str, id: &str, extension: Option<&str>, why: String) {
        tracing::warn!("the {kind} {id:?} is not offered: {why}");
        self.refused
            .retain(|each| !(each.kind == kind && each.id == id));
        self.refused.push(Refused {
            kind,
            id: id.to_owned(),
            extension: extension.map(str::to_owned),
            why,
        });
    }

    fn add_source(
        &mut self,
        extension: Option<&str>,
        registry: &Arc<Registry>,
        id: &str,
    ) -> Result<(), String> {
        let offer = registry
            .offer::<dyn ContentSourceProvider>(id)
            .ok_or_else(|| format!("no provider {id}"))?
            .map_err(|_| format!("{id} is not a content_source"))?;
        let info = offer
            .default_instance()
            .ok_or_else(|| format!("{id} needs settings"))?
            .describe()
            .map_err(|error| error.to_string())?;
        if info.id != id {
            return Err(format!("{id} describes itself as {}", info.id));
        }
        if let Some(problem) = info.problem() {
            return Err(problem);
        }
        if self.sources.iter().any(|each| each.info.id == info.id) {
            return Err(format!("the content source {id:?} is already offered"));
        }
        if let Some((scheme, held)) = info.schemes.iter().find_map(|scheme| {
            self.sources
                .iter()
                .find(|each| {
                    each.info
                        .schemes
                        .iter()
                        .any(|taken| taken.name == scheme.name)
                })
                .map(|held| (&scheme.name, held))
        }) {
            return Err(format!("{scheme} is already offered by {}", held.info.id));
        }
        self.sources.push(SourceHeld {
            backend: Backend::Loaded {
                registry: Arc::clone(registry),
                id: id.to_owned(),
            },
            extension: extension.map(str::to_owned),
            info,
        });
        Ok(())
    }

    fn add_generator(
        &mut self,
        extension: Option<&str>,
        registry: &Arc<Registry>,
        id: &str,
    ) -> Result<(), String> {
        let offer = registry
            .offer::<dyn CatalogGeneratorProvider>(id)
            .ok_or_else(|| format!("no provider {id}"))?
            .map_err(|_| format!("{id} is not a catalog_generator"))?;
        let info = offer
            .default_instance()
            .ok_or_else(|| format!("{id} needs settings"))?
            .describe()
            .map_err(|error| error.to_string())?;
        if info.id != id {
            return Err(format!("{id} describes itself as {}", info.id));
        }
        if let Some(problem) = info.problem() {
            return Err(problem);
        }
        if self.generators.iter().any(|each| each.info.id == info.id) {
            return Err(format!("the generator {id:?} is already offered"));
        }
        self.generators.push(GeneratorHeld {
            backend: Backend::Loaded {
                registry: Arc::clone(registry),
                id: id.to_owned(),
            },
            extension: extension.map(str::to_owned),
            info,
        });
        Ok(())
    }

    /// The providers a library offered that are not run, with the reasons.
    pub(crate) fn refused(&self) -> &[Refused] {
        &self.refused
    }

    /// Each scheme the providers serve, the built-in ones first.
    pub(crate) fn schemes(&self) -> Vec<SchemeRow> {
        self.sources
            .iter()
            .flat_map(|held| {
                held.info.schemes.iter().map(move |scheme| SchemeRow {
                    scheme: scheme.name.clone(),
                    grammar: scheme.grammar.clone(),
                    title: scheme.title.clone(),
                    provider: held.info.id.clone(),
                    extension: held.extension.clone(),
                    lists: scheme.lists,
                    resolves: scheme.resolves,
                    on: !held.off(),
                })
            })
            .collect()
    }

    /// Each generator and the extension that brought it.
    pub(crate) fn generators(&self) -> impl Iterator<Item = (&GeneratorInfo, Option<&str>)> {
        self.generators
            .iter()
            .filter(|each| !each.off())
            .map(|each| (&each.info, each.extension.as_deref()))
    }

    /// The provider that serves the scheme of `uri`, which holds no password: a secret goes in the entry's credential.
    fn route(&self, uri: &str) -> Result<&SourceHeld, Refusal> {
        if matches!(guamo::Uri::parse(uri), Err(guamo::Error::Password)) {
            return Err(Refusal::new(
                RefusalKind::RefusedPlace,
                format!(
                    "{} holds a password: a secret goes in the entry's credential, not in the address",
                    shown(uri)
                ),
            ));
        }
        self.serving(uri)
    }

    /// The provider that serves the scheme of `uri`.
    fn serving(&self, uri: &str) -> Result<&SourceHeld, Refusal> {
        let scheme = guamo::scheme_of(uri)
            .map(str::to_ascii_lowercase)
            .unwrap_or_else(|| "file".to_owned());
        let serving = |held: &&SourceHeld| held.info.schemes.iter().any(|each| each.name == scheme);
        let Some(held) = self.sources.iter().find(serving) else {
            let offered: Vec<&str> = self
                .sources
                .iter()
                .flat_map(|held| held.info.schemes.iter().map(|each| each.name.as_str()))
                .collect();
            return Err(Refusal::new(
                RefusalKind::RefusedPlace,
                format!(
                    "no provider offers {scheme}:, which {} names; the schemes offered are {}",
                    shown(uri),
                    offered.join(", ")
                ),
            ));
        };
        if held.off() {
            return Err(Refusal::new(
                RefusalKind::RefusedPlace,
                format!(
                    "{scheme}: is served by {}, which [host.disabled] turns off",
                    held.info.id
                ),
            ));
        }
        Ok(held)
    }

    fn ask<T>(
        held: &SourceHeld,
        call: impl FnOnce(&dyn ContentSourceProvider) -> Result<T, ProviderError>,
    ) -> Result<T, Refusal> {
        held.with(call)
            .map_err(|why| Refusal::new(RefusalKind::BadReply, format!("{}: {why}", held.info.id)))?
            .map_err(|error| refusal_of(&held.info.id, &error))
    }

    fn target(uri: &str, person: bool) -> Target {
        if person {
            Target::own(uri)
        } else {
            Target::named(uri)
        }
    }

    /// What is at `uri`.
    ///
    /// # Errors
    ///
    /// Why nothing could be said: no provider for the scheme, or the place refused.
    pub(crate) fn stat(&self, uri: &str, person: bool) -> Result<Stat, Refusal> {
        let held = self.route(uri)?;
        Self::ask(held, |provider| {
            provider.stat(Self::target(uri, person), &crate::reach::host())
        })?
        .into_result()
    }

    /// The first page of what is under `uri`, at most `max_entries`.
    ///
    /// # Errors
    ///
    /// As [`stat`](Self::stat).
    pub(crate) fn list(
        &self,
        uri: &str,
        person: bool,
        max_entries: u32,
    ) -> Result<Listing, Refusal> {
        self.list_page(uri, person, max_entries, None)
    }

    /// One page of what is under `uri`, from the page `cursor` names (the first when none).
    ///
    /// # Errors
    ///
    /// As [`stat`](Self::stat).
    pub(crate) fn list_page(
        &self,
        uri: &str,
        person: bool,
        max_entries: u32,
        cursor: Option<String>,
    ) -> Result<Listing, Refusal> {
        self.list_pages(uri, person, max_entries, cursor, false)
    }

    /// As [`list_page`](Self::list_page); `recursive` asks for every file below the folder, which a provider that cannot answer
    /// may give as the folder's own entries alone.
    ///
    /// # Errors
    ///
    /// As [`stat`](Self::stat).
    pub(crate) fn list_pages(
        &self,
        uri: &str,
        person: bool,
        max_entries: u32,
        cursor: Option<String>,
        recursive: bool,
    ) -> Result<Listing, Refusal> {
        let held = self.route(uri)?;
        let mut request = ListRequest::of(Self::target(uri, person), max_entries);
        request.cursor = cursor;
        request.recursive = recursive;
        let mut listing = Self::ask(held, |provider| {
            provider.list(request, &crate::reach::host())
        })?
        .into_result()?;
        // A name that is not one path component is not an entry.
        listing
            .entries
            .retain(|entry| entry.path.split('/').all(canoa::content::is_component));
        Ok(listing)
    }

    /// The bytes of the file at `uri`, at most `max_bytes`.
    ///
    /// # Errors
    ///
    /// As [`stat`](Self::stat), or the file is longer than `max_bytes`.
    pub(crate) fn open_bytes(
        &self,
        uri: &str,
        person: bool,
        max_bytes: u64,
    ) -> Result<Vec<u8>, Refusal> {
        self.open_full(uri, person, max_bytes)
            .map(|(bytes, _)| bytes)
    }

    /// As [`open_bytes`](Self::open_bytes), with what the provider knew of the file; a document the cache holds that is still fresh
    /// is answered from it unless `refresh`, and what is read is kept. `from` says which.
    ///
    /// # Errors
    ///
    /// As [`open_bytes`](Self::open_bytes).
    pub(crate) fn read_cached(
        &self,
        uri: &str,
        person: bool,
        max_bytes: u64,
        refresh: bool,
    ) -> Result<Read, Refusal> {
        if !refresh
            && let Some(cache) = &self.cache
            && let Some(kept) = cache.get(uri)
            && kept.body.len() as u64 <= max_bytes
            && (kept.immutable
                || u128::from(cache::now_ms().saturating_sub(kept.fetched_ms))
                    < self.ttl.as_millis())
        {
            return Ok(Read {
                bytes: kept.body,
                from: "cache",
                stat: None,
            });
        }
        let (bytes, stat) = self.open_full(uri, person, max_bytes)?;
        if let Some(cache) = &self.cache {
            cache.put(uri, &bytes, stat.immutable);
        }
        Ok(Read {
            bytes,
            from: "fetched",
            stat: Some(stat),
        })
    }

    fn open_full(
        &self,
        uri: &str,
        person: bool,
        max_bytes: u64,
    ) -> Result<(Vec<u8>, Stat), Refusal> {
        let held = self.route(uri)?;
        let opened = Self::ask(held, |provider| {
            provider.open(
                OpenRequest::of(Self::target(uri, person), max_bytes),
                &crate::reach::host(),
            )
        })?
        .into_result()?;
        let stat = opened.stat;
        if let Some(inline) = opened.delivery.inline {
            return if inline.0.len() as u64 > max_bytes {
                Err(too_large(max_bytes, uri))
            } else {
                Ok((inline.0, stat))
            };
        }
        if let Some(locator) = opened.delivery.locator {
            let allowed = reachable(held, uri, &locator.url);
            return https::get_bytes(&self.built.fetching, &locator.url, allowed, max_bytes)
                .map(|bytes| (bytes, stat));
        }
        Err(Refusal::new(
            RefusalKind::BadReply,
            format!("{} gave no content for {}", held.info.id, shown(uri)),
        ))
    }

    /// How the file at `uri` reaches a reader that writes it to disk, which holds at most `max_bytes`: the bytes when they are
    /// short, the address the reader fetches with its own client, or a file the reader asks for a part at a time.
    ///
    /// # Errors
    ///
    /// As [`stat`](Self::stat).
    pub(crate) fn download(
        &self,
        uri: &str,
        person: bool,
        max_bytes: u64,
    ) -> Result<Download, Refusal> {
        // A download's address may carry the login its publisher asks for: whoever named it chose to.
        let held = self.serving(uri)?;
        let mut request = OpenRequest::of(Self::target(uri, person), max_bytes);
        request.max_inline = request.max_inline.min(DOWNLOAD_INLINE);
        let opened = Self::ask(held, |provider| {
            provider.open(request, &crate::reach::host())
        })?
        .into_result()?;
        let stat = opened.stat;
        let delivery = opened.delivery;
        let body = if let Some(inline) = delivery.inline {
            Body::Inline(inline.0)
        } else if let Some(locator) = delivery.locator {
            Body::Locator {
                places: held.info.endpoints.clone(),
                url: locator.url,
            }
        } else if stat.ranges && !delivery.not_modified {
            Body::Ranged
        } else {
            return Err(Refusal::new(
                RefusalKind::BadReply,
                format!("{} gave no content for {}", held.info.id, shown(uri)),
            ));
        };
        Ok(Download { stat, body })
    }

    /// At most `length` bytes of the file at `uri` from `start`, for a file that [`download`](Self::download) said is ranged.
    ///
    /// # Errors
    ///
    /// As [`stat`](Self::stat), or the provider answered with no bytes it was asked for.
    pub(crate) fn open_part(
        &self,
        uri: &str,
        person: bool,
        start: u64,
        length: u64,
    ) -> Result<Vec<u8>, Refusal> {
        let held = self.serving(uri)?;
        let mut request = OpenRequest::of(Self::target(uri, person), length);
        request.range = Some(canoa::content::ByteRange::of(start, length));
        let opened = Self::ask(held, |provider| {
            provider.open(request, &crate::reach::host())
        })?
        .into_result()?;
        match opened.delivery.inline {
            Some(inline) if inline.0.len() as u64 <= length => Ok(inline.0),
            Some(_) => Err(too_large(length, uri)),
            None => Err(Refusal::new(
                RefusalKind::BadReply,
                format!("{} gave no part of {}", held.info.id, shown(uri)),
            )),
        }
    }

    /// The text of the file at `uri`, at most `max_bytes`.
    ///
    /// # Errors
    ///
    /// As [`open_bytes`](Self::open_bytes), or the file is not UTF-8 text.
    pub(crate) fn open_text(
        &self,
        uri: &str,
        person: bool,
        max_bytes: u64,
    ) -> Result<String, Refusal> {
        String::from_utf8(self.open_bytes(uri, person, max_bytes)?)
            .map_err(|_| Refusal::new(RefusalKind::BadReply, format!("{} is not text", shown(uri))))
    }

    /// Reads blobs from a listing of the built-in Git provider at a fixed revision.
    /// Other providers are read one file at a time through their ordinary open method.
    pub(crate) fn listed_git_blobs(
        &self,
        uri: &str,
        trust: crate::control::Trust,
        ids: &[String],
        max_bytes: u64,
    ) -> Option<std::collections::BTreeMap<String, Vec<u8>>> {
        let held = self.route(uri).ok()?;
        if held.extension.is_some()
            || held.info.id != "git"
            || !matches!(held.backend, Backend::Native(_))
        {
            return None;
        }
        let source = tree::TreeSource::parse(uri).ok()?;
        let revision = source
            .reference
            .as_deref()
            .filter(|id| crate::profile::full_commit_id(id))?;
        let overlays = self.built.git_overlays.as_ref()?;
        let fetched = overlays
            .content_fetch(trust, &source.repo, Some(revision))
            .ok()?;
        overlays.content_blobs(&fetched, ids, max_bytes).ok()
    }

    /// Whether the provider of `uri`'s scheme turns a moving reference into a revision.
    pub(crate) fn resolves(&self, uri: &str) -> bool {
        guamo::scheme_of(uri).is_some_and(|scheme| {
            self.schemes()
                .iter()
                .any(|row| row.scheme.eq_ignore_ascii_case(scheme) && row.on && row.resolves)
        })
    }

    /// `uri` with its revision fixed.
    ///
    /// # Errors
    ///
    /// As [`stat`](Self::stat), or the scheme has no revisions.
    pub(crate) fn resolve(&self, uri: &str, person: bool) -> Result<Resolved, Refusal> {
        let held = self.route(uri)?;
        Self::ask(held, |provider| {
            provider.resolve(Self::target(uri, person), &crate::reach::host())
        })?
        .into_result()
    }

    /// What a provider that reads documents is handed: the registry, reaching `endpoints` and nothing else.
    pub(crate) fn host_for(&self, endpoints: &[String]) -> Object<dyn ContentHost> {
        let places = endpoints
            .iter()
            .map(|each| reading::Place::declared(each))
            .collect();
        ContentHost::into_object(reading::HostReach::new(self.clone(), places))
    }

    /// The catalog `id` makes from the source and endpoints named by the entry or generator.
    ///
    /// # Errors
    ///
    /// Why the generator gave no catalog.
    pub(crate) fn generate(
        &self,
        id: &str,
        request: GenerateRequest,
        endpoints: &[String],
    ) -> Result<String, String> {
        let held = self
            .generators
            .iter()
            .filter(|each| !each.off())
            .find(|each| each.info.id == id)
            .ok_or_else(|| {
                let offered: Vec<&str> = self
                    .generators()
                    .map(|(info, _)| info.id.as_str())
                    .collect();
                format!(
                    "this host has no catalog generator {id:?}; it offers {}",
                    offered.join(", ")
                )
            })?;
        if !held.info.serves(&request.kind) {
            return Err(format!(
                "the generator {id:?} does not serve the type {:?}",
                request.kind
            ));
        }
        match (held.info.source, request.source.as_deref()) {
            (canoa::content::SourceUse::Required, None) => {
                return Err(format!("the generator {id:?} reads a source: name it"));
            }
            (canoa::content::SourceUse::Absent, Some(_)) => {
                return Err(format!("the generator {id:?} reads no source"));
            }
            _ => {}
        }
        let mut places: Vec<reading::Place> = held
            .info
            .endpoints
            .iter()
            .chain(endpoints)
            .map(|each| reading::Place::declared(each))
            .collect();
        if let Some(source) = &request.source {
            places.push(reading::Place::written(source));
        }
        let host = ContentHost::into_object(reading::HostReach::new(self.clone(), places));
        held.with(|generator| {
            generator.generate(
                request,
                Reach(LocalSpawner::new()).into_object(),
                host,
                &crate::reach::host(),
            )
        })?
        .map_err(|error| error.to_string())
    }
}

fn native_source<P: ContentSourceProvider + 'static>(provider: P) -> SourceHeld {
    let info = provider
        .describe()
        .unwrap_or_else(|_| ContentInfo::new("native", "A built-in source"));
    SourceHeld {
        backend: Backend::Native(Arc::new(provider)),
        extension: None,
        info,
    }
}

#[cfg(test)]
#[path = "content/tests.rs"]
pub(crate) mod tests;
