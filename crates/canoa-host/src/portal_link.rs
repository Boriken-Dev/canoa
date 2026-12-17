//! A host run for a portal (`serve --portal DIR --portal-user NAME`): every entry and the control channel listen on a socket in
//! `DIR`, a socket of the portal's own introduces a browser's key, and a connection is let in only when the system says its
//! process runs as the portal's user.

use alloc::string::{String, ToString};
use alloc::sync::Arc;
use core::net::{IpAddr, SocketAddr};
use core::sync::atomic::{AtomicBool, Ordering};
use core::time::Duration;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::thread;

use coqui_peer_webcrypto::TrustStore;
use coqui_transport_pipe::{Listener, PipeName, Stream};

use crate::config::{Config, ControlConfig, Listen};
use crate::link_proof::{self, Key, Session, Target};
use crate::peers;
use crate::serve::ServeError;

/// The folder of the entries' sockets under the portal's directory.
pub const ENTRIES: &str = "entries";
/// The control channel's socket in the portal's directory.
pub const CONTROL: &str = "control.sock";
/// The introduction socket in the portal's directory.
pub const INTRODUCTION: &str = "portal.sock";
/// The longest request the introduction socket reads.
const MAX_REQUEST: usize = 4096;
/// How long a request may take to arrive.
const REQUEST_TIME: Duration = Duration::from_secs(5);
/// How long an idle accept waits before looking at whether the host stopped.
const REST: Duration = Duration::from_millis(50);

/// Where a host run for a portal listens, and who may connect.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct PortalSockets {
    /// The directory the sockets are made in. The portal's service makes it for this user, under a `/run/canoa` only root
    /// writes, so only this user and root can put a socket in it.
    pub dir: PathBuf,
    /// The user id of the portal. The sockets' mode lets any local user connect; a connection whose peer the system says is
    /// another user is closed before a byte is read, so this is the whole of who may reach the host.
    pub uid: u32,
    /// A TCP address that carries the same sockets to a caller that holds the link's key, for a host whose portal is not on this
    /// machine's own user ids (a container).
    pub link: Option<TcpLink>,
}

/// Where a host run for a portal also listens on TCP, and the key a caller proves it holds (`link_proof`).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct TcpLink {
    /// The address to listen on; port 0 takes any.
    pub listen: SocketAddr,
    /// The key the portal and this host share. Nothing else reaches the sockets through this address.
    pub key: Key,
}

impl TcpLink {
    /// A link on `listen`, proved by `key`.
    #[must_use]
    pub fn new(listen: SocketAddr, key: Key) -> Self {
        Self { listen, key }
    }
}

/// Where a host reads the link's key from when `--portal-link-key` does not say: the tmpfs the container's controller writes it to.
pub const DEFAULT_LINK_KEY: &str = "/run/canoa/link.key";

/// The address `--portal-link` names: `tcp:PORT` is every address on that port, `tcp:ADDRESS:PORT` one.
///
/// # Errors
///
/// A message when it is neither.
pub fn parse_link(spec: &str) -> Result<SocketAddr, String> {
    let rest = spec
        .strip_prefix("tcp:")
        .ok_or_else(|| "--portal-link: tcp:PORT or tcp:ADDRESS:PORT".to_owned())?;
    if let Ok(port) = rest.parse::<u16>() {
        return Ok(SocketAddr::from(([0, 0, 0, 0], port)));
    }
    rest.parse::<SocketAddr>()
        .map_err(|_| "--portal-link: tcp:PORT or tcp:ADDRESS:PORT".to_owned())
}

/// The user id of `user`: a number, or a name in `/etc/passwd`.
///
/// # Errors
///
/// When the account is not in that file, or the file cannot be read.
pub fn uid_of(user: &str) -> std::io::Result<u32> {
    if let Ok(uid) = user.parse::<u32>() {
        return Ok(uid);
    }
    let passwd = std::fs::read_to_string("/etc/passwd")?;
    passwd
        .lines()
        .find_map(|line| {
            let mut fields = line.split(':');
            let name = fields.next()?;
            let uid = fields.nth(1)?;
            (name == user).then(|| uid.parse::<u32>().ok()).flatten()
        })
        .ok_or_else(|| std::io::Error::other("no such account in /etc/passwd"))
}

/// Refuses to run a host for a portal as an account the portal must never start one for: root, a user id below `min_uid`, an
/// account whose name (`USER`, which systemd sets for `User=`) is not the last part of `dir`, or a `dir` this account does not
/// own. The unit's `User=%i` and `/run/canoa/%i` are what make the last two agree; a portal asked to start a host for
/// another account's name would otherwise run it as that account in someone else's folder.
///
/// # Errors
///
/// A message saying which rule was broken.
pub fn check_account(
    dir: &Path,
    min_uid: u32,
    admission: Admission,
    groups: &[String],
) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        let uid = rustix::process::geteuid().as_raw();
        let owner = std::fs::metadata(dir).map(|meta| meta.uid()).ok();
        let name = std::env::var("USER").ok();
        let (own, allowed) = if admission == Admission::Groups && !groups.is_empty() {
            (
                own_gids()?,
                groups.iter().filter_map(|group| gid_of(group)).collect(),
            )
        } else {
            (Vec::new(), Vec::new())
        };
        let found = Groups {
            own: &own,
            allowed: &allowed,
            named: groups.len(),
        };
        check_account_of(
            uid,
            name.as_deref(),
            dir,
            owner,
            min_uid,
            (admission, &found),
        )
    }
    #[cfg(not(unix))]
    {
        let _ = (dir, min_uid, admission, groups);
        Err("--portal is Unix only".to_owned())
    }
}

/// [`check_account`] for a host inside a user namespace (`--portal-namespace`), where the person's name and id come from the
/// portal's sign-in and not from an account of this machine: the person's root is accepted when the namespace maps it to an id
/// that is not root outside, and the rules on the id (`system_uid`, `min_uid`) are applied to that id outside. No group is
/// asked for: the portal admitted the person, and there is no directory here to read groups from.
///
/// # Errors
///
/// A message saying which rule was broken.
pub fn check_namespace(dir: &Path, min_uid: u32) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        let uid = rustix::process::geteuid().as_raw();
        let map = std::fs::read_to_string("/proc/self/uid_map").map_err(|error| {
            format!("--portal-namespace: the user id map cannot be read, so the host cannot tell who it runs as: {error}")
        })?;
        let owner = std::fs::metadata(dir).map(|meta| meta.uid()).ok();
        let name = std::env::var("USER").ok();
        check_namespace_of(uid, &map, name.as_deref(), dir, owner, min_uid)
    }
    #[cfg(not(unix))]
    {
        let _ = (dir, min_uid);
        Err("--portal is Unix only".to_owned())
    }
}

/// The id outside that `inner` stands for, in the text of a `uid_map`: lines of `INSIDE OUTSIDE COUNT`.
#[cfg(unix)]
fn outer_id(map: &str, inner: u32) -> Option<u64> {
    map.lines().find_map(|line| {
        let mut fields = line.split_whitespace();
        let start = fields.next()?.parse::<u64>().ok()?;
        let outer = fields.next()?.parse::<u64>().ok()?;
        let count = fields.next()?.parse::<u64>().ok()?;
        let at = u64::from(inner).checked_sub(start)?;
        (at < count).then(|| outer + at)
    })
}

#[cfg(unix)]
fn check_namespace_of(
    uid: u32,
    map: &str,
    name: Option<&str>,
    dir: &Path,
    owner: Option<u32>,
    min_uid: u32,
) -> Result<(), String> {
    let Some(outer) = outer_id(map, uid) else {
        return Err(format!(
            "--portal-namespace: user id {uid} is not mapped by this namespace"
        ));
    };
    if uid == 0 && outer == 0 {
        return Err(
            "--portal-namespace: this host runs as root and the namespace does not map root to anyone else"
                .to_owned(),
        );
    }
    let Ok(outer) = u32::try_from(outer) else {
        return Err(format!(
            "--portal-namespace: user id {uid} is {outer} outside, which is not a user id"
        ));
    };
    if system_uid(outer) {
        return Err(format!(
            "--portal-namespace: user id {uid} is {outer} outside, a system or dynamic one"
        ));
    }
    if outer < min_uid {
        return Err(format!(
            "--portal-namespace: user id {uid} is {outer} outside, below --portal-min-uid {min_uid}"
        ));
    }
    let base = dir.file_name().and_then(|part| part.to_str());
    if name.is_none() || name != base {
        return Err("--portal: the account's name (USER) is not the last part of DIR".to_owned());
    }
    if owner != Some(uid) {
        return Err("--portal: DIR is not there or is not owned by this account".to_owned());
    }
    Ok(())
}

/// Whether `uid` is one a person never has: the machine's service and dynamic-user ranges, `nobody` and the top of the range.
/// People of a directory have large ids of their own, below these, so this is not a lowest-id rule.
#[must_use]
pub const fn system_uid(uid: u32) -> bool {
    uid == 0 || (uid >= 61184 && uid <= 65535) || uid == u32::MAX
}

/// How a host run for a portal decides which accounts may have one, besides the user id rules every account must pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Admission {
    /// Only the members of the named groups.
    #[default]
    Groups,
    /// Any account that passes the user id rules; no group is asked for.
    Any,
}

/// Runs `program` with `args` and returns its standard output, or `None` when it cannot run or fails.
#[cfg(unix)]
fn output_of(program: &str, args: &[&str]) -> Option<String> {
    let output = crate::spawn::Command::new(program)
        .args(args)
        .env("LC_ALL", "C")
        .stdin(crate::spawn::Stdio::Null)
        .stderr(crate::spawn::Stdio::Null)
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The numeric ids of the groups this process is in. Ids, not names: a group's name may hold a space, which `id -Gn` cannot
/// tell from the one between two names.
#[cfg(unix)]
fn own_gids() -> Result<Vec<u32>, String> {
    let text = output_of("/usr/bin/id", &["-G"])
        .ok_or_else(|| "--portal: the account's groups could not be read".to_owned())?;
    Ok(text
        .split_whitespace()
        .filter_map(|id| id.parse().ok())
        .collect())
}

/// The id of the group in one line of the group database (`NAME:PASSWORD:GID:MEMBERS`) when the line is for `name`.
#[cfg(unix)]
fn gid_in_line(line: &str, name: &str) -> Option<u32> {
    let mut fields = line.trim_end().split(':');
    (fields.next()? == name).then_some(())?;
    fields.nth(1)?.parse().ok()
}

/// The id of the group called `name`, as the system's group database says (`getent` covers SSSD and LDAP; the file is the
/// fallback where there is no `getent`), or `None` when there is no such group.
#[cfg(unix)]
fn gid_of(name: &str) -> Option<u32> {
    if let Some(text) = output_of("/usr/bin/getent", &["group", name])
        .or_else(|| output_of("/bin/getent", &["group", name]))
    {
        return text.lines().find_map(|line| gid_in_line(line, name));
    }
    std::fs::read_to_string("/etc/group")
        .ok()?
        .lines()
        .find_map(|line| gid_in_line(line, name))
}

/// The accounts' rules of [`check_account_of`] about groups: `own` are the ids this account is in and `allowed` the ids of
/// the groups that may have a host, with `named` how many groups were asked for.
#[cfg(unix)]
struct Groups<'a> {
    own: &'a [u32],
    allowed: &'a [u32],
    named: usize,
}

#[cfg(unix)]
fn check_account_of(
    uid: u32,
    name: Option<&str>,
    dir: &Path,
    owner: Option<u32>,
    min_uid: u32,
    (admission, groups): (Admission, &Groups<'_>),
) -> Result<(), String> {
    if uid == 0 {
        return Err("--portal: this host must not run as root".to_owned());
    }
    if system_uid(uid) {
        return Err(format!(
            "--portal: user id {uid} is a system or dynamic one"
        ));
    }
    if uid < min_uid {
        return Err(format!(
            "--portal: user id {uid} is below --portal-min-uid {min_uid}"
        ));
    }
    if admission == Admission::Groups {
        if groups.named == 0 {
            return Err(
                "--portal: name the groups that may have a host with --portal-group, or admit any account with --portal-admit any"
                    .to_owned(),
            );
        }
        if !groups.allowed.iter().any(|id| groups.own.contains(id)) {
            return Err(
                "--portal: this account is in none of the --portal-group groups".to_owned(),
            );
        }
    }
    let base = dir.file_name().and_then(|part| part.to_str());
    if name.is_none() || name != base {
        return Err("--portal: the account's name (USER) is not the last part of DIR".to_owned());
    }
    if owner != Some(uid) {
        return Err("--portal: DIR is not there or is not owned by this account".to_owned());
    }
    Ok(())
}

/// Whether the system says `stream`'s peer runs as user `uid`.
pub(crate) fn from_user(stream: &Stream, uid: u32) -> bool {
    stream
        .peer()
        .ok()
        .and_then(|peer| peer.user)
        .and_then(|user| user.parse::<u32>().ok())
        == Some(uid)
}

impl PortalSockets {
    /// Sockets in `dir`, for the portal running as user id `uid`.
    #[must_use]
    pub fn new(dir: impl Into<PathBuf>, uid: u32) -> Self {
        Self {
            dir: dir.into(),
            uid,
            link: None,
        }
    }

    /// The same sockets, also over `link`.
    #[must_use]
    pub fn with_link(mut self, link: TcpLink) -> Self {
        self.link = Some(link);
        self
    }

    /// The socket of the entry `name`.
    pub(crate) fn entry(&self, name: &str) -> Result<PipeName, ServeError> {
        PipeName::at(entry_socket(&self.dir, name)).map_err(|error| ServeError::Pipe {
            entry: name.to_owned(),
            error,
        })
    }

    /// A socket in this directory that any local user may connect to; [`from_user`] turns the others away.
    pub(crate) fn bind(&self, name: &PipeName) -> Result<Listener, coqui_transport_pipe::Error> {
        Listener::builder()
            .name(name)
            .socket_mode(0o666)
            .build()
            .map_err(|error| match error {
                coqui_transport_pipe::BuildError::Failed(error) => error,
                _ => coqui_transport_pipe::Error::InvalidOptions,
            })
    }
}

/// The socket of the entry `entry` in the portal's directory `dir`.
#[must_use]
pub fn entry_socket(dir: &Path, entry: &str) -> PathBuf {
    dir.join(ENTRIES).join(format!("{entry}.sock"))
}

/// `config` with every entry and the control channel on a socket in the portal's directory, and no web app: whatever the file
/// says of an address is replaced, so a user's canoa.cfg cannot open a port.
///
/// # Errors
///
/// [`ServeError::Pipe`] when the folder cannot be made or a name cannot make a socket path.
pub(crate) fn adapt(config: &Config, sockets: &PortalSockets) -> Result<Config, ServeError> {
    let pipe_error = |entry: &str, error| ServeError::Pipe {
        entry: entry.to_owned(),
        error,
    };
    make_folder(&sockets.dir.join(ENTRIES))
        .map_err(|error| pipe_error("portal", coqui_transport_pipe::Error::Io(error)))?;
    let mut config = config.clone();
    config.web = None;
    for entry in &mut config.entries {
        if !entry.local {
            entry.listen = Listen::Pipe(sockets.entry(&entry.name)?);
        }
    }
    let listen = PipeName::at(sockets.dir.join(CONTROL))
        .map_err(|error| pipe_error(crate::control::NAME, error))?;
    let mut control = config.control.take().unwrap_or(ControlConfig {
        listen: None,
        grants: indexmap::IndexMap::new(),
        max_records: crate::control::DEFAULT_MAX_RECORDS,
        max_record_bytes: crate::control::DEFAULT_MAX_RECORD_BYTES,
        max_upload_bytes: crate::control::DEFAULT_MAX_UPLOAD_BYTES,
        max_upload_total_bytes: crate::control::DEFAULT_MAX_UPLOAD_TOTAL,
        max_uploads: crate::control::DEFAULT_MAX_UPLOADS,
        max_overlay_plans: crate::control::DEFAULT_MAX_OVERLAY_PLANS,
        overlay_plan_seconds: crate::control::DEFAULT_OVERLAY_PLAN_SECONDS,
    });
    control.listen = Some(Listen::Pipe(listen));
    config.control = Some(control);
    Ok(config)
}

/// Makes `folder` with its parents.
fn make_folder(folder: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o755);
    builder.create(folder)
}

/// What the introduction socket answers `index` with: the host's id and method and its entries, each as the served list gives
/// it but with no address, which the portal gives.
pub(crate) fn index_of(peer: &str, method: &str, entries: &[crate::serve::Listening]) -> String {
    let index = crate::web::HostIndex {
        peer: peer.to_owned(),
        method: method.to_owned(),
        os: std::env::consts::OS.to_owned(),
        entries: entries
            .iter()
            .map(|entry| crate::web::IndexEntry {
                url: None,
                ..entry.index_entry()
            })
            .collect(),
        ..crate::web::HostIndex::default()
    };
    serde_json::to_string(&index).unwrap_or_default()
}

/// Listens on the introduction socket until `stopped`: `{"op":"index"}` answers the host's entries,
/// `{"op":"accept","peer":ID}` accepts a key that waits in the trust store, `{"op":"revoke","peer":ID}` removes one, and
/// `{"op":"activity"}` answers what holds the host up and for how long nothing has (`canoa::instance_controller::Activity`). A
/// caller is let in only when the system says it runs as the portal's user; the keys it accepts still prove themselves on every
/// connection. Every request but `activity` counts as a use of the host, so a host the portal has just started is not idle.
///
/// # Errors
///
/// When the socket cannot be bound.
pub(crate) fn introduce(
    sockets: &PortalSockets,
    store: Arc<TrustStore>,
    own: Option<crate::own::OwnKeys>,
    index: String,
    ledger: Arc<crate::activity::ActivityLedger>,
    stopped: Arc<AtomicBool>,
) -> Result<(), ServeError> {
    let name = PipeName::at(sockets.dir.join(INTRODUCTION)).map_err(|error| ServeError::Pipe {
        entry: "portal".to_owned(),
        error,
    })?;
    let listener = sockets.bind(&name).map_err(|error| ServeError::Pipe {
        entry: "portal".to_owned(),
        error,
    })?;
    let uid = sockets.uid;
    mark_accepted(&store, own.as_ref());
    thread::Builder::new()
        .name("canoa-introduction".to_owned())
        .spawn(move || {
            while !stopped.load(Ordering::SeqCst) {
                match listener.accept_timeout(Some(REST)) {
                    Ok(stream) if from_user(&stream, uid) => {
                        answer(&stream, &store, own.as_ref(), &index, &ledger);
                    }
                    Ok(_) => tracing::warn!(
                        "a connection to the introduction socket from another user was refused"
                    ),
                    Err(coqui_transport_pipe::Error::TimedOut) => {}
                    Err(error) => {
                        tracing::warn!("the introduction socket failed: {error}");
                        thread::sleep(REST);
                    }
                }
            }
        })
        .map_err(|error| ServeError::Transport {
            entry: "portal".to_owned(),
            what: error.to_string(),
        })?;
    Ok(())
}

/// Marks the keys this host already accepts as the person's own: each was admitted through the portal after the person's
/// sign-in, before the portal marked the keys it admits.
fn mark_accepted(store: &TrustStore, own: Option<&crate::own::OwnKeys>) {
    let Some(own) = own else { return };
    let marked = own.list();
    for id in store.accepted().unwrap_or_default() {
        let id = id.to_string();
        if !marked.contains(&id)
            && let Err(error) = own.set(&id, true)
        {
            tracing::warn!(
                "a key this host accepts could not be marked as the person's own: {error}"
            );
        }
    }
}

/// How many connections may be proving that they hold the link's key at once: a caller that cannot prove it holds a thread for at
/// most [`PROOF_TIME`], and no more than this many at a time.
const PROVING: usize = 32;
/// How many of those may come from one address: a party that can reach the link cannot take every place for itself.
const PROVING_PER_SOURCE: usize = 8;
/// How long a caller has to finish the whole proof, however it paces its bytes.
const PROOF_TIME: Duration = Duration::from_secs(5);

/// The connections that are proving that they hold the link's key, in all and by the address each comes from.
#[derive(Debug, Default)]
struct Proving {
    held: Mutex<Held>,
}

#[derive(Debug, Default)]
struct Held {
    total: usize,
    by_source: HashMap<IpAddr, usize>,
}

impl Proving {
    /// A place for a connection from `source`, or why there is none.
    fn enter(self: &Arc<Self>, source: IpAddr) -> Result<Place, &'static str> {
        let source = source.to_canonical();
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        if held.total >= PROVING {
            return Err("too many are proving themselves");
        }
        let count = held.by_source.entry(source).or_default();
        if *count >= PROVING_PER_SOURCE {
            return Err("too many from this address are proving themselves");
        }
        *count += 1;
        held.total += 1;
        Ok(Place {
            proving: Arc::clone(self),
            source,
        })
    }
}

/// One connection's place among those proving: given back when it is dropped, however the connection ends or whether its thread
/// ever started.
#[derive(Debug)]
struct Place {
    proving: Arc<Proving>,
    source: IpAddr,
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut held = self
            .proving
            .held
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        held.total = held.total.saturating_sub(1);
        if let Some(count) = held.by_source.get_mut(&self.source) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                held.by_source.remove(&self.source);
            }
        }
    }
}

/// Runs `work` with `place` on the thread `spawn` starts. A thread that cannot be started drops `place` with the work.
fn launch(
    place: Place,
    spawn: impl FnOnce(Box<dyn FnOnce() + Send>) -> std::io::Result<()>,
    work: impl FnOnce(Place) + Send + 'static,
) {
    if let Err(error) = spawn(Box::new(move || work(place))) {
        tracing::warn!("a connection to the portal link was dropped: {error}");
    }
}

/// Listens on the link's address until `stopped`, if the host has one: a caller that proves it holds the link's key is given the
/// socket of the host it asked for, and the rest of its connection is copied to and from that socket. The sockets stay as they are
/// and are still closed to every user but this host's own, so the key is the whole of who may come this way. Returns the address
/// bound.
///
/// # Errors
///
/// When the address cannot be bound.
pub(crate) fn serve_link(
    sockets: &PortalSockets,
    stopped: Arc<AtomicBool>,
) -> Result<Option<SocketAddr>, ServeError> {
    let Some(link) = &sockets.link else {
        return Ok(None);
    };
    let transport = |what: String| ServeError::Transport {
        entry: "portal link".to_owned(),
        what,
    };
    let listener = TcpListener::bind(link.listen)
        .and_then(|listener| listener.set_nonblocking(true).map(|()| listener))
        .map_err(|error| transport(format!("{}: {error}", link.listen)))?;
    let address = listener
        .local_addr()
        .map_err(|error| transport(error.to_string()))?;
    let (dir, key) = (sockets.dir.clone(), link.key.clone());
    let proving = Arc::new(Proving::default());
    thread::Builder::new()
        .name("canoa-link".to_owned())
        .spawn(move || {
            while !stopped.load(Ordering::SeqCst) {
                let (stream, from) = match listener.accept() {
                    Ok(accepted) => accepted,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(REST);
                        continue;
                    }
                    Err(error) => {
                        tracing::warn!("the portal link failed: {error}");
                        thread::sleep(REST);
                        continue;
                    }
                };
                // macOS and the BSDs hand on the listener's non-blocking mode to the connection; the proof waits on its timeouts.
                if let Err(error) = stream.set_nonblocking(false) {
                    tracing::warn!(%from, "a connection to the portal link was dropped: {error}");
                    continue;
                }
                let place = match proving.enter(from.ip()) {
                    Ok(place) => place,
                    Err(why) => {
                        tracing::warn!(%from, "a connection to the portal link was dropped: {why}");
                        continue;
                    }
                };
                let (dir, key) = (dir.clone(), key.clone());
                launch(
                    place,
                    |task| {
                        thread::Builder::new()
                            .name("canoa-link-peer".to_owned())
                            .spawn(task)
                            .map(drop)
                    },
                    move |place| link_connection(stream, &dir, &key, place, from),
                );
            }
        })
        .map_err(|error| transport(error.to_string()))?;
    Ok(Some(address))
}

/// One caller of the link: the proof, the socket it asks for, and the copy between the two.
fn link_connection(mut stream: TcpStream, dir: &Path, key: &Key, place: Place, from: SocketAddr) {
    let proved = prove(&mut stream, key);
    drop(place);
    let (target, session) = match proved {
        Ok(proved) => proved,
        Err(error) => {
            tracing::warn!(%from, "a connection to the portal link was refused: {error}");
            return;
        }
    };
    let path = match &target {
        Target::Introduction => dir.join(INTRODUCTION),
        Target::Control => dir.join(CONTROL),
        Target::Entry(name) => entry_socket(dir, name),
    };
    let local = PipeName::at(&path)
        .map_err(|error| error.to_string())
        .and_then(|name| Stream::connect(&name).map_err(|error| error.to_string()));
    let local = match local {
        Ok(local) => local,
        Err(error) => {
            tracing::warn!("the portal link could not reach {}: {error}", target.wire());
            return;
        }
    };
    if stream.set_read_timeout(None).is_err() || stream.set_write_timeout(None).is_err() {
        return;
    }
    // What follows the proof is sealed under keys made from it, so a party on the path reads and changes none of it.
    let Ok(sealed) = session.for_host(stream) else {
        return;
    };
    bridge(crate::pipe::Wire::from(sealed), local);
}

fn prove(stream: &mut TcpStream, key: &Key) -> Result<(Target, Session), link_proof::ProofError> {
    stream.set_nodelay(true)?;
    link_proof::accept(stream, key, PROOF_TIME)
}

/// Copies between a proved, sealed stream and the host's own socket until either ends.
fn bridge(net: crate::pipe::Wire, local: Stream) {
    use crate::pipe::Wire;
    let (net, local) = (Arc::new(net), Arc::new(Wire::from(local)));
    let back = {
        let (net, local) = (Arc::clone(&net), Arc::clone(&local));
        thread::Builder::new()
            .name("canoa-link-back".to_owned())
            .spawn(move || {
                copy(&local, &net);
                // The host has said all it will: the caller sees the end of the stream, and ends its own.
                net.finish();
            })
    };
    if back.is_err() {
        return;
    }
    copy(&net, &local);
    let _ = local.shutdown();
    if let Ok(back) = back {
        let _ = back.join();
    }
    let _ = net.shutdown();
}

fn copy(from: &crate::pipe::Wire, to: &crate::pipe::Wire) {
    let (mut from, mut to) = (from, to);
    let mut buffer = [0_u8; 16 * 1024];
    loop {
        match from.read(&mut buffer) {
            Ok(0) => return,
            Ok(read) => {
                if to.write_all(&buffer[..read]).is_err() {
                    return;
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return,
        }
    }
}

fn answer(
    stream: &Stream,
    store: &TrustStore,
    own: Option<&crate::own::OwnKeys>,
    index: &str,
    ledger: &crate::activity::ActivityLedger,
) {
    use coqui_transport_pipe::ReadTimeout;
    let mut stream = stream;
    let _ = stream.set_read_timeout(Some(REQUEST_TIME));
    let mut request = Vec::new();
    let mut byte = [0_u8; 1];
    // One request, a line of JSON.
    while request.len() < MAX_REQUEST {
        match stream.read(&mut byte) {
            Ok(1) if byte[0] != b'\n' => request.push(byte[0]),
            _ => break,
        }
    }
    let reply = respond(&request, store, own, index, ledger);
    let _ = stream.write_all(reply.as_bytes());
    let _ = stream.write_all(b"\n");
}

/// The line the introduction socket answers `request` with.
pub(crate) fn respond(
    request: &[u8],
    store: &TrustStore,
    own: Option<&crate::own::OwnKeys>,
    index: &str,
    ledger: &crate::activity::ActivityLedger,
) -> String {
    let Ok(request) = serde_json::from_slice::<serde_json::Value>(request) else {
        return serde_json::json!({"error": "not JSON"}).to_string();
    };
    let peer = request.get("peer").and_then(serde_json::Value::as_str);
    let op = request.get("op").and_then(serde_json::Value::as_str);
    if op == Some("activity") {
        return ledger.activity().to_json().to_string();
    }
    if matches!(op, Some("index" | "accept" | "revoke")) {
        ledger.touch();
    }
    match (op, peer) {
        (Some("index"), _) => index.to_owned(),
        (Some("accept"), Some(peer)) => match peers::accept(store, peer) {
            Ok(id) => {
                // The portal asks only for a browser whose person signed in to it, and this host is that person's alone.
                if let Some(own) = own
                    && let Err(error) = own.set(&id.to_string(), true)
                {
                    let _ = peers::revoke(store, peer);
                    return serde_json::json!({"error": format!("the key could not be marked as the person's own: {error}")}).to_string();
                }
                serde_json::json!({"ok": true, "peer": id.to_string()}).to_string()
            }
            Err(error) => serde_json::json!({"error": error.to_string()}).to_string(),
        },
        (Some("revoke"), Some(peer)) => match peers::revoke(store, peer) {
            Ok(found) => {
                if let Some(own) = own {
                    let _ = own.set(peer.trim(), false);
                }
                serde_json::json!({"ok": found}).to_string()
            }
            Err(error) => serde_json::json!({"error": error.to_string()}).to_string(),
        },
        _ => serde_json::json!({"error": "not an operation"}).to_string(),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use alloc::sync::Arc;
    use core::sync::atomic::{AtomicBool, Ordering};
    use core::time::Duration;
    use std::io::{Read, Write};
    use std::path::Path;

    use super::{Admission, Groups, check_account_of};

    fn ask(
        store: &coqui_peer_webcrypto::TrustStore,
        ledger: &crate::activity::ActivityLedger,
        request: &str,
    ) -> serde_json::Value {
        let line = super::respond(request.as_bytes(), store, None, "{}", ledger);
        serde_json::from_str(&line).expect("a line of JSON")
    }

    #[test]
    fn the_introduction_socket_says_what_holds_the_host_and_how_long_nothing_has() {
        let dir = std::env::temp_dir().join(format!("canoa-activity-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("made");
        let store = coqui_peer_webcrypto::TrustStore::open(&dir).expect("a store");
        let ledger = crate::activity::ActivityLedger::new();
        std::thread::sleep(core::time::Duration::from_millis(40));
        let idle = ask(&store, &ledger, r#"{"op":"activity"}"#);
        assert_eq!(idle["busy"], false);
        assert!(
            idle["idle_ms"].as_u64().is_some_and(|ms| ms >= 40),
            "{idle}"
        );
        // Asking is not using: the answer does not start the idle time again.
        let again = ask(&store, &ledger, r#"{"op":"activity"}"#);
        assert!(again["idle_ms"].as_u64() >= idle["idle_ms"].as_u64());
        let _terminal = ledger.hold(crate::activity::kind::TERMINAL);
        let _turn = ledger.hold_for(crate::activity::kind::TURN, "Claude");
        let busy = ask(&store, &ledger, r#"{"op":"activity"}"#);
        assert_eq!(busy["busy"], true);
        assert_eq!(busy["idle_ms"], 0);
        let reasons = busy["reasons"].as_array().expect("reasons");
        assert!(
            reasons
                .iter()
                .any(|reason| reason["kind"] == "turn" && reason["detail"] == "Claude")
        );
        assert!(reasons.iter().any(|reason| reason["kind"] == "terminal"));
        let read = canoa::instance_controller::Activity::from_json(&busy).expect("an activity");
        assert!(read.busy);
        std::fs::remove_dir_all(&dir).expect("cleaned");
    }

    #[test]
    fn a_request_of_the_portal_counts_as_a_use_of_the_host_and_asking_for_activity_does_not() {
        let dir = std::env::temp_dir().join(format!("canoa-touch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("made");
        let store = coqui_peer_webcrypto::TrustStore::open(&dir).expect("a store");
        let ledger = crate::activity::ActivityLedger::new();
        std::thread::sleep(core::time::Duration::from_millis(80));
        ask(&store, &ledger, r#"{"op":"activity"}"#);
        assert!(ledger.idle_for() >= core::time::Duration::from_millis(80));
        let index = ask(&store, &ledger, r#"{"op":"index"}"#);
        assert!(index.is_object());
        assert!(
            ledger.idle_for() < core::time::Duration::from_millis(80),
            "a host that has just introduced itself is not idle"
        );
        std::fs::remove_dir_all(&dir).expect("cleaned");
    }

    #[test]
    fn root_in_a_namespace_that_maps_it_to_someone_is_that_someone_and_root_in_none_is_root() {
        let dir = Path::new("/run/canoa/alice");
        let check =
            |uid, map, name, owner, min| super::check_namespace_of(uid, map, name, dir, owner, min);
        let mapped = "         0 2200000000      65536\n";
        // The person's root is accepted: it is 2200000000 outside, above the lowest id and not a system one.
        assert!(check(0, mapped, Some("alice"), Some(0), 1000).is_ok());
        // Root in no namespace of its own: the identity map.
        for identity in ["         0          0 4294967295\n", "0 0 1\n"] {
            let why = check(0, identity, Some("alice"), Some(0), 1000).expect_err("root");
            assert!(why.contains("runs as root"), "{why}");
        }
        // An id the namespace maps to the ends of the ranges nobody has, or below the lowest.
        for (map, why) in [
            ("0 65534 1\n", "system"),
            ("0 61184 1\n", "system"),
            ("0 4294967295 1\n", "system"),
            ("0 999 1\n", "below"),
            ("0 4294967296 1\n", "not a user id"),
        ] {
            let said = check(0, map, Some("alice"), Some(0), 1000).expect_err(map);
            assert!(said.contains(why), "{map}: {said}");
        }
        // The rules of the id apply to the id outside: 1000 inside is 2200001000 outside.
        let sudo = "0 2200000000 65536\n";
        assert!(check(1000, sudo, Some("alice"), Some(1000), 1000).is_ok());
        // An id the map does not cover is nobody's.
        assert!(check(70000, sudo, Some("alice"), Some(70000), 1000).is_err());
        assert!(check(0, "", Some("alice"), Some(0), 1000).is_err());
        // Without a namespace an ordinary user passes by the same rules as before, and root does not.
        assert!(check(1001, "0 0 4294967295\n", Some("alice"), Some(1001), 1000).is_ok());
        assert!(check(999, "0 0 4294967295\n", Some("alice"), Some(999), 1000).is_err());
        // The name and the folder are checked as they are without a namespace; no group is asked for.
        assert!(check(0, mapped, Some("bob"), Some(0), 1000).is_err());
        assert!(check(0, mapped, None, Some(0), 1000).is_err());
        assert!(check(0, mapped, Some("alice"), Some(1), 1000).is_err());
        assert!(check(0, mapped, Some("alice"), None, 1000).is_err());
    }

    #[test]
    fn a_link_is_named_by_its_port_or_its_address_and_port() {
        use super::parse_link;
        assert_eq!(
            parse_link("tcp:7870").expect("a port"),
            "0.0.0.0:7870".parse().expect("an address")
        );
        assert_eq!(
            parse_link("tcp:127.0.0.1:0").expect("an address"),
            "127.0.0.1:0".parse().expect("an address")
        );
        assert_eq!(
            parse_link("tcp:[::1]:7870").expect("an address"),
            "[::1]:7870".parse().expect("an address")
        );
        for bad in ["7870", "tcp:", "tcp:host:1", "udp:7870", "tcp:70000"] {
            assert!(parse_link(bad).is_err(), "{bad}");
        }
    }

    /// A folder whose sockets answer whatever they are sent, upper-cased and led by their own name, and the link that reaches them.
    fn linked(
        tag: &str,
        key: &crate::link_proof::Key,
    ) -> (std::path::PathBuf, core::net::SocketAddr, Arc<AtomicBool>) {
        use coqui_transport_pipe::{Listener, PipeName, ReadTimeout as _};
        let dir = std::env::temp_dir().join(format!("canoa-link-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(super::ENTRIES)).expect("made");
        let stopped = Arc::new(AtomicBool::new(false));
        for socket in [
            dir.join(super::INTRODUCTION),
            dir.join(super::CONTROL),
            super::entry_socket(&dir, "Claude"),
        ] {
            let listener = Listener::builder()
                .name(PipeName::at(&socket).expect("a name"))
                .socket_mode(0o666)
                .build()
                .expect("listening");
            let stopped = Arc::clone(&stopped);
            let which = socket
                .file_name()
                .expect("a name")
                .to_string_lossy()
                .into_owned();
            std::thread::spawn(move || {
                while !stopped.load(Ordering::SeqCst) {
                    let Ok(stream) = listener.accept_timeout(Some(Duration::from_millis(20)))
                    else {
                        continue;
                    };
                    let which = which.clone();
                    std::thread::spawn(move || {
                        let mut stream = &stream;
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                        let mut buffer = [0_u8; 64];
                        while let Ok(read) = stream.read(&mut buffer) {
                            if read == 0 {
                                break;
                            }
                            let mut reply = format!("{which}:").into_bytes();
                            reply.extend(buffer[..read].to_ascii_uppercase());
                            if stream.write_all(&reply).is_err() {
                                break;
                            }
                        }
                    });
                }
            });
        }
        let sockets = super::PortalSockets::new(&dir, 0).with_link(super::TcpLink::new(
            "127.0.0.1:0".parse().expect("an address"),
            key.clone(),
        ));
        let address = super::serve_link(&sockets, Arc::clone(&stopped))
            .expect("bound")
            .expect("a link");
        (dir, address, stopped)
    }

    fn through(
        address: core::net::SocketAddr,
        key: &crate::link_proof::Key,
        target: &crate::link_proof::Target,
        says: &str,
    ) -> std::io::Result<String> {
        let mut stream = std::net::TcpStream::connect(address)?;
        let session = crate::link_proof::open(&mut stream, key, target, Duration::from_secs(5))
            .map_err(|error| std::io::Error::other(error.to_string()))?;
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        let sealed = session.for_portal(stream)?;
        (&sealed).write_all(says.as_bytes())?;
        let mut answer = [0_u8; 64];
        let read = (&sealed).read(&mut answer)?;
        Ok(String::from_utf8_lossy(&answer[..read]).into_owned())
    }

    #[test]
    fn a_caller_that_proves_it_holds_the_key_reaches_the_socket_it_asked_for_and_nothing_else_does()
    {
        use crate::link_proof::{Key, Target};
        let key = Key::random().expect("a key");
        let (dir, address, stopped) = linked("proof", &key);
        for (target, socket) in [
            (Target::Introduction, "portal.sock"),
            (Target::Control, "control.sock"),
            (Target::Entry("Claude".to_owned()), "Claude.sock"),
        ] {
            assert_eq!(
                through(address, &key, &target, "hi").expect("answered"),
                format!("{socket}:HI"),
                "{target:?}"
            );
        }
        // Another key is refused.
        let other = Key::random().expect("a key");
        assert!(through(address, &other, &Target::Introduction, "hi").is_err());
        // A caller that never proves anything holds nothing up: the next one is served while it waits.
        let idle = std::net::TcpStream::connect(address).expect("connected");
        assert_eq!(
            through(address, &key, &Target::Introduction, "again").expect("answered"),
            "portal.sock:AGAIN"
        );
        // An entry that does not exist ends the connection with nothing said.
        assert!(
            through(address, &key, &Target::Entry("Nobody".to_owned()), "hi")
                .unwrap_or_default()
                .is_empty()
        );
        drop(idle);
        stopped.store(true, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(100));
        std::fs::remove_dir_all(&dir).expect("cleaned");
    }

    #[test]
    fn a_caller_that_proves_the_key_but_sends_plain_bytes_is_served_nothing() {
        use crate::link_proof::{Key, Target, open};
        let key = Key::random().expect("a key");
        let (dir, address, stopped) = linked("plain", &key);
        let mut stream = std::net::TcpStream::connect(address).expect("connected");
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("a timeout");
        let _session = open(
            &mut stream,
            &key,
            &Target::Introduction,
            Duration::from_secs(5),
        )
        .expect("the proof is right");
        // What a party on the path could say once the proof is over: the host's socket is never asked.
        stream.write_all(b"{\"op\":\"accept\"}\n").expect("sent");
        let mut answer = Vec::new();
        let ended = stream.read_to_end(&mut answer);
        assert!(
            !String::from_utf8_lossy(&answer).contains("portal.sock"),
            "the host answered a plain request: {answer:?} {ended:?}"
        );
        stopped.store(true, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(100));
        std::fs::remove_dir_all(&dir).expect("cleaned");
    }

    /// One address must not be able to fill every place.
    const _: () = assert!(super::PROVING_PER_SOURCE < super::PROVING);

    #[test]
    fn one_address_cannot_take_every_place_among_the_connections_that_are_proving() {
        use crate::link_proof::{Key, Target};
        let key = Key::random().expect("a key");
        let (dir, address, stopped) = linked("source", &key);
        let connect = |wait: Duration| -> std::io::Result<std::net::TcpStream> {
            let mut stream = std::net::TcpStream::connect(address)?;
            stream.set_read_timeout(Some(wait))?;
            // A connection with a place is sent the host's nonce at once.
            stream.read_exact(&mut [0_u8; 16])?;
            Ok(stream)
        };
        let mut held = Vec::new();
        for _ in 0..super::PROVING_PER_SOURCE {
            held.push(connect(Duration::from_secs(5)).expect("a place"));
        }
        assert!(
            connect(Duration::from_millis(600)).is_err(),
            "a ninth from one address was given a place"
        );
        // A place given back is taken again: the host sees its caller go and frees it.
        drop(held.pop());
        let mut again = None;
        for _ in 0..40 {
            if let Ok(stream) = connect(Duration::from_millis(250)) {
                again = Some(stream);
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(again.is_some(), "a place that was given back was not free");
        drop(held);
        drop(again);
        assert_eq!(
            through(address, &key, &Target::Introduction, "x").unwrap_or_default(),
            "portal.sock:X"
        );
        stopped.store(true, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(100));
        std::fs::remove_dir_all(&dir).expect("cleaned");
    }

    #[test]
    fn a_connection_whose_thread_could_not_start_gives_its_place_back() {
        let proving = Arc::new(super::Proving::default());
        let source: core::net::IpAddr = "10.0.0.1".parse().expect("an address");
        for _ in 0..(super::PROVING_PER_SOURCE * 3) {
            let place = proving.enter(source).expect("a place");
            super::launch(
                place,
                |_task| Err(std::io::Error::other("no thread")),
                |_place| {},
            );
        }
        let places: Vec<_> = (0..super::PROVING_PER_SOURCE)
            .map(|_| proving.enter(source).expect("every place was given back"))
            .collect();
        assert!(proving.enter(source).is_err(), "the cap of one address");
        assert!(
            proving
                .enter("10.0.0.2".parse().expect("an address"))
                .is_ok(),
            "another address has places"
        );
        drop(places);
        assert!(proving.enter(source).is_ok());
    }

    #[test]
    fn the_entries_of_a_portal_host_listen_on_its_sockets() {
        let dir = std::env::temp_dir().join(format!("canoa-adapt-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("made");
        let text = "[host.agents.Claude]
harness = \"claude\"

[host.agents.Mine]
program = \"agent\"
listen = \"127.0.0.1:0\"
";
        let config = crate::config::Config::from_str_in(text, &dir).expect("parses");
        let sockets = super::PortalSockets::new(dir.clone(), 1000);
        let adapted = super::adapt(&config, &sockets).expect("adapted");
        for name in ["Claude", "Mine"] {
            let entry = adapted
                .entries
                .iter()
                .find(|entry| entry.name == name)
                .expect(name);
            assert!(
                matches!(entry.listen, crate::config::Listen::Pipe(_)),
                "{name} listens on a socket of the portal"
            );
        }
        std::fs::remove_dir_all(&dir).expect("cleaned");
    }

    #[test]
    fn a_host_runs_for_a_portal_only_as_the_account_whose_folder_it_is_and_who_may_have_one() {
        let dir = Path::new("/run/canoa/alice");
        let (mine, other): (Vec<u32>, Vec<u32>) = (vec![1001, 2000], vec![1001]);
        let team = vec![2000];
        let ok = |uid, name, owner, min, own: &[u32], allowed: &[u32], named| {
            let groups = Groups {
                own,
                allowed,
                named,
            };
            check_account_of(uid, name, dir, owner, min, (Admission::Groups, &groups))
        };
        assert!(ok(1001, Some("alice"), Some(1001), 1000, &mine, &team, 1).is_ok());
        assert!(
            ok(
                486_801_112,
                Some("alice"),
                Some(486_801_112),
                1000,
                &mine,
                &team,
                1
            )
            .is_ok(),
            "a directory's large ids are people"
        );
        for (uid, name, owner, min, own, allowed, named) in [
            (0, Some("alice"), Some(0), 1000, &mine, &team, 1),
            (0, Some("root"), Some(0), 0, &mine, &team, 1),
            (999, Some("alice"), Some(999), 1000, &mine, &team, 1),
            (65534, Some("alice"), Some(65534), 1000, &mine, &team, 1),
            (61184, Some("alice"), Some(61184), 1000, &mine, &team, 1),
            (65535, Some("alice"), Some(65535), 1000, &mine, &team, 1),
            (1001, Some("bob"), Some(1001), 1000, &mine, &team, 1),
            (1001, None, Some(1001), 1000, &mine, &team, 1),
            (1001, Some("alice"), Some(1002), 1000, &mine, &team, 1),
            (1001, Some("alice"), None, 1000, &mine, &team, 1),
            (1001, Some("alice"), Some(1001), 1000, &other, &team, 1),
            (1001, Some("alice"), Some(1001), 1000, &mine, &Vec::new(), 0),
            (1001, Some("alice"), Some(1001), 1000, &mine, &Vec::new(), 1),
        ] {
            assert!(
                ok(uid, name, owner, min, own, allowed, named).is_err(),
                "{uid} {name:?} {owner:?}"
            );
        }
        let groups = Groups {
            own: &mine,
            allowed: &team,
            named: 1,
        };
        assert!(
            check_account_of(
                1001,
                Some("alice"),
                Path::new("/run/canoa/alice/"),
                Some(1001),
                1000,
                (Admission::Groups, &groups)
            )
            .is_ok()
        );
    }

    #[test]
    fn any_account_admission_asks_for_no_group_and_keeps_the_user_id_rules() {
        let dir = Path::new("/run/canoa/alice");
        let none = Groups {
            own: &[],
            allowed: &[],
            named: 0,
        };
        let any = |uid, name, owner, min| {
            check_account_of(uid, name, dir, owner, min, (Admission::Any, &none))
        };
        assert!(any(1001, Some("alice"), Some(1001), 1000).is_ok());
        for (uid, name, owner, min) in [
            (0, Some("alice"), Some(0), 0),
            (999, Some("alice"), Some(999), 1000),
            (65534, Some("alice"), Some(65534), 1000),
            (61184, Some("alice"), Some(61184), 1000),
            (1001, Some("bob"), Some(1001), 1000),
            (1001, Some("alice"), Some(1002), 1000),
        ] {
            assert!(any(uid, name, owner, min).is_err(), "{uid} {name:?}");
        }
        let by_group = check_account_of(
            1001,
            Some("alice"),
            dir,
            Some(1001),
            1000,
            (Admission::Groups, &none),
        );
        assert!(by_group.unwrap_err().contains("--portal-admit any"));
    }

    #[test]
    fn a_group_is_found_by_its_whole_name_and_its_id() {
        use super::gid_in_line;
        let line = "build team:x:2000:alice,bob\n";
        assert_eq!(gid_in_line(line, "build team"), Some(2000));
        assert_eq!(gid_in_line(line, "build"), None);
        assert_eq!(gid_in_line(line, "team"), None);
        assert_eq!(gid_in_line("short:x", "short"), None);
    }

    #[test]
    fn a_group_name_with_a_space_is_checked_by_id_against_the_system() {
        // The first group of this process, whatever its name holds; the ids are what the check compares.
        let own = super::own_gids().expect("ids");
        assert!(!own.is_empty());
        let text = std::fs::read_to_string("/etc/group").unwrap_or_default();
        let named = text.lines().find_map(|line| {
            let mut fields = line.split(':');
            let name = fields.next()?;
            let gid: u32 = fields.nth(1)?.parse().ok()?;
            (own.contains(&gid) && !name.is_empty()).then(|| (name.to_owned(), gid))
        });
        if let Some((name, gid)) = named {
            assert_eq!(super::gid_of(&name), Some(gid));
        }
        assert_eq!(super::gid_of("no such group, with spaces"), None);
    }
}

#[cfg(test)]
mod own_tests {
    use coqui_peer_webcrypto::{KeyMaterial, TrustStore};

    use crate::own::OwnKeys;

    fn key(tag: u8) -> KeyMaterial {
        KeyMaterial::new("noise", "PUBLIC KEY", vec![tag; 32]).expect("a key")
    }

    fn ask(
        store: &TrustStore,
        own: Option<&OwnKeys>,
        request: &serde_json::Value,
    ) -> serde_json::Value {
        let ledger = crate::activity::ActivityLedger::new();
        let line = super::respond(request.to_string().as_bytes(), store, own, "{}", &ledger);
        serde_json::from_str(&line).expect("a line of JSON")
    }

    #[test]
    fn a_key_the_portal_accepts_is_marked_as_the_persons_own_and_the_mark_goes_with_the_key() {
        let dir = std::env::temp_dir().join(format!("canoa-portal-own-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("trust")).expect("a folder");
        let store = TrustStore::open(&dir.join("trust")).expect("a store");
        let own = OwnKeys::at(&dir);
        let (browser, other) = (key(1), key(2));
        store.record_waiting(&browser, None);
        store.record_waiting(&other, None);
        let id = browser.id().to_string();

        let accepted = ask(
            &store,
            Some(&own),
            &serde_json::json!({"op": "accept", "peer": id}),
        );
        assert_eq!(accepted["ok"], true, "{accepted}");
        assert!(own.contains(&id));
        // A key that waits and was not introduced is not marked.
        assert!(!own.contains(&other.id().to_string()));
        // A refused acceptance marks nothing.
        let again = ask(
            &store,
            Some(&own),
            &serde_json::json!({"op": "accept", "peer": "sha256:00"}),
        );
        assert!(again.get("error").is_some(), "{again}");
        assert_eq!(own.list().len(), 1);

        let revoked = ask(
            &store,
            Some(&own),
            &serde_json::json!({"op": "revoke", "peer": id}),
        );
        assert_eq!(revoked["ok"], true, "{revoked}");
        assert!(own.list().is_empty());
        std::fs::remove_dir_all(&dir).expect("cleaned");
    }

    #[test]
    fn the_keys_a_host_accepted_before_the_portal_marked_keys_are_marked_when_it_starts() {
        let dir = std::env::temp_dir().join(format!("canoa-portal-old-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("trust")).expect("a folder");
        let store = TrustStore::open(&dir.join("trust")).expect("a store");
        let own = OwnKeys::at(&dir);
        let (old, waiting) = (key(3), key(4));
        store.accept_key(&old).expect("accepted");
        store.record_waiting(&waiting, None);

        super::mark_accepted(&store, Some(&own));
        assert!(own.contains(&old.id().to_string()));
        assert!(!own.contains(&waiting.id().to_string()));
        std::fs::remove_dir_all(&dir).expect("cleaned");
    }
}
