//! The `host_reach` kind: what the host lets a provider reach, named by where it is: a place (this computer, or an environment) for
//! programs, terminals and files, and the network by the route the call's scope selected.
//!
//! The host implements it over its environments and its network and lends it to a provider for the length of one call, so a
//! library written in Python or JavaScript has no other way to a path, a program or a URL than the person's own configuration:
//! the environment a session runs in, the proxy, the certificates and the route an account or a profile named. A provider that is
//! a Rust library may use [`Network::current`](crate::network::Network::current) as it does today.
//!
//! The kind is flat on purpose: a script binding cannot load a kind that hands out an object of its own kind, so a file is named
//! by its place and path in every call, and what is handed out is the object of a kind the environment already defines
//! ([`Process`], [`File`], [`Terminal`]) or the exchange of one HTTP request ([`ReachExchange`]). The models of programs, files and
//! terminals are the environment's ([`crate::environment::model`]), not repeated here.
//!
//! A failure of a file or a program keeps the environment's word at the start of its message ([`crate::environment::files::word`]:
//! `not_found`, `denied`, `outside_root`, `exists`, `not_a_directory`, `is_a_directory`, `not_empty`, `invalid`, `unsupported`,
//! `io`, `crosses_devices`); an HTTP call adds the words of [`word`]. A message holds no URL, header or credential.
//!
//! The models are plain data, the same in every language.

use alloc::string::String;
use alloc::vec::Vec;

use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_api::guatiao::{Bytes, FromValue, Schema, Secret, Status, ToValue};

use crate::egress::Egress;
use crate::environment::model::{
    DirEntryModel, ExecStart, FileStat, OpenModel, TerminalOpen, TimeModel,
};
use crate::environment::{File, Process, Terminal};

mod client;
mod path;

pub use client::ReachClient;
pub use path::ReachPath;

/// The name of the `host_reach` kind.
pub const KIND: &str = "host_reach";

/// The place that is the computer the host runs on.
pub const HERE: &str = "here";

/// How long a connection may take to open when a request names no time, in milliseconds.
pub const CONNECT_TIMEOUT_MS: u64 = 10_000;
/// How long a read of a reply may wait for more when a request names no time, in milliseconds.
pub const READ_TIMEOUT_MS: u64 = 60_000;
/// The most [`HostReach::fetch`] holds of a reply when a request names no number, in bytes.
pub const MAX_REPLY_BYTES: u64 = 8 * 1024 * 1024;
/// The most interim (1xx) answers [`ReachExchange::finish`] skips before the head it returns.
pub const MAX_INTERIM: u32 = 8;

/// The words an HTTP failure starts with, after the environment's.
pub mod word {
    /// A connection, a read or the whole request took longer than it was given.
    pub const TIMEOUT: &str = "timeout";
    /// The server could not be reached.
    pub const CONNECT: &str = "connect";
    /// The server's certificate was not accepted, or the handshake failed.
    pub const TLS: &str = "tls";
    /// The proxy refused or could not be reached.
    pub const PROXY: &str = "proxy";
    /// The route the scope selected does not open; the words after it are the route's own, and the request was not sent.
    pub const ROUTE: &str = "route";
    /// The reply is longer than the caller asked to hold.
    pub const TOO_LARGE: &str = "too_large";

    /// Every word of an HTTP failure.
    pub const ALL: [&str; 6] = [TIMEOUT, CONNECT, TLS, PROXY, ROUTE, TOO_LARGE];
}

/// The words a failure of [`HostReach::secret`] starts with besides the environment's `not_found`.
pub mod secret_word {
    /// The store that holds the secret is locked, and the host opens it only with what it already holds, never by asking.
    pub const LOCKED: &str = "locked";
    /// The store that holds the secret did not answer; the words after it are the store's own and hold no value.
    pub const UNAVAILABLE: &str = "unavailable";
}

/// A failure that starts with `word` (one of [`word`]'s, or the environment's) and says `message`.
#[must_use]
pub fn failure(word: &str, message: &str) -> ProviderError {
    let status = if word == word::TOO_LARGE {
        Status::GUATIAO_ERR_BAD_VALUE
    } else {
        Status::GUATIAO_ERR_INTERNAL
    };
    ProviderError::new(status, &alloc::format!("{word}: {message}"))
}

/// What a call reaches by default: where it is made for, and by which route its requests leave.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct ReachScope {
    /// `host`, `account` or `session`.
    pub kind: String,
    /// The account's name or the session's id, for those two.
    pub name: Option<String>,
    /// The place a call that names none is made in: `here`, or the environment the session runs in.
    pub place: String,
    /// The route its requests leave by, in a sentence for a log or a page: never an address with a secret.
    pub route: String,
    /// Present for account-provider calls that use origin-scoped HTTP. The current contract is version 1.
    pub account_http_version: Option<u32>,
}

impl ReachScope {
    /// A scope of `kind`, naming `name`, whose default place is `place` and whose requests leave as `route` says.
    #[must_use]
    pub fn new(
        kind: impl Into<String>,
        name: Option<String>,
        place: impl Into<String>,
        route: impl Into<String>,
    ) -> Self {
        Self {
            kind: kind.into(),
            name,
            place: place.into(),
            route: route.into(),
            account_http_version: None,
        }
    }
}

/// One place a call may name.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct PlaceInfo {
    /// What a call names: `here`, or the environment's name in `[host.environments]`.
    pub name: String,
    /// What a person calls it.
    pub title: String,
    /// The operating system, as the environment words it.
    pub os: String,
    /// The processor architecture, as the environment words it.
    pub arch: String,
    /// How its paths are written: `posix` or `windows`.
    pub paths: String,
    /// Whether it is the computer the host runs on.
    pub local: bool,
    /// `ready`, `waiting` or `down`.
    pub state: String,
    /// Why it is not ready, when it is not.
    pub detail: Option<String>,
    /// Whether it runs programs.
    pub exec: bool,
    /// Whether it serves files.
    pub files: bool,
    /// Whether it opens terminals.
    pub terminal: bool,
    /// The person's home folder there, when it says.
    pub home: Option<String>,
    /// The folder a relative path is taken from there, when it says.
    pub cwd: Option<String>,
}

impl PlaceInfo {
    /// A place called `name` and titled `title` that is ready and has nothing to say of itself yet: set what it knows.
    #[must_use]
    pub fn new(name: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            title: title.into(),
            os: String::new(),
            arch: String::new(),
            paths: String::new(),
            local: false,
            state: "ready".to_owned(),
            detail: None,
            exec: false,
            files: false,
            terminal: false,
            home: None,
            cwd: None,
        }
    }
}

/// A host service a provider can look up by name: an extension's provider of some kind, made once per host.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct ServiceOffer {
    /// The name callers look it up by: 1 to 64 of `a-z`, `0-9`, `_`, `.` and `-`.
    pub name: String,
    /// The kind the provider serves.
    pub kind: String,
    /// The provider's id.
    pub provider: String,
    /// What a person calls it, when the extension says.
    pub title: Option<String>,
    /// The id of the extension that declares it.
    pub extension: String,
}

impl ServiceOffer {
    /// The service `name`, which `provider` of `kind` answers, declared by `extension`.
    #[must_use]
    pub fn new(
        name: impl Into<String>,
        kind: impl Into<String>,
        provider: impl Into<String>,
        extension: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            kind: kind.into(),
            provider: provider.into(),
            title: None,
            extension: extension.into(),
        }
    }
}

/// What one path of the host's configuration holds, from [`HostReach::config`].
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct ConfigHeld {
    /// The value as JSON text, from the highest layer that names the path, or none when no layer does.
    pub json: Option<String>,
    /// The id of the layer it comes from (`own`, `ext-defaults:ID`, `ext-enforced:ID`, ...).
    pub layer: Option<String>,
}

impl ConfigHeld {
    /// `json` held by `layer`.
    #[must_use]
    pub fn new(json: Option<String>, layer: Option<String>) -> Self {
        Self { json, layer }
    }

    /// The value read as the struct `C` that describes it, or `None` when no layer names the path.
    ///
    /// # Errors
    ///
    /// The member of the value that does not fit `C`, and the layer it comes from.
    pub fn value<C: FromValue>(&self) -> Result<Option<C>, String> {
        let Some(json) = &self.json else {
            return Ok(None);
        };
        crate::typed::from_json(json)
            .map(Some)
            .map_err(|why| match &self.layer {
                Some(layer) => alloc::format!("{why} (from {layer})"),
                None => why,
            })
    }

    /// Nothing held.
    #[must_use]
    pub const fn none() -> Self {
        Self {
            json: None,
            layer: None,
        }
    }
}

/// How [`HostReach::write_file`] writes.
#[derive(ToValue, FromValue, Schema, Debug, Clone, Copy, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, default)]
#[non_exhaustive]
pub struct WriteModel {
    /// Write a file of another name beside it and rename it over the name, so a reader never sees half of it. The default.
    pub atomic: bool,
    /// Make the folders above that do not exist. The default.
    pub parents: bool,
    /// The permission bits of a file made now, where the place has them.
    pub mode: Option<u32>,
}

impl Default for WriteModel {
    fn default() -> Self {
        Self {
            atomic: true,
            parents: true,
            mode: None,
        }
    }
}

/// A page of a folder's entries.
#[derive(ToValue, FromValue, Schema, Debug, Clone, Default, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct Listing {
    /// The entries of the page, in the order of the name they sort by.
    #[map(default)]
    pub entries: Vec<DirEntryModel>,
    /// What to pass as `after` for the next page; `None` when this was the last.
    pub next: Option<String>,
}

impl Listing {
    /// A page of `entries`; `next` is what to pass as `after` for the page that follows, `None` for the last.
    #[must_use]
    pub fn new(entries: Vec<DirEntryModel>, next: Option<String>) -> Self {
        Self { entries, next }
    }
}

/// One header of a request or a reply. A value may be a credential: it is wiped when dropped and shown as `[redacted]`.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct Header {
    /// The field's name.
    pub name: String,
    /// The field's value.
    pub value: Secret<String>,
}

impl Header {
    /// A header `name` with `value`.
    #[must_use]
    pub fn new(name: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            value: Secret::new(value.into()),
        }
    }
}

/// One HTTP request. The body of [`HostReach::fetch`] is `body`; [`HostReach::begin`] sends `body` first, then what
/// [`ReachExchange::write`] gives.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct HttpRequest {
    /// `GET`, `POST`, ...
    pub method: String,
    /// An `http` or `https` address. Its user name and password are not sent: a credential is a header.
    pub url: String,
    /// The headers, in the order they are sent. The host adds `Host`, `Content-Length` or chunking, and, when `decode` is set, the
    /// `Accept-Encoding` it can undo; it adds no other.
    #[map(default)]
    pub headers: Vec<Header>,
    /// The body, in memory.
    pub body: Option<Bytes>,
    /// The length of a body that [`ReachExchange::write`] gives, so it is sent with that length and not chunked.
    pub body_length: Option<u64>,
    /// How long opening the connection may take; [`CONNECT_TIMEOUT_MS`] when not set.
    pub connect_timeout_ms: Option<u64>,
    /// How long a wait for the server's next bytes may take; [`READ_TIMEOUT_MS`] when not set.
    pub read_timeout_ms: Option<u64>,
    /// How long the whole request may take, from the call to the last byte of the reply; none when not set.
    pub deadline_ms: Option<u64>,
    /// How many redirects of `GET`, `HEAD` and `OPTIONS` to follow, a 303 turning into `GET`; any other method is never followed.
    /// None by default. `Authorization`, `Cookie` and `Proxy-Authorization` are dropped on a hop that changes scheme, host or port.
    #[map(default)]
    pub max_redirects: u32,
    /// The most [`HostReach::fetch`] holds of a reply; [`MAX_REPLY_BYTES`] when not set. [`HostReach::begin`] has no such limit.
    pub max_reply_bytes: Option<u64>,
    /// Undo `gzip` and `deflate` in the reply. Off by default: the body is what the server sent.
    #[map(default)]
    pub decode: bool,
}

impl HttpRequest {
    /// A request of `method` for `url`, with no header and no body, and every limit at its default.
    #[must_use]
    pub fn new(method: impl Into<String>, url: impl Into<String>) -> Self {
        Self {
            method: method.into(),
            url: url.into(),
            headers: Vec::new(),
            body: None,
            body_length: None,
            connect_timeout_ms: None,
            read_timeout_ms: None,
            deadline_ms: None,
            max_redirects: 0,
            max_reply_bytes: None,
            decode: false,
        }
    }
}

/// The status line and headers of a reply.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct HttpHead {
    /// The status code. A 404 is a reply, not a failure.
    pub status: u16,
    /// The reason phrase of the status, as HTTP names it (empty for a code it has no name for).
    pub reason: String,
    /// The headers, in the order they came.
    #[map(default)]
    pub headers: Vec<Header>,
    /// The address the reply came from, after the redirects that were followed: no user name, no password, no fragment.
    pub url: String,
}

impl HttpHead {
    /// A head with `status` and its `reason`, no headers, from `url`.
    #[must_use]
    pub fn new(status: u16, reason: impl Into<String>, url: impl Into<String>) -> Self {
        Self {
            status,
            reason: reason.into(),
            headers: Vec::new(),
            url: url.into(),
        }
    }
}

/// A whole reply.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct HttpReply {
    /// Its status line and headers.
    pub head: HttpHead,
    /// Its body.
    pub body: Bytes,
}

impl HttpReply {
    /// A reply of `head` whose body is `body`.
    #[must_use]
    pub fn new(head: HttpHead, body: Vec<u8>) -> Self {
        Self {
            head,
            body: Bytes(body),
        }
    }
}

/// What a call reaches: places and the network, by the scope of the call. Lent to a provider for the call; what it hands out ends
/// with the call, and a process or terminal still running then is killed with its tree.
///
/// A `place` is `""` for the scope's default (see [`ReachScope::place`]), [`HERE`], or the name of an environment. One that is not
/// configured is `not_found: this host has no environment NAME`; one that is down or waiting for approval is `unavailable` with its
/// detail, never a prompt; a part it does not declare is `unsupported`. A path is absolute, in the syntax of the place. The host
/// adds no limit on what the person's account reaches there.
#[coqui_acp_api::guatiao::kind(object, name = "host_reach", crate = ::coqui_acp_api::guatiao)]
pub trait HostReach: Send + Sync {
    /// Where this reach was made for.
    fn scope(&self) -> Result<ReachScope, ProviderError>;

    /// Every place a call may name: `here` first, then `[host.environments]` in its order.
    fn places(&self) -> Result<Vec<PlaceInfo>, ProviderError>;

    /// Starts a program in `place`. The handle is the environment's: `read`, `write`, `close_input`, `wait`, `kill`, `pid`, `signal`.
    fn spawn(&self, place: &str, start: ExecStart) -> Result<Object<dyn Process>, ProviderError>;

    /// Opens a terminal in `place`.
    fn open_terminal(
        &self,
        place: &str,
        request: TerminalOpen,
    ) -> Result<Object<dyn Terminal>, ProviderError>;

    /// What is at `path`; with `follow` a link is followed.
    fn stat(&self, place: &str, path: &str, follow: bool) -> Result<FileStat, ProviderError>;

    /// A page of at most `max` entries of the folder at `path` (the host's `max_listing` if that is fewer), after the entry named
    /// `after` when it is not empty.
    fn list(
        &self,
        place: &str,
        path: &str,
        after: &str,
        max: u32,
    ) -> Result<Listing, ProviderError>;

    /// The whole file, which is `invalid` past `max_bytes` (or the host's `max_buffered_bytes` if that is fewer).
    fn read_file(&self, place: &str, path: &str, max_bytes: u64) -> Result<Bytes, ProviderError>;

    /// Writes `data` as the whole file.
    fn write_file(
        &self,
        place: &str,
        path: &str,
        data: &[u8],
        options: WriteModel,
    ) -> Result<(), ProviderError>;

    /// Opens a file for positioned reads and writes, as `options` say.
    fn open_file(
        &self,
        place: &str,
        path: &str,
        options: OpenModel,
    ) -> Result<Object<dyn File>, ProviderError>;

    /// Makes the folder at `path`, and the ones above it when `parents`.
    fn create_dir(
        &self,
        place: &str,
        path: &str,
        parents: bool,
        mode: Option<u32>,
    ) -> Result<(), ProviderError>;

    /// Removes a file, a link or a folder; a folder that is not empty only when `recursive`.
    fn remove(&self, place: &str, path: &str, recursive: bool) -> Result<(), ProviderError>;

    /// Renames within one place; a name that exists is replaced only when `overwrite`. Across places is `crosses_devices`.
    fn rename(
        &self,
        place: &str,
        from_path: &str,
        to_path: &str,
        overwrite: bool,
    ) -> Result<(), ProviderError>;

    /// Where the link at `path` points.
    fn read_link(&self, place: &str, path: &str) -> Result<String, ProviderError>;

    /// Makes `link` a symbolic link to `target`.
    fn symlink(
        &self,
        place: &str,
        target: &str,
        link: &str,
        to_directory: bool,
    ) -> Result<(), ProviderError>;

    /// Sets the times of `path` that are given.
    fn set_times(
        &self,
        place: &str,
        path: &str,
        accessed: Option<TimeModel>,
        modified: Option<TimeModel>,
    ) -> Result<(), ProviderError>;

    /// Sets the permission bits of `path`.
    fn set_mode(&self, place: &str, path: &str, mode: u32) -> Result<(), ProviderError>;

    /// One request and its whole reply, through the route of the scope. No retry. A reply longer than `max_reply_bytes` is
    /// `too_large`.
    fn fetch(&self, request: HttpRequest) -> Result<HttpReply, ProviderError>;

    /// One request whose body goes out as it is written and whose reply is read as it comes.
    fn begin(&self, request: HttpRequest) -> Result<Object<dyn ReachExchange>, ProviderError>;

    /// The egress `id`, to send requests by that route alone ([`crate::egress`]); `""` is the one the call's scope uses. The host
    /// decides which ones the scope may have: an id it may not have answers as one the host does not have, `not_found: no egress ID`.
    fn egress(&self, id: &str) -> Result<Object<dyn Egress>, ProviderError>;

    /// The value of the secret `id` of the host's store (the id `{secret:ID}` and a `password_secret` name), for as long as the
    /// caller holds it: it is wiped when dropped and shown as `[redacted]`, so it belongs in a header or a program's input, never in
    /// a log, a reply the person did not ask for or a document.
    ///
    /// The host decides which ones the scope may read: those its own account's settings name, and those the person shared with
    /// it (`[host.secrets.ID] share_with`). One it may not read answers as one the store does not hold, `not_found: no secret ID`.
    /// A store that is locked answers `locked: ...` and the host asks no one; one that cannot be read answers `unavailable: ...`.
    fn secret(&self, id: &str) -> Result<Secret<String>, ProviderError>;

    /// The host services extensions declare, in the order the host chose them (a name two extensions declare is listed once, as the
    /// one the host uses).
    fn services(&self) -> Result<Vec<ServiceOffer>, ProviderError>;

    /// The host service `name`: `not_found` when no extension declares it.
    fn service(&self, name: &str) -> Result<ServiceOffer, ProviderError>;

    /// What the host's configuration holds at `path` (keys joined with `.`, as `ext.proxy.endpoint`): the value as the layers of
    /// canoa.cfg and the extensions' defaults and enforced values merge it, and the layer it comes from.
    fn config(&self, path: &str) -> Result<ConfigHeld, ProviderError>;
}

impl dyn HostReach + '_ {
    /// What the host's configuration holds at `path`, read as the struct `C` that describes it, or `None` when no layer names it.
    ///
    /// # Errors
    ///
    /// The host's own refusal, or `bad_value` naming the member that does not fit `C`.
    pub fn config_as<C: FromValue>(&self, path: &str) -> Result<Option<C>, ProviderError> {
        self.config(path)?.value().map_err(|why| {
            ProviderError::new(
                Status::GUATIAO_ERR_BAD_VALUE,
                &alloc::format!("the setting {path}: {why}"),
            )
        })
    }
}

/// One HTTP request in flight, from [`HostReach::begin`].
#[coqui_acp_api::guatiao::kind(object, name = "reach_exchange", crate = ::coqui_acp_api::guatiao)]
pub trait ReachExchange: Send + Sync {
    /// Gives the next bytes of the request's body, before [`finish`](Self::finish). Returns how many were taken. Without a
    /// `body_length` the body goes out chunked.
    fn write(&self, data: &[u8]) -> Result<u64, ProviderError>;

    /// Ends the body and waits for the reply's head, skipping at most [`MAX_INTERIM`] interim answers.
    fn finish(&self) -> Result<HttpHead, ProviderError>;

    /// Reads the reply's body into `dst`, waiting at most `wait_ms` for it to begin: the count, `0` for none yet, `-1` when the
    /// body ended (as the environment's `Process::read` answers).
    fn read(&self, dst: &mut [u8], wait_ms: u64) -> Result<i64, ProviderError>;

    /// Ends the request and drops the connection.
    fn cancel(&self) -> Result<(), ProviderError>;
}

/// The descriptions of `host_reach` and of the kinds it hands out, as the JSON of a kinds document lists them: the document of
/// every kind whose slots are lent a reach carries them beside its own, so a binding that loads it knows what the reach is.
#[must_use]
pub fn descriptions() -> String {
    [
        HostReachVtable::description(),
        ReachExchangeVtable::description(),
        crate::egress::EgressVtable::description(),
        crate::environment::exec::ProcessVtable::description(),
        crate::environment::files::FileVtable::description(),
        crate::environment::terminal::TerminalVtable::description(),
    ]
    .join(",")
}

/// A reach that reaches nothing: its scope is the host's, it names no place, and every call that would leave answers
/// `unsupported`. It is what a check or a test hands a provider whose work does not leave, and what a caller with no host
/// behind it (a library's own tests) lends in place of the host's.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoReach;

fn nothing<T>() -> Result<T, ProviderError> {
    Err(crate::status::unsupported("this call reaches nothing"))
}

impl HostReach for NoReach {
    fn scope(&self) -> Result<ReachScope, ProviderError> {
        Ok(ReachScope::new("host", None, HERE, "no route"))
    }

    fn places(&self) -> Result<Vec<PlaceInfo>, ProviderError> {
        Ok(Vec::new())
    }

    fn spawn(&self, _place: &str, _start: ExecStart) -> Result<Object<dyn Process>, ProviderError> {
        nothing()
    }

    fn open_terminal(
        &self,
        _place: &str,
        _request: TerminalOpen,
    ) -> Result<Object<dyn Terminal>, ProviderError> {
        nothing()
    }

    fn stat(&self, _place: &str, _path: &str, _follow: bool) -> Result<FileStat, ProviderError> {
        nothing()
    }

    fn list(
        &self,
        _place: &str,
        _path: &str,
        _after: &str,
        _max: u32,
    ) -> Result<Listing, ProviderError> {
        nothing()
    }

    fn read_file(
        &self,
        _place: &str,
        _path: &str,
        _max_bytes: u64,
    ) -> Result<Bytes, ProviderError> {
        nothing()
    }

    fn write_file(
        &self,
        _place: &str,
        _path: &str,
        _data: &[u8],
        _options: WriteModel,
    ) -> Result<(), ProviderError> {
        nothing()
    }

    fn open_file(
        &self,
        _place: &str,
        _path: &str,
        _options: OpenModel,
    ) -> Result<Object<dyn File>, ProviderError> {
        nothing()
    }

    fn create_dir(
        &self,
        _place: &str,
        _path: &str,
        _parents: bool,
        _mode: Option<u32>,
    ) -> Result<(), ProviderError> {
        nothing()
    }

    fn remove(&self, _place: &str, _path: &str, _recursive: bool) -> Result<(), ProviderError> {
        nothing()
    }

    fn rename(
        &self,
        _place: &str,
        _from_path: &str,
        _to_path: &str,
        _overwrite: bool,
    ) -> Result<(), ProviderError> {
        nothing()
    }

    fn read_link(&self, _place: &str, _path: &str) -> Result<String, ProviderError> {
        nothing()
    }

    fn symlink(
        &self,
        _place: &str,
        _target: &str,
        _link: &str,
        _to_directory: bool,
    ) -> Result<(), ProviderError> {
        nothing()
    }

    fn set_times(
        &self,
        _place: &str,
        _path: &str,
        _accessed: Option<TimeModel>,
        _modified: Option<TimeModel>,
    ) -> Result<(), ProviderError> {
        nothing()
    }

    fn set_mode(&self, _place: &str, _path: &str, _mode: u32) -> Result<(), ProviderError> {
        nothing()
    }

    fn fetch(&self, _request: HttpRequest) -> Result<HttpReply, ProviderError> {
        nothing()
    }

    fn begin(&self, _request: HttpRequest) -> Result<Object<dyn ReachExchange>, ProviderError> {
        nothing()
    }

    fn egress(&self, id: &str) -> Result<Object<dyn Egress>, ProviderError> {
        Err(crate::environment::files::failure(
            crate::environment::files::word::NOT_FOUND,
            &alloc::format!("no egress {id}"),
        ))
    }

    fn secret(&self, id: &str) -> Result<Secret<String>, ProviderError> {
        Err(crate::environment::files::failure(
            crate::environment::files::word::NOT_FOUND,
            &alloc::format!("no secret {id}"),
        ))
    }

    fn services(&self) -> Result<Vec<ServiceOffer>, ProviderError> {
        Ok(Vec::new())
    }

    fn service(&self, name: &str) -> Result<ServiceOffer, ProviderError> {
        Err(crate::environment::files::failure(
            crate::environment::files::word::NOT_FOUND,
            &alloc::format!("no service {name}"),
        ))
    }

    fn config(&self, _path: &str) -> Result<ConfigHeld, ProviderError> {
        Ok(ConfigHeld::none())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(ToValue, FromValue, Schema, Debug, PartialEq)]
    #[map(crate = ::coqui_acp_api::guatiao)]
    struct Proxy {
        /// Where it is.
        endpoint: String,
    }

    #[test]
    fn a_held_value_is_read_as_a_struct_and_a_wrong_one_names_the_member_and_layer() {
        let held = ConfigHeld::new(
            Some(r#"{"endpoint":"http://x"}"#.into()),
            Some("own".into()),
        );
        assert_eq!(
            held.value::<Proxy>().unwrap(),
            Some(Proxy {
                endpoint: "http://x".into()
            })
        );
        assert_eq!(ConfigHeld::none().value::<Proxy>().unwrap(), None);
        let wrong = ConfigHeld::new(Some(r#"{"endpoint":3}"#.into()), Some("own".into()));
        let why = wrong.value::<Proxy>().unwrap_err();
        assert!(why.contains("endpoint") && why.contains("own"), "{why}");
    }

    #[test]
    fn a_request_starts_with_the_defaults() {
        let request = HttpRequest::new("GET", "http://127.0.0.1/x");
        assert_eq!(request.max_redirects, 0);
        assert!(!request.decode);
        assert!(request.body.is_none() && request.deadline_ms.is_none());
    }

    #[test]
    fn a_header_value_is_never_printed() {
        let header = Header::new("Authorization", "Bearer hunter2");
        assert!(!alloc::format!("{header:?}").contains("hunter2"));
    }

    #[test]
    fn a_failure_starts_with_its_word() {
        for word in word::ALL {
            assert!(failure(word, "x").message().starts_with(word));
        }
        assert_eq!(
            failure(word::TOO_LARGE, "x").status,
            Status::GUATIAO_ERR_BAD_VALUE
        );
    }

    #[test]
    fn a_write_is_atomic_and_makes_parents_unless_told_not_to() {
        let model = WriteModel::default();
        assert!(model.atomic && model.parents && model.mode.is_none());
    }
}
