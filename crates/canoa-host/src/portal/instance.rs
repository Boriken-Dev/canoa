//! One host per user: started when a user signs in and uses it, stopped when nobody has for a while and the host itself says it is
//! idle.
//!
//! What starts and stops a host is a provider of the `instance_controller` kind (`canoa::instance_controller`): the portal asks it
//! for the person's instance and is told where to reach it. [`Systemd`] is the provider that runs the host as the person's own
//! account through systemd.
//!
//! Each user's host has a state of its own, and no lock is held across a call to a controller or a socket for longer than that
//! user's own start or stop: one user's slow host never delays another's.

use alloc::sync::Arc;
use canoa::reach::HostReach;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use core::time::Duration;
use std::collections::HashMap;
use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::Instant;

use canoa::instance_controller::{
    Activity, ControllerInfo, InstanceController, Link, LinkKind, LinkSecret, Listed,
    RemoveStorage, Start, Started, State, Status, StatusOf, Stop, Storage, StorageState, bad_value,
    unavailable, unsupported,
};
use coqui_acp_api::guatiao::library::ProviderError;
use coqui_acp_api::guatiao::{FromValue, Provider, Schema, Status as Code, ToValue};
use coqui_transport_pipe::{PipeName, Stream};

use super::people::People;
use super::signin::valid_user;
use crate::link_proof::{self, Key, Target};
use crate::pipe::Wire;
use crate::portal_link::{CONTROL, INTRODUCTION, entry_socket};
use crate::spawn::{Command, Stdio};

/// The longest answer the introduction socket is read for.
const MAX_ANSWER: usize = canoa::instance_controller::MAX_ACTIVITY_BYTES;
/// How long a started host is asked again for its socket.
const POLL: Duration = Duration::from_millis(100);
/// How long one request to the introduction socket may take in all, however its answer arrives.
const CALL_TIME: Duration = Duration::from_secs(5);
/// How long a connection to a host's address may take to be made and proved.
const LINK_TIME: Duration = Duration::from_secs(5);

fn default_socket_dir() -> String {
    "/run/canoa".to_owned()
}

fn default_unit() -> String {
    "canoa@{user}.service".to_owned()
}

fn default_systemctl() -> String {
    "systemctl".to_owned()
}

const fn default_timeout() -> u64 {
    60
}

/// What the `system` controller is configured with (`[instances.settings]` of the portal's file).
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
#[non_exhaustive]
pub struct SystemSettings {
    /// Where each user's host keeps its sockets, `DIR/USER`: an absolute path.
    #[map(default = default_socket_dir())]
    pub socket_dir: String,
    /// The unit of a user's host, `{user}` standing for the account.
    #[map(default = default_unit())]
    pub unit: String,
    /// The program that starts and stops it.
    #[map(default = default_systemctl())]
    pub systemctl: String,
    /// A command put before `systemctl` to start and stop, for a machine with no polkit rule.
    #[map(default)]
    pub elevate: Vec<String>,
    /// The program that lists and asks after units, which needs no privilege: `systemctl` unless a helper stands in for it.
    pub list: Option<String>,
    /// How long a call to `systemctl` may take before it is ended.
    #[map(default = default_timeout())]
    pub timeout_seconds: u64,
}

impl Default for SystemSettings {
    fn default() -> Self {
        Self {
            socket_dir: default_socket_dir(),
            unit: default_unit(),
            systemctl: default_systemctl(),
            elevate: Vec::new(),
            list: None,
            timeout_seconds: default_timeout(),
        }
    }
}

/// systemd's template unit, `canoa@USER.service`, started and stopped with `systemctl`. The portal runs as a service user with
/// no rights of its own, so `start` and `stop` are what a polkit rule or a root helper allows it for those units and nothing
/// more (`elevate` puts a command, such as `sudo -n`, before `systemctl`; `systemctl` may then be the helper, which takes
/// the same words). The host runs as the person's account, in `socket_dir/USER`, so the sockets in it are the person's.
#[derive(Clone, Debug, PartialEq, Eq, Provider)]
#[provider(InstanceController, id = "system", config = SystemSettings, crate = ::coqui_acp_api::guatiao)]
pub struct Systemd {
    /// Where each user's host keeps its sockets, `DIR/USER`.
    pub socket_dir: PathBuf,
    /// The `systemctl` program.
    pub systemctl: PathBuf,
    /// A command put before `systemctl` for `start` and `stop`; listing runs without it, and without `systemctl` being the
    /// helper, which takes only those two words.
    pub elevate: Vec<OsString>,
    /// The unit's name, `{user}` standing for the account.
    pub unit: String,
    /// The program that lists the running units, which needs no privilege.
    pub list: PathBuf,
    /// How long a call may take before it is ended.
    pub timeout: Duration,
}

impl From<SystemSettings> for Systemd {
    fn from(settings: SystemSettings) -> Self {
        let systemctl = PathBuf::from(&settings.systemctl);
        Self {
            socket_dir: PathBuf::from(settings.socket_dir),
            list: settings
                .list
                .map_or_else(|| PathBuf::from("systemctl"), PathBuf::from),
            systemctl,
            elevate: settings.elevate.into_iter().map(OsString::from).collect(),
            unit: settings.unit,
            timeout: Duration::from_secs(settings.timeout_seconds),
        }
    }
}

impl Systemd {
    /// `systemctl` and the unit `canoa@{user}.service`, with sockets in `/run/canoa`.
    #[must_use]
    pub fn new() -> Self {
        Self::from(SystemSettings::default())
    }

    /// Runs `command` for at most `timeout`: its output, or an error after ending it.
    fn output(&self, command: &mut Command) -> io::Result<(bool, Vec<u8>, Vec<u8>)> {
        let mut child = command.spawn()?;
        let until = Instant::now() + self.timeout;
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            if Instant::now() >= until {
                let _ = child.kill();
                let _ = child.wait();
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "systemctl took too long",
                ));
            }
            thread::sleep(Duration::from_millis(25));
        };
        let (mut out, mut err) = (Vec::new(), Vec::new());
        if let Some(mut stream) = child.stdout.take() {
            let _ = stream.read_to_end(&mut out);
        }
        if let Some(mut stream) = child.stderr.take() {
            let _ = stream.read_to_end(&mut err);
        }
        Ok((status.success(), out, err))
    }

    fn unit_of(&self, user: &str) -> io::Result<String> {
        if !valid_user(user) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "not a name a unit is made of",
            ));
        }
        Ok(self.unit.replace("{user}", user))
    }

    fn run(&self, verb: &str, unit: &str) -> io::Result<()> {
        let mut words = self.elevate.clone();
        words.push(self.systemctl.clone().into_os_string());
        let mut command = Command::new(&words[0]);
        command
            .args(&words[1..])
            .args([verb, "--no-ask-password", unit])
            .env("PATH", "/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin")
            .stdin(Stdio::Null)
            .stdout(Stdio::Null)
            .stderr(Stdio::Piped);
        let (ok, _, stderr) = self.output(&mut command)?;
        if ok {
            return Ok(());
        }
        Err(io::Error::other(format!(
            "systemctl {verb} {unit}: {}",
            String::from_utf8_lossy(&stderr).trim()
        )))
    }

    /// The users whose unit is active now.
    fn running(&self) -> io::Result<Vec<String>> {
        let pattern = self.unit.replace("{user}", "*");
        let mut command = Command::new(&self.list);
        command
            .args(["list-units", "--plain", "--no-legend", "--state=active"])
            .arg(&pattern)
            .env("PATH", "/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin")
            .stdin(Stdio::Null)
            .stdout(Stdio::Piped)
            .stderr(Stdio::Null);
        let (_, stdout, _) = self.output(&mut command)?;
        let (before, after) = self.unit.split_once("{user}").unwrap_or((&self.unit, ""));
        Ok(String::from_utf8_lossy(&stdout)
            .lines()
            .filter_map(|line| {
                let unit = line.split_whitespace().next()?;
                let user = unit.strip_prefix(before)?.strip_suffix(after)?;
                valid_user(user).then(|| user.to_owned())
            })
            .collect())
    }

    /// What `systemctl is-active` says of `unit`.
    fn activity_of(&self, unit: &str) -> io::Result<String> {
        let mut command = Command::new(&self.list);
        command
            .args(["is-active", unit])
            .env("PATH", "/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin")
            .stdin(Stdio::Null)
            .stdout(Stdio::Piped)
            .stderr(Stdio::Null);
        let (_, stdout, _) = self.output(&mut command)?;
        Ok(String::from_utf8_lossy(&stdout).trim().to_owned())
    }

    /// The account that owns the person's socket folder, which the unit makes for the account it runs the host as.
    fn owner_of(&self, user: &str) -> Option<u32> {
        use std::os::unix::fs::MetadataExt as _;
        std::fs::metadata(self.socket_dir.join(user))
            .ok()
            .map(|meta| meta.uid())
    }

    fn link_of(&self, user: &str, uid: u32) -> Link {
        Link::Socket {
            dir: self.socket_dir.join(user).to_string_lossy().into_owned(),
            maker_uid: uid,
        }
    }
}

impl Default for Systemd {
    fn default() -> Self {
        Self::new()
    }
}

/// A call's failure as the kind says it: a name no unit is made of is the caller's, anything else is the system's.
fn failed(error: &io::Error) -> ProviderError {
    match error.kind() {
        io::ErrorKind::InvalidInput => bad_value(error.to_string()),
        _ => unavailable(error.to_string()),
    }
}

impl InstanceController for Systemd {
    fn describe(&self) -> Result<ControllerInfo, ProviderError> {
        if !self.unit.contains("{user}") {
            return Err(bad_value("unit: needs {user}"));
        }
        if !self.socket_dir.is_absolute() {
            return Err(bad_value("socket_dir: an absolute path"));
        }
        let mut info =
            ControllerInfo::new("systemd", vec![Storage::Persistent], vec![LinkKind::Socket]);
        info.detail = Some(
            "Runs each host as the person's own account, in a unit of the machine's service manager; their home is the account's."
                .to_owned(),
        );
        Ok(info)
    }

    fn start(&self, request: Start, _reach: &dyn HostReach) -> Result<Started, ProviderError> {
        if request.storage != Storage::Persistent {
            return Err(unsupported(
                "the system controller has no instance store: a person's files are their account's",
            ));
        }
        if request.id_map.is_some() {
            return Err(unsupported(
                "the system controller maps no ids: the host runs as the person's own account",
            ));
        }
        let uid = request.person.uid().ok_or_else(|| {
            bad_value(
                "the system controller needs the person's account id, a key of the form uid:N",
            )
        })?;
        let unit = self
            .unit_of(&request.person.name)
            .map_err(|error| failed(&error))?;
        self.run("start", &unit).map_err(|error| failed(&error))?;
        Ok(Started::at(self.link_of(&request.person.name, uid)))
    }

    fn stop(&self, request: Stop, _reach: &dyn HostReach) -> Result<(), ProviderError> {
        let unit = self
            .unit_of(&request.name)
            .map_err(|error| failed(&error))?;
        self.run("stop", &unit).map_err(|error| failed(&error))
    }

    fn status(&self, request: StatusOf, _reach: &dyn HostReach) -> Result<Status, ProviderError> {
        let unit = self
            .unit_of(&request.name)
            .map_err(|error| failed(&error))?;
        let said = self.activity_of(&unit).map_err(|error| failed(&error))?;
        let state = match said.as_str() {
            "active" | "reloading" => State::Running,
            "activating" => State::Starting,
            "deactivating" => State::Stopping,
            "failed" => State::Failed,
            _ => State::Absent,
        };
        let mut status = Status::of(state);
        if state == State::Running
            && let Some(uid) = request
                .person_key
                .strip_prefix("uid:")
                .and_then(|uid| uid.parse().ok())
                .or_else(|| self.owner_of(&request.name))
        {
            status.link = Some(self.link_of(&request.name, uid));
        }
        status.storage = Some(StorageState::new(Storage::Persistent, true));
        Ok(status)
    }

    /// The units running now. A unit says only its user's name: the key is `name:NAME` and the slot 0.
    fn list(&self, _reach: &dyn HostReach) -> Result<Vec<Listed>, ProviderError> {
        let users = self.running().map_err(|error| failed(&error))?;
        Ok(users
            .into_iter()
            .map(|user| {
                Listed::new(
                    format!("name:{user}"),
                    user,
                    0,
                    State::Running,
                    StorageState::new(Storage::Persistent, true),
                )
            })
            .collect())
    }

    fn remove_storage(
        &self,
        _request: RemoveStorage,
        _reach: &dyn HostReach,
    ) -> Result<(), ProviderError> {
        Err(unsupported(
            "a person's home is their account's: the system controller removes no storage",
        ))
    }
}

/// A provider's error as the portal's own: what a caller of an instance reads, and the kind of failure.
fn io_error(error: &ProviderError) -> io::Error {
    let kind = if error.status == Code::GUATIAO_ERR_BAD_VALUE {
        io::ErrorKind::InvalidInput
    } else if error.status == Code::GUATIAO_ERR_UNSUPPORTED {
        io::ErrorKind::Unsupported
    } else if error.status == Code::GUATIAO_ERR_GONE {
        io::ErrorKind::ConnectionRefused
    } else {
        io::ErrorKind::Other
    };
    let message = match error.message() {
        "" => "the instance controller refused",
        words => words,
    };
    io::Error::new(kind, message.to_owned())
}

/// Connects to `path`, a socket the portal dials for a person whose host the system says is made by user id `uid`, and says it
/// only when the process that made the socket runs as that user. The person's own folder holds the path and so can make a link
/// in it to another person's socket; whoever is there is that other person's host, and is turned away here.
///
/// # Errors
///
/// When the socket cannot be reached, or was made by another user.
pub fn dial(path: &Path, uid: u32) -> io::Result<Stream> {
    let name = PipeName::at(path).map_err(|error| io::Error::other(error.to_string()))?;
    let stream = Stream::connect(&name).map_err(|error| io::Error::other(error.to_string()))?;
    let made_by = stream
        .peer()?
        .user
        .and_then(|user| user.parse::<u32>().ok());
    if made_by != Some(uid) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "the socket was not made by the person it was dialed for",
        ));
    }
    Ok(stream)
}

/// Opens `target` of the host `link` names, for a person whose host's sockets must have been made by user id `maker_uid` (a
/// socket link) or whose host proves it holds `secret` (a TCP link). Whoever answers on the other end has been shown to be that
/// person's host, or the connection is not made.
///
/// # Errors
///
/// When the host cannot be reached, is not the person's, or a TCP link has no key.
pub fn open(link: &Link, secret: Option<&LinkSecret>, target: &Target) -> io::Result<Wire> {
    match link {
        Link::Socket { dir, maker_uid } => {
            let dir = Path::new(dir);
            let path = match target {
                Target::Introduction => dir.join(INTRODUCTION),
                Target::Control => dir.join(CONTROL),
                Target::Entry(name) => entry_socket(dir, name),
            };
            dial(&path, *maker_uid).map(Wire::Pipe)
        }
        Link::Tcp { address, port } => {
            let secret = secret.ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "a host reached over TCP is not known without its key",
                )
            })?;
            let key = Key::from_hex(&secret.hex)
                .map_err(|why| io::Error::new(io::ErrorKind::InvalidData, why))?;
            let found = std::net::ToSocketAddrs::to_socket_addrs(&(address.as_str(), *port))?
                .next()
                .ok_or_else(|| {
                    io::Error::new(io::ErrorKind::NotFound, "no address for the host")
                })?;
            let mut stream = std::net::TcpStream::connect_timeout(&found, LINK_TIME)?;
            stream.set_nodelay(true)?;
            // The host is the person's only when it proves it holds the key made for this start: another process that took the
            // address cannot. What follows is sealed under keys made from that proof.
            let session = link_proof::open(&mut stream, &key, target, LINK_TIME).map_err(
                |error| match error {
                    link_proof::ProofError::Io(error) => error,
                    refused @ link_proof::ProofError::Refused(_) => {
                        io::Error::new(io::ErrorKind::PermissionDenied, refused.to_string())
                    }
                },
            )?;
            stream.set_read_timeout(None)?;
            stream.set_write_timeout(None)?;
            Ok(Wire::from(session.for_portal(stream)?))
        }
        _ => Err(io::Error::from(io::ErrorKind::Unsupported)),
    }
}

/// Where a person's host is reached: its link, the key a TCP link is proved with, and the key and slot of the person both were made
/// for. A name the directory gives to another account is another person, and nothing made for the first is used for them.
#[derive(Clone)]
struct Reach {
    link: Link,
    secret: Option<LinkSecret>,
    who: (String, u32),
}

/// What the portal knows of one user's host.
#[derive(Default)]
struct Slot {
    relays: AtomicUsize,
    /// Whether the host is up, as far as the portal knows: counted against `max_hosts`.
    up: AtomicBool,
    last: Mutex<Option<Instant>>,
    /// Where the host is reached and the key its link is proved with, from the last start or the controller's word, and the person
    /// they were made for.
    reach: Mutex<Option<Reach>>,
    /// The person's key and slot, as the controller knows them.
    who: Mutex<Option<(String, u32)>>,
    /// Held while this user's host is started or stopped, and nowhere else.
    op: Mutex<()>,
}

/// What the portal knows of each user's host: who is using it, and since when nobody has.
pub struct Instances {
    controller: Arc<dyn InstanceController>,
    idle: Duration,
    start_wait: Duration,
    max_relays: usize,
    max_hosts: usize,
    people: People,
    /// Hosts up or being started: one count, so that starts by different people cannot together pass `max_hosts`.
    hosts: AtomicUsize,
    slots: Mutex<HashMap<String, Arc<Slot>>>,
}

impl core::fmt::Debug for Instances {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Instances").finish_non_exhaustive()
    }
}

/// A user's host in use: the instance is not stopped for being idle while one lives.
#[derive(Debug)]
pub struct Lease {
    slot: Arc<Slot>,
}

impl core::fmt::Debug for Slot {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Slot").finish_non_exhaustive()
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        self.slot.relays.fetch_sub(1, Ordering::SeqCst);
        *self
            .slot
            .last
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
    }
}

impl Instances {
    /// Hosts started by `controller`, stopped after `idle` with nobody using them (and the host not busy), given `start_wait` to
    /// start, at most `max_relays` open for a user and `max_hosts` running, for the people `people` describes.
    #[must_use]
    pub fn new(
        controller: Arc<dyn InstanceController>,
        idle: Duration,
        start_wait: Duration,
        max_relays: usize,
        max_hosts: usize,
        people: People,
    ) -> Arc<Self> {
        Arc::new(Self {
            controller,
            idle,
            start_wait,
            max_relays,
            max_hosts,
            people,
            hosts: AtomicUsize::new(0),
            slots: Mutex::new(HashMap::new()),
        })
    }

    /// Opens `target` of the host of `user`, the account of user id `uid`, which the portal must have reached once already for that
    /// person: a socket made by the user id the controller said, or a TCP address that proves it holds the key made for the host's
    /// start.
    ///
    /// # Errors
    ///
    /// When no link of this person's host is known (one made for another person under the same name is not), or the host cannot be
    /// reached or is not the person's.
    pub fn connect(&self, user: &str, uid: u32, target: &Target) -> io::Result<Wire> {
        let who = self.people.identity(user, uid)?;
        let slot = self.slot(user);
        let reach = lock(&slot.reach)
            .clone()
            .filter(|reach| reach.who == who)
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::NotFound, "no link to this host is known")
            })?;
        open(&reach.link, reach.secret.as_ref(), target)
    }

    fn slot(&self, user: &str) -> Arc<Slot> {
        let mut slots = self.slots.lock().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(slots.entry(user.to_owned()).or_default())
    }

    /// The hosts that already run are counted as used just now, so a portal that started again stops them in time.
    pub fn adopt(&self) {
        let Ok(listed) = self.controller.list(&crate::reach::host()) else {
            return;
        };
        for each in listed {
            if each.state != State::Running || !valid_user(&each.name) {
                continue;
            }
            // A controller that lists an instance by its name alone (the system one) says nothing of the person's slot: the ledger,
            // when the portal keeps one, does.
            let who = self
                .people
                .named(&each.name)
                .filter(|_| each.person_key.starts_with("name:"))
                .unwrap_or((each.person_key, each.slot));
            // An instance is the person's only if the ledger says that person has that slot: the portal reaches none that it did not
            // make for someone it knows.
            if !self.people.agrees(&who.0, who.1) {
                tracing::warn!(
                    "an instance of {} that the ledger of people does not know (slot {}) is not adopted",
                    each.name,
                    who.1
                );
                continue;
            }
            let slot = self.slot(&each.name);
            self.mark_up(&slot);
            *lock(&slot.who) = Some(who);
            *lock(&slot.last) = Some(Instant::now());
        }
    }

    /// Counts the host as up, once.
    fn mark_up(&self, slot: &Slot) {
        if !slot.up.swap(true, Ordering::SeqCst) {
            self.hosts.fetch_add(1, Ordering::SeqCst);
        }
    }

    /// Counts the host as down, once.
    fn mark_down(&self, slot: &Slot) {
        if slot.up.swap(false, Ordering::SeqCst) {
            self.hosts.fetch_sub(1, Ordering::SeqCst);
        }
    }

    /// Makes sure `user`'s host runs and answers, starting it when it does not, and counts one more use of it until the lease
    /// is dropped.
    ///
    /// # Errors
    ///
    /// When the user has too many open already, too many hosts run, or the host could not be started or did not answer in time.
    pub fn acquire(&self, user: &str, uid: u32) -> io::Result<Lease> {
        if !valid_user(user) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "not a user name",
            ));
        }
        let slot = self.slot(user);
        if slot.relays.fetch_add(1, Ordering::SeqCst) >= self.max_relays {
            slot.relays.fetch_sub(1, Ordering::SeqCst);
            return Err(io::Error::other("too many connections open for this user"));
        }
        let lease = Lease {
            slot: Arc::clone(&slot),
        };
        self.ready(user, uid, &slot)?;
        Ok(lease)
    }

    /// Counts a use of `user`'s host that is over in a moment, so that it is not stopped for being idle yet.
    pub fn touch(&self, user: &str) {
        *lock(&self.slot(user).last) = Some(Instant::now());
    }

    /// Where the host of `user`, the person `who`, is: what the portal last learned for that person, or else the controller's word.
    /// What was learned for another person is dropped, and `None` is given when the host runs nowhere known.
    fn reach_for(&self, user: &str, who: &(String, u32), slot: &Slot) -> Option<Reach> {
        {
            let mut held = lock(&slot.reach);
            match held.as_ref() {
                Some(reach) if reach.who == *who => return Some(reach.clone()),
                Some(_) => *held = None,
                None => {}
            }
        }
        let status = self
            .controller
            .status(
                StatusOf::of(who.0.clone(), user, who.1),
                &crate::reach::host(),
            )
            .ok()?;
        let link = status.link.filter(|_| status.state == State::Running)?;
        let reach = Reach {
            link,
            secret: status.secret,
            who: who.clone(),
        };
        *lock(&slot.reach) = Some(reach.clone());
        Some(reach)
    }

    /// The person last served in `slot`, the instance of `user`'s name when nobody was.
    fn who_of(user: &str, slot: &Slot) -> (String, u32) {
        lock(&slot.who)
            .clone()
            .unwrap_or_else(|| (format!("name:{user}"), 0))
    }

    fn ready(&self, user: &str, uid: u32, slot: &Slot) -> io::Result<()> {
        let index = r#"{"op":"index"}"#;
        // Only this user's own start or stop waits on this.
        let _own = slot.op.lock().unwrap_or_else(PoisonError::into_inner);
        let mut start = self.people.start_for(user, uid).inspect_err(|error| {
            tracing::warn!("{user} was given no place: {error}");
        })?;
        let who = (start.person.key.clone(), start.person.slot);
        // A link made for another person (the directory gave this name to a new account) is not this person's.
        {
            let mut held = lock(&slot.reach);
            if held.as_ref().is_some_and(|reach| reach.who != who) {
                *held = None;
            }
        }
        *lock(&slot.who) = Some(who.clone());
        // Taken before the first question, so a stop that is under way ends before this user is told the host is there.
        let mut reach = self.reach_for(user, &who, slot);
        let mut asked_again = false;
        while let Some(found) = reach.take() {
            match ask_reach(&found, index) {
                Ok(_) => {
                    self.mark_up(slot);
                    return Ok(());
                }
                // A socket another user made is not a host to start over.
                Err(error)
                    if error.kind() == io::ErrorKind::PermissionDenied
                        && matches!(found.link, Link::Socket { .. }) =>
                {
                    return Err(error);
                }
                // An address that no longer proves the key it was given is not this person's host, or its key is not the one the
                // portal holds: what was learned is dropped and the controller is asked again, and when it does not settle it the
                // host is started with a key of its own.
                Err(error) if error.kind() == io::ErrorKind::PermissionDenied && !asked_again => {
                    asked_again = true;
                    *lock(&slot.reach) = None;
                    reach = self.reach_for(user, &who, slot);
                }
                Err(_) => {}
            }
        }
        *lock(&slot.reach) = None;
        // The place is taken before the start, in the one count every person's start goes through.
        if !slot.up.load(Ordering::SeqCst) {
            if self.hosts.fetch_add(1, Ordering::SeqCst) >= self.max_hosts {
                self.hosts.fetch_sub(1, Ordering::SeqCst);
                return Err(io::Error::other("too many hosts are running"));
            }
            slot.up.store(true, Ordering::SeqCst);
        }
        start.idle_seconds = self.idle.as_secs();
        let started = match self.controller.start(start.clone(), &crate::reach::host()) {
            Ok(started) => started,
            Err(error) => {
                self.mark_down(slot);
                return Err(io_error(&error));
            }
        };
        let reach = Reach {
            link: started.link.clone(),
            secret: start.secret,
            who,
        };
        *lock(&slot.reach) = Some(reach.clone());
        let until = Instant::now() + self.start_wait;
        loop {
            match ask_reach(&reach, index) {
                Ok(_) => return Ok(()),
                Err(error)
                    if error.kind() == io::ErrorKind::PermissionDenied
                        && matches!(reach.link, Link::Socket { .. }) =>
                {
                    return Err(error);
                }
                // A TCP address that does not prove the key yet may be a host still starting: it is asked until the time is up, and a
                // later request starts over from what the controller says.
                Err(_) => {}
            }
            if Instant::now() >= until {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "the host did not answer after it was started",
                ));
            }
            thread::sleep(POLL);
        }
    }

    /// One request to the introduction socket of the host of `user`, the account of user id `uid`: a line of JSON, answered with a
    /// line of JSON, all within a few seconds however the other end paces its bytes.
    ///
    /// # Errors
    ///
    /// When the socket cannot be reached, was made by another user, or does not answer with JSON in time.
    pub fn ask(&self, user: &str, uid: u32, request: &str) -> io::Result<serde_json::Value> {
        let who = self.people.identity(user, uid)?;
        let slot = self.slot(user);
        let reach = self.reach_for(user, &who, &slot).ok_or_else(|| {
            io::Error::new(io::ErrorKind::NotFound, "no link to this host is known")
        })?;
        ask_reach(&reach, request)
    }

    /// What `user`'s host says it is doing, or `None` when it cannot say (not reached, or a host that does not know the request).
    pub fn activity(&self, user: &str) -> Option<Activity> {
        let slot = self.slot(user);
        let who = Self::who_of(user, &slot);
        let reach = self.reach_for(user, &who, &slot)?;
        Activity::from_json(&ask_reach(&reach, r#"{"op":"activity"}"#).ok()?)
    }

    /// Stops each host nobody has used for `idle` and that does not say it is busy; returns who was stopped.
    ///
    /// A host that holds anything (a turn, a terminal, a program, a session or service left going) is not stopped for having
    /// no channel open: its own report decides, and a host that cannot give one is stopped by the portal's clock as before.
    pub fn sweep(&self) -> Vec<String> {
        let now = Instant::now();
        let candidates: Vec<(String, Arc<Slot>)> = {
            let slots = self.slots.lock().unwrap_or_else(PoisonError::into_inner);
            slots
                .iter()
                .map(|(user, slot)| (user.clone(), Arc::clone(slot)))
                .collect()
        };
        let mut stopped = Vec::new();
        for (user, slot) in candidates {
            let idle = |slot: &Slot| {
                slot.relays.load(Ordering::SeqCst) == 0
                    && lock(&slot.last).is_some_and(|last| now.duration_since(last) >= self.idle)
            };
            if !idle(&slot) {
                continue;
            }
            // A user whose host is being started or stopped is not idle; the system is asked with no lock but this user's.
            let Ok(_own) = slot.op.try_lock() else {
                continue;
            };
            // A relay that came while this one was deciding keeps the host.
            if !idle(&slot) {
                continue;
            }
            if let Some(activity) = self.activity(&user)
                && (activity.busy || Duration::from_millis(activity.idle_ms) < self.idle)
            {
                continue;
            }
            let (key, number) = Self::who_of(&user, &slot);
            match self
                .controller
                .stop(Stop::of(key, &user, number), &crate::reach::host())
            {
                Ok(()) => {
                    self.mark_down(&slot);
                    // The host is gone, and so is what the portal knew of how to reach it: whatever takes that address next is not
                    // this person's host, and the next start makes a new key.
                    *lock(&slot.reach) = None;
                    *lock(&slot.last) = None;
                    stopped.push(user);
                }
                Err(error) => {
                    tracing::warn!(
                        "the idle host of {user} could not be stopped: {}",
                        io_error(&error)
                    );
                }
            }
        }
        stopped
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn ask_reach(reach: &Reach, request: &str) -> io::Result<serde_json::Value> {
    ask_link(&reach.link, reach.secret.as_ref(), request)
}

/// One request to the introduction socket of the host `link` names, made by the user id the link says (a socket link) or proved
/// with `secret` (a TCP link): a line of JSON, answered with a line of JSON, all within a few seconds.
///
/// # Errors
///
/// When the host cannot be reached, is not the person's, or does not answer with JSON in time.
pub fn ask_link(
    link: &Link,
    secret: Option<&LinkSecret>,
    request: &str,
) -> io::Result<serde_json::Value> {
    ask_wire(&open(link, secret, &Target::Introduction)?, request)
}

/// One request to the introduction socket in `dir`, made by a process of user `maker_uid`: a line of JSON, answered with a line of
/// JSON.
///
/// # Errors
///
/// When the socket cannot be reached, was made by another user, or does not answer with JSON in time.
pub fn ask_socket(dir: &Path, maker_uid: u32, request: &str) -> io::Result<serde_json::Value> {
    ask_wire(
        &dial(&dir.join(INTRODUCTION), maker_uid).map(Wire::Pipe)?,
        request,
    )
}

fn ask_wire(wire: &Wire, request: &str) -> io::Result<serde_json::Value> {
    let deadline = Instant::now() + CALL_TIME;
    let mut stream = wire;
    wire.set_write_timeout(Some(CALL_TIME))?;
    stream.write_all(request.as_bytes())?;
    stream.write_all(b"\n")?;
    let mut answer = Vec::new();
    let mut chunk = [0_u8; 4096];
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "the host answered too slowly",
            ));
        }
        wire.set_read_timeout(Some(left))?;
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => {
                answer.extend_from_slice(&chunk[..read]);
                if answer.len() > MAX_ANSWER {
                    return Err(io::Error::other("the host's answer is too long"));
                }
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    serde_json::from_slice(&answer).map_err(io::Error::other)
}

coqui_acp_api::guatiao::local_providers!(
    id = "canoa-instance-controllers",
    version = env!("CARGO_PKG_VERSION"),
    providers = [Systemd]
);

/// Adds the controllers the portal carries to `registry`.
pub(super) fn register(
    registry: &mut coqui_acp_api::guatiao::library::Registry,
) -> Result<(), String> {
    registry
        .register_local("canoa-instance-controllers", library)
        .map(drop)
        .map_err(|error| error.to_string())
}
