//! `content/stat`, `content/list`, `content/read`, `content/resolve` and `content/cache`: the content registry asked directly, which is
//! what the Content page's Try box does. The person's grant to host things is what reads a URI, since a URI may be a file of this
//! computer or a repository fetched with their git settings.

use canoa::content::{EntryKind, Provenance, Refusal, RefusalKind, Stat};
use coqui_acp_api::guatiao::FromValue;
use serde::Serialize;
use serde_json::Value;

use super::params::{read, reply};
use super::{Control, NOT_FOUND, REFUSED, bad};

type Outcome = Result<Value, (i32, String)>;

/// The most a page of a listing holds unless the caller asks for less.
const PAGE: u32 = 200;
/// The most of a document `content/read` shows as text unless the caller asks for more.
const PREVIEW_BYTES: u64 = 64 * 1024;

/// What `content/stat`, `content/resolve` take: the place to ask about.
#[derive(FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct UriParams {
    /// The address or the path.
    uri: String,
}

/// What `content/list` takes.
#[derive(FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct ListParams {
    uri: String,
    /// Where the last page left off.
    cursor: Option<String>,
    /// The most entries a page holds.
    max_entries: Option<u64>,
}

/// What `content/read` takes.
#[derive(FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct ReadParams {
    uri: String,
    /// The most bytes of the document to show as text.
    max_bytes: Option<u64>,
    /// Reads past the cache.
    refresh: Option<bool>,
}

/// What `content/cache` takes.
#[derive(FromValue, Debug, Default)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct CacheParams {
    /// Forgets the cache before it answers.
    clear: Option<bool>,
}

/// A digest of a file and who vouches for it.
#[derive(Debug, Serialize)]
struct DigestRow {
    algorithm: String,
    value: String,
    provenance: &'static str,
}

/// What a provider knew of a file without reading it.
#[derive(Debug, Serialize)]
struct StatRow {
    kind: &'static str,
    size: Option<u64>,
    modified_ms: Option<i64>,
    etag: Option<String>,
    content_type: Option<String>,
    revision: Option<String>,
    immutable: bool,
    digests: Vec<DigestRow>,
}

/// `content/stat`.
#[derive(Debug, Serialize)]
struct Statted {
    stat: StatRow,
    badge: Option<String>,
}

/// One entry of `content/list`.
#[derive(Debug, Serialize)]
struct EntryRow {
    path: String,
    kind: &'static str,
    size: Option<u64>,
}

/// `content/list`.
#[derive(Debug, Serialize)]
struct Listed {
    entries: Vec<EntryRow>,
    next: Option<String>,
}

/// `content/read`.
#[derive(Debug, Serialize)]
struct Shown {
    text: String,
    bytes: usize,
    truncated: bool,
    from: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    stat: Option<StatRow>,
    /// Present with `stat`: null when the file's digests are not a publisher's.
    #[serde(skip_serializing_if = "Option::is_none")]
    badge: Option<Option<String>>,
}

/// `content/resolve`.
#[derive(Debug, Serialize)]
struct Resolved {
    uri: String,
    revision: String,
    immutable: bool,
}

/// `content/cache`.
#[derive(Debug, Serialize)]
struct CacheKept {
    entries: usize,
    bytes: u64,
    max_bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    cleared: Option<usize>,
}

fn kind_word(kind: EntryKind) -> &'static str {
    match kind {
        EntryKind::Dir => "dir",
        _ => "file",
    }
}

fn stat_row(stat: &Stat) -> StatRow {
    StatRow {
        kind: kind_word(stat.kind),
        size: stat.size,
        modified_ms: stat.modified_ms,
        etag: stat.etag.clone(),
        content_type: stat.content_type.clone(),
        revision: stat.revision.clone(),
        immutable: stat.immutable,
        digests: stat
            .digests
            .iter()
            .map(|digest| DigestRow {
                algorithm: digest.algorithm.clone(),
                value: digest.value.clone(),
                provenance: match digest.provenance {
                    Provenance::Published => "published",
                    _ => "derived",
                },
            })
            .collect(),
    }
}

/// What the Content page says a digest of a file is worth: the badge names the hash its publisher states, or says none is.
fn badge(stat: &Stat) -> Option<String> {
    stat.digests
        .iter()
        .find(|digest| digest.provenance == Provenance::Published)
        .map(|digest| match digest.algorithm.as_str() {
            "sha256" => "SHA-256".to_owned(),
            "sha512" => "SHA-512".to_owned(),
            "sha1" => "SHA-1".to_owned(),
            "md5" => "MD5".to_owned(),
            "git_blob" => "Git blob".to_owned(),
            other => other.to_ascii_uppercase(),
        })
}

fn refused(refusal: &Refusal) -> (i32, String) {
    let code = if refusal.kind == RefusalKind::NotFound {
        NOT_FOUND
    } else {
        REFUSED
    };
    (code, refusal.why.clone())
}

/// The address a request names, which is not blank.
fn uri_of(uri: &str) -> Result<&str, (i32, String)> {
    Some(uri)
        .filter(|uri| !uri.trim().is_empty())
        .ok_or_else(|| bad("uri is the address or the path to ask about"))
}

impl Control {
    /// `content/stat` `{"uri"}` -> `{"stat": {kind, size?, modified_ms?, etag?, content_type?, revision?, immutable, digests: [{algorithm,
    /// value, provenance}]}, "badge"}` where `badge` names the hash the publisher states (`SHA-256`, `Git blob`, ...) or is null.
    /// Needs `hosting`.
    pub(super) fn content_stat(&self, params: &Value) -> Outcome {
        let asked: UriParams = read("content/stat", params)?;
        let uri = uri_of(&asked.uri)?;
        let stat = self
            .content_sources()
            .content()
            .stat(uri, true)
            .map_err(|why| refused(&why))?;
        Ok(reply(&Statted {
            stat: stat_row(&stat),
            badge: badge(&stat),
        }))
    }

    /// `content/list` `{"uri", "cursor"?, "max_entries"?}` -> `{"entries": [{path, kind, size?}], "next"?}`. Needs `hosting`.
    pub(super) fn content_list(&self, params: &Value) -> Outcome {
        let asked: ListParams = read("content/list", params)?;
        let uri = uri_of(&asked.uri)?;
        let max = asked
            .max_entries
            .map_or(PAGE, |max| u32::try_from(max).unwrap_or(PAGE))
            .max(1);
        let listing = self
            .content_sources()
            .content()
            .list_page(uri, true, max, asked.cursor)
            .map_err(|why| refused(&why))?;
        Ok(reply(&Listed {
            entries: listing
                .entries
                .iter()
                .map(|entry| EntryRow {
                    path: entry.path.clone(),
                    kind: kind_word(entry.kind),
                    size: entry.stat.as_ref().and_then(|stat| stat.size),
                })
                .collect(),
            next: listing.next,
        }))
    }

    /// `content/read` `{"uri", "max_bytes"?, "refresh"?}` -> `{"text", "bytes", "truncated", "from": "cache" | "fetched", "stat"?,
    /// "badge"?}`: the file as text (lossy), at most `max_bytes` of it (64 KiB unless asked), read through the content cache
    /// unless `refresh`. Needs `hosting`.
    pub(super) fn content_read(&self, params: &Value) -> Outcome {
        let asked: ReadParams = read("content/read", params)?;
        let uri = uri_of(&asked.uri)?;
        let shown = asked.max_bytes.unwrap_or(PREVIEW_BYTES);
        let refresh = asked.refresh.unwrap_or(false);
        let sources = self.content_sources();
        let content = sources.content();
        let read = content
            .read_cached(uri, true, content.most_bytes(), refresh)
            .map_err(|why| refused(&why))?;
        let total = read.bytes.len();
        let cut = usize::try_from(shown).unwrap_or(usize::MAX).min(total);
        Ok(reply(&Shown {
            text: String::from_utf8_lossy(&read.bytes[..cut]).into_owned(),
            bytes: total,
            truncated: cut < total,
            from: read.from,
            stat: read.stat.as_ref().map(stat_row),
            badge: read.stat.as_ref().map(badge),
        }))
    }

    /// `content/resolve` `{"uri"}` -> `{"uri", "revision", "immutable"}`: a branch or tag made a commit. Needs `hosting`.
    pub(super) fn content_resolve(&self, params: &Value) -> Outcome {
        let asked: UriParams = read("content/resolve", params)?;
        let uri = uri_of(&asked.uri)?;
        let resolved = self
            .content_sources()
            .content()
            .resolve(uri, true)
            .map_err(|why| refused(&why))?;
        Ok(reply(&Resolved {
            uri: resolved.uri,
            revision: resolved.revision,
            immutable: resolved.immutable,
        }))
    }

    /// `content/cache` `{"clear"?}` -> `{"entries", "bytes", "max_bytes", "cleared"?}`: what the content cache keeps; `clear: true`
    /// forgets it all first. Needs `hosting`.
    pub(super) fn content_cache(&self, params: &Value) -> Outcome {
        let sources = self.content_sources();
        let content = sources.content();
        let asked: CacheParams = read("content/cache", params)?;
        let cleared = asked.clear.unwrap_or(false).then(|| content.clear_cache());
        let (entries, bytes, max_bytes) = content.cache_stats().unwrap_or((0, 0, 0));
        Ok(reply(&CacheKept {
            entries,
            bytes,
            max_bytes,
            cleared,
        }))
    }
}
