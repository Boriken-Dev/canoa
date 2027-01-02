//! [`LocalTools`]: the host's [`InstallTools`], on this machine. A store never opens a connection or writes a file by
//! itself; it asks for each here, and each is checked on the way: the place of every URI and redirect, the digest of every
//! download as it is written, and every path of an archive before a byte of it is.
//!
//! A file is named by a URI and obtained through the content registry, so a scheme an extension registers serves a download as it
//! serves a catalog: the provider of the scheme says where the bytes are (inline, at an address the host fetches with its own
//! client, or a part at a time) and this writes and checks them.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "files, paths and sockets are std's"
)]

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt;
use core::time::Duration;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use batey_net::network::Network;
use canoa::content::{Provenance, Refusal, RefusalKind, Stat};
use canoa::store::{
    Check, FetchRequest, Fetched, FindRequest, Found, InstallTools, UnpackRequest, Unpacked,
};
use coqui_acp_api::guatiao::Status;
use coqui_acp_api::guatiao::library::ProviderError;
use md5::Md5;
use sha2::{Digest, Sha256, Sha512};

use crate::content::{Body, Content};
use crate::store::sources::Fetching;

/// Limits a host puts on what a store fetches and unpacks. Each has a default and no floor.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct ToolsLimits {
    /// How many redirects one fetch follows.
    pub redirects: u32,
    /// How long a download waits for the publisher's answer.
    pub response_timeout: Duration,
    /// How long a download waits for a connection.
    pub connect_timeout: Duration,
    /// How long a lookup (a release list, a checksum file, a model catalog) waits for a connection: what is only read is not
    /// waited on as long as what is downloaded.
    pub lookup_connect: Duration,
    /// How long a lookup waits for the publisher's answer.
    pub lookup_response: Duration,
    /// Whether this request is a lookup. [`LocalTools`] sets it for the documents a store reads, and a transport that keeps what a
    /// publisher said (its `ETag`) asks the publisher whether it changed instead of reading it again.
    pub lookup: bool,
    /// How long a body may take, whole.
    pub body_timeout: Duration,
    /// The most files an unpack writes unless the request asks for less.
    pub unpack_files: u64,
    /// The most bytes an unpack writes unless the request asks for less.
    pub unpack_bytes: u64,
}

impl Default for ToolsLimits {
    fn default() -> Self {
        Self {
            redirects: 5,
            response_timeout: Duration::from_secs(60),
            connect_timeout: Duration::from_secs(60),
            lookup_connect: Duration::from_secs(10),
            lookup_response: Duration::from_secs(15),
            lookup: false,
            body_timeout: Duration::from_secs(30 * 60),
            unpack_files: 100_000,
            unpack_bytes: 4 << 30,
        }
    }
}

/// One answer to a request, from a [`Transport`].
#[non_exhaustive]
pub struct Reply {
    /// The HTTP status.
    pub status: u16,
    /// The `Location` header of a redirect.
    pub location: Option<String>,
    /// The body.
    pub body: Box<dyn Read + Send>,
}

impl fmt::Debug for Reply {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Reply")
            .field("status", &self.status)
            .finish_non_exhaustive()
    }
}

/// Fetches one URL, without following a redirect: [`LocalTools`] follows each hop itself, so it can check its origin.
pub trait Transport: Send + Sync + fmt::Debug {
    /// Asks for `url`.
    ///
    /// # Errors
    ///
    /// The reason the request did not get an answer.
    fn get(&self, url: &str, limits: &ToolsLimits) -> Result<Reply, String>;

    /// POST a JSON query to `url`, without following any redirect.
    ///
    /// # Errors
    /// The transport does not support POST or the request did not get an answer.
    fn post_json(&self, _url: &str, _body: &str, _limits: &ToolsLimits) -> Result<Reply, String> {
        Err("this transport cannot POST JSON".to_owned())
    }

    /// Asks for `url` from byte `start` on, and says which byte the body starts at: `start` when the publisher honoured the
    /// range, 0 when it answered with the whole file. A transport that cannot ask for a range answers with the whole file.
    ///
    /// # Errors
    ///
    /// The reason the request did not get an answer.
    fn get_from(
        &self,
        url: &str,
        limits: &ToolsLimits,
        start: u64,
    ) -> Result<(Reply, u64), String> {
        let _ = start;
        self.get(url, limits).map(|reply| (reply, 0))
    }

    /// Asks for the first byte of `url` alone, to say whether the place answers. A transport that cannot ask for a range asks
    /// for the whole, whose body the caller does not read.
    ///
    /// # Errors
    ///
    /// The reason the request did not get an answer.
    fn first_byte(&self, url: &str, limits: &ToolsLimits) -> Result<Reply, String> {
        self.get(url, limits)
    }

    /// Keeps what lookups learn (an `ETag` and the document it was for) in `dir`, for a transport that asks the publisher whether a
    /// document changed. Others keep nothing.
    fn keep_in(&self, _dir: &Path) {}
}

/// The most a lookup's answer is kept at, with the `ETag` that says which it was.
const KEPT_BYTES: usize = 8 << 20;

/// What a publisher said to a lookup, and which version of it that was.
#[derive(Debug, Clone)]
struct Kept {
    etag: String,
    body: Vec<u8>,
}

#[derive(Debug, Default)]
struct Shared {
    /// The one client every request goes through, with the network it was made for: its connections are reused.
    agent: Mutex<Option<(Arc<Network>, ureq::Agent)>>,
    kept: Mutex<BTreeMap<String, Kept>>,
    /// Where what is kept is also written, so a run that starts later asks whether it changed too.
    dir: std::sync::OnceLock<PathBuf>,
}

impl Shared {
    fn file(&self, url: &str) -> Option<PathBuf> {
        let name = data_encoding::HEXLOWER.encode(&Sha256::digest(url.as_bytes()));
        Some(self.dir.get()?.join(format!("{}.http", &name[..32])))
    }

    fn held(&self, url: &str) -> Option<Kept> {
        if let Some(kept) = self.kept.lock().ok()?.get(url) {
            return Some(kept.clone());
        }
        // The file is the ETag, a line, then the url's line, then the body.
        let bytes = fs::read(self.file(url)?).ok()?;
        let (etag, rest) = split_line(&bytes)?;
        let (named, body) = split_line(rest)?;
        if named != url.as_bytes() {
            return None;
        }
        let kept = Kept {
            etag: String::from_utf8(etag.to_vec()).ok()?,
            body: body.to_vec(),
        };
        self.kept.lock().ok()?.insert(url.to_owned(), kept.clone());
        Some(kept)
    }

    fn keep(&self, url: &str, kept: Kept) {
        if let Some(file) = self.file(url) {
            let mut bytes = Vec::with_capacity(kept.body.len() + url.len() + kept.etag.len() + 2);
            bytes.extend_from_slice(kept.etag.as_bytes());
            bytes.push(b'\n');
            bytes.extend_from_slice(url.as_bytes());
            bytes.push(b'\n');
            bytes.extend_from_slice(&kept.body);
            if let Some(folder) = file.parent() {
                let _ = fs::create_dir_all(folder);
            }
            let _ = crate::replace::write_file_in_folder(&file, &bytes, crate::replace::SHARED);
        }
        if let Ok(mut all) = self.kept.lock() {
            all.insert(url.to_owned(), kept);
        }
    }
}

fn split_line(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let at = bytes.iter().position(|byte| *byte == b'\n')?;
    Some((&bytes[..at], &bytes[at + 1..]))
}

/// [`Transport`] over HTTPS with `ureq`, through [`Network`]: the system's proxy and its login, the operating system's certificate
/// verifier and the client certificate of its keystores, unless `[host.network]` says otherwise.
///
/// One client serves every request, so its connections to a publisher are reused and the certificate verifier starts once. A
/// lookup that the publisher gave an `ETag` for is asked again with `If-None-Match`, and a `304` answers with what was kept.
#[derive(Debug, Default, Clone)]
pub struct HttpTransport {
    network: Option<Arc<Network>>,
    shared: Arc<Shared>,
}

impl HttpTransport {
    /// Sends through `network` instead of the process's.
    #[must_use]
    pub fn on(network: Arc<Network>) -> Self {
        Self {
            network: Some(network),
            shared: Arc::default(),
        }
    }

    /// The client for `network`: the one made before while it is the same network.
    fn agent(&self, network: &Arc<Network>) -> Result<ureq::Agent, String> {
        let mut held = self
            .shared
            .agent
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((made_for, agent)) = held.as_ref()
            && Arc::ptr_eq(made_for, network)
        {
            return Ok(agent.clone());
        }
        // Timeouts are each request's own; a redirect is for the caller to check, and an error status is its answer.
        let config = ureq::Agent::config_builder()
            .max_redirects(0)
            .http_status_as_error(false)
            .build();
        let agent = network.agent(config).map_err(|error| error.to_string())?;
        *held = Some((Arc::clone(network), agent.clone()));
        Ok(agent)
    }
}

impl Transport for HttpTransport {
    fn get(&self, url: &str, limits: &ToolsLimits) -> Result<Reply, String> {
        self.request(url, limits, 0, &mut 0)
    }

    fn post_json(&self, url: &str, body: &str, limits: &ToolsLimits) -> Result<Reply, String> {
        let network = self.network.clone().unwrap_or_else(canoa::network::current);
        let agent = self.agent(&network)?;
        let response = agent
            .post(url)
            .config()
            .timeout_connect(Some(limits.lookup_connect))
            .timeout_recv_response(Some(limits.lookup_response))
            .timeout_recv_body(Some(limits.lookup_response))
            .build()
            .header("Content-Type", "application/json")
            .header("Accept", "application/json")
            .send(body)
            .map_err(|error| error.to_string())?;
        Ok(Reply {
            status: response.status().as_u16(),
            location: None,
            body: Box::new(response.into_body().into_reader()),
        })
    }

    fn get_from(
        &self,
        url: &str,
        limits: &ToolsLimits,
        start: u64,
    ) -> Result<(Reply, u64), String> {
        let mut from = 0;
        let reply = self.request(url, limits, start, &mut from)?;
        Ok((reply, from))
    }

    fn first_byte(&self, url: &str, limits: &ToolsLimits) -> Result<Reply, String> {
        let network = self.network.clone().unwrap_or_else(canoa::network::current);
        let agent = self.agent(&network)?;
        let response = agent
            .get(url)
            .config()
            .timeout_connect(Some(limits.connect_timeout))
            .timeout_recv_response(Some(limits.response_timeout))
            .build()
            .header("Range", "bytes=0-0")
            .call()
            .map_err(|error| error.to_string())?;
        let status = response.status().as_u16();
        let location = response
            .headers()
            .get("location")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        Ok(Reply {
            // A part of the file, or a file with no bytes to give a part of: the place has it.
            status: if status == 206 || status == 416 {
                200
            } else {
                status
            },
            location,
            body: Box::new(io::empty()),
        })
    }

    fn keep_in(&self, dir: &Path) {
        let _ = self.shared.dir.set(dir.to_path_buf());
    }
}

impl HttpTransport {
    /// One request for `url`, from byte `start` when it is not 0; `from` is the byte the body starts at.
    fn request(
        &self,
        url: &str,
        limits: &ToolsLimits,
        start: u64,
        from: &mut u64,
    ) -> Result<Reply, String> {
        let network = self.network.clone().unwrap_or_else(canoa::network::current);
        let agent = self.agent(&network)?;
        let (connect, response) = if limits.lookup {
            (limits.lookup_connect, limits.lookup_response)
        } else {
            (limits.connect_timeout, limits.response_timeout)
        };
        let mut request = agent
            .get(url)
            .config()
            .timeout_connect(Some(connect))
            .timeout_recv_response(Some(response))
            .timeout_recv_body(Some(limits.body_timeout))
            .build();
        let kept = if limits.lookup {
            self.shared.held(url)
        } else {
            None
        };
        if let Some(kept) = &kept {
            request = request.header("If-None-Match", &kept.etag);
        }
        if start > 0 && !limits.lookup {
            request = request.header("Range", &format!("bytes={start}-"));
        }
        let response = request.call().map_err(|error| error.to_string())?;
        let mut status = response.status().as_u16();
        if status == 206 {
            // `Content-Range: bytes START-END/TOTAL`: the body starts where the publisher says, which is what was asked for or the
            // caller starts over.
            *from = response
                .headers()
                .get("content-range")
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.strip_prefix("bytes "))
                .and_then(|value| value.split(['-', '/']).next())
                .and_then(|first| first.trim().parse().ok())
                .unwrap_or(0);
            status = 200;
        }
        if status == 304
            && let Some(kept) = kept
        {
            return Ok(Reply {
                status: 200,
                location: None,
                body: Box::new(io::Cursor::new(kept.body)),
            });
        }
        let location = response
            .headers()
            .get("location")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let etag = response
            .headers()
            .get("etag")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let mut body = response.into_body().into_reader();
        if limits.lookup
            && status == 200
            && let Some(etag) = etag
        {
            let mut read = Vec::new();
            (&mut body)
                .take(KEPT_BYTES as u64 + 1)
                .read_to_end(&mut read)
                .map_err(|error| error.to_string())?;
            if read.len() > KEPT_BYTES {
                return Ok(Reply {
                    status,
                    location,
                    body: Box::new(io::Cursor::new(read).chain(body)),
                });
            }
            self.shared.keep(
                url,
                Kept {
                    etag,
                    body: read.clone(),
                },
            );
            return Ok(Reply {
                status,
                location,
                body: Box::new(io::Cursor::new(read)),
            });
        }
        Ok(Reply {
            status,
            location,
            body: Box::new(body),
        })
    }
}

/// How `find` and `~` read the environment of the program the store is for, which is not always this process's.
#[derive(Debug, Clone, Default)]
pub struct Lookup {
    /// The `PATH` to search; only its absolute entries are read.
    pub path: OsString,
    /// What `~` means.
    pub home: Option<PathBuf>,
    /// The variables `%NAME%` and `$NAME` open a directory with.
    pub variables: BTreeMap<String, String>,
}

impl Lookup {
    /// This process's own `PATH`, home and variables.
    #[must_use]
    pub fn process() -> Self {
        crate::isolated();
        Self {
            path: std::env::var_os("PATH").unwrap_or_default(),
            home: std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
                .map(PathBuf::from),
            variables: std::env::vars().collect(),
        }
    }
}

/// A file a fetch wrote: where from, where to and its SHA-256.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct FetchRecord {
    /// The URI.
    pub uri: String,
    /// The path inside the granted folder.
    pub path: String,
    /// Its SHA-256.
    pub sha256: String,
}

/// The host's [`InstallTools`] on this machine.
#[must_use]
pub struct LocalTools {
    fetched: Arc<Mutex<Vec<FetchRecord>>>,
    urls: Arc<Mutex<Vec<String>>>,
    transport: Arc<dyn Transport>,
    endpoints: Vec<String>,
    granted: Option<PathBuf>,
    lookup: Lookup,
    limits: ToolsLimits,
    loopback_http: bool,
    allow_unverified: bool,
    policy: Arc<canoa::policy::Policy>,
    anywhere: bool,
    cancel: Arc<AtomicBool>,
    deadline: Option<std::time::Instant>,
    releases: Option<ReleasesReader>,
    /// The registry a URI is obtained through; the schemes the host ships, over this transport, when none is given.
    content: Option<Content>,
    /// Where a download that did not finish is kept, to go on from its last byte; none keeps nothing.
    resume: Option<PathBuf>,
}

/// What reads and merges the releases catalogs of one program's scope: the text of a `canoa.releases/1` document, or why none.
pub type ReleasesReader = Arc<dyn Fn() -> Result<String, String> + Send + Sync>;

impl fmt::Debug for LocalTools {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LocalTools")
            .field("endpoints", &self.endpoints)
            .field("granted", &self.granted)
            .finish_non_exhaustive()
    }
}

impl LocalTools {
    /// Tools that fetch from `endpoints` (origins such as `https://downloads.example`) over `transport`.
    pub fn new(transport: Arc<dyn Transport>, endpoints: Vec<String>) -> Self {
        Self {
            fetched: Arc::new(Mutex::new(Vec::new())),
            urls: Arc::new(Mutex::new(Vec::new())),
            transport,
            endpoints,
            granted: None,
            lookup: Lookup::process(),
            limits: ToolsLimits::default(),
            loopback_http: false,
            allow_unverified: false,
            policy: Arc::new(canoa::policy::Policy::shipped()),
            anywhere: false,
            cancel: Arc::new(AtomicBool::new(false)),
            deadline: None,
            releases: None,
            content: None,
            resume: None,
        }
    }

    /// These tools keeping a download that was cut off (a cancel, a crash, a dropped connection) in `dir`, with the URI, the digest
    /// and the size it was started for, so the next try for the same file goes on from its last byte. A source whose digest or size
    /// is not the recorded one is started over.
    pub fn resume_in(mut self, dir: impl Into<PathBuf>) -> Self {
        self.resume = Some(dir.into());
        self
    }

    /// These tools obtaining every URI through `content`, which holds the schemes the host and its extensions register.
    pub(crate) fn through(mut self, content: Content) -> Self {
        self.content = Some(content);
        self
    }

    /// The registry a URI is obtained through.
    fn content(&self) -> Content {
        self.content.clone().unwrap_or_else(|| {
            Content::built_in(
                Fetching::over(Arc::clone(&self.transport), self.limits.clone()),
                None,
            )
        })
    }

    /// These tools answering `releases` with what `reader` makes of the program's catalogs.
    pub fn releases_from(mut self, reader: Option<ReleasesReader>) -> Self {
        self.releases = reader;
        self
    }

    /// Makes every call answer `GUATIAO_ERR_GONE` with `install timed out` once `deadline` has passed.
    pub const fn deadline(mut self, deadline: std::time::Instant) -> Self {
        self.deadline = Some(deadline);
        self
    }

    /// Every file fetched so far, kept by a handle that outlives the tools.
    #[must_use]
    pub fn fetch_log(&self) -> Arc<Mutex<Vec<FetchRecord>>> {
        Arc::clone(&self.fetched)
    }

    /// Every URL asked for so far, redirects included, kept by a handle that outlives the tools.
    #[must_use]
    pub fn url_log(&self) -> Arc<Mutex<Vec<String>>> {
        Arc::clone(&self.urls)
    }

    /// The folder `fetch` and `unpack` may write in, which must exist.
    pub fn granted(mut self, dir: impl Into<PathBuf>) -> Self {
        self.granted = Some(dir.into());
        self
    }

    /// What `find` reads instead of this process's environment.
    pub fn lookup(mut self, lookup: Lookup) -> Self {
        self.lookup = lookup;
        self
    }

    /// The limits.
    pub fn limits(mut self, limits: ToolsLimits) -> Self {
        self.limits = limits;
        self
    }

    /// Makes every request wait at most `wait` to connect and for an answer.
    pub(crate) const fn quick(mut self, wait: std::time::Duration) -> Self {
        self.limits.connect_timeout = wait;
        self.limits.response_timeout = wait;
        self.limits.lookup_connect = wait;
        self.limits.lookup_response = wait;
        self
    }

    /// Lets `http` reach a loopback address. A test's setting: a download over it is never safe.
    pub const fn loopback_http(mut self, allowed: bool) -> Self {
        self.loopback_http = allowed;
        self
    }

    /// Lets `fetch` take a download nothing checks (`Check::Unverified`) without asking the policy: for the host's own catalog documents
    /// and the model files whose row says they are not verified. Off by default, when `store.download_checked` of the policy decides.
    pub const fn allow_unverified(mut self, allowed: bool) -> Self {
        self.allow_unverified = allowed;
        self
    }

    /// The policy that judges a download nothing checks when [`allow_unverified`](Self::allow_unverified) has not let it through.
    pub fn policy(mut self, policy: Arc<canoa::policy::Policy>) -> Self {
        self.policy = policy;
        self
    }

    /// Lets a fetch reach any origin, `http` as well as `https`, redirects included, not only the endpoints. For a download whose digest the person's
    /// confirmed plan names: what is fetched is checked against it, so the server that sends it is not trusted.
    pub const fn anywhere(mut self, allowed: bool) -> Self {
        self.anywhere = allowed;
        self
    }

    /// A flag that, once set, makes every call answer `GUATIAO_ERR_GONE`.
    pub fn cancelled_by(mut self, cancel: Arc<AtomicBool>) -> Self {
        self.cancel = cancel;
        self
    }

    /// The bytes of the document at `url`, as a lookup (a publisher's `ETag` may answer it): `GUATIAO_ERR_BAD_VALUE` for one over
    /// `max_bytes`.
    pub fn fetch_bytes(&self, url: &str, max_bytes: u64) -> Result<Vec<u8>, ProviderError> {
        let reply = self.open_with(url, true)?;
        Self::read_document(reply, max_bytes)
    }

    pub(crate) fn post_json(
        &self,
        url: &str,
        body: &str,
        max_bytes: u64,
    ) -> Result<String, ProviderError> {
        self.allowed(url, &[])?;
        self.gone()?;
        let reply = self
            .transport
            .post_json(url, body, &self.limits)
            .map_err(|why| refused(Status::GUATIAO_ERR_INTERNAL, &why))?;
        if !(200..300).contains(&reply.status) {
            return Err(refused(
                Status::GUATIAO_ERR_INTERNAL,
                &format!("the catalog answered {}", reply.status),
            ));
        }
        let bytes = Self::read_document(reply, max_bytes)?;
        let text = String::from_utf8(bytes)
            .map_err(|_| refused(Status::GUATIAO_ERR_BAD_VALUE, "the catalog is not UTF-8"))?;
        serde_json::from_str::<serde_json::Value>(&text)
            .map_err(|_| refused(Status::GUATIAO_ERR_BAD_VALUE, "the catalog is not JSON"))?;
        Ok(text)
    }

    fn read_document(reply: Reply, max_bytes: u64) -> Result<Vec<u8>, ProviderError> {
        let mut body = Vec::new();
        reply
            .body
            .take(max_bytes.saturating_add(1))
            .read_to_end(&mut body)
            .map_err(|e| {
                refused(
                    Status::GUATIAO_ERR_INTERNAL,
                    &format!("download failed: {e}"),
                )
            })?;
        if body.len() as u64 > max_bytes {
            return Err(refused(
                Status::GUATIAO_ERR_BAD_VALUE,
                "the document is larger than the limit",
            ));
        }
        Ok(body)
    }

    /// One try at `request`: from the last byte of a part kept for it, when there is one, else from the first.
    fn fetch_once(&self, request: &FetchRequest, target: &Path) -> Result<Fetched, Attempt> {
        let (content, stat, body) = self.delivery(&request.uri, request.max_bytes)?;
        let check = check_of(&request.check, &stat);
        if matches!(check, Check::Unverified { .. }) && !self.allow_unverified {
            let said = self.policy.judge(
                canoa::policy::Fact::DownloadChecked,
                false,
                "a download that nothing checks: the plan names no digest for it",
            );
            match said {
                canoa::policy::Verdict::Refused(why) => {
                    return Err(refused(Status::GUATIAO_ERR_BAD_VALUE, &why).into());
                }
                canoa::policy::Verdict::Reported(note) => tracing::info!("non-default: {note}"),
                _ => {}
            }
        }
        // A file nothing checks cannot be told from a spliced one, so only a checked file is kept to go on.
        let staged = match (&self.resume, matches!(check, Check::Unverified { .. })) {
            (Some(dir), false) => Some(Staged::open(dir, request, &check)?),
            _ => None,
        };
        let asked = staged.as_ref().map_or(0, |staged| staged.len);
        let (mut reader, from) =
            self.read_body(content, &request.uri, &stat, body, false, asked)?;
        if from != asked && from != 0 {
            Staged::discard(
                staged.as_ref(),
                &staged
                    .as_ref()
                    .map_or_else(PathBuf::new, |s| s.part.clone()),
            );
            return Err(refused(
                Status::GUATIAO_ERR_INTERNAL,
                "download failed: the publisher answered with a range that was not asked for",
            )
            .into());
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| io_error(&e))?;
        }
        let mut hashes = Hashes::for_check(&check);
        let (path, mut file) = if let Some(staged) = &staged {
            let mut file = if from > 0 {
                // The publisher honoured the range: the kept part is the start of the file, and its bytes are hashed first.
                let mut kept = File::open(&staged.part).map_err(|e| io_error(&e))?;
                let mut buffer = vec![0u8; 64 * 1024];
                let mut left = from;
                while left > 0 {
                    let want =
                        usize::try_from(left.min(buffer.len() as u64)).unwrap_or(buffer.len());
                    kept.read_exact(&mut buffer[..want])
                        .map_err(|e| io_error(&e))?;
                    hashes.update(&buffer[..want]);
                    left -= want as u64;
                }
                OpenOptions::new()
                    .write(true)
                    .open(&staged.part)
                    .map_err(|e| io_error(&e))?
            } else {
                File::create(&staged.part).map_err(|e| io_error(&e))?
            };
            if from > 0 {
                use std::io::Seek as _;
                file.set_len(from).map_err(|e| io_error(&e))?;
                file.seek(io::SeekFrom::Start(from))
                    .map_err(|e| io_error(&e))?;
            }
            fs::write(&staged.record, &staged.text).map_err(|e| io_error(&e))?;
            (staged.part.clone(), file)
        } else {
            let file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(target)
                .map_err(|e| io_error(&e))?;
            (target.to_path_buf(), file)
        };
        let mut written: u64 = from;
        let mut buffer = vec![0u8; 64 * 1024];
        // Whether the file is kept when this ends badly: a cut-off body is, a body that is too long is not.
        let mut keep = staged.is_some();
        let outcome: Result<(), ProviderError> = loop {
            if let Err(error) = self.gone() {
                break Err(error);
            }
            let count = match reader.read(&mut buffer) {
                Ok(0) => break Ok(()),
                Ok(count) => count,
                Err(error) => {
                    break Err(refused(
                        Status::GUATIAO_ERR_INTERNAL,
                        &format!("download failed: {error}"),
                    ));
                }
            };
            written += count as u64;
            if written > request.max_bytes {
                keep = false;
                break Err(refused(
                    Status::GUATIAO_ERR_BAD_VALUE,
                    "the download is larger than the limit",
                ));
            }
            hashes.update(&buffer[..count]);
            if let Err(error) = file.write_all(&buffer[..count]) {
                break Err(io_error(&error));
            }
        };
        drop(file);
        if let Err(error) = outcome {
            if !keep {
                Staged::discard(staged.as_ref(), &path);
            }
            return Err(error.into());
        }
        let (sha256, mut matches) = hashes.finish(&check);
        if let Check::GitBlob { value } = &check {
            matches = git_blob_of(&path, written).is_ok_and(|id| id.eq_ignore_ascii_case(value));
        }
        if !matches {
            Staged::discard(staged.as_ref(), &path);
            return Err(Attempt {
                error: refused(
                    Status::GUATIAO_ERR_BAD_VALUE,
                    &format!("checksum mismatch: {}", request.uri),
                ),
                spliced: from > 0,
            });
        }
        if let Some(staged) = &staged {
            staged.finish(target)?;
        }
        if request.executable {
            make_executable(target).map_err(|e| io_error(&e))?;
        }
        if let Ok(mut fetched) = self.fetched.lock() {
            fetched.push(FetchRecord {
                uri: request.uri.clone(),
                path: request.path.clone(),
                sha256: sha256.clone(),
            });
        }
        Ok(Fetched::new(written, sha256))
    }

    fn gone(&self) -> Result<(), ProviderError> {
        if self.cancel.load(Ordering::SeqCst) {
            return Err(refused(Status::GUATIAO_ERR_GONE, "install cancelled"));
        }
        if self
            .deadline
            .is_some_and(|d| std::time::Instant::now() >= d)
        {
            return Err(refused(Status::GUATIAO_ERR_GONE, "install timed out"));
        }
        Ok(())
    }

    fn within_granted(&self, relative: &str) -> Result<PathBuf, ProviderError> {
        let root = self.granted.as_ref().ok_or_else(|| {
            refused(
                Status::GUATIAO_ERR_UNSUPPORTED,
                "this host granted no folder",
            )
        })?;
        Ok(root.join(relative_path(relative)?))
    }

    /// Opens `url`, following redirects while each hop stays in an endpoint. A `lookup` is a document a store reads, which waits less
    /// and may be answered from what was kept.
    fn open_with(&self, url: &str, lookup: bool) -> Result<Reply, ProviderError> {
        self.open_among(url, lookup, &[], 0).map(|(reply, _)| reply)
    }

    /// As [`open_with`](Self::open_with), each hop also allowed at one of `places`, which the provider that named the address says it
    /// leads to.
    fn open_among(
        &self,
        url: &str,
        lookup: bool,
        places: &[String],
        start: u64,
    ) -> Result<(Reply, u64), ProviderError> {
        self.follow(url, lookup, places, |url, limits| {
            if start > 0 {
                self.transport.get_from(url, limits, start)
            } else {
                self.transport.get(url, limits).map(|reply| (reply, 0))
            }
        })
    }

    /// Asks for the first byte of what `uri` names, by the route and the rules of a fetch of it, and reads no more.
    ///
    /// # Errors
    ///
    /// Why the place did not give it.
    pub(crate) fn first_byte(&self, uri: &str) -> Result<(), ProviderError> {
        let (_, _, body) = self.delivery(uri, u64::MAX)?;
        if let Body::Locator { url, places } = body {
            self.follow(&url, false, &places, |url, limits| {
                self.transport
                    .first_byte(url, limits)
                    .map(|reply| (reply, 0))
            })?;
        }
        Ok(())
    }

    /// Asks `ask` for `url` and then for wherever it redirects to, each hop held to the places a fetch may reach.
    fn follow(
        &self,
        url: &str,
        lookup: bool,
        places: &[String],
        ask: impl Fn(&str, &ToolsLimits) -> Result<(Reply, u64), String>,
    ) -> Result<(Reply, u64), ProviderError> {
        let mut limits = self.limits.clone();
        limits.lookup = lookup;
        let mut current = url.to_owned();
        for _ in 0..=self.limits.redirects {
            self.gone()?;
            self.allowed(&current, places)?;
            if let Ok(mut urls) = self.urls.lock() {
                urls.push(current.clone());
            }
            let (reply, from) = ask(&current, &limits).map_err(|why| {
                refused(
                    Status::GUATIAO_ERR_INTERNAL,
                    &format!("download failed: {why}"),
                )
            })?;
            match reply.status {
                200 => return Ok((reply, from)),
                301 | 302 | 303 | 307 | 308 => {
                    let next = reply.location.ok_or_else(|| {
                        refused(Status::GUATIAO_ERR_INTERNAL, "a redirect with no location")
                    })?;
                    current = join_url(&current, &next);
                }
                other => {
                    return Err(refused(
                        Status::GUATIAO_ERR_INTERNAL,
                        &format!("download failed: the server answered {other}"),
                    ));
                }
            }
        }
        Err(refused(Status::GUATIAO_ERR_INTERNAL, "too many redirects"))
    }

    fn allowed(&self, url: &str, places: &[String]) -> Result<(), ProviderError> {
        // Where any origin is allowed, user information is the person's own credentials for it: the origin is its host.
        let parsed = if self.anywhere {
            split_origin_any(url)
        } else {
            split_origin(url)
        };
        let (scheme, host_port) = parsed
            .ok_or_else(|| refused(Status::GUATIAO_ERR_BAD_VALUE, "a URL this host cannot read"))?;
        let origin = format!("{scheme}://{host_port}");
        let host = host_of(&host_port);
        let loopback = matches!(host.as_str(), "localhost" | "127.0.0.1" | "[::1]");
        if scheme != "https"
            && !(scheme == "http" && ((self.loopback_http && loopback) || self.anywhere))
        {
            return Err(refused(
                Status::GUATIAO_ERR_BAD_VALUE,
                "only https is fetched",
            ));
        }
        if has_dot_segment(url) {
            return Err(refused(
                Status::GUATIAO_ERR_BAD_VALUE,
                &format!(
                    "{origin} is not one of the store's endpoints: the path has a dot segment"
                ),
            ));
        }
        if !self.anywhere
            && !self
                .endpoints
                .iter()
                .chain(places)
                .any(|endpoint| endpoint_reaches(endpoint, url, &origin))
        {
            return Err(self.outside(&origin));
        }
        Ok(())
    }

    /// The refusal of an address that is none of the places this download may come from, which names them.
    fn outside(&self, place: &str) -> ProviderError {
        let listed = if self.endpoints.is_empty() {
            String::from(", and it names none")
        } else {
            format!("; the places are {}", self.endpoints.join(", "))
        };
        refused(
            Status::GUATIAO_ERR_BAD_VALUE,
            &format!("{place} is not one of the store's endpoints{listed}"),
        )
    }

    /// Whether the file named by `uri` is at a place this download may come from. An `https` address has the rules of a fetch (only
    /// `https`, no dot segment, an endpoint); a URI of another scheme must be in an endpoint as well, as a prefix.
    fn reaches(&self, uri: &str) -> Result<(), ProviderError> {
        if guamo::scheme_of(uri).is_some_and(|scheme| {
            scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http")
        }) {
            return self.allowed(uri, &[]);
        }
        let (scheme, authority) = split_origin_any(uri)
            .ok_or_else(|| refused(Status::GUATIAO_ERR_BAD_VALUE, "a URI this host cannot read"))?;
        let origin = format!("{scheme}://{authority}");
        if has_dot_segment(uri) {
            return Err(refused(
                Status::GUATIAO_ERR_BAD_VALUE,
                &format!(
                    "{origin} is not one of the store's endpoints: the path has a dot segment"
                ),
            ));
        }
        if !self.anywhere
            && !self
                .endpoints
                .iter()
                .any(|endpoint| endpoint_reaches(endpoint, uri, &origin))
        {
            return Err(self.outside(&origin));
        }
        Ok(())
    }

    /// What the provider of `uri`'s scheme says it is and how its content reaches this host, before any of it is fetched.
    fn delivery(&self, uri: &str, max_bytes: u64) -> Result<(Content, Stat, Body), ProviderError> {
        self.gone()?;
        self.reaches(uri)?;
        let content = self.content();
        // A catalog document named the URI, never the person.
        let download = content
            .download(uri, false, max_bytes)
            .map_err(|refusal| failure_of(&refusal))?;
        Ok((content, download.stat, download.body))
    }

    /// The bytes of `body`, which `uri` named, as a reader; this is where the network is first reached.
    fn read_body(
        &self,
        content: Content,
        uri: &str,
        stat: &Stat,
        body: Body,
        lookup: bool,
        start: u64,
    ) -> Result<(Box<dyn Read + Send>, u64), ProviderError> {
        Ok(match body {
            Body::Inline(bytes) => {
                let from = if start <= bytes.len() as u64 {
                    start
                } else {
                    0
                };
                let mut cursor = io::Cursor::new(bytes);
                cursor.set_position(from);
                (Box::new(cursor), from)
            }
            Body::Locator { url, places } => {
                let (reply, from) = self.open_among(&url, lookup, &places, start)?;
                (reply.body, from)
            }
            Body::Ranged => (
                Box::new(Ranged {
                    content,
                    uri: uri.to_owned(),
                    next: start,
                    size: stat.size,
                    part: io::Cursor::new(Vec::new()),
                }),
                start,
            ),
        })
    }
}

/// Why a try at a download failed, and whether it was a kept part that did not match.
struct Attempt {
    error: ProviderError,
    /// The file went on from a kept part and then did not match, so another try from the first byte may.
    spliced: bool,
}

impl From<ProviderError> for Attempt {
    fn from(error: ProviderError) -> Self {
        Self {
            error,
            spliced: false,
        }
    }
}

/// A download kept to go on: the part, and the record of what it was started for.
struct Staged {
    part: PathBuf,
    record: PathBuf,
    /// The URI, the digest and the size the part is for.
    text: String,
    /// How many bytes of the part are kept and belong to this request.
    len: u64,
}

impl Staged {
    /// The part kept for `request` in `dir` when its record is the same URI, digest and size; any other is removed, and the
    /// download starts again.
    fn open(dir: &Path, request: &FetchRequest, check: &Check) -> Result<Self, ProviderError> {
        fs::create_dir_all(dir).map_err(|e| io_error(&e))?;
        let name = data_encoding::HEXLOWER.encode(&Sha256::digest(request.uri.as_bytes()));
        let part = dir.join(format!("{}.part", &name[..32]));
        let record = dir.join(format!("{}.json", &name[..32]));
        let wanted = format!(
            "{}\n{}\n{}",
            request.uri,
            check_text(check),
            request.max_bytes
        );
        let len = match (fs::read_to_string(&record), fs::metadata(&part)) {
            (Ok(text), Ok(meta)) if text == wanted && meta.len() <= request.max_bytes => meta.len(),
            _ => 0,
        };
        if len == 0 {
            let _ = fs::remove_file(&part);
            let _ = fs::remove_file(&record);
        }
        Ok(Self {
            part,
            record,
            text: wanted,
            len,
        })
    }

    /// Forgets a part that cannot be gone on from.
    fn discard(staged: Option<&Self>, path: &Path) {
        let _ = fs::remove_file(path);
        if let Some(staged) = staged {
            let _ = fs::remove_file(&staged.record);
        }
    }

    /// Moves the finished file to `target`, which must not be there, and forgets the record.
    fn finish(&self, target: &Path) -> Result<(), ProviderError> {
        if target.exists() {
            let _ = fs::remove_file(&self.part);
            let _ = fs::remove_file(&self.record);
            return Err(io_error(&io::Error::from(io::ErrorKind::AlreadyExists)));
        }
        if fs::rename(&self.part, target).is_err() {
            // Another volume: copy it and take the part away.
            fs::copy(&self.part, target).map_err(|e| io_error(&e))?;
            let _ = fs::remove_file(&self.part);
        }
        let _ = fs::remove_file(&self.record);
        Ok(())
    }
}

/// A check as the record names it.
fn check_text(check: &Check) -> String {
    match check {
        Check::Sha256 { value } => format!("sha256:{}", value.to_ascii_lowercase()),
        Check::Sha512 { value } => format!("sha512:{}", value.to_ascii_lowercase()),
        Check::Md5 { value } => format!("md5:{}", value.to_ascii_lowercase()),
        Check::GitBlob { value } => format!("git_blob:{}", value.to_ascii_lowercase()),
        other => format!("{other:?}"),
    }
}

/// How many bytes of a ranged file one request asks for.
const PART_BYTES: u64 = 1 << 20;

/// A file a provider hands over a part at a time.
struct Ranged {
    content: Content,
    uri: String,
    next: u64,
    size: Option<u64>,
    part: io::Cursor<Vec<u8>>,
}

impl Read for Ranged {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        loop {
            let count = self.part.read(buffer)?;
            if count > 0 || buffer.is_empty() {
                return Ok(count);
            }
            if self.size.is_some_and(|size| self.next >= size) {
                return Ok(0);
            }
            let bytes = self
                .content
                .open_part(&self.uri, false, self.next, PART_BYTES)
                .map_err(|refusal| io::Error::other(refusal.why))?;
            if bytes.is_empty() {
                return Ok(0);
            }
            self.next += bytes.len() as u64;
            self.part = io::Cursor::new(bytes);
        }
    }
}

/// What a refusal of the place a file was asked for means for the download.
fn failure_of(refusal: &Refusal) -> ProviderError {
    match refusal.kind {
        RefusalKind::RefusedPlace | RefusalKind::TooLarge => {
            refused(Status::GUATIAO_ERR_BAD_VALUE, &refusal.why)
        }
        _ => refused(
            Status::GUATIAO_ERR_INTERNAL,
            &format!("download failed: {}", refusal.why),
        ),
    }
}

/// The check a download is held to: the one the item gave or, when it gave none, a digest the provider of an unchanging URI states.
fn check_of(given: &Check, stat: &Stat) -> Check {
    if !matches!(given, Check::Unverified { .. }) || !stat.immutable {
        return given.clone();
    }
    stat.digests
        .iter()
        .filter(|digest| digest.provenance == Provenance::Published)
        .find_map(|digest| {
            let value = digest.value.to_ascii_lowercase();
            match digest.algorithm.as_str() {
                "sha256" => Some(Check::Sha256 { value }),
                "sha512" => Some(Check::Sha512 { value }),
                "md5" => Some(Check::Md5 { value }),
                "git_blob" => Some(Check::GitBlob { value }),
                _ => None,
            }
        })
        .unwrap_or_else(|| given.clone())
}

/// Whether `url`, whose origin is `origin`, is at the endpoint `endpoint`: an origin allows every path of its host, and an endpoint
/// with a path is a prefix, the bucket and not the whole host.
pub(crate) fn endpoint_reaches(endpoint: &str, url: &str, origin: &str) -> bool {
    let after_scheme = endpoint.split_once("://").map_or("", |(_, rest)| rest);
    if after_scheme.contains('/') {
        url.starts_with(endpoint) && !url[endpoint.len()..].contains("..")
    } else {
        endpoint.eq_ignore_ascii_case(origin)
    }
}

fn refused(status: Status, message: &str) -> ProviderError {
    ProviderError::new(status, message)
}

/// Whether the path of `url` has a `.` or `..` segment, or an encoded slash or backslash, after decoding it once.
fn has_dot_segment(url: &str) -> bool {
    let after = url.split_once("://").map_or(url, |(_, rest)| rest);
    let path = after.split_once('/').map_or("", |(_, path)| path);
    let path = path.split(['?', '#']).next().unwrap_or("");
    let lower = path.to_ascii_lowercase();
    if lower.contains("%2f") || lower.contains("%5c") {
        return true;
    }
    let mut decoded = Vec::with_capacity(path.len());
    let bytes = path.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%'
            && at + 2 < bytes.len()
            && let (Some(high), Some(low)) = (hex_value(bytes[at + 1]), hex_value(bytes[at + 2]))
        {
            decoded.push(high * 16 + low);
            at += 3;
        } else {
            decoded.push(bytes[at]);
            at += 1;
        }
    }
    let decoded = String::from_utf8_lossy(&decoded);
    decoded
        .split(['/', '\\'])
        .any(|segment| segment == "." || segment == "..")
}

const fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// `(scheme, host[:port])` of an absolute URL.
fn split_origin(url: &str) -> Option<(String, String)> {
    let (scheme, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    Some((scheme.to_ascii_lowercase(), authority.to_ascii_lowercase()))
}

/// As [`split_origin`], for a fetch that may reach any origin: user information is dropped from the origin rather than refused,
/// since no endpoint is compared with it.
fn split_origin_any(url: &str) -> Option<(String, String)> {
    let (scheme, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    if host.is_empty() {
        return None;
    }
    Some((scheme.to_ascii_lowercase(), host.to_ascii_lowercase()))
}

fn host_of(authority: &str) -> String {
    if authority.starts_with('[') {
        return authority
            .find(']')
            .map_or_else(|| authority.to_owned(), |end| authority[..=end].to_owned());
    }
    authority.split(':').next().unwrap_or(authority).to_owned()
}

/// A redirect's target against the URL it came from.
fn join_url(base: &str, location: &str) -> String {
    if location.contains("://") {
        return location.to_owned();
    }
    let Some((scheme, authority)) = split_origin(base) else {
        return location.to_owned();
    };
    if location.starts_with('/') {
        return format!("{scheme}://{authority}{location}");
    }
    let dir = base.rsplit_once('/').map_or(base, |(dir, _)| dir);
    format!("{dir}/{location}")
}

/// A relative path with no part that leaves its folder.
pub(crate) fn relative_path(text: &str) -> Result<PathBuf, ProviderError> {
    let bad = || {
        refused(
            Status::GUATIAO_ERR_BAD_VALUE,
            "a path that leaves its folder",
        )
    };
    if text.is_empty() || text.starts_with('/') || text.contains('\\') {
        return Err(bad());
    }
    let mut out = PathBuf::new();
    for part in text.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if !safe_part(part) {
            return Err(bad());
        }
        out.push(part);
    }
    if out.as_os_str().is_empty() {
        return Err(bad());
    }
    Ok(out)
}

/// Whether `part` is one plain name: not `..`, no separator or drive, not a device name.
fn safe_part(part: &str) -> bool {
    if part == ".." || part.contains(['/', '\\', ':', '\0']) {
        return false;
    }
    let stem = part.split('.').next().unwrap_or(part).to_uppercase();
    let numbered = |prefix: &str| {
        stem.strip_prefix(prefix).is_some_and(|rest| {
            let mut chars = rest.chars();
            matches!(
                chars.next(),
                Some('0'..='9' | '\u{b9}' | '\u{b2}' | '\u{b3}')
            ) && chars.next().is_none()
        })
    };
    let device = matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || numbered("COM")
        || numbered("LPT");
    !device && !part.ends_with(' ') && !part.ends_with('.')
}

/// What a download is hashed with, as it is written: its SHA-256 always (the record of what was fetched) and the algorithm the
/// check names, when that is another.
#[allow(
    clippy::large_enum_variant,
    reason = "one lives on the stack for one download"
)]
enum Hashes {
    Plain(Sha256),
    Sha512(Sha256, Sha512),
    Md5(Sha256, Md5),
}

impl Hashes {
    fn for_check(check: &Check) -> Self {
        match check {
            Check::Sha512 { .. } => Self::Sha512(Sha256::new(), Sha512::new()),
            Check::Md5 { .. } => Self::Md5(Sha256::new(), Md5::new()),
            _ => Self::Plain(Sha256::new()),
        }
    }

    fn update(&mut self, bytes: &[u8]) {
        match self {
            Self::Plain(a) => a.update(bytes),
            Self::Sha512(a, b) => {
                a.update(bytes);
                b.update(bytes);
            }
            Self::Md5(a, b) => {
                a.update(bytes);
                b.update(bytes);
            }
        }
    }

    /// The SHA-256 of what was written, and whether `check`'s own digest matches (true for a check made of neither: the git blob
    /// id is compared by the caller, and an unverified download has nothing to match).
    fn finish(self, check: &Check) -> (String, bool) {
        let hex = |bytes: &[u8]| data_encoding::HEXLOWER.encode(bytes);
        match (self, check) {
            (Self::Plain(a), Check::Sha256 { value }) => {
                let sha = hex(&a.finalize());
                let ok = sha.eq_ignore_ascii_case(value);
                (sha, ok)
            }
            (Self::Sha512(a, b), Check::Sha512 { value }) => {
                let ok = hex(&b.finalize()).eq_ignore_ascii_case(value);
                (hex(&a.finalize()), ok)
            }
            (Self::Md5(a, b), Check::Md5 { value }) => {
                let ok = hex(&b.finalize()).eq_ignore_ascii_case(value);
                (hex(&a.finalize()), ok)
            }
            (Self::Plain(a) | Self::Sha512(a, _) | Self::Md5(a, _), _) => {
                (hex(&a.finalize()), true)
            }
        }
    }
}

/// The git blob id of the file at `path`, which holds `size` bytes: the SHA-1 of `blob <size>`, a NUL and the bytes.
fn git_blob_of(path: &Path, size: u64) -> io::Result<String> {
    use sha1::{Digest as _, Sha1};
    let mut file = fs::File::open(path)?;
    let mut hash = Sha1::new();
    hash.update(format!("blob {size}\0").as_bytes());
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    Ok(data_encoding::HEXLOWER.encode(&hash.finalize()))
}

impl InstallTools for LocalTools {
    fn find(&self, request: FindRequest) -> Result<Vec<Found>, ProviderError> {
        self.gone()?;
        let mut dirs: Vec<PathBuf> = std::env::split_paths(&self.lookup.path)
            .filter(|dir| dir.is_absolute())
            .collect();
        for text in &request.dirs {
            if let Some(dir) = expand(text, &self.lookup)
                && dir.is_absolute()
            {
                dirs.push(dir);
            }
        }
        let extensions: &[&str] = if cfg!(windows) {
            &["", ".exe", ".cmd", ".bat", ".com"]
        } else {
            &[""]
        };
        let mut found = Vec::new();
        for dir in dirs {
            for name in &request.names {
                if !safe_part(name) {
                    continue;
                }
                for extension in extensions {
                    let path = dir.join(format!("{name}{extension}"));
                    let Ok(meta) = fs::metadata(&path) else {
                        continue;
                    };
                    if !meta.is_file() {
                        continue;
                    }
                    let text = path.to_string_lossy().into_owned();
                    if found.iter().any(|f: &Found| f.path == text) {
                        continue;
                    }
                    let modified_ms = meta
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
                    found.push(Found::new(text, meta.len(), modified_ms));
                }
            }
        }
        Ok(found)
    }

    fn releases(&self) -> Result<String, ProviderError> {
        self.gone()?;
        let Some(reader) = &self.releases else {
            return Err(refused(
                Status::GUATIAO_ERR_UNSUPPORTED,
                "this program registers no catalogs of releases",
            ));
        };
        reader().map_err(|why| refused(Status::GUATIAO_ERR_INTERNAL, &why))
    }

    fn fetch_text(&self, uri: &str, max_bytes: u64) -> Result<String, ProviderError> {
        let (content, stat, body) = self.delivery(uri, max_bytes)?;
        let (reader, _) = self.read_body(content, uri, &stat, body, true, 0)?;
        let mut body = Vec::new();
        reader
            .take(max_bytes.saturating_add(1))
            .read_to_end(&mut body)
            .map_err(|e| {
                refused(
                    Status::GUATIAO_ERR_INTERNAL,
                    &format!("download failed: {e}"),
                )
            })?;
        if body.len() as u64 > max_bytes {
            return Err(refused(
                Status::GUATIAO_ERR_BAD_VALUE,
                "the document is larger than the limit",
            ));
        }
        String::from_utf8(body)
            .map_err(|_| refused(Status::GUATIAO_ERR_BAD_VALUE, "the document is not text"))
    }

    fn fetch(&self, request: FetchRequest) -> Result<Fetched, ProviderError> {
        let target = self.within_granted(&request.path)?;
        match self.fetch_once(&request, &target) {
            // A file that went on from a kept part and then did not match is that part and another source's tail: the kept part is
            // gone, so the file is fetched whole once more.
            Err(Attempt {
                spliced: true,
                error: _,
            }) => self.fetch_once(&request, &target),
            other => other,
        }
        .map_err(|attempt| attempt.error)
    }

    fn unpack(&self, request: UnpackRequest) -> Result<Unpacked, ProviderError> {
        self.gone()?;
        let archive = self.within_granted(&request.archive)?;
        let into = self.within_granted(&request.into)?;
        let mut limits = Limits {
            files: request.max_files.min(self.limits.unpack_files),
            bytes: request.max_bytes.min(self.limits.unpack_bytes),
            used_files: 0,
            used_bytes: 0,
            strip: request.strip as usize,
            skip_links: request.skip_links,
            rename: request.rename.clone(),
            renamed: false,
        };
        if let Some(name) = &request.rename
            && !safe_part(name)
        {
            return Err(refused(
                Status::GUATIAO_ERR_BAD_VALUE,
                "a rename that is not one plain file name",
            ));
        }
        fs::create_dir_all(&into).map_err(|e| io_error(&e))?;
        match request.format.as_str() {
            "zip" => unpack_zip(&archive, &into, &mut limits, &self.cancel)?,
            "tar" => unpack_tar(
                File::open(&archive).map_err(|e| io_error(&e))?,
                &into,
                &mut limits,
                &self.cancel,
            )?,
            "tar.gz" => unpack_tar(
                flate2::read::GzDecoder::new(File::open(&archive).map_err(|e| io_error(&e))?),
                &into,
                &mut limits,
                &self.cancel,
            )?,
            other => {
                return Err(refused(
                    Status::GUATIAO_ERR_UNSUPPORTED,
                    &format!("an archive of format {other}"),
                ));
            }
        }
        if request.remove_archive {
            fs::remove_file(&archive).map_err(|e| io_error(&e))?;
        }
        Ok(Unpacked::new(limits.used_files, limits.used_bytes))
    }
}

fn io_error(error: &io::Error) -> ProviderError {
    refused(Status::GUATIAO_ERR_INTERNAL, &error.to_string())
}

#[cfg(unix)]
fn make_executable(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
}

#[cfg(not(unix))]
fn make_executable(_path: &Path) -> io::Result<()> {
    Ok(())
}

/// What an unpack may still write.
struct Limits {
    files: u64,
    bytes: u64,
    used_files: u64,
    used_bytes: u64,
    strip: usize,
    skip_links: bool,
    rename: Option<String>,
    /// Whether the file `rename` names was written.
    renamed: bool,
}

/// `target`, a file of the archive, under the name the unpack was asked to give its one file; a second file is refused.
fn named(target: PathBuf, limits: &mut Limits) -> Result<PathBuf, ProviderError> {
    let Some(name) = &limits.rename else {
        return Ok(target);
    };
    if limits.renamed {
        return Err(refused(
            Status::GUATIAO_ERR_BAD_VALUE,
            "an archive of more than one file cannot be renamed",
        ));
    }
    limits.renamed = true;
    Ok(target.with_file_name(name))
}

/// Where the entry `name` goes under `into`, or `None` when stripping leaves nothing.
/// How deep an archive's entry may be nested.
const MAX_DEPTH: usize = 64;

fn entry_target(name: &str, into: &Path, strip: usize) -> Result<Option<PathBuf>, ProviderError> {
    let bad = || {
        refused(
            Status::GUATIAO_ERR_BAD_VALUE,
            "an archive entry that leaves its folder",
        )
    };
    if name.starts_with('/') || name.starts_with('\\') || name.contains('\\') {
        return Err(bad());
    }
    let parts: Vec<&str> = name
        .split('/')
        .filter(|p| !p.is_empty() && *p != ".")
        .collect();
    if parts.iter().any(|part| !safe_part(part)) || parts.len() > MAX_DEPTH {
        return Err(bad());
    }
    if parts.len() <= strip {
        return Ok(None);
    }
    let mut path = into.to_path_buf();
    for part in &parts[strip..] {
        path.push(part);
    }
    Ok(Some(path))
}

fn copy_limited(
    from: &mut dyn Read,
    to: &mut File,
    limits: &mut Limits,
    cancel: &AtomicBool,
) -> Result<(), ProviderError> {
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err(refused(Status::GUATIAO_ERR_GONE, "cancelled"));
        }
        let count = from.read(&mut buffer).map_err(|e| io_error(&e))?;
        if count == 0 {
            return Ok(());
        }
        limits.used_bytes += count as u64;
        if limits.used_bytes > limits.bytes {
            return Err(refused(
                Status::GUATIAO_ERR_BAD_VALUE,
                "the archive unpacks to more than the limit",
            ));
        }
        to.write_all(&buffer[..count]).map_err(|e| io_error(&e))?;
    }
}

fn count_file(limits: &mut Limits) -> Result<(), ProviderError> {
    limits.used_files += 1;
    if limits.used_files > limits.files {
        return Err(refused(
            Status::GUATIAO_ERR_BAD_VALUE,
            "the archive holds more files than the limit",
        ));
    }
    Ok(())
}

fn unpack_tar<R: Read>(
    reader: R,
    into: &Path,
    limits: &mut Limits,
    cancel: &AtomicBool,
) -> Result<(), ProviderError> {
    let mut archive = tar::Archive::new(reader);
    let entries = archive.entries().map_err(|e| io_error(&e))?;
    for entry in entries {
        let mut entry = entry.map_err(|e| io_error(&e))?;
        let kind = entry.header().entry_type();
        let name = entry
            .path()
            .map_err(|e| io_error(&e))?
            .to_string_lossy()
            .into_owned();
        use tar::EntryType as T;
        match kind {
            T::XGlobalHeader | T::XHeader | T::GNULongName | T::GNULongLink => continue,
            T::Symlink | T::Link if limits.skip_links => continue,
            T::Regular | T::Continuous | T::Directory => {}
            _ => {
                return Err(refused(
                    Status::GUATIAO_ERR_BAD_VALUE,
                    &format!("an archive entry that is a link or a device: {name}"),
                ));
            }
        }
        let Some(target) = entry_target(&name, into, limits.strip)? else {
            continue;
        };
        if kind == T::Directory {
            count_file(limits)?;
            fs::create_dir_all(&target).map_err(|e| io_error(&e))?;
            continue;
        }
        count_file(limits)?;
        let target = named(target, limits)?;
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| io_error(&e))?;
        }
        let mode = entry.header().mode().unwrap_or(0o644);
        let mut file = File::options()
            .write(true)
            .create_new(true)
            .open(&target)
            .map_err(|e| io_error(&e))?;
        copy_limited(&mut entry, &mut file, limits, cancel)?;
        drop(file);
        if mode & 0o111 != 0 {
            make_executable(&target).map_err(|e| io_error(&e))?;
        }
    }
    Ok(())
}

fn unpack_zip(
    archive: &Path,
    into: &Path,
    limits: &mut Limits,
    cancel: &AtomicBool,
) -> Result<(), ProviderError> {
    let file = File::open(archive).map_err(|e| io_error(&e))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| {
        refused(
            Status::GUATIAO_ERR_BAD_VALUE,
            &format!("not a zip archive: {e}"),
        )
    })?;
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).map_err(|e| {
            refused(
                Status::GUATIAO_ERR_BAD_VALUE,
                &format!("a bad zip entry: {e}"),
            )
        })?;
        let name = entry
            .name()
            .map_err(|e| {
                refused(
                    Status::GUATIAO_ERR_BAD_VALUE,
                    &format!("a bad zip entry name: {e}"),
                )
            })?
            .into_owned();
        let link = entry
            .unix_mode()
            .is_some_and(|mode| mode & 0o170_000 == 0o120_000);
        if link {
            if limits.skip_links {
                continue;
            }
            return Err(refused(
                Status::GUATIAO_ERR_BAD_VALUE,
                &format!("an archive entry that is a link: {name}"),
            ));
        }
        let Some(target) = entry_target(name.trim_end_matches('/'), into, limits.strip)? else {
            continue;
        };
        if entry.is_dir() {
            count_file(limits)?;
            fs::create_dir_all(&target).map_err(|e| io_error(&e))?;
            continue;
        }
        count_file(limits)?;
        let target = named(target, limits)?;
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| io_error(&e))?;
        }
        let mode = entry.unix_mode().unwrap_or(0o644);
        let mut out = File::options()
            .write(true)
            .create_new(true)
            .open(&target)
            .map_err(|e| io_error(&e))?;
        copy_limited(&mut entry, &mut out, limits, cancel)?;
        drop(out);
        if mode & 0o111 != 0 {
            make_executable(&target).map_err(|e| io_error(&e))?;
        }
    }
    Ok(())
}

/// A directory text that may open with `~` or a variable.
fn expand(text: &str, lookup: &Lookup) -> Option<PathBuf> {
    let mut out = String::new();
    let mut rest = text;
    if let Some(after) = rest.strip_prefix('~') {
        out.push_str(&lookup.home.as_ref()?.to_string_lossy());
        rest = after;
    }
    let mut chars = rest.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '%' => {
                let mut name = String::new();
                for n in chars.by_ref() {
                    if n == '%' {
                        break;
                    }
                    name.push(n);
                }
                out.push_str(variable(lookup, &name)?);
            }
            '$' => {
                let mut name = String::new();
                while let Some(&n) = chars.peek() {
                    if n.is_ascii_alphanumeric() || n == '_' {
                        name.push(n);
                        chars.next();
                    } else {
                        break;
                    }
                }
                out.push_str(variable(lookup, &name)?);
            }
            other => out.push(other),
        }
    }
    Some(PathBuf::from(out))
}

fn variable<'a>(lookup: &'a Lookup, name: &str) -> Option<&'a str> {
    lookup
        .variables
        .iter()
        .find(|(key, _)| {
            if cfg!(windows) {
                key.eq_ignore_ascii_case(name)
            } else {
                key.as_str() == name
            }
        })
        .map(|(_, value)| value.as_str())
}

/// Whether `path` lies inside `root`, by its parts alone (neither need exist).
#[must_use]
pub fn is_inside(path: &Path, root: &Path) -> bool {
    let normal = |p: &Path| -> Option<Vec<String>> {
        let mut parts = Vec::new();
        for component in p.components() {
            match component {
                Component::ParentDir => return None,
                Component::CurDir => {}
                other => parts.push(other.as_os_str().to_string_lossy().to_ascii_lowercase()),
            }
        }
        Some(parts)
    };
    match (normal(path), normal(root)) {
        (Some(path), Some(root)) => path.len() > root.len() && path[..root.len()] == root[..],
        _ => false,
    }
}
