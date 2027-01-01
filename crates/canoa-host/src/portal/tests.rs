//! The portal against stand-in accounts and a stand-in for each user's host: the sign-in, the cookie, the throttle, the relay and
//! the idle stop. The real accounts and real hosts are in tests/portal_users.rs.
//!
//! A browser behind the proxy comes on the Unix socket (`callu`, the proxy's address in `X-Forwarded-For`); one on the
//! loopback TCP address (`call`) is what any local user could be, and is believed about nothing.

use alloc::sync::Arc;
use canoa::reach::{HostReach, NoReach};
use core::net::SocketAddr;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use core::time::Duration;
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::thread;

use canoa::instance_controller::{
    Activity, ControllerInfo, InstanceController, Link, LinkKind, Listed, Person, Reason,
    RemoveStorage, Start, Started, State, Status, StatusOf, Stop, Storage, StorageState,
};
use coqui_acp_api::guatiao::Status as Code;
use coqui_acp_api::guatiao::library::ProviderError;
use coqui_transport::Channel;
use coqui_transport_pipe::{Listener, PipeName};

use cabuya::link::Services;

use super::brand::Brand;
use super::*;
use crate::portal_link::INTRODUCTION_PROTOCOL;
use crate::portal_link::introduction::{
    self, HostIndex, IndexEntry, IntroductionAnswer, IntroductionRequest,
};

/// Accounts that are `name:password` pairs; counts each time it is asked. The password `FAIL` is an accounts failure.
struct Fixed {
    /// Each name's password and user id.
    accounts: Mutex<HashMap<String, (String, u32)>>,
    gone: Mutex<HashSet<String>>,
    unsure: Mutex<HashSet<String>>,
    asked: AtomicUsize,
    /// The certificate header value that is the named account's certificate.
    certificates: Mutex<HashMap<String, String>>,
    /// The address the last certificate sign-in was asked for.
    last_client: Mutex<Option<IpAddr>>,
    /// The headers each certificate sign-in was asked with.
    presented: Mutex<Vec<Vec<(String, String)>>>,
}

/// A certificate whose header value is this and an account's name is that account's, accepted with no pin of its fingerprint.
const TRUSTED: &str = "MIIB-trusted-";

/// A pin under this header value makes the pins unreadable to `certificate_stands`.
const PINS_UNREADABLE: &str = "MIIB-pins-unreadable";

/// The settings a TOML text says, as the `[portal]` table of a canoa.cfg would.
pub(crate) fn settings_of(text: &str) -> Result<Settings, String> {
    let value = guatiao_serde::text::toml::from_str(
        text,
        coqui_acp_api::guatiao::Alloc::rust(),
        guatiao_serde::Presentation::new(),
    )
    .map_err(|error| format!("{error:?}"))?;
    Settings::from_value(&value)
}

/// The members a provider's configuration written as JSON holds.
pub(crate) fn map_of(json: &serde_json::Value) -> coqui_acp_api::guatiao::Map {
    coqui_acp_api::guatiao::Map::try_from(canoa::config_store::value_of(json)).unwrap_or_default()
}

/// This process's user id: the stand-in hosts run in it, so it is whose process made their sockets.
fn mine() -> u32 {
    rustix::process::geteuid().as_raw()
}

impl Accounts for Fixed {
    fn methods(&self) -> Vec<Method> {
        vec![Method::Password, Method::Certificate]
    }

    fn certificate_status(
        &self,
        user: &str,
        _uid: u32,
        headers: &[(String, String)],
    ) -> Option<CertificateStatus> {
        let pins = self.certificates.lock().unwrap();
        let presented = headers
            .iter()
            .find(|(name, _)| name == "x-client-cert")
            .map(|(_, cert)| {
                let subject = if cert == "MIIB-xss" {
                    "<script>alert(1)</script>".to_owned()
                } else {
                    format!("CN={user}")
                };
                let state = match pins.get(cert) {
                    Some(owner) if owner == user => PinState::Yours,
                    Some(_) => PinState::Another,
                    None => PinState::Unpinned,
                };
                (
                    Presented {
                        subject,
                        fingerprint: format!("sha256:{cert}"),
                        expired: cert == "MIIB-expired",
                    },
                    state,
                )
            });
        let pinned = pins.values().any(|owner| owner == user);
        Some(CertificateStatus {
            presented,
            unreadable: false,
            pinned,
            disabled: false,
        })
    }

    fn pin(&self, user: &str, _uid: u32, headers: &[(String, String)]) -> Result<(), PinError> {
        let cert = headers
            .iter()
            .find(|(name, _)| name == "x-client-cert")
            .map(|(_, cert)| cert.clone())
            .ok_or(PinError::NoCertificate)?;
        let mut pins = self.certificates.lock().unwrap();
        if pins.get(&cert).is_some_and(|owner| owner != user) {
            return Err(PinError::Taken);
        }
        pins.retain(|_, owner| owner != user);
        pins.insert(cert, user.to_owned());
        Ok(())
    }

    fn certificate_stands(
        &self,
        user: &str,
        _uid: u32,
        _provider: &str,
        fingerprint: &str,
    ) -> Result<bool, PinError> {
        let pins = self.certificates.lock().unwrap();
        if pins.contains_key(PINS_UNREADABLE) {
            return Err(PinError::Failed("the pins cannot be read".to_owned()));
        }
        Ok(fingerprint
            .strip_prefix("sha256:")
            .and_then(|cert| pins.get(cert))
            .is_some_and(|owner| owner == user))
    }

    fn unpin(&self, user: &str, _uid: u32) -> Result<bool, PinError> {
        let mut pins = self.certificates.lock().unwrap();
        let before = pins.len();
        pins.retain(|_, owner| owner != user);
        Ok(pins.len() != before)
    }

    fn carries_certificate(&self, headers: &[(String, String)]) -> bool {
        headers.iter().any(|(name, _)| name == "x-client-cert")
    }

    fn certificate_subject(&self, headers: &[(String, String)]) -> Option<String> {
        let (_, cert) = headers.iter().find(|(name, _)| name == "x-client-cert")?;
        (cert != "MIIB-unreadable").then(|| format!("CN=Zoë\n{}", "x".repeat(300)))
    }

    fn sign_in_certificate(
        &self,
        headers: &[(String, String)],
        client: IpAddr,
        _providers: &[String],
    ) -> SignIn {
        self.asked.fetch_add(1, Ordering::SeqCst);
        *self.last_client.lock().unwrap() = Some(client);
        self.presented.lock().unwrap().push(headers.to_vec());
        let value = headers
            .iter()
            .find(|(name, _)| name == "x-client-cert")
            .map(|(_, value)| value.as_str());
        if value == Some("MIIB-expired") {
            return SignIn::Expired;
        }
        match value {
            Some("MIIB-unreadable") => return SignIn::Unreadable,
            Some("MIIB-no-account") => return SignIn::NoAccount,
            Some("MIIB-several") => return SignIn::SeveralAccounts,
            Some("MIIB-differs") => return SignIn::AccountDiffers,
            Some("MIIB-refused") => return SignIn::Refused,
            _ => {}
        }
        // Accepted with no pin of its fingerprint, as a certificate authority or a pin of its public key accepts one.
        if let Some(user) = value.and_then(|value| value.strip_prefix(TRUSTED))
            && let Some((_, uid)) = self.accounts.lock().unwrap().get(user)
        {
            return SignIn::Admitted {
                user: user.to_owned(),
                uid: *uid,
                groups: Vec::new(),
                provider: "stand-in".to_owned(),
            };
        }
        let user = value.and_then(|value| self.certificates.lock().unwrap().get(value).cloned());
        let known = user.is_some();
        match user.and_then(|user| {
            let uid = self
                .accounts
                .lock()
                .unwrap()
                .get(&user)
                .map(|(_, uid)| *uid)?;
            Some((user, uid))
        }) {
            Some((user, uid)) => SignIn::Admitted {
                user,
                uid,
                groups: Vec::new(),
                provider: "stand-in".to_owned(),
            },
            None if value.is_none() => SignIn::NoCertificate,
            None if !known => SignIn::Unpinned,
            None => SignIn::Refused,
        }
    }

    fn sign_in(&self, user: &str, password: &str, _providers: &[String]) -> SignIn {
        self.asked.fetch_add(1, Ordering::SeqCst);
        if password == "NOACCOUNT" {
            return SignIn::NoAccount;
        }
        if password == "FAIL" {
            return SignIn::Failed("the directory is down".to_owned());
        }
        match self.accounts.lock().unwrap().get(user) {
            Some((expected, uid)) if expected == password => SignIn::Admitted {
                user: user.to_owned(),
                uid: *uid,
                groups: Vec::new(),
                provider: "stand-in".to_owned(),
            },
            _ => SignIn::Refused,
        }
    }

    fn still(&self, user: &str, uid: u32) -> Standing {
        // The account is the name and the user id together, as the system directory answers for them: a name made again with
        // another id, or an id that is someone else's now, is not the account that signed in.
        let same = self
            .accounts
            .lock()
            .unwrap()
            .get(user)
            .is_some_and(|(_, now)| *now == uid);
        if !same || self.gone.lock().unwrap().contains(user) {
            Standing::Gone
        } else if self.unsure.lock().unwrap().contains(user) {
            Standing::Unknown
        } else {
            Standing::Present(Vec::new())
        }
    }
}

/// The peer id the stand-in hosts name: the shape a page reads, so the app can run against them.
const STAND_IN_PEER: &str =
    "sha256:0000000000000000000000000000000000000000000000000000000000000000";

/// A host for each user that starts when asked: a link socket that answers the introduction and one entry, `x`, that answers each message with the
/// user's name and the message. The host of `canoatestslow` takes a request and never answers it.
struct Hosts {
    dir: PathBuf,
    running: Mutex<HashMap<String, Arc<AtomicBool>>>,
    starts: AtomicUsize,
    stops: AtomicUsize,
    introduced: Arc<Mutex<Vec<String>>>,
    /// How many `accept` requests are answered "not waiting" before one succeeds.
    refuse_accepts: usize,
    /// What the hosts answer `activity` with: a host that does not know the request when it is `None`.
    activity: Arc<Mutex<Option<canoa::instance_controller::Activity>>>,
    /// Real hosts in place of the stand-ins, for a run of a client that proves a key to them.
    real: Option<RealHosts>,
}

/// A real `canoa serve --portal` for each user, with one entry, `Scripted`, that runs the scripted agent of `stdio_agent`: what a
/// person's host is, so that a client's key is proved to it and a session on it answers.
struct RealHosts {
    program: PathBuf,
    agent: PathBuf,
    children: Mutex<HashMap<String, std::process::Child>>,
}

impl RealHosts {
    /// A host for each user from `program`, a built `canoa`, whose entry runs `agent`, a built `stdio_agent`.
    fn new(program: PathBuf, agent: PathBuf) -> Self {
        Self {
            program,
            agent,
            children: Mutex::new(HashMap::new()),
        }
    }

    /// Starts the host of `user` in `dir`, the portal's folder for it (the last part of which is the user's name, as the host
    /// requires), and answers when its sockets are there.
    fn start(&self, user: &str, dir: &Path) -> io::Result<()> {
        use std::process::{Command, Stdio};
        std::fs::create_dir_all(dir)?;
        let state = dir.with_file_name(format!("{user}-state"));
        std::fs::create_dir_all(&state)?;
        let config = state.join("canoa.cfg");
        let agent = serde_json::to_string(&self.agent.to_string_lossy()).unwrap();
        std::fs::write(
            &config,
            format!(
                "[host.agents.Scripted]\nprogram = {agent}\nargs = [\"--scripted\"]\n\n[host.warm]\nahead = 0\n"
            ),
        )?;
        let mut command = Command::new(&self.program);
        command
            .arg("serve")
            .arg("--config")
            .arg(&config)
            .arg("--portal")
            .arg(dir)
            .args(["--portal-user", &mine().to_string()])
            .args(["--portal-admit", "any", "--portal-min-uid", "1"])
            .env("USER", user)
            .env("AGENTIC_PEER_HOME", state.join("home"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        // Where a host keeps what it learns, and where its agents sign in, is this run's folder and never the person's.
        for name in [
            "HOME",
            "XDG_DATA_HOME",
            "XDG_CONFIG_HOME",
            "XDG_STATE_HOME",
            "XDG_CACHE_HOME",
            "CLAUDE_CONFIG_DIR",
            "CODEX_HOME",
            "PI_CODING_AGENT_DIR",
            "GROK_HOME",
        ] {
            command.env(name, state.join("logins").join(name));
        }
        for name in [
            "ANTHROPIC_API_KEY",
            "CLAUDE_CODE_OAUTH_TOKEN",
            "ANTHROPIC_AUTH_TOKEN",
            "CODEX_API_KEY",
            "OPENAI_API_KEY",
        ] {
            command.env_remove(name);
        }
        let mut child = command.spawn()?;
        // A host whose standard output is closed ends when it next writes: read it to the end.
        if let Some(out) = child.stdout.take() {
            thread::spawn(move || {
                let _ = io::copy(&mut io::BufReader::new(out), &mut io::sink());
            });
        }
        let ready = [
            dir.join("link.sock"),
            dir.join("control.sock"),
            dir.join("entries").join("Scripted.sock"),
        ];
        let until = std::time::Instant::now() + Duration::from_secs(60);
        while !ready.iter().all(|path| path.exists()) {
            if child.try_wait()?.is_some() || std::time::Instant::now() > until {
                let _ = child.kill();
                return Err(io::Error::other("the host did not start"));
            }
            thread::sleep(Duration::from_millis(50));
        }
        self.children.lock().unwrap().insert(user.to_owned(), child);
        Ok(())
    }

    fn stop(&self, user: &str) {
        if let Some(mut child) = self.children.lock().unwrap().remove(user) {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    fn stop_all(&self) {
        let users: Vec<String> = self.children.lock().unwrap().keys().cloned().collect();
        for user in users {
            self.stop(&user);
        }
    }
}

impl Hosts {
    fn start_host(&self, user: &str) -> io::Result<()> {
        if !valid_user(user) {
            return Err(io::Error::other("not a user"));
        }
        let mut running = self.running.lock().unwrap();
        if running.contains_key(user) {
            return Ok(());
        }
        self.starts.fetch_add(1, Ordering::SeqCst);
        let stop = Arc::new(AtomicBool::new(false));
        running.insert(user.to_owned(), Arc::clone(&stop));
        let home = self.dir.join(user);
        if let Some(real) = &self.real {
            return real.start(user, &home).inspect_err(|_| {
                running.remove(user);
            });
        }
        std::fs::create_dir_all(home.join("entries"))?;
        let bind = |path: PathBuf| Listener::bind(&PipeName::at(path).unwrap()).unwrap();
        let introduction = bind(home.join("link.sock"));
        let entry = bind(home.join("entries").join("x.sock"));
        let control = bind(home.join("control.sock"));
        let (introduced, refuse) = (Arc::clone(&self.introduced), self.refuse_accepts);
        let activity = Arc::clone(&self.activity);
        let name = user.to_owned();
        {
            let held = Arc::clone(&stop);
            let refused = AtomicUsize::new(0);
            let services = Arc::new(Services::default().with(
                INTRODUCTION_PROTOCOL,
                introduction::handler(move |request| {
                    if name == "canoatestslow" {
                        // Takes the request and says nothing, for as long as the test runs.
                        while !held.load(Ordering::SeqCst) {
                            thread::sleep(Duration::from_millis(50));
                        }
                        return IntroductionAnswer::Refused {
                            reason: "stopped".to_owned(),
                        };
                    }
                    match request {
                        IntroductionRequest::Index => IntroductionAnswer::Index(HostIndex {
                            peer: STAND_IN_PEER.to_owned(),
                            method: "noise".to_owned(),
                            os: "linux".to_owned(),
                            entries: vec![
                                IndexEntry {
                                    name: "x".to_owned(),
                                    kind: "agent".to_owned(),
                                    ..IndexEntry::default()
                                },
                                IndexEntry {
                                    name: "@control".to_owned(),
                                    kind: "control".to_owned(),
                                    ..IndexEntry::default()
                                },
                            ],
                            ..HostIndex::default()
                        }),
                        IntroductionRequest::Activity => match activity.lock().unwrap().clone() {
                            Some(activity) => IntroductionAnswer::Activity { activity },
                            None => IntroductionAnswer::Refused {
                                reason: "no".to_owned(),
                            },
                        },
                        IntroductionRequest::Accept { .. }
                            if refused.fetch_add(1, Ordering::SeqCst) < refuse =>
                        {
                            IntroductionAnswer::Refused {
                                reason: "that key is not waiting".to_owned(),
                            }
                        }
                        IntroductionRequest::Accept { peer } => {
                            introduced.lock().unwrap().push(format!("{name}:{peer}"));
                            IntroductionAnswer::Accepted { peer }
                        }
                        _ => IntroductionAnswer::Refused {
                            reason: "no".to_owned(),
                        },
                    }
                }),
            ));
            let stop = Arc::clone(&stop);
            thread::spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    let Ok(stream) = introduction.accept_timeout(Some(Duration::from_millis(20)))
                    else {
                        continue;
                    };
                    let services = Arc::clone(&services);
                    thread::spawn(move || {
                        crate::portal_link::serve_unproved(stream, &services, 1 << 20);
                    });
                }
            });
        }
        for (listener, tag) in [(entry, "entry"), (control, "control")] {
            let (stop, name) = (Arc::clone(&stop), user.to_owned());
            thread::spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    let Ok(stream) = listener.accept_timeout(Some(Duration::from_millis(20)))
                    else {
                        continue;
                    };
                    let (stop, name) = (Arc::clone(&stop), name.clone());
                    thread::spawn(move || {
                        let channel =
                            crate::pipe::PipeChannel::new(stream, 1 << 20).expect("a channel");
                        while !stop.load(Ordering::SeqCst) {
                            match channel.receive(Some(Duration::from_millis(50))) {
                                Ok(Some(message)) => {
                                    let mut reply = format!("{name}/{tag}:").into_bytes();
                                    reply.extend_from_slice(&message);
                                    if channel.send(&reply).is_err() {
                                        break;
                                    }
                                }
                                Ok(None) => break,
                                Err(coqui_transport::Failure::Timeout) => {}
                                Err(_) => break,
                            }
                        }
                    });
                }
            });
        }
        Ok(())
    }

    fn stop_host(&self, user: &str) -> io::Result<()> {
        self.stops.fetch_add(1, Ordering::SeqCst);
        if let Some(real) = &self.real {
            real.stop(user);
        }
        if let Some(stop) = self.running.lock().unwrap().remove(user) {
            stop.store(true, Ordering::SeqCst);
        }
        // The listeners notice within their rest and remove their sockets.
        thread::sleep(Duration::from_millis(100));
        Ok(())
    }

    fn running_hosts(&self) -> Vec<String> {
        self.running.lock().unwrap().keys().cloned().collect()
    }
}

fn refused(error: &io::Error) -> ProviderError {
    canoa::instance_controller::unavailable(error.to_string())
}

impl InstanceController for Hosts {
    fn describe(&self) -> Result<ControllerInfo, ProviderError> {
        Ok(ControllerInfo::new(
            "stand-in",
            vec![Storage::Persistent],
            vec![LinkKind::Socket],
        ))
    }

    fn start(&self, request: Start, _reach: &dyn HostReach) -> Result<Started, ProviderError> {
        let user = request.person.name.as_str();
        if !valid_user(user) {
            return Err(canoa::instance_controller::bad_value("not a user"));
        }
        self.start_host(user).map_err(|error| refused(&error))?;
        Ok(Started::at(Link::Socket {
            dir: self.dir.join(user).to_string_lossy().into_owned(),
            maker_uid: request.person.uid().unwrap_or(0),
        }))
    }

    fn stop(&self, request: Stop, _reach: &dyn HostReach) -> Result<(), ProviderError> {
        self.stop_host(&request.name)
            .map_err(|error| refused(&error))
    }

    fn status(&self, request: StatusOf, _reach: &dyn HostReach) -> Result<Status, ProviderError> {
        if !self.running_hosts().contains(&request.name) {
            return Ok(Status::of(State::Absent));
        }
        let mut status = Status::of(State::Running);
        status.link = Some(Link::Socket {
            dir: self.dir.join(&request.name).to_string_lossy().into_owned(),
            maker_uid: request
                .person_key
                .strip_prefix("uid:")
                .and_then(|uid| uid.parse().ok())
                .unwrap_or_else(mine),
        });
        Ok(status)
    }

    fn list(&self, _reach: &dyn HostReach) -> Result<Vec<Listed>, ProviderError> {
        Ok(self
            .running_hosts()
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
        Err(canoa::instance_controller::unsupported("no storage"))
    }
}

struct Rig<A = Fixed> {
    addr: SocketAddr,
    sock: PathBuf,
    accounts: Arc<A>,
    hosts: Arc<Hosts>,
    stopper: Stopper,
    inner: Arc<Inner>,
    dir: PathBuf,
    root: PathBuf,
}

impl<A> Drop for Rig<A> {
    fn drop(&mut self) {
        self.stopper.stop();
        if let Some(real) = &self.hosts.real {
            real.stop_all();
        }
        for stop in self.hosts.running.lock().unwrap().values() {
            stop.store(true, Ordering::SeqCst);
        }
        thread::sleep(Duration::from_millis(80));
        let _ = std::fs::remove_dir_all(&self.dir);
        let _ = std::fs::remove_dir_all(&self.root);
        // The rest of the rig's folder: its database and the proxy's socket.
        if let Some(base) = self.dir.parent() {
            let _ = std::fs::remove_dir_all(base);
        }
    }
}

fn rig(change: impl FnOnce(&mut Settings), refuse_accepts: usize) -> Rig {
    let accounts = Arc::new(Fixed {
        accounts: Mutex::new(
            [
                ("canoatesta", "pw-a", mine()),
                ("canoatestb", "pw-b", mine()),
                ("canoatestslow", "pw-s", mine()),
                ("rootish", "pw-r", 0),
                ("lowuid", "pw-l", mine().saturating_sub(1)),
            ]
            .into_iter()
            .map(|(name, password, uid)| (name.to_owned(), (password.to_owned(), uid)))
            .collect(),
        ),
        gone: Mutex::new(HashSet::new()),
        unsure: Mutex::new(HashSet::new()),
        asked: AtomicUsize::new(0),
        certificates: Mutex::new(
            [("MIIB-test-cert".to_owned(), "canoatesta".to_owned())]
                .into_iter()
                .collect(),
        ),
        presented: Mutex::new(Vec::new()),
        last_client: Mutex::new(None),
    });
    rig_with(accounts, change, refuse_accepts)
}

/// A portal over `accounts` and stand-in hosts, on a Unix socket for the proxy and a loopback address.
fn rig_with<A: Accounts + 'static>(
    accounts: Arc<A>,
    change: impl FnOnce(&mut Settings),
    refuse_accepts: usize,
) -> Rig<A> {
    rig_hosted(accounts, change, refuse_accepts, None, None)
}

/// [`rig_with`] with a sign-in policy of the test's own, when it gives one.
fn rig_policy<A: Accounts + 'static>(
    accounts: Arc<A>,
    change: impl FnOnce(&mut Settings),
    refuse_accepts: usize,
    policy: Option<policy::Policy>,
) -> Rig<A> {
    rig_hosted(accounts, change, refuse_accepts, policy, None)
}

/// [`rig_policy`] with real hosts in place of the stand-ins, when it gives them.
fn rig_hosted<A: Accounts + 'static>(
    accounts: Arc<A>,
    change: impl FnOnce(&mut Settings),
    refuse_accepts: usize,
    policy: Option<policy::Policy>,
    real: Option<RealHosts>,
) -> Rig<A> {
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    let id = COUNT.fetch_add(1, Ordering::SeqCst);
    let base =
        crate::test_isolation::temp_dir().join(format!("canoa-portal-{}-{id}", std::process::id()));
    let dir = base.join("run");
    let root = base.join("site");
    let sock = base.join("front").join("portal.sock");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(sock.parent().unwrap()).unwrap();
    std::fs::write(root.join("index.html"), "<!doctype html>the app").unwrap();
    let hosts = Arc::new(Hosts {
        dir: dir.clone(),
        running: Mutex::new(HashMap::new()),
        starts: AtomicUsize::new(0),
        stops: AtomicUsize::new(0),
        introduced: Arc::new(Mutex::new(Vec::new())),
        refuse_accepts,
        activity: Arc::new(Mutex::new(None)),
        real,
    });
    let mut settings = Settings {
        socket: Some(sock.clone()),
        listen: Some("127.0.0.1:0".parse().unwrap()),
        site: Some(root.clone()),
        database: base.join("portal.sqlite3"),
        pair: Duration::from_secs(3),
        failure_floor: Duration::ZERO,
        slow: Duration::ZERO,
        // The stand-in accounts have this process's user id, which is below the default 1000 where the first user is 501 (macOS).
        min_uid: mine().max(1),
        account_check: crate::portal::settings::AccountCheckMode::Off,
        ..Settings::default()
    };
    change(&mut settings);
    let portal = match policy {
        Some(policy) => {
            settings.check().unwrap();
            Portal::bind_with_policy(settings, accounts.clone(), hosts.clone(), policy)
        }
        None => Portal::bind(settings, accounts.clone(), hosts.clone()),
    }
    .unwrap();
    let addr = portal.local_addr().unwrap();
    let stopper = portal.stopper();
    let inner = Arc::clone(&portal.inner);
    thread::spawn(move || portal.run());
    Rig {
        addr,
        sock,
        accounts,
        hosts,
        stopper,
        inner,
        dir,
        root,
    }
}

/// The portal of `rig` started again, as after a restart: the same accounts, settings and database, on a socket and an address
/// of its own. Stop `rig` first, with what is to change while it is stopped done after that.
fn restarted<A: Accounts + 'static>(rig: &Rig<A>) -> Rig<A> {
    let before = rig.inner.settings.clone();
    rig_with(
        Arc::clone(&rig.accounts),
        move |settings| {
            let (socket, listen, site) = (
                settings.socket.clone(),
                settings.listen,
                settings.site.clone(),
            );
            *settings = before;
            settings.socket = socket;
            settings.listen = listen;
            settings.site = site;
        },
        0,
    )
}

struct Answer {
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
}

impl Answer {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(each, _)| each.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    fn cookie(&self) -> Option<String> {
        self.header("set-cookie")
            .and_then(|line| line.split(';').next())
            .filter(|pair| !pair.ends_with('='))
            .map(str::to_owned)
    }
}

/// Where a request is made: the loopback address, or the proxy's socket.
#[derive(Clone)]
enum To {
    Tcp(SocketAddr),
    Unix(PathBuf),
}

impl To {
    fn host(&self) -> String {
        match self {
            Self::Tcp(addr) => addr.to_string(),
            Self::Unix(_) => "localhost".to_owned(),
        }
    }

    fn origin(&self) -> String {
        format!("http://{}", self.host())
    }

    fn connect(&self) -> Conn {
        match self {
            Self::Tcp(addr) => Conn::Tcp(Arc::new(TcpStream::connect(addr).unwrap())),
            Self::Unix(path) => Conn::Pipe(Arc::new(
                coqui_transport_pipe::Stream::connect(&PipeName::at(path).unwrap()).unwrap(),
            )),
        }
    }
}

fn request(to: &To, method: &str, path: &str, extra: &[(&str, String)], body: &str) -> Answer {
    let mut conn = to.connect();
    conn.set_read_timeout(Some(Duration::from_secs(20)))
        .unwrap();
    let mut text = format!(
        "{method} {path} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n",
        to.host()
    );
    for (name, value) in extra {
        text.push_str(&format!("{name}: {value}\r\n"));
    }
    if !body.is_empty() {
        text.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    text.push_str("\r\n");
    text.push_str(body);
    conn.write_all(text.as_bytes()).unwrap();
    let mut raw = Vec::new();
    let _ = conn.read_to_end(&mut raw);
    let raw = String::from_utf8_lossy(&raw).into_owned();
    let (head, body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
    let mut lines = head.lines();
    let status = lines
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse().ok())
        .unwrap_or(0);
    Answer {
        status,
        headers: lines
            .filter_map(|line| line.split_once(':'))
            .map(|(name, value)| (name.trim().to_owned(), value.trim().to_owned()))
            .collect(),
        body: body.to_owned(),
    }
}

fn call(
    addr: SocketAddr,
    method: &str,
    path: &str,
    extra: &[(&str, String)],
    body: &str,
) -> Answer {
    request(&To::Tcp(addr), method, path, extra, body)
}

/// A sign-in from the proxy, saying the browser is at `forwarded`.
fn login(rig: &Rig, user: &str, password: &str, forwarded: &str) -> Answer {
    let to = To::Unix(rig.sock.clone());
    request(
        &to,
        "POST",
        LOGIN,
        &[
            ("Origin", to.origin()),
            (
                "Content-Type",
                "application/x-www-form-urlencoded".to_owned(),
            ),
            ("X-Forwarded-For", forwarded.to_owned()),
        ],
        &format!("user={user}&password={password}"),
    )
}

fn signed_in(rig: &Rig, user: &str) -> String {
    let password = match user {
        "canoatesta" => "pw-a",
        "canoatestb" => "pw-b",
        _ => "pw-s",
    };
    login(rig, user, password, "198.51.100.7")
        .cookie()
        .expect("a cookie")
}

fn origin(rig: &Rig<impl Sized>) -> String {
    format!("http://{}", rig.addr)
}

#[test]
fn the_app_and_its_files_are_given_to_a_browser_that_has_not_signed_in_and_nothing_of_a_person_is()
{
    let rig = rig(|_| {}, 0);
    // The sign-in is the app's own screen: the sign-in address, the root and the app's files all answer with the app.
    for path in [LOGIN, "/", "/index.html"] {
        let page = call(rig.addr, "GET", path, &[], "");
        assert_eq!(page.status, 200, "{path}");
        assert_eq!(page.body, "<!doctype html>the app", "{path}");
        assert!(
            page.header("content-type")
                .unwrap()
                .starts_with("text/html")
        );
    }
    assert_eq!(call(rig.addr, "GET", web::HOST_INDEX, &[], "").status, 401);
    assert_eq!(
        call(rig.addr, "GET", "/portal/session", &[], "").status,
        401
    );
    assert_eq!(call(rig.addr, "GET", ACCOUNT, &[], "").status, 401);
    assert_eq!(call(rig.addr, "POST", "/portal/pair", &[], "").status, 401);
    // The pages that are a person's own send the browser to the sign-in, which is the app.
    for path in [CERTIFICATE, FACTOR, PASSKEYS] {
        let answer = call(rig.addr, "GET", path, &[], "");
        assert_eq!(
            (answer.status, answer.header("location")),
            (303, Some(LOGIN)),
            "{path}"
        );
    }
}

#[test]
fn the_manifest_the_favicon_and_the_icons_are_given_to_a_browser_that_has_not_signed_in() {
    // A browser fetches the manifest with no cookie, whoever is looking.
    let rig = rig(|_| {}, 0);
    std::fs::create_dir_all(rig.root.join("icons")).unwrap();
    std::fs::write(rig.root.join("manifest.json"), "{}").unwrap();
    std::fs::write(rig.root.join("favicon.ico"), "ico").unwrap();
    std::fs::write(rig.root.join("icons").join("Icon-192.png"), "png").unwrap();
    std::fs::write(rig.root.join("main.dart.js"), "code").unwrap();
    for path in ["/manifest.json", "/favicon.ico", "/icons/Icon-192.png"] {
        let answer = call(rig.addr, "GET", path, &[], "");
        assert_eq!(answer.status, 200, "{path}");
        assert_eq!(answer.header("cache-control"), Some("no-cache"), "{path}");
    }
    assert_eq!(
        call(rig.addr, "GET", "/icons/none.png", &[], "").status,
        404
    );
    // The rest of the app's files are given as well, with no promise that a cache may keep them.
    for path in ["/main.dart.js", "/index.html"] {
        let answer = call(rig.addr, "GET", path, &[], "");
        assert_eq!(answer.status, 200, "{path}");
        assert_eq!(answer.header("cache-control"), Some("no-cache"), "{path}");
    }
}

#[test]
fn the_manifest_the_web_build_names_by_its_digest_is_given_to_a_browser_that_has_not_signed_in() {
    let rig = rig(|_| {}, 0);
    std::fs::write(rig.root.join("manifest.0123456789abcdef.json"), "{}").unwrap();
    let answer = call(rig.addr, "GET", "/manifest.0123456789abcdef.json", &[], "");
    assert_eq!(answer.status, 200);
    // Not a file this build has, so it is the site's own answer.
    assert_eq!(call(rig.addr, "GET", "/manifest.json", &[], "").status, 404);
}

#[test]
fn a_right_password_gives_a_cookie_that_script_cannot_read_and_the_site() {
    let rig = rig(|_| {}, 0);
    let answer = login(&rig, "canoatesta", "pw-a", "198.51.100.7");
    assert_eq!((answer.status, answer.header("location")), (303, Some("/")));
    let line = answer.header("set-cookie").unwrap().to_owned();
    for attribute in [
        "__Host-canoa=",
        "HttpOnly",
        "Secure",
        "SameSite=Strict",
        "Path=/",
        "Max-Age=",
    ] {
        assert!(line.contains(attribute), "{attribute} in {line}");
    }
    assert!(!line.contains("Domain"));
    let cookie = answer.cookie().unwrap();
    let home = call(rig.addr, "GET", "/", &[("Cookie", cookie.clone())], "");
    assert_eq!(home.status, 200);
    assert!(home.body.contains("the app"));
    let token = cookie.split_once('=').unwrap().1;
    let session = call(
        rig.addr,
        "GET",
        "/portal/session",
        &[("Cookie", cookie.clone())],
        "",
    );
    assert_eq!(session.status, 200);
    assert!(session.body.contains("canoatesta") && !session.body.contains(token));
    assert!(!home.body.contains(token) && !answer.body.contains(token));
}

#[test]
fn the_login_form_works_with_the_headers_a_real_browser_sends() {
    // Edge and Chrome send Origin, Sec-Fetch-Site and a Referer with a form posted from the page, and `null` for the origin
    // when the page said it sends no referrer: the login page must not say that.
    let rig = rig(|_| {}, 0);
    let to = To::Unix(rig.sock.clone());
    let page = request(&to, "GET", LOGIN, &[], "");
    assert_eq!(page.header("referrer-policy"), Some("same-origin"));
    assert_eq!(page.status, 200);
    assert_eq!(
        request(&to, "GET", "/portal/session", &[], "").header("referrer-policy"),
        Some("same-origin")
    );
    let browser = |origin: &str, site: &str| {
        request(
            &to,
            "POST",
            LOGIN,
            &[
                ("Origin", origin.to_owned()),
                ("Sec-Fetch-Site", site.to_owned()),
                ("Sec-Fetch-Mode", "navigate".to_owned()),
                ("Referer", "http://localhost/portal/login".to_owned()),
                (
                    "Content-Type",
                    "application/x-www-form-urlencoded".to_owned(),
                ),
                ("X-Forwarded-For", "198.51.100.7".to_owned()),
            ],
            "user=canoatesta&password=pw-a",
        )
    };
    assert_eq!(browser("http://localhost", "same-origin").status, 303);
    // A `null` origin is nobody's, and a form from another site is turned away.
    assert_eq!(browser("null", "same-origin").status, 403);
    assert_eq!(browser("http://localhost", "cross-site").status, 403);
    assert_eq!(browser("http://evil.example", "same-site").status, 403);
    assert_eq!(
        browser("null", "same-origin").header("portal-refusal"),
        Some("origin")
    );
}

#[test]
fn the_origin_must_be_the_sites_own_scheme_and_host() {
    let rig = rig(|_| {}, 0);
    let to = To::Unix(rig.sock.clone());
    let post = |origin: &str, proto: Option<&str>| {
        let mut extra = vec![
            ("Origin", origin.to_owned()),
            (
                "Content-Type",
                "application/x-www-form-urlencoded".to_owned(),
            ),
            ("X-Forwarded-For", "198.51.100.7".to_owned()),
        ];
        if let Some(proto) = proto {
            extra.push(("X-Forwarded-Proto", proto.to_owned()));
        }
        request(&to, "POST", LOGIN, &extra, "user=canoatesta&password=pw-a").status
    };
    // Plain http on localhost is the site's own scheme; https is not, until the proxy says the page came over it.
    assert_eq!(post("https://localhost", None), 403);
    assert_eq!(post("http://localhost", Some("https")), 403);
    assert_eq!(post("https://localhost", Some("https")), 303);
    assert_eq!(post("http://localhost", None), 303);
}

#[test]
fn a_wrong_password_is_refused_and_one_addresss_failures_for_an_account_stop_the_tries_before_they_reach_the_accounts()
 {
    let rig = rig(|settings| settings.max_failures_per_pair = 3, 0);
    for _ in 0..3 {
        let answer = login(&rig, "canoatesta", "wrong", "203.0.113.9");
        assert_eq!(answer.status, 401);
        assert!(answer.cookie().is_none());
    }
    assert_eq!(rig.accounts.asked.load(Ordering::SeqCst), 3);
    // Past the limit even the right password is not asked of the accounts.
    let blocked = login(&rig, "canoatesta", "pw-a", "203.0.113.9");
    assert_eq!(blocked.status, 429);
    assert!(blocked.cookie().is_none());
    assert_eq!(rig.accounts.asked.load(Ordering::SeqCst), 3);
    // Another browser behind the proxy is not held to it, nor this one for another account.
    assert_eq!(
        login(&rig, "canoatesta", "pw-a", "203.0.113.10").status,
        303
    );
    assert_eq!(login(&rig, "canoatestb", "pw-b", "203.0.113.9").status, 303);
}

#[test]
fn tries_made_together_cannot_all_pass_the_limit_before_any_is_counted() {
    let rig = Arc::new(rig(|settings| settings.max_failures_per_pair = 3, 0));
    let threads: Vec<_> = (0..16)
        .map(|_| {
            let rig = Arc::clone(&rig);
            thread::spawn(move || login(&rig, "canoatesta", "wrong", "203.0.113.20").status)
        })
        .collect();
    let statuses: Vec<u16> = threads
        .into_iter()
        .map(|thread| thread.join().unwrap())
        .collect();
    assert_eq!(rig.accounts.asked.load(Ordering::SeqCst), 3, "{statuses:?}");
    assert_eq!(statuses.iter().filter(|status| **status == 429).count(), 13);
}

#[test]
fn an_accounts_failure_counts_and_a_busy_portal_does_not() {
    let rig = rig(|settings| settings.max_failures_per_pair = 2, 0);
    assert_eq!(
        login(&rig, "canoatesta", "FAIL", "203.0.113.30").status,
        503
    );
    assert_eq!(
        login(&rig, "canoatesta", "FAIL", "203.0.113.30").status,
        503
    );
    assert_eq!(
        login(&rig, "canoatesta", "pw-a", "203.0.113.30").status,
        429
    );
    assert_eq!(rig.accounts.asked.load(Ordering::SeqCst), 2);
}

#[test]
fn an_address_the_proxy_names_counts_and_one_a_local_user_names_does_not() {
    // On the loopback TCP address any local user can reach, the header is not believed: every try is from one address.
    let rig = rig(|settings| settings.max_failures_per_pair = 2, 0);
    let over_tcp = |forwarded: &str, password: &str| {
        call(
            rig.addr,
            "POST",
            LOGIN,
            &[
                ("Origin", origin(&rig)),
                (
                    "Content-Type",
                    "application/x-www-form-urlencoded".to_owned(),
                ),
                ("X-Forwarded-For", forwarded.to_owned()),
            ],
            &format!("user=canoatesta&password={password}"),
        )
        .status
    };
    assert_eq!(over_tcp("203.0.113.1", "wrong"), 401);
    assert_eq!(over_tcp("203.0.113.2", "wrong"), 401);
    assert_eq!(over_tcp("203.0.113.3", "pw-a"), 429);
    // On the proxy's socket the last address is the browser's; what the browser itself sent before it is not.
    let rig = self::rig(
        |settings| {
            settings.max_failures_per_pair = 2;
            settings.trusted_proxies = vec!["10.0.0.1".to_owned()];
        },
        0,
    );
    login(&rig, "canoatesta", "wrong", "203.0.113.1");
    login(&rig, "canoatesta", "wrong", "evil, 203.0.113.1, 10.0.0.1");
    assert_eq!(login(&rig, "canoatesta", "pw-a", "203.0.113.1").status, 429);
    assert_eq!(login(&rig, "canoatesta", "pw-a", "203.0.113.2").status, 303);
}

#[test]
fn an_account_is_slowed_for_everyone_once_it_has_many_failures_and_never_shut_out() {
    let rig = rig(
        |settings| {
            settings.slow_after_user_failures = 1;
            settings.slow = Duration::from_secs(1);
            settings.max_failures_per_pair = 5;
        },
        0,
    );
    for from in ["203.0.113.40", "203.0.113.41"] {
        login(&rig, "canoatesta", "wrong", from);
    }
    let started = std::time::Instant::now();
    let slowed = login(&rig, "canoatesta", "pw-a", "203.0.113.42");
    assert_eq!(slowed.status, 303, "the right password still gets in");
    assert!(
        started.elapsed() >= Duration::from_millis(250),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn a_failed_sign_in_takes_as_long_whether_or_not_the_account_exists() {
    let rig = rig(
        |settings| settings.failure_floor = Duration::from_millis(400),
        0,
    );
    for user in ["canoatesta", "no-such-canoa-account", "rootish", "lowuid"] {
        let started = std::time::Instant::now();
        let answer = login(&rig, user, "wrong", "203.0.113.50");
        assert_eq!(answer.status, 401, "{user}");
        assert!(
            started.elapsed() >= Duration::from_millis(380),
            "{user}: {:?}",
            started.elapsed()
        );
    }
    // A success is not held back.
    let started = std::time::Instant::now();
    assert_eq!(
        login(&rig, "canoatesta", "pw-a", "203.0.113.51").status,
        303
    );
    assert!(
        started.elapsed() < Duration::from_millis(300),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn root_and_an_account_below_the_lowest_user_id_never_sign_in_even_with_the_right_password() {
    let rig = rig(|_| {}, 0);
    for (user, password) in [("rootish", "pw-r"), ("lowuid", "pw-l")] {
        let answer = login(&rig, user, password, "203.0.113.60");
        assert_eq!(answer.status, 401, "{user}");
        assert!(answer.cookie().is_none());
    }
}

#[test]
fn a_sign_in_from_another_site_is_refused_before_the_accounts_are_asked() {
    let rig = rig(|_| {}, 0);
    for origin in ["http://evil.example", "null"] {
        let answer = call(
            rig.addr,
            "POST",
            LOGIN,
            &[
                ("Origin", origin.to_owned()),
                (
                    "Content-Type",
                    "application/x-www-form-urlencoded".to_owned(),
                ),
            ],
            "user=canoatesta&password=pw-a",
        );
        assert_eq!(answer.status, 403, "{origin}");
    }
    let none = call(
        rig.addr,
        "POST",
        LOGIN,
        &[(
            "Content-Type",
            "application/x-www-form-urlencoded".to_owned(),
        )],
        "user=canoatesta&password=pw-a",
    );
    assert_eq!(none.status, 403);
    assert_eq!(rig.accounts.asked.load(Ordering::SeqCst), 0);
    let host = call(
        rig.addr,
        "GET",
        LOGIN,
        &[("Host", "evil.example".to_owned())],
        "",
    );
    assert!(host.status == 421 || host.status == 400, "{}", host.status);
}

#[test]
fn signing_out_ends_the_session_and_clears_the_cookie() {
    let rig = rig(|_| {}, 0);
    let cookie = signed_in(&rig, "canoatesta");
    let out = call(
        rig.addr,
        "POST",
        "/portal/logout",
        &[("Cookie", cookie.clone()), ("Origin", origin(&rig))],
        "",
    );
    assert_eq!(out.status, 303);
    assert!(out.header("set-cookie").unwrap().contains("Max-Age=0"));
    assert_eq!(
        call(
            rig.addr,
            "GET",
            "/portal/session",
            &[("Cookie", cookie)],
            ""
        )
        .status,
        401
    );
}

#[test]
fn an_account_keeps_only_so_many_sessions() {
    let rig = rig(|settings| settings.max_sessions_per_user = 2, 0);
    // The shared sessions count their use in whole seconds: each sign-in comes in a later second than the one before.
    let first = signed_in(&rig, "canoatesta");
    thread::sleep(Duration::from_millis(1100));
    let second = signed_in(&rig, "canoatesta");
    let other = signed_in(&rig, "canoatestb");
    thread::sleep(Duration::from_millis(1100));
    let third = signed_in(&rig, "canoatesta");
    let alive = |cookie: &str| {
        call(
            rig.addr,
            "GET",
            "/portal/session",
            &[("Cookie", cookie.to_owned())],
            "",
        )
        .status
    };
    assert_eq!(alive(&first), 401, "the oldest went");
    assert_eq!(
        (alive(&second), alive(&third), alive(&other)),
        (200, 200, 200)
    );
}

#[test]
fn the_index_lists_the_users_own_host_with_channels_through_the_portal_and_starts_it_once() {
    let rig = rig(|_| {}, 0);
    let cookie = signed_in(&rig, "canoatesta");
    for _ in 0..2 {
        let index = call(
            rig.addr,
            "GET",
            web::HOST_INDEX,
            &[("Cookie", cookie.clone())],
            "",
        );
        assert_eq!(index.status, 200);
        let json =
            serde_json::to_value(toml::from_str::<toml::Value>(&index.body).unwrap()).unwrap();
        assert_eq!(json["peer"], STAND_IN_PEER);
        assert_eq!(json["user"], "canoatesta");
        let urls: Vec<&str> = json["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry["url"].as_str().unwrap())
            .collect();
        let host = rig.addr.to_string();
        assert_eq!(
            urls,
            [
                format!("ws://{host}/portal/ws/entry/x"),
                format!("ws://{host}/portal/ws/control")
            ]
        );
    }
    assert_eq!(rig.hosts.starts.load(Ordering::SeqCst), 1);
}

#[test]
fn only_the_sites_own_page_may_start_the_users_host() {
    let rig = rig(|_| {}, 0);
    let cookie = signed_in(&rig, "canoatesta");
    let get = |site: Option<&str>| {
        let mut extra = vec![("Cookie", cookie.clone())];
        if let Some(site) = site {
            extra.push(("Sec-Fetch-Site", site.to_owned()));
        }
        call(rig.addr, "GET", web::HOST_INDEX, &extra, "").status
    };
    assert_eq!(get(Some("cross-site")), 403);
    assert_eq!(get(Some("same-site")), 403);
    assert_eq!(
        rig.hosts.starts.load(Ordering::SeqCst),
        0,
        "a cross-site request started a host"
    );
    assert_eq!(get(Some("same-origin")), 200);
    assert_eq!(get(None), 200);
}

#[test]
fn an_account_that_is_gone_is_given_no_host_and_loses_its_sessions() {
    let rig = rig(|_| {}, 0);
    let cookie = signed_in(&rig, "canoatesta");
    assert_eq!(
        call(
            rig.addr,
            "GET",
            web::HOST_INDEX,
            &[("Cookie", cookie.clone())],
            ""
        )
        .status,
        200
    );
    rig.accounts
        .gone
        .lock()
        .unwrap()
        .insert("canoatesta".to_owned());
    assert_eq!(
        call(
            rig.addr,
            "GET",
            web::HOST_INDEX,
            &[("Cookie", cookie.clone())],
            ""
        )
        .status,
        401
    );
    assert_eq!(
        call(
            rig.addr,
            "GET",
            "/portal/session",
            &[("Cookie", cookie)],
            ""
        )
        .status,
        401
    );
}

#[test]
fn only_so_many_hosts_run_at_once() {
    let rig = rig(|settings| settings.max_hosts = 1, 0);
    let (a, b) = (signed_in(&rig, "canoatesta"), signed_in(&rig, "canoatestb"));
    assert_eq!(
        call(rig.addr, "GET", web::HOST_INDEX, &[("Cookie", a)], "").status,
        200
    );
    assert_eq!(
        call(rig.addr, "GET", web::HOST_INDEX, &[("Cookie", b)], "").status,
        503
    );
    assert_eq!(rig.hosts.starts.load(Ordering::SeqCst), 1);
}

#[test]
fn a_host_that_never_answers_delays_nobody_else() {
    let rig = Arc::new(rig(|settings| settings.start = Duration::from_secs(2), 0));
    let (slow, b) = (
        signed_in(&rig, "canoatestslow"),
        signed_in(&rig, "canoatestb"),
    );
    let waiting = {
        let rig = Arc::clone(&rig);
        thread::spawn(move || {
            call(rig.addr, "GET", web::HOST_INDEX, &[("Cookie", slow)], "").status
        })
    };
    thread::sleep(Duration::from_millis(300));
    let started = std::time::Instant::now();
    assert_eq!(
        call(rig.addr, "GET", web::HOST_INDEX, &[("Cookie", b)], "").status,
        200
    );
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "{:?}",
        started.elapsed()
    );
    // The one that is waiting ends within the question's own deadline, not a read at a time.
    let began = std::time::Instant::now();
    assert_eq!(waiting.join().unwrap(), 503);
    assert!(
        began.elapsed() < Duration::from_secs(14),
        "{:?}",
        began.elapsed()
    );
}

fn open_channel(
    rig: &Rig<impl Sized>,
    path: &str,
    cookie: &str,
    origin: &str,
) -> Result<tungstenite::WebSocket<TcpStream>, u16> {
    open_channel_via(rig, rig.addr, path, cookie, origin)
}

/// [`open_channel`] reaching the portal at `via`, a proxy in front of it, still naming the portal in `Host`.
fn open_channel_via(
    rig: &Rig<impl Sized>,
    via: SocketAddr,
    path: &str,
    cookie: &str,
    origin: &str,
) -> Result<tungstenite::WebSocket<TcpStream>, u16> {
    let stream = TcpStream::connect(via).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let request = tungstenite::http::Request::builder()
        .uri(format!("ws://{}{path}", rig.addr))
        .header("Host", rig.addr.to_string())
        .header("Origin", origin)
        .header("Cookie", cookie)
        .header("Connection", "Upgrade")
        .header("Upgrade", "websocket")
        .header("Sec-WebSocket-Version", "13")
        .header(
            "Sec-WebSocket-Key",
            tungstenite::handshake::client::generate_key(),
        )
        .body(())
        .unwrap();
    match tungstenite::client(request, stream) {
        Ok((socket, _)) => Ok(socket),
        Err(tungstenite::HandshakeError::Failure(tungstenite::Error::Http(response))) => {
            Err(response.status().as_u16())
        }
        Err(_) => Err(0),
    }
}

fn exchange(socket: &mut tungstenite::WebSocket<TcpStream>, message: &[u8]) -> String {
    socket
        .send(tungstenite::Message::Binary(message.to_vec().into()))
        .unwrap();
    match socket.read().unwrap() {
        tungstenite::Message::Binary(reply) => String::from_utf8_lossy(&reply).into_owned(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn each_user_reaches_only_their_own_host_and_a_channel_needs_the_cookie_the_page_and_a_plain_name()
{
    let rig = rig(|_| {}, 0);
    let (a, b) = (signed_in(&rig, "canoatesta"), signed_in(&rig, "canoatestb"));
    let origin = origin(&rig);
    let mut for_a = open_channel(&rig, "/portal/ws/entry/x", &a, &origin).unwrap();
    let mut for_b = open_channel(&rig, "/portal/ws/entry/x", &b, &origin).unwrap();
    assert_eq!(exchange(&mut for_a, b"hello"), "canoatesta/entry:hello");
    assert_eq!(exchange(&mut for_b, b"hello"), "canoatestb/entry:hello");
    let mut control = open_channel(&rig, "/portal/ws/control", &a, &origin).unwrap();
    assert_eq!(
        exchange(&mut control, b"ledger"),
        "canoatesta/control:ledger"
    );
    for path in [
        "/portal/ws/entry/..%2Fcanoatestb",
        "/portal/ws/entry/../../canoatestb/entries/x",
        "/portal/ws/entry/x.sock",
        "/portal/ws/entry/",
        "/portal/ws/entry/canoatestb/x",
        "/portal/ws/canoatestb",
    ] {
        assert!(
            matches!(open_channel(&rig, path, &a, &origin), Err(404 | 400)),
            "{path}"
        );
    }
    assert_eq!(
        open_channel(&rig, "/portal/ws/entry/x", "__Host-canoa=nothing", &origin).err(),
        Some(401)
    );
    assert_eq!(
        open_channel(&rig, "/portal/ws/entry/x", &a, "http://evil.example").err(),
        Some(403)
    );
    assert_eq!(
        open_channel(&rig, "/portal/ws/entry/x", &a, "").err(),
        Some(403)
    );
}

#[test]
fn signing_out_closes_the_channels_the_session_holds() {
    let rig = rig(|_| {}, 0);
    let cookie = signed_in(&rig, "canoatesta");
    let origin = origin(&rig);
    let mut socket = open_channel(&rig, "/portal/ws/entry/x", &cookie, &origin).unwrap();
    assert_eq!(exchange(&mut socket, b"a"), "canoatesta/entry:a");
    call(
        rig.addr,
        "POST",
        "/portal/logout",
        &[("Cookie", cookie), ("Origin", origin)],
        "",
    );
    let ended = (0..40).any(|_| {
        thread::sleep(Duration::from_millis(100));
        socket
            .send(tungstenite::Message::Binary(b"b".to_vec().into()))
            .is_err()
            || socket.read().is_err()
    });
    assert!(ended, "the channel outlived the session");
}

#[test]
fn a_user_may_hold_only_so_many_channels() {
    let rig = rig(|settings| settings.max_relays_per_user = 2, 0);
    let cookie = signed_in(&rig, "canoatesta");
    let origin = origin(&rig);
    let _one = open_channel(&rig, "/portal/ws/entry/x", &cookie, &origin).unwrap();
    let _two = open_channel(&rig, "/portal/ws/entry/x", &cookie, &origin).unwrap();
    assert_eq!(
        open_channel(&rig, "/portal/ws/entry/x", &cookie, &origin).err(),
        Some(503)
    );
}

#[test]
fn a_message_over_the_limit_ends_the_channel() {
    let rig = rig(|settings| settings.max_message = 1000, 0);
    let cookie = signed_in(&rig, "canoatesta");
    let mut socket = open_channel(&rig, "/portal/ws/entry/x", &cookie, &origin(&rig)).unwrap();
    assert_eq!(
        exchange(&mut socket, &[b'a'; 100]).len(),
        "canoatesta/entry:".len() + 100
    );
    let _ = socket.send(tungstenite::Message::Binary(vec![b'a'; 5000].into()));
    let ended = (0..40).any(|_| {
        thread::sleep(Duration::from_millis(100));
        socket.read().is_err()
    });
    assert!(ended, "a message over the limit was carried");
}

#[test]
fn a_text_message_reaches_the_host_as_the_same_bytes() {
    let rig = rig(|settings| settings.max_message = 1000, 0);
    let cookie = signed_in(&rig, "canoatesta");
    let mut socket = open_channel(&rig, "/portal/ws/entry/x", &cookie, &origin(&rig)).unwrap();
    // The browser's WebCrypto proof hello is a text message holding JSON.
    let hello = r#"{"type":"hello","key":"AQID"}"#;
    socket
        .send(tungstenite::Message::Text(hello.to_owned().into()))
        .unwrap();
    match socket.read().unwrap() {
        tungstenite::Message::Binary(reply) => {
            assert_eq!(
                String::from_utf8_lossy(&reply),
                format!("canoatesta/entry:{hello}")
            );
        }
        other => panic!("{other:?}"),
    }
    // The channel carries on after it.
    assert_eq!(exchange(&mut socket, b"a"), "canoatesta/entry:a");
}

#[test]
fn a_text_message_over_the_limit_ends_the_channel() {
    let rig = rig(|settings| settings.max_message = 1000, 0);
    let cookie = signed_in(&rig, "canoatesta");
    let mut socket = open_channel(&rig, "/portal/ws/entry/x", &cookie, &origin(&rig)).unwrap();
    let _ = socket.send(tungstenite::Message::Text("a".repeat(5000).into()));
    let ended = (0..40).any(|_| {
        thread::sleep(Duration::from_millis(100));
        socket.read().is_err()
    });
    assert!(ended, "a text message over the limit was carried");
}

/// A proxy in front of `target` that cuts a connection which has carried no byte either way for `idle`, as one with a short
/// client timeout does. Returns its address.
fn idle_cutting_proxy(target: SocketAddr, idle: Duration) -> SocketAddr {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    thread::spawn(move || {
        while let Ok((client, _)) = listener.accept() {
            let Ok(server) = TcpStream::connect(target) else {
                continue;
            };
            let last = Arc::new(Mutex::new(std::time::Instant::now()));
            for (mut from, mut to) in [
                (client.try_clone().unwrap(), server.try_clone().unwrap()),
                (server, client),
            ] {
                let last = Arc::clone(&last);
                thread::spawn(move || {
                    from.set_read_timeout(Some(Duration::from_millis(50)))
                        .unwrap();
                    let mut buffer = [0u8; 4096];
                    loop {
                        match from.read(&mut buffer) {
                            Ok(0) => break,
                            Ok(n) => {
                                *last.lock().unwrap() = std::time::Instant::now();
                                if to.write_all(&buffer[..n]).is_err() {
                                    break;
                                }
                            }
                            Err(error)
                                if matches!(
                                    error.kind(),
                                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                                ) =>
                            {
                                if last.lock().unwrap().elapsed() >= idle {
                                    break;
                                }
                            }
                            Err(_) => break,
                        }
                    }
                    let _ = from.shutdown(std::net::Shutdown::Both);
                    let _ = to.shutdown(std::net::Shutdown::Both);
                });
            }
        }
    });
    addr
}

/// Reads and answers whatever arrives for `span`, as a browser does by itself.
fn stay_for(socket: &mut tungstenite::WebSocket<TcpStream>, span: Duration) {
    socket
        .get_mut()
        .set_read_timeout(Some(Duration::from_millis(100)))
        .unwrap();
    let until = std::time::Instant::now() + span;
    while std::time::Instant::now() < until {
        match socket.read() {
            Ok(_) | Err(tungstenite::Error::Io(_)) => {}
            Err(error) => panic!("the channel ended: {error}"),
        }
        let _ = socket.flush();
    }
    socket
        .get_mut()
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
}

#[test]
fn a_proxy_that_cuts_a_silent_connection_keeps_a_channel_the_portal_pings() {
    let rig = rig(|settings| settings.ping = Duration::from_millis(200), 0);
    let cookie = signed_in(&rig, "canoatesta");
    let proxy = idle_cutting_proxy(rig.addr, Duration::from_millis(1000));
    let mut socket =
        open_channel_via(&rig, proxy, "/portal/ws/control", &cookie, &origin(&rig)).unwrap();
    assert_eq!(exchange(&mut socket, b"one"), "canoatesta/control:one");
    stay_for(&mut socket, Duration::from_millis(3000));
    assert_eq!(exchange(&mut socket, b"two"), "canoatesta/control:two");
}

#[test]
fn a_channel_that_answers_no_ping_is_closed_after_two() {
    let rig = rig(|settings| settings.ping = Duration::from_millis(200), 0);
    let cookie = signed_in(&rig, "canoatesta");
    let mut socket = open_channel(&rig, "/portal/ws/control", &cookie, &origin(&rig)).unwrap();
    // Read the bytes raw, so no pong is ever sent.
    let raw = socket.get_mut();
    raw.set_read_timeout(Some(Duration::from_millis(100)))
        .unwrap();
    let mut buffer = [0u8; 256];
    let began = std::time::Instant::now();
    let ended = loop {
        match raw.read(&mut buffer) {
            Ok(0) => break true,
            Ok(_) => {}
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) => {}
            Err(_) => break true,
        }
        if began.elapsed() > Duration::from_secs(5) {
            break false;
        }
    };
    assert!(ended, "a channel that answered no ping stayed open");
}

#[test]
fn the_browsers_key_is_introduced_to_its_users_host_only_and_waited_for() {
    let rig = rig(|_| {}, 2);
    let cookie = signed_in(&rig, "canoatesta");
    let origin = origin(&rig);
    let pair = |cookie: &str, origin: &str| {
        call(
            rig.addr,
            "POST",
            "/portal/pair",
            &[
                ("Cookie", cookie.to_owned()),
                ("Origin", origin.to_owned()),
                ("Content-Type", "application/json".to_owned()),
            ],
            r#"{"peer":"sha256:browserkey"}"#,
        )
    };
    assert_eq!(pair(&cookie, &origin).status, 200);
    assert_eq!(
        rig.hosts.introduced.lock().unwrap().as_slice(),
        ["canoatesta:sha256:browserkey"]
    );
    assert_eq!(pair("", &origin).status, 401);
    assert_eq!(pair(&cookie, "http://evil.example").status, 403);
    assert_eq!(rig.hosts.introduced.lock().unwrap().len(), 1);
}

#[test]
fn a_key_that_never_connects_is_not_introduced() {
    let rig = rig(
        |settings| settings.pair = Duration::from_millis(600),
        usize::MAX,
    );
    let cookie = signed_in(&rig, "canoatesta");
    let answer = call(
        rig.addr,
        "POST",
        "/portal/pair",
        &[("Cookie", cookie), ("Origin", origin(&rig))],
        r#"{"peer":"sha256:x"}"#,
    );
    assert_eq!(answer.status, 404);
    assert!(rig.hosts.introduced.lock().unwrap().is_empty());
}

#[test]
fn an_idle_host_is_stopped_and_comes_back_at_the_next_use_and_one_in_use_is_not() {
    let rig = rig(|settings| settings.idle = Duration::from_millis(300), 0);
    let cookie = signed_in(&rig, "canoatesta");
    let origin = origin(&rig);
    let mut socket = open_channel(&rig, "/portal/ws/entry/x", &cookie, &origin).unwrap();
    assert_eq!(exchange(&mut socket, b"1"), "canoatesta/entry:1");
    thread::sleep(Duration::from_millis(1500));
    assert_eq!(
        rig.hosts.stops.load(Ordering::SeqCst),
        0,
        "a host in use was stopped"
    );
    assert_eq!(exchange(&mut socket, b"2"), "canoatesta/entry:2");
    drop(socket);
    let stopped = (0..60).any(|_| {
        thread::sleep(Duration::from_millis(100));
        rig.hosts.stops.load(Ordering::SeqCst) == 1
    });
    assert!(stopped, "an idle host was not stopped");
    let mut again = open_channel(&rig, "/portal/ws/entry/x", &cookie, &origin).unwrap();
    assert_eq!(exchange(&mut again, b"3"), "canoatesta/entry:3");
    assert_eq!(rig.hosts.starts.load(Ordering::SeqCst), 2);
}

#[test]
fn a_host_that_says_it_is_busy_is_not_stopped_for_having_no_channel_and_one_that_says_it_is_idle_is()
 {
    let rig = rig(|settings| settings.idle = Duration::from_millis(300), 0);
    let busy = Activity::busy(vec![Reason::new("terminal", 1)]);
    *rig.hosts.activity.lock().unwrap() = Some(busy);
    let cookie = signed_in(&rig, "canoatesta");
    let origin = origin(&rig);
    let mut socket = open_channel(&rig, "/portal/ws/entry/x", &cookie, &origin).unwrap();
    assert_eq!(exchange(&mut socket, b"1"), "canoatesta/entry:1");
    drop(socket);
    thread::sleep(Duration::from_millis(2000));
    assert_eq!(
        rig.hosts.stops.load(Ordering::SeqCst),
        0,
        "a host with a terminal running was stopped for having no channel open"
    );
    // Idle, but not for as long as the portal waits: the host's own time counts.
    *rig.hosts.activity.lock().unwrap() = Some(Activity::idle(50));
    thread::sleep(Duration::from_millis(1200));
    assert_eq!(rig.hosts.stops.load(Ordering::SeqCst), 0);
    *rig.hosts.activity.lock().unwrap() = Some(Activity::idle(60_000));
    let stopped = (0..60).any(|_| {
        thread::sleep(Duration::from_millis(100));
        rig.hosts.stops.load(Ordering::SeqCst) == 1
    });
    assert!(
        stopped,
        "a host that reports it has been idle was not stopped"
    );
}

#[test]
fn the_portal_reads_what_a_host_says_it_is_doing_and_nothing_when_it_cannot_say() {
    let rig = rig(|_| {}, 0);
    let cookie = signed_in(&rig, "canoatesta");
    let origin = origin(&rig);
    let _socket = open_channel(&rig, "/portal/ws/entry/x", &cookie, &origin).unwrap();
    // A host that does not know the request answers with an error: no report.
    assert_eq!(rig.inner.instances.activity("canoatesta"), None);
    *rig.hosts.activity.lock().unwrap() = Some(Activity::busy(vec![{
        let mut reason = Reason::new("turn", 1);
        reason.detail = Some("Claude".to_owned());
        reason
    }]));
    let report = rig
        .inner
        .instances
        .activity("canoatesta")
        .expect("a report");
    assert!(report.busy);
    assert_eq!(report.reasons[0], {
        let mut reason = Reason::new("turn", 1);
        reason.detail = Some("Claude".to_owned());
        reason
    });
    assert_eq!(rig.inner.instances.activity("nobody"), None);
}

#[test]
fn the_unit_controller_takes_no_name_a_unit_is_not_made_of() {
    let systemd = Systemd {
        systemctl: PathBuf::from("/nonexistent/systemctl"),
        elevate: Vec::new(),
        unit: "canoa@{user}.service".to_owned(),
        ..Systemd::new()
    };
    for bad in ["", "a b", "a@b", "../x", "a/b", "-x", "a\nb", "1000", "0"] {
        let error = systemd.start(start_of(bad, 1001), &NoReach).unwrap_err();
        assert_eq!(error.status, Code::GUATIAO_ERR_BAD_VALUE, "{bad:?}");
        assert_eq!(
            systemd
                .stop(Stop::of("uid:1001", bad, 1001), &NoReach)
                .unwrap_err()
                .status,
            Code::GUATIAO_ERR_BAD_VALUE
        );
    }
    assert_ne!(
        systemd
            .start(start_of("canoatesta", 1001), &NoReach)
            .unwrap_err()
            .status,
        Code::GUATIAO_ERR_BAD_VALUE
    );
}

fn start_of(name: &str, uid: u32) -> Start {
    Start::new(Person::new(format!("uid:{uid}"), name, uid))
}

#[test]
fn the_unit_controller_runs_a_host_for_the_persons_own_account_and_says_where_and_who() {
    let dir =
        crate::test_isolation::temp_dir().join(format!("canoa-portal-link-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("systemctl");
    std::fs::write(&script, "#!/bin/sh\nexit 0\n").unwrap();
    std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let systemd = Systemd {
        systemctl: script,
        socket_dir: PathBuf::from("/run/canoa"),
        ..Systemd::new()
    };
    assert_eq!(systemd.describe().unwrap().problem(), None);
    let started = systemd
        .start(start_of("canoatesta", 1001), &NoReach)
        .unwrap();
    assert_eq!(
        started.link,
        Link::Socket {
            dir: "/run/canoa/canoatesta".to_owned(),
            maker_uid: 1001
        },
        "the sockets are the person's own folder's, made by the person's account"
    );
    // What a person's own account does not have is refused, and says which.
    let mut instance_store = start_of("canoatesta", 1001);
    instance_store.storage = Storage::Instance;
    assert_eq!(
        systemd.start(instance_store, &NoReach).unwrap_err().status,
        Code::GUATIAO_ERR_UNSUPPORTED
    );
    let mut mapped = start_of("canoatesta", 1001);
    mapped.id_map = Some(canoa::instance_controller::IdMap::new(
        0,
        2_000_000_000,
        65536,
    ));
    assert_eq!(
        systemd.start(mapped, &NoReach).unwrap_err().status,
        Code::GUATIAO_ERR_UNSUPPORTED
    );
    // A person with no account id on the sign-in has no unit to run as.
    let nameless = Start::new(Person::new("name:canoatesta", "canoatesta", 1));
    assert_eq!(
        systemd.start(nameless, &NoReach).unwrap_err().status,
        Code::GUATIAO_ERR_BAD_VALUE
    );
    assert_eq!(
        systemd
            .remove_storage(RemoveStorage::of("uid:1001", "canoatesta", 1001), &NoReach)
            .unwrap_err()
            .status,
        Code::GUATIAO_ERR_UNSUPPORTED
    );
    let bad_unit = Systemd {
        unit: "canoa.service".to_owned(),
        ..Systemd::new()
    };
    assert!(
        bad_unit.describe().is_err(),
        "a unit with no {{user}} is refused"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn start_and_stop_never_wait_for_a_password() {
    let dir = crate::test_isolation::temp_dir()
        .join(format!("canoa-portal-words-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("systemctl");
    std::fs::write(&script, "#!/bin/sh\necho \"$@\" > \"$0.said\"\n").unwrap();
    std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let systemd = Systemd {
        systemctl: script.clone(),
        elevate: Vec::new(),
        unit: "canoa@{user}.service".to_owned(),
        ..Systemd::new()
    };
    systemd
        .start(start_of("canoatesta", 1001), &NoReach)
        .unwrap();
    let said = std::fs::read_to_string(dir.join("systemctl.said")).unwrap();
    assert_eq!(
        said.trim(),
        "start --no-ask-password canoa@canoatesta.service"
    );
    systemd
        .stop(Stop::of("uid:1001", "canoatesta", 1001), &NoReach)
        .unwrap();
    let said = std::fs::read_to_string(dir.join("systemctl.said")).unwrap();
    assert_eq!(
        said.trim(),
        "stop --no-ask-password canoa@canoatesta.service"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_running_hosts_are_the_users_named_in_the_units_systemctl_lists() {
    let dir =
        crate::test_isolation::temp_dir().join(format!("canoa-portal-ctl-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("systemctl");
    std::fs::write(
        &script,
        "#!/bin/sh\ncat <<'LIST'\ncanoa@canoatesta.service loaded active running Canoa for canoatesta\ncanoa@bad@name.service loaded active running x\ncanoa@..%2Fx.service loaded active running x\ncanoa@1000.service loaded active running x\nother.service loaded active running x\nLIST\n",
    )
    .unwrap();
    std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    // Listing is its own program: the one that starts and stops may be a helper that takes no other words.
    let systemd = Systemd {
        systemctl: PathBuf::from("/nonexistent/helper"),
        list: script,
        ..Systemd::new()
    };
    let listed = systemd.list(&NoReach).unwrap();
    assert_eq!(
        listed
            .iter()
            .map(|each| each.name.as_str())
            .collect::<Vec<_>>(),
        ["canoatesta"]
    );
    assert!(listed.iter().all(|each| each.state == State::Running));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_portal_with_no_site_or_a_site_without_an_index_does_not_start() {
    let none = Portal::bind(
        Settings::default(),
        Arc::new(Fixed {
            accounts: Mutex::new(HashMap::new()),
            gone: Mutex::new(HashSet::new()),
            unsure: Mutex::new(HashSet::new()),
            asked: AtomicUsize::new(0),
            certificates: Mutex::new(HashMap::new()),
            presented: Mutex::new(Vec::new()),
            last_client: Mutex::new(None),
        }),
        Arc::new(Systemd::new()),
    );
    assert!(matches!(none, Err(PortalError::Site(_))));
    let empty = crate::test_isolation::temp_dir()
        .join(format!("canoa-portal-empty-{}", std::process::id()));
    std::fs::create_dir_all(&empty).unwrap();
    let settings = Settings {
        site: Some(empty.clone()),
        ..Settings::default()
    };
    let missing = Portal::bind(
        settings,
        Arc::new(Fixed {
            accounts: Mutex::new(HashMap::new()),
            gone: Mutex::new(HashSet::new()),
            unsure: Mutex::new(HashSet::new()),
            asked: AtomicUsize::new(0),
            certificates: Mutex::new(HashMap::new()),
            presented: Mutex::new(Vec::new()),
            last_client: Mutex::new(None),
        }),
        Arc::new(Systemd::new()),
    );
    assert!(matches!(missing, Err(PortalError::Site(_))));
    let _ = std::fs::remove_dir_all(empty);
}

#[test]
fn a_socket_another_users_process_made_is_never_dialed_for_a_person_whose_folder_leads_to_it() {
    let rig = rig(|_| {}, 0);
    rig.accounts
        .accounts
        .lock()
        .unwrap()
        .get_mut("canoatestb")
        .unwrap()
        .1 = mine() + 1;
    let a = signed_in(&rig, "canoatesta");
    let b = login(&rig, "canoatestb", "pw-b", "198.51.100.8")
        .cookie()
        .expect("a cookie");
    let origin = origin(&rig);
    let mut channel = open_channel(&rig, "/portal/ws/entry/x", &a, &origin).unwrap();
    assert_eq!(exchange(&mut channel, b"hello"), "canoatesta/entry:hello");
    assert_eq!(
        call(
            rig.addr,
            "GET",
            web::HOST_INDEX,
            &[("Cookie", b.clone())],
            ""
        )
        .status,
        503
    );
    assert_eq!(
        open_channel(&rig, "/portal/ws/entry/x", &b, &origin).err(),
        Some(503)
    );
    let pair = call(
        rig.addr,
        "POST",
        "/portal/pair",
        &[("Cookie", b), ("Origin", origin)],
        r#"{"peer":"sha256:x"}"#,
    );
    assert_eq!(pair.status, 503);
    assert!(rig.hosts.introduced.lock().unwrap().is_empty());
}

#[test]
fn the_rule_the_guide_gives_polkit_is_the_validators_pattern() {
    // Names that the pattern's first character or length refuses are refused by the validator too, and the other way round.
    for (name, valid) in [
        ("a", true),
        ("_", true),
        ("Zed.x-y_9", true),
        ("9a", false),
        ("1000", false),
        (".a", false),
        ("-a", false),
        ("a@b", false),
    ] {
        assert_eq!(valid_user(name), valid, "{name}");
    }
}

#[test]
fn the_root_helper_refuses_what_the_validator_does_and_every_account_below_the_lowest_user_id() {
    let helper = format!("{}/dist/canoa-instance", env!("CARGO_MANIFEST_DIR"));
    for words in [
        ["start", "canoa@root.service"],
        ["start", "canoa@daemon.service"],
        ["start", "canoa@1000.service"],
        ["start", "canoa@0.service"],
        ["start", "canoa@a@b.service"],
        ["start", "canoa@.service"],
        ["start", "canoa@a/b.service"],
        ["start", "other@alice.service"],
        ["restart", "canoa@alice.service"],
        ["start", "canoa@-x.service"],
    ] {
        let status = std::process::Command::new("sh")
            .arg(&helper)
            .args(words)
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(2), "{words:?}");
    }
}

#[test]
fn a_request_waits_while_the_directory_cannot_say_and_the_session_ends_only_when_it_says_gone() {
    let rig = rig(|_| {}, 0);
    let cookie = signed_in(&rig, "canoatesta");
    rig.accounts
        .unsure
        .lock()
        .unwrap()
        .insert("canoatesta".to_owned());
    let index = |cookie: &str| {
        call(
            rig.addr,
            "GET",
            web::HOST_INDEX,
            &[("Cookie", cookie.to_owned())],
            "",
        )
        .status
    };
    // The groups the policy is told cannot be learnt, so the request is not served, and nobody is signed out for it.
    assert_eq!(index(&cookie), 503, "a directory that does not answer");
    rig.accounts.unsure.lock().unwrap().clear();
    assert_eq!(index(&cookie), 200, "and the session stood meanwhile");
    rig.accounts
        .unsure
        .lock()
        .unwrap()
        .insert("canoatesta".to_owned());
    rig.accounts
        .gone
        .lock()
        .unwrap()
        .insert("canoatesta".to_owned());
    assert_eq!(index(&cookie), 401);
}

#[test]
fn a_call_to_systemctl_that_never_ends_is_ended() {
    let dir =
        crate::test_isolation::temp_dir().join(format!("canoa-portal-slow-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("systemctl");
    std::fs::write(&script, "#!/bin/sh\nexec sleep 30\n").unwrap();
    std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let systemd = Systemd {
        systemctl: script,
        timeout: Duration::from_millis(400),
        ..Systemd::new()
    };
    let started = std::time::Instant::now();
    let error = systemd
        .start(start_of("canoatesta", 1001), &NoReach)
        .unwrap_err();
    assert_eq!(error.status, Code::GUATIAO_ERR_GONE);
    assert!(error.message().contains("too long"), "{}", error.message());
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_portal_that_starts_again_adopts_the_hosts_already_running_and_stops_them_when_idle() {
    let first = rig(|_| {}, 0);
    let cookie = signed_in(&first, "canoatesta");
    assert_eq!(
        call(
            first.addr,
            "GET",
            web::HOST_INDEX,
            &[("Cookie", cookie)],
            ""
        )
        .status,
        200
    );
    first.stopper.stop();
    thread::sleep(Duration::from_millis(200));
    // A second portal, on the same machine's units, with nobody using the host that is up.
    let base = first.dir.parent().unwrap().to_path_buf();
    let settings = Settings {
        socket: Some(base.join("front").join("second.sock")),
        listen: None,
        site: Some(first.root.clone()),
        database: first.inner.settings.database.clone(),
        idle: Duration::from_millis(400),
        failure_floor: Duration::ZERO,
        ..Settings::default()
    };
    let second = Portal::bind(settings, first.accounts.clone(), first.hosts.clone()).unwrap();
    let stopper = second.stopper();
    thread::spawn(move || second.run());
    let stopped = (0..60).any(|_| {
        thread::sleep(Duration::from_millis(100));
        first.hosts.stops.load(Ordering::SeqCst) == 1
    });
    stopper.stop();
    assert!(
        stopped,
        "a host that was up when the portal started was never stopped"
    );
}

#[test]
fn the_site_behind_the_sign_in_is_kept_private_and_asked_about_with_its_tag() {
    let rig = rig(|_| {}, 0);
    std::fs::create_dir_all(rig.root.join("canvaskit")).unwrap();
    std::fs::write(rig.root.join("main.dart.js"), "code").unwrap();
    std::fs::write(rig.root.join("main.3f9a1b2c.js"), "hashed").unwrap();
    std::fs::write(rig.root.join("canvaskit").join("canvaskit.wasm"), "wasm").unwrap();
    let cookie = signed_in(&rig, "canoatesta");
    let with = |path: &str, extra: &[(&str, String)]| {
        let mut headers = vec![("Cookie", cookie.clone())];
        headers.extend(extra.iter().cloned());
        call(rig.addr, "GET", path, &headers, "")
    };
    for (path, cache) in [
        ("/", "private, no-cache"),
        ("/main.dart.js", "private, no-cache"),
        ("/canvaskit/canvaskit.wasm", "private, no-cache"),
        ("/main.3f9a1b2c.js", "private, max-age=31536000, immutable"),
    ] {
        let answer = with(path, &[]);
        assert_eq!(answer.status, 200, "{path}");
        assert_eq!(answer.header("cache-control"), Some(cache), "{path}");
        assert!(answer.header("last-modified").is_some(), "{path}");
    }
    let first = with("/main.dart.js", &[]);
    let tag = first.header("etag").unwrap().to_owned();
    assert!(!tag.starts_with("W/"), "{tag}");
    let again = with("/main.dart.js", &[("If-None-Match", tag.clone())]);
    assert_eq!(again.status, 304);
    assert!(again.body.is_empty());
    assert_eq!(again.header("etag"), Some(tag.as_str()));
    assert_eq!(again.header("cache-control"), Some("private, no-cache"));
    assert_eq!(again.header("content-length"), None);

    std::fs::write(rig.root.join("main.dart.js"), "new code, longer").unwrap();
    let changed = with("/main.dart.js", &[("If-None-Match", tag.clone())]);
    assert_eq!(changed.status, 200);
    assert_eq!(changed.body, "new code, longer");
    assert_ne!(changed.header("etag"), Some(tag.as_str()));

    // The file is anyone's: the old tag matches nothing now, so a browser with no session is sent the new file.
    let anonymous = call(
        rig.addr,
        "GET",
        "/main.dart.js",
        &[("If-None-Match", tag)],
        "",
    );
    assert_eq!(anonymous.status, 200);
}

#[test]
fn a_file_the_build_coded_is_sent_in_that_coding_behind_the_sign_in_and_the_index_never_is() {
    use std::io::Write as _;
    let rig = rig(|_| {}, 0);
    let code = "function start() { return 1; }\n".repeat(300);
    let gzip = |bytes: &[u8]| {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        encoder.write_all(bytes).unwrap();
        encoder.finish().unwrap()
    };
    let coded = gzip(code.as_bytes());
    for name in ["main.3f9a1b2c.js", "index.html"] {
        std::fs::write(rig.root.join(name), &code).unwrap();
        std::fs::write(rig.root.join(format!("{name}.gz")), &coded).unwrap();
    }
    let cookie = signed_in(&rig, "canoatesta");
    let with = |path: &str, encoding: &str| {
        let mut headers = vec![("Cookie", cookie.clone())];
        if !encoding.is_empty() {
            headers.push(("Accept-Encoding", encoding.to_owned()));
        }
        call(rig.addr, "GET", path, &headers, "")
    };
    let answered = with("/main.3f9a1b2c.js", "gzip, br");
    assert_eq!(answered.status, 200);
    assert_eq!(answered.header("content-encoding"), Some("gzip"));
    assert_eq!(answered.header("vary"), Some("Accept-Encoding"));
    assert_eq!(
        answered.header("cache-control"),
        Some("private, max-age=31536000, immutable")
    );
    assert_eq!(
        answered.header("content-length"),
        Some(coded.len().to_string().as_str())
    );
    let plain = with("/main.3f9a1b2c.js", "");
    assert_eq!(plain.header("content-encoding"), None);
    assert_eq!(plain.header("vary"), Some("Accept-Encoding"));
    assert_eq!(plain.body, code);
    assert_ne!(answered.header("etag"), plain.header("etag"));
    let index = with("/", "gzip");
    assert_eq!(index.status, 200);
    assert_eq!(index.header("content-encoding"), None);
    assert_eq!(index.body, code);
}

/// A certificate sign-in as the proxy makes it, carrying `cert` in the header the portal reads, on the Unix socket.
fn cert_login(rig: &Rig, cert: Option<&str>, forwarded: &str) -> Answer {
    let to = To::Unix(rig.sock.clone());
    let mut extra = vec![
        ("Origin", to.origin()),
        (
            "Content-Type",
            "application/x-www-form-urlencoded".to_owned(),
        ),
        ("X-Forwarded-For", forwarded.to_owned()),
        ("Cookie", "__Host-canoa=not-a-session".to_owned()),
        ("Authorization", "Bearer secret".to_owned()),
    ];
    if let Some(cert) = cert {
        extra.push(("X-Client-Cert", cert.to_owned()));
    }
    request(&to, "POST", LOGIN, &extra, "method=certificate")
}

#[test]
fn the_methods_list_what_this_connection_may_use_and_needs_no_cookie() {
    let rig = rig(|_| {}, 0);
    let proxied = request(&To::Unix(rig.sock.clone()), "GET", METHODS, &[], "");
    assert_eq!(proxied.status, 200);
    let list: serde_json::Value = serde_json::from_str(&proxied.body).unwrap();
    assert_eq!(
        list,
        serde_json::json!({"methods": ["password", "certificate"], "next": false, "certificate": false})
    );
    assert_eq!(proxied.header("cache-control"), Some("no-store"));
    // A header on the loopback address is anyone's: a certificate is not offered there.
    let local = call(rig.addr, "GET", METHODS, &[], "");
    let list: serde_json::Value = serde_json::from_str(&local.body).unwrap();
    assert_eq!(
        list,
        serde_json::json!({"methods": ["password"], "next": false})
    );
}

#[test]
fn the_app_runs_nothing_inline_and_the_portals_own_pages_have_their_stylesheet_and_script() {
    let rig = rig(|_| {}, 0);
    for page in [
        request(&To::Unix(rig.sock.clone()), "GET", LOGIN, &[], ""),
        call(rig.addr, "GET", LOGIN, &[], ""),
    ] {
        let policy = page.header("content-security-policy").unwrap();
        // The app draws its own styles inline; no script runs but the app's own.
        let scripts = policy
            .split(';')
            .map(str::trim)
            .find(|part| part.starts_with("script-src"))
            .unwrap();
        assert!(
            scripts.contains("'self'") && !scripts.contains("unsafe-inline"),
            "{policy}"
        );
        assert_eq!(page.header("x-frame-options"), Some("DENY"));
        assert_eq!(page.header("x-content-type-options"), Some("nosniff"));
    }
    for (path, kind) in [
        ("/portal/pages.css", "text/css"),
        ("/portal/pages.js", "text/javascript"),
    ] {
        let asset = call(rig.addr, "GET", path, &[], "");
        assert_eq!(asset.status, 200);
        assert!(asset.header("content-type").unwrap().starts_with(kind));
    }
    // The old sign-in page's stylesheet and script are gone: the app answers in their place no more than it does for any
    // address of the portal's own.
    for path in ["/portal/login.css", "/portal/login.js"] {
        assert_eq!(call(rig.addr, "GET", path, &[], "").status, 404, "{path}");
    }
}

#[test]
fn the_pages_carry_the_builds_brand() {
    let rig = rig(|_| {}, 0);
    let css = call(rig.addr, "GET", "/portal/pages.css", &[], "");
    assert!(css.body.contains("--mark: #9a5b1e") && css.body.contains("--mark: #d9a066"));
    // The default brand draws the mark in the default look's accent, which the buttons and links use too.
    assert!(css.body.contains("--accent: #9a5b1e") && css.body.contains("--accent: #d9a066"));
    let icon = call(rig.addr, "GET", "/portal/icon.svg", &[], "");
    assert_eq!(icon.status, 200);
    assert!(
        icon.header("content-type")
            .unwrap()
            .starts_with("image/svg+xml")
    );
    assert!(icon.body.contains("<svg") && icon.body.contains("#9A5B1E"));
    let cookie = signed_in(&rig, "canoatesta");
    for path in [CERTIFICATE, FACTOR, PASSKEYS] {
        let page = call(rig.addr, "GET", path, &[("Cookie", cookie.clone())], "");
        assert!(page.body.contains("<h1>Canoa</h1>"), "{path}");
        assert!(page.body.contains("<svg class=\"mark\""), "{path}");
        assert!(page.body.contains("href=\"/portal/icon.svg\""), "{path}");
    }
}

#[test]
fn a_brand_file_changes_the_name_the_mark_and_the_accent() {
    let base = crate::test_isolation::temp_dir()
        .join(format!("canoa-portal-brand-{}", std::process::id()));
    std::fs::create_dir_all(base.join("art")).unwrap();
    std::fs::write(
        base.join("brand.json"),
        r##"{"name": "Rio <Mail>", "icon": "art/rio.svg", "accent": "#aa2200", "accent_on_dark": "#ffb09a"}"##,
    )
    .unwrap();
    std::fs::write(
        base.join("art/rio.svg"),
        "<?xml version=\"1.0\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 8 8\" width=\"8\" height=\"8\"><title>Rio</title><!-- a square --><rect width=\"8\" height=\"8\" fill=\"#AA2200\"/></svg>",
    )
    .unwrap();
    let file = base.join("brand.json");
    let rig = rig(|settings| settings.brand = Some(file), 0);
    let css = call(rig.addr, "GET", "/portal/pages.css", &[], "");
    assert!(css.body.contains("--mark: #aa2200") && css.body.contains("--mark: #ffb09a"));
    assert!(css.body.contains("[fill=\"#aa2200\" i]"));
    assert!(!css.body.contains("[fill=\"#9A5B1E\" i]"));
    let icon = call(rig.addr, "GET", "/portal/icon.svg", &[], "");
    assert!(icon.body.contains("<rect"));
    let cookie = signed_in(&rig, "canoatesta");
    let page = call(rig.addr, "GET", CERTIFICATE, &[("Cookie", cookie)], "");
    assert!(page.body.contains("Rio &lt;Mail&gt;") && !page.body.contains("Canoa"));
    std::fs::remove_dir_all(base).unwrap();
}

#[test]
fn a_brand_file_that_cannot_be_read_stops_the_portal_binding() {
    let base = crate::test_isolation::temp_dir()
        .join(format!("canoa-portal-brand-bad-{}", std::process::id()));
    std::fs::create_dir_all(&base).unwrap();
    let write = |json: &str| {
        std::fs::write(base.join("brand.json"), json).unwrap();
        Brand::load(&base.join("brand.json"), true).map(|_| ())
    };
    assert!(
        write(
            r##"{"name": "A", "icon": "none.svg", "accent": "#aa2200", "accent_on_dark": "#fff"}"##
        )
        .is_err()
    );
    std::fs::write(
        base.join("a.svg"),
        "<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
    )
    .unwrap();
    assert!(
        write(r##"{"name": "A", "icon": "a.svg", "accent": "red", "accent_on_dark": "#fff"}"##)
            .is_err()
    );
    assert!(
        write(r##"{"name": "", "icon": "a.svg", "accent": "#aa2200", "accent_on_dark": "#fff"}"##)
            .is_err()
    );
    assert!(
        write(r##"{"name": "A", "icon": "a.svg", "accent": "#aa2200", "accent_on_dark": "#fff"}"##)
            .is_ok()
    );
    std::fs::write(base.join("a.svg"), "<svg><script>1</script></svg>").unwrap();
    assert!(
        write(r##"{"name": "A", "icon": "a.svg", "accent": "#aa2200", "accent_on_dark": "#fff"}"##)
            .is_err()
    );
    std::fs::remove_dir_all(base).unwrap();
}
#[test]
fn a_certificate_from_the_proxy_signs_in_and_the_provider_sees_no_cookie() {
    let rig = rig(|_| {}, 0);
    let answer = cert_login(&rig, Some("MIIB-test-cert"), "198.51.100.7");
    assert_eq!((answer.status, answer.header("location")), (303, Some("/")));
    let cookie = answer.cookie().expect("a session cookie");
    let home = call(rig.addr, "GET", "/", &[("Cookie", cookie)], "");
    assert_eq!(home.status, 200);
    let seen = rig.accounts.presented.lock().unwrap().clone();
    assert_eq!(seen.len(), 1);
    assert!(seen[0].iter().any(|(name, _)| name == "x-client-cert"));
    assert!(
        !seen[0]
            .iter()
            .any(|(name, _)| name == "cookie" || name == "authorization")
    );
}

#[test]
fn a_certificate_is_refused_on_the_loopback_address_whatever_header_it_carries() {
    let rig = rig(|_| {}, 0);
    let answer = call(
        rig.addr,
        "POST",
        LOGIN,
        &[
            ("Origin", origin(&rig)),
            (
                "Content-Type",
                "application/x-www-form-urlencoded".to_owned(),
            ),
            ("X-Client-Cert", "MIIB-test-cert".to_owned()),
        ],
        "method=certificate",
    );
    assert_eq!(answer.status, 403);
    assert!(answer.cookie().is_none());
    assert_eq!(rig.accounts.asked.load(Ordering::SeqCst), 0);
}

#[test]
fn an_unknown_certificate_is_a_counted_failure_and_the_throttle_holds_every_method() {
    let rig = rig(|settings| settings.max_failures_per_pair = 2, 0);
    for _ in 0..2 {
        let answer = cert_login(&rig, Some("MIIB-other"), "203.0.113.50");
        assert_eq!(answer.status, 401);
        assert_eq!(
            answer.header("portal-refusal"),
            Some("certificate-unpinned")
        );
        assert!(answer.cookie().is_none());
    }
    // Past the limit even the right one is not asked of the accounts.
    let blocked = cert_login(&rig, Some("MIIB-test-cert"), "203.0.113.50");
    assert_eq!(blocked.status, 429);
    // Until the failures leave the window: the whole of it, less what has passed since.
    let wait: u64 = blocked.header("retry-after").unwrap().parse().unwrap();
    assert!((890..=900).contains(&wait), "{wait}");
    assert_eq!(blocked.header("portal-reason"), Some("too_many_attempts"));
    assert_eq!(blocked.header("portal-refusal"), Some("too-many-attempts"));
    assert_eq!(rig.accounts.asked.load(Ordering::SeqCst), 2);
    // The password form from that address still has its own count, and another address its own.
    assert_eq!(
        login(&rig, "canoatesta", "pw-a", "203.0.113.50").status,
        303
    );
    assert_eq!(
        cert_login(&rig, Some("MIIB-other"), "203.0.113.51").status,
        401
    );
}

#[test]
fn a_try_with_no_certificate_says_so_is_not_counted_and_asks_no_provider() {
    let rig = rig(|settings| settings.max_failures_per_pair = 2, 0);
    for _ in 0..5 {
        let answer = cert_login(&rig, None, "203.0.113.70");
        assert_eq!(answer.status, 401);
        assert_eq!(answer.header("portal-refusal"), Some("certificate-absent"));
        assert!(answer.cookie().is_none());
    }
    assert_eq!(rig.accounts.asked.load(Ordering::SeqCst), 0);
    // None of those tries counted: the certificate is accepted at once, from the same address.
    let signed = cert_login(&rig, Some("MIIB-test-cert"), "203.0.113.70");
    assert_eq!(signed.status, 303);
}

#[test]
fn a_certificate_that_cannot_be_read_has_its_own_notice_and_counts() {
    let rig = rig(|settings| settings.max_failures_per_pair = 1, 0);
    let unreadable = cert_login(&rig, Some("MIIB-unreadable"), "203.0.113.81");
    assert_eq!(unreadable.status, 401);
    assert_eq!(
        unreadable.header("portal-refusal"),
        Some("certificate-unreadable")
    );
    assert!(!unreadable.body.contains("MIIB"));
    assert_eq!(
        cert_login(&rig, Some("MIIB-test-cert"), "203.0.113.81").status,
        429
    );
}

#[test]
fn a_refused_certificate_is_named_with_its_cause() {
    let rig = rig(|settings| settings.max_failures_per_pair = 20, 0);
    let named = format!("CN%3DZo%C3%AB{}", "x".repeat(page::MAX_SUBJECT - 6));
    for (cert, reason, shared) in [
        (
            "MIIB-no-account",
            "certificate-no-account",
            "certificate_not_enrolled",
        ),
        ("MIIB-several", "certificate-several-accounts", "failed"),
        ("MIIB-differs", "certificate-account-differs", "failed"),
        (
            "MIIB-nobody",
            "certificate-unpinned",
            "certificate_not_enrolled",
        ),
        ("MIIB-expired", "certificate-expired", "certificate_expired"),
        ("MIIB-refused", "certificate-refused", "failed"),
    ] {
        let answer = cert_login(&rig, Some(cert), "203.0.113.61");
        assert_eq!(answer.status, 401, "{cert}");
        assert_eq!(answer.header("portal-refusal"), Some(reason));
        assert_eq!(answer.header("portal-reason"), Some(shared));
        assert_eq!(answer.header("portal-certificate"), Some(named.as_str()));
        assert!(!format!("{} {:?}", answer.body, answer.headers).contains("canoatest"));
    }
    // One that is absent or cannot be read has no name to show.
    for cert in [None, Some("MIIB-unreadable")] {
        let answer = cert_login(&rig, cert, "203.0.113.61");
        assert_eq!(answer.status, 401);
        assert_eq!(answer.header("portal-certificate"), None);
    }
}

#[test]
fn a_password_refusal_never_has_a_certificates_reason() {
    let rig = rig(|_| {}, 0);
    let answer = login(&rig, "canoatesta", "NOACCOUNT", "203.0.113.31");
    assert_eq!(answer.status, 401);
    assert_eq!(answer.header("portal-refusal"), Some("credentials"));
    assert_eq!(answer.header("portal-certificate"), None);
}

#[test]
fn a_page_names_the_refused_certificate_and_escapes_it() {
    let shown = page::notice_html(Some(page::CertNotice::refused("Refused.", Some("CN=<b>"))));
    assert!(
        shown.contains("Refused.<br>Certificate sent: CN=&lt;b&gt;</p>"),
        "{shown}"
    );
    let unnamed = page::notice_html(Some(page::CertNotice::refused("Refused.", None)));
    assert!(!unnamed.contains("Certificate sent"), "{unnamed}");
}

#[test]
fn an_expired_and_an_unpinned_certificate_each_have_their_own_notice_and_both_count() {
    let rig = rig(|settings| settings.max_failures_per_pair = 2, 0);
    let expired = cert_login(&rig, Some("MIIB-expired"), "203.0.113.80");
    assert_eq!(expired.status, 401);
    assert_eq!(
        expired.header("portal-refusal"),
        Some("certificate-expired")
    );
    let unpinned = cert_login(&rig, Some("MIIB-nobody"), "203.0.113.80");
    assert_eq!(unpinned.status, 401);
    assert_eq!(
        unpinned.header("portal-refusal"),
        Some("certificate-unpinned")
    );
    // No account is named by either.
    for page in [&expired, &unpinned] {
        let said = format!("{} {:?}", page.body, page.headers);
        assert!(!said.contains("canoatest") && !said.contains("MIIB"));
    }
    // Two failures reached the limit.
    assert_eq!(
        cert_login(&rig, Some("MIIB-test-cert"), "203.0.113.80").status,
        429
    );
}

#[test]
fn a_certificate_for_an_account_the_portal_does_not_admit_is_refused() {
    let rig = rig(|_| {}, 0);
    rig.accounts
        .certificates
        .lock()
        .unwrap()
        .insert("MIIB-root".to_owned(), "rootish".to_owned());
    rig.accounts
        .certificates
        .lock()
        .unwrap()
        .insert("MIIB-low".to_owned(), "lowuid".to_owned());
    for cert in ["MIIB-root", "MIIB-low"] {
        let answer = cert_login(&rig, Some(cert), "203.0.113.60");
        assert_eq!(answer.status, 401);
        assert_eq!(answer.header("portal-refusal"), Some("certificate-refused"));
        assert!(answer.cookie().is_none());
    }
}

/// A request to the certificate page or its actions, with `cookie`, as the proxy makes it, carrying `cert`.
fn cert_page(rig: &Rig, method: &str, cookie: &str, cert: Option<&str>, body: &str) -> Answer {
    let to = To::Unix(rig.sock.clone());
    let mut extra = vec![
        ("Origin", to.origin()),
        (
            "Content-Type",
            "application/x-www-form-urlencoded".to_owned(),
        ),
        ("X-Forwarded-For", "198.51.100.7".to_owned()),
        ("Cookie", cookie.to_owned()),
    ];
    if let Some(cert) = cert {
        extra.push(("X-Client-Cert", cert.to_owned()));
    }
    request(&to, method, CERTIFICATE, &extra, body)
}

fn cert_session(rig: &Rig) -> String {
    cert_login(rig, Some("MIIB-test-cert"), "198.51.100.8")
        .cookie()
        .expect("a certificate session")
}

#[test]
fn a_person_signed_in_by_password_with_a_new_certificate_is_offered_it_and_pinning_it_lets_it_sign_in()
 {
    let rig = rig(|_| {}, 0);
    let to = To::Unix(rig.sock.clone());
    // The password sign-in carries the browser's certificate: the person is taken to the page that offers it.
    let answer = request(
        &to,
        "POST",
        LOGIN,
        &[
            ("Origin", to.origin()),
            (
                "Content-Type",
                "application/x-www-form-urlencoded".to_owned(),
            ),
            ("X-Forwarded-For", "198.51.100.7".to_owned()),
            ("X-Client-Cert", "MIIB-new".to_owned()),
        ],
        "user=canoatestb&password=pw-b",
    );
    assert_eq!(
        (answer.status, answer.header("location")),
        (303, Some(CERTIFICATE))
    );
    let cookie = answer.cookie().unwrap();
    let page = cert_page(&rig, "GET", &cookie, Some("MIIB-new"), "");
    assert_eq!(page.status, 200);
    assert!(page.body.contains("Use this certificate to sign in"));
    assert!(page.body.contains("CN=canoatestb") && page.body.contains("sha256:MIIB-new"));
    assert_eq!(
        cert_login(&rig, Some("MIIB-new"), "198.51.100.9").status,
        401
    );
    let done = cert_page(&rig, "POST", &cookie, Some("MIIB-new"), "action=enrol");
    assert_eq!(done.status, 200);
    assert!(done.body.contains("now signs you in"));
    // The certificate alone signs the person in, as themselves.
    let alone = cert_login(&rig, Some("MIIB-new"), "198.51.100.10");
    assert_eq!(alone.status, 303);
    let session = call(
        rig.addr,
        "GET",
        "/portal/session",
        &[("Cookie", alone.cookie().unwrap())],
        "",
    );
    assert!(session.body.contains("canoatestb"));
    // A password sign-in without a certificate, or on the loopback address, goes straight in.
    assert_eq!(
        login(&rig, "canoatesta", "pw-a", "198.51.100.7").header("location"),
        Some("/")
    );
}

#[test]
fn the_app_signing_in_with_a_new_certificate_is_told_of_the_offer_in_a_header_it_can_read() {
    let rig = rig(|_| {}, 0);
    let to = To::Unix(rig.sock.clone());
    let post = |cert: Option<&str>, mode: &str| {
        let mut extra = vec![
            ("Origin", to.origin()),
            (
                "Content-Type",
                "application/x-www-form-urlencoded".to_owned(),
            ),
            ("X-Forwarded-For", "198.51.100.7".to_owned()),
            ("Sec-Fetch-Mode", mode.to_owned()),
        ];
        if let Some(cert) = cert {
            extra.push(("X-Client-Cert", cert.to_owned()));
        }
        request(
            &to,
            "POST",
            LOGIN,
            &extra,
            "method=password&user=canoatestb&password=pw-b",
        )
    };
    let offered = post(Some("MIIB-new"), "cors");
    assert_eq!(offered.status, 200, "{}", offered.body);
    assert!(offered.header("location").is_none());
    assert_eq!(offered.header("portal-offer"), Some("certificate"));
    assert!(offered.cookie().is_some());
    // A page's form is still sent to the offer, and no certificate means nothing to offer.
    let page = post(Some("MIIB-new"), "navigate");
    assert_eq!(page.header("location"), Some(CERTIFICATE));
    assert!(page.header("portal-offer").is_none());
    let none = post(None, "cors");
    assert_eq!(none.header("location"), Some("/"));
    assert!(none.header("portal-offer").is_none());
}

#[test]
fn pinning_needs_a_fresh_password_sign_in_in_the_same_session() {
    let rig = rig(|_| {}, 0);
    // A session a certificate opened never pins, however recent.
    let by_certificate = cert_session(&rig);
    let refused = cert_page(
        &rig,
        "POST",
        &by_certificate,
        Some("MIIB-new"),
        "action=enrol",
    );
    assert_eq!(refused.status, 403);
    assert!(refused.body.contains("Enter your password"));
    assert!(
        !rig.accounts
            .certificates
            .lock()
            .unwrap()
            .contains_key("MIIB-new")
    );
    // The page asks for the password with the button.
    let page = cert_page(&rig, "GET", &by_certificate, Some("MIIB-new"), "");
    assert!(page.body.contains("name=\"password\""));
    // A password session whose time is up does not either.
    let stale = rig_with_enrol_window_zero();
    let cookie = signed_in(&stale, "canoatesta");
    std::thread::sleep(Duration::from_millis(5));
    let late = cert_page(&stale, "POST", &cookie, Some("MIIB-new"), "action=enrol");
    assert_eq!(late.status, 403);
    assert!(
        !stale
            .accounts
            .certificates
            .lock()
            .unwrap()
            .contains_key("MIIB-new")
    );
    // Nor does a request with no session, or from another site's page.
    let to = To::Unix(rig.sock.clone());
    let anonymous = request(
        &to,
        "POST",
        CERTIFICATE,
        &[
            ("Origin", to.origin()),
            (
                "Content-Type",
                "application/x-www-form-urlencoded".to_owned(),
            ),
        ],
        "action=enrol",
    );
    assert_eq!(anonymous.status, 401);
    let password = signed_in(&rig, "canoatesta");
    let cross = request(
        &to,
        "POST",
        CERTIFICATE,
        &[
            ("Origin", "http://evil.example".to_owned()),
            (
                "Content-Type",
                "application/x-www-form-urlencoded".to_owned(),
            ),
            ("Cookie", password),
            ("X-Client-Cert", "MIIB-new".to_owned()),
        ],
        "action=enrol",
    );
    assert_eq!(cross.status, 403);
    assert!(
        !rig.accounts
            .certificates
            .lock()
            .unwrap()
            .contains_key("MIIB-new")
    );
}

fn rig_with_enrol_window_zero() -> Rig {
    rig(|settings| settings.enrol = Duration::ZERO, 0)
}

#[test]
fn a_certificate_pinned_to_another_account_cannot_be_enrolled() {
    let rig = rig(|_| {}, 0);
    // MIIB-test-cert is canoatesta's.
    let cookie = signed_in(&rig, "canoatestb");
    let page = cert_page(&rig, "GET", &cookie, Some("MIIB-test-cert"), "");
    assert!(page.body.contains("already used by another account"));
    assert!(!page.body.contains("Use this certificate to sign in"));
    let refused = cert_page(
        &rig,
        "POST",
        &cookie,
        Some("MIIB-test-cert"),
        "action=enrol&password=pw-b",
    );
    assert!(refused.body.contains("belongs to another account"));
    assert_eq!(
        rig.accounts
            .certificates
            .lock()
            .unwrap()
            .get("MIIB-test-cert")
            .map(String::as_str),
        Some("canoatesta")
    );
}

#[test]
fn a_pinned_certificate_is_shown_and_can_be_removed_and_then_signs_no_one_in() {
    let rig = rig(|_| {}, 0);
    let cookie = signed_in(&rig, "canoatesta");
    let page = cert_page(&rig, "GET", &cookie, Some("MIIB-test-cert"), "");
    assert!(page.body.contains("signs you in") && page.body.contains("A certificate is pinned"));
    let removed = cert_page(
        &rig,
        "POST",
        &cookie,
        Some("MIIB-test-cert"),
        "action=remove",
    );
    assert_eq!(removed.status, 200);
    assert!(
        removed.body.contains("is removed") && removed.body.contains("No certificate is pinned")
    );
    assert_eq!(
        cert_login(&rig, Some("MIIB-test-cert"), "198.51.100.11").status,
        401
    );
    // Removing is for the signed-in person's own pin only.
    let other = signed_in(&rig, "canoatestb");
    rig.accounts
        .certificates
        .lock()
        .unwrap()
        .insert("MIIB-b".to_owned(), "canoatestb".to_owned());
    cert_page(&rig, "POST", &cookie, None, "action=remove");
    assert!(
        rig.accounts
            .certificates
            .lock()
            .unwrap()
            .contains_key("MIIB-b")
    );
    drop(other);
}

#[test]
fn a_certificates_subject_is_escaped_on_the_page() {
    let rig = rig(|_| {}, 0);
    let cookie = signed_in(&rig, "canoatesta");
    let page = cert_page(&rig, "GET", &cookie, Some("MIIB-xss"), "");
    assert!(page.body.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(!page.body.contains("<script>alert"));
}

#[test]
fn a_fresh_password_session_cannot_pin_a_certificate_other_than_the_one_it_signed_in_with() {
    let rig = rig(|settings| settings.max_failures_per_pair = 3, 0);
    let to = To::Unix(rig.sock.clone());
    let signed = request(
        &to,
        "POST",
        LOGIN,
        &[
            ("Origin", to.origin()),
            (
                "Content-Type",
                "application/x-www-form-urlencoded".to_owned(),
            ),
            ("X-Forwarded-For", "198.51.100.7".to_owned()),
            ("X-Client-Cert", "MIIB-mine".to_owned()),
        ],
        "user=canoatestb&password=pw-b",
    );
    let cookie = signed.cookie().unwrap();
    // A thief holding the cookie, with a certificate of their own, within the fresh window.
    let pinned = |cert: &str| rig.accounts.certificates.lock().unwrap().contains_key(cert);
    let page = cert_page(&rig, "GET", &cookie, Some("MIIB-thief"), "");
    assert!(page.body.contains("name=\"password\""));
    let without = cert_page(&rig, "POST", &cookie, Some("MIIB-thief"), "action=enrol");
    assert_eq!(without.status, 403);
    assert!(without.body.contains("Enter your password"));
    assert!(!pinned("MIIB-thief"));
    // Guessing the password at the form goes through the throttle: three wrong ones and the fourth is not asked.
    for _ in 0..3 {
        let wrong = cert_page(
            &rig,
            "POST",
            &cookie,
            Some("MIIB-thief"),
            "action=enrol&password=nope",
        );
        assert!(wrong.body.contains("That password was not accepted"));
    }
    let asked = rig.accounts.asked.load(Ordering::SeqCst);
    let blocked = cert_page(
        &rig,
        "POST",
        &cookie,
        Some("MIIB-thief"),
        "action=enrol&password=pw-b",
    );
    assert!(blocked.body.contains("Too many failed attempts"));
    assert_eq!(rig.accounts.asked.load(Ordering::SeqCst), asked);
    assert!(!pinned("MIIB-thief"));
    // The certificate the password was typed with pins with no second password.
    let own = cert_page(&rig, "POST", &cookie, Some("MIIB-mine"), "action=enrol");
    assert_eq!(own.status, 200);
    assert!(pinned("MIIB-mine"));
}

#[test]
fn a_person_who_types_the_password_again_may_pin_the_certificate_on_offer() {
    let rig = rig(|_| {}, 0);
    let cookie = signed_in(&rig, "canoatestb");
    let done = cert_page(
        &rig,
        "POST",
        &cookie,
        Some("MIIB-card"),
        "action=enrol&password=pw-b",
    );
    assert_eq!(done.status, 200);
    assert_eq!(
        rig.accounts
            .certificates
            .lock()
            .unwrap()
            .get("MIIB-card")
            .map(String::as_str),
        Some("canoatestb")
    );
    // Another account's password does not do.
    let other = cert_page(
        &rig,
        "POST",
        &cookie,
        Some("MIIB-card-2"),
        "action=enrol&password=pw-a",
    );
    assert!(other.body.contains("That password was not accepted"));
    assert!(
        !rig.accounts
            .certificates
            .lock()
            .unwrap()
            .contains_key("MIIB-card-2")
    );
}

#[test]
fn what_a_removed_or_replaced_pin_let_in_does_not_outlive_it() {
    let rig = rig(|_| {}, 0);
    // A certificate session of canoatesta, whose pin is MIIB-test-cert.
    let by_certificate = cert_session(&rig);
    let session = |cookie: &String| {
        call(
            rig.addr,
            "GET",
            "/portal/session",
            &[("Cookie", cookie.clone())],
            "",
        )
        .status
    };
    assert_eq!(session(&by_certificate), 200);
    // The account pins another certificate, from a password session: the old pin's session ends.
    let to = To::Unix(rig.sock.clone());
    let signed = request(
        &to,
        "POST",
        LOGIN,
        &[
            ("Origin", to.origin()),
            (
                "Content-Type",
                "application/x-www-form-urlencoded".to_owned(),
            ),
            ("X-Forwarded-For", "198.51.100.7".to_owned()),
            ("X-Client-Cert", "MIIB-renewed".to_owned()),
        ],
        "user=canoatesta&password=pw-a",
    );
    let by_password = signed.cookie().unwrap();
    assert_eq!(session(&by_certificate), 200, "signing in changes nothing");
    cert_page(
        &rig,
        "POST",
        &by_password,
        Some("MIIB-renewed"),
        "action=enrol",
    );
    assert_eq!(session(&by_certificate), 401);
    assert_eq!(session(&by_password), 200);
    // A session the new pin opened ends when the pin is removed.
    let renewed = cert_login(&rig, Some("MIIB-renewed"), "198.51.100.12")
        .cookie()
        .unwrap();
    assert_eq!(session(&renewed), 200);
    cert_page(&rig, "POST", &by_password, None, "action=remove");
    assert_eq!(session(&renewed), 401);
    assert_eq!(session(&by_password), 200);
}

#[test]
fn an_expired_certificate_is_said_to_be_and_not_offered_for_pinning() {
    let rig = rig(|_| {}, 0);
    let cookie = signed_in(&rig, "canoatestb");
    let page = cert_page(&rig, "GET", &cookie, Some("MIIB-expired"), "");
    assert!(page.body.contains("has expired"));
    assert!(!page.body.contains("Use this certificate to sign in"));
}

#[test]
fn the_certificate_sign_in_is_asked_for_the_browsers_address_not_the_proxys() {
    let rig = rig(|_| {}, 0);
    cert_login(&rig, Some("MIIB-test-cert"), "198.51.100.77");
    assert_eq!(
        *rig.accounts.last_client.lock().unwrap(),
        Some("198.51.100.77".parse().unwrap())
    );
}

#[test]
fn the_browsers_address_is_read_past_trusted_networks_and_a_hop_that_is_no_address_ends_the_reading()
 {
    let rig = rig(
        |settings| {
            settings.trusted_proxies = vec!["10.0.0.0/24".to_owned(), "192.0.2.1".to_owned()]
        },
        0,
    );
    let seen = |forwarded: &str| {
        *rig.accounts.last_client.lock().unwrap() = None;
        cert_login(&rig, Some("MIIB-test-cert"), forwarded);
        rig.accounts.last_client.lock().unwrap().unwrap()
    };
    let unknown: IpAddr = Ipv4Addr::UNSPECIFIED.into();
    // Every hop of a trusted network, and a mapped one, is passed over.
    assert_eq!(
        seen("198.51.100.78, 10.0.0.9, ::ffff:10.0.0.200, 192.0.2.1"),
        "198.51.100.78".parse::<IpAddr>().unwrap()
    );
    // The first hop not ours does not read: what stands left of it is the browser's own text, never a reason to look further.
    assert_eq!(seen("198.51.100.79, junk, 10.0.0.9"), unknown);
    assert_eq!(seen("198.51.100.79, , 10.0.0.9"), unknown);
    // Some proxies write a port after the address; it is dropped.
    assert_eq!(
        seen("198.51.100.79, 203.0.113.5:443, 10.0.0.9"),
        "203.0.113.5".parse::<IpAddr>().unwrap()
    );
    // Every hop ours, or no header: not known, never the proxy's address.
    assert_eq!(seen("10.0.0.9"), unknown);
}

#[test]
fn a_trusted_proxy_entry_that_is_no_address_or_network_or_trusts_everyone_stops_the_portal_at_its_start()
 {
    for entry in ["any", "0.0.0.0/0", "::/0", "proxy.example", "10.0.0.0/33"] {
        let settings = Settings {
            trusted_proxies: vec![entry.to_owned()],
            ..Settings::default()
        };
        let refused = settings.check().unwrap_err();
        assert!(
            refused.starts_with("trusted_proxies: "),
            "{entry}: {refused}"
        );
    }
    let settings = Settings {
        client_address_header: "forwarded".to_owned(),
        ..Settings::default()
    };
    assert!(
        settings
            .check()
            .unwrap_err()
            .starts_with("client_address_header: ")
    );
    // What a canoa.cfg holds today keeps its meaning: addresses, IPv6 too.
    let settings = Settings {
        trusted_proxies: vec!["10.0.0.1".to_owned(), "::1".to_owned()],
        ..Settings::default()
    };
    assert!(settings.proxies().is_ok());
}

mod account;
mod chooser;
mod contained;
mod office;
mod passkeys;
mod prefix;
mod second_step;
mod sessions;
mod sign_in_policy;

#[test]
fn no_answer_carries_a_header_twice() {
    let rig = rig(|_| {}, 0);
    let to = To::Unix(rig.sock.clone());
    let cookie = signed_in(&rig, "canoatesta");
    for (path, cookie) in [
        (LOGIN, ""),
        (METHODS, ""),
        ("/portal/pages.css", ""),
        ("/portal/pages.js", ""),
        (CERTIFICATE, cookie.as_str()),
    ] {
        let extra: Vec<(&str, String)> = if cookie.is_empty() {
            vec![]
        } else {
            vec![("Cookie", cookie.to_owned())]
        };
        let answer = request(&to, "GET", path, &extra, "");
        let count = |name: &str| {
            answer
                .headers
                .iter()
                .filter(|(each, _)| each.eq_ignore_ascii_case(name))
                .count()
        };
        for name in [
            "cache-control",
            "content-security-policy",
            "content-type",
            "referrer-policy",
        ] {
            assert!(
                count(name) <= 1,
                "{path}: {name} sent {} times",
                count(name)
            );
        }
        assert_eq!(count("cache-control"), 1, "{path}");
    }
}

#[test]
fn the_contrast_check_is_a_setting_that_defaults_on() {
    assert!(Settings::default().adjust_contrast);
    assert!(settings_of("").unwrap().adjust_contrast);
    assert!(
        !settings_of("adjust_contrast = false")
            .unwrap()
            .adjust_contrast
    );
    // The rendered sheet is the look's colours either way, since the default look already holds the contrast.
    let sheet = |adjust| Brand::builtin(adjust).css().to_owned();
    assert!(
        sheet(true).contains("--accent: #9a5b1e") && sheet(false).contains("--accent: #9a5b1e")
    );
}

/// Runs `dist/canoa-session` with the words after it, under `path` as the PATH and with the bus the process has (or none).
fn session(path: &str, bus: Option<&str>, words: &[&str]) -> std::process::Output {
    let script = format!("{}/dist/canoa-session", env!("CARGO_MANIFEST_DIR"));
    let mut command = std::process::Command::new("/bin/sh");
    command
        .arg(script)
        .args(words)
        .env_clear()
        .env("PATH", path);
    if let Some(bus) = bus {
        command.env("DBUS_SESSION_BUS_ADDRESS", bus);
    }
    command.output().unwrap()
}

/// A folder of this test's own with `programs` in it, each a script whose body is the text given, and the symbolic links to the
/// system's `sh` that scripts run under.
fn programs(name: &str, programs: &[(&str, &str)]) -> std::path::PathBuf {
    let dir = crate::test_isolation::temp_dir()
        .join(format!("canoa-session-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::os::unix::fs::symlink("/bin/sh", dir.join("sh")).unwrap();
    for (program, body) in programs {
        let path = dir.join(program);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
    }
    dir
}

const SHOW_BUS: &str = r#"printf '%s' "${DBUS_SESSION_BUS_ADDRESS:-none}""#;

#[test]
fn the_session_wrapper_gives_the_host_a_bus_where_the_machine_can_and_leaves_it_as_it_is_where_it_cannot()
 {
    // With `dbus-run-session` on the PATH and no bus yet, the host runs inside the one it makes.
    let with = programs(
        "with",
        &[(
            "dbus-run-session",
            "[ \"$1\" = -- ] || exit 9\nshift\nDBUS_SESSION_BUS_ADDRESS=unix:path=/made-for-the-host exec \"$@\"",
        )],
    );
    let path = with.to_string_lossy().into_owned();
    let made = session(&path, None, &["sh", "-c", SHOW_BUS]);
    assert_eq!(
        String::from_utf8_lossy(&made.stdout),
        "unix:path=/made-for-the-host"
    );
    // A bus that is already there is the host's, and no second one is made.
    let kept = session(&path, Some("unix:path=/already"), &["sh", "-c", SHOW_BUS]);
    assert_eq!(String::from_utf8_lossy(&kept.stdout), "unix:path=/already");
    // Without it nothing changes: the program runs as it was started.
    let without = programs("without", &[]);
    let path = without.to_string_lossy().into_owned();
    let plain = session(&path, None, &["sh", "-c", SHOW_BUS]);
    assert_eq!(String::from_utf8_lossy(&plain.stdout), "none");
    assert!(plain.status.success());
    for dir in [with, without] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn the_session_wrapper_passes_the_programs_exit_status_on_so_a_requested_restart_still_restarts() {
    let with = programs(
        "status",
        &[("dbus-run-session", "[ \"$1\" = -- ] && shift\nexec \"$@\"")],
    );
    let none = programs("status-none", &[]);
    for dir in [&with, &none] {
        let path = dir.to_string_lossy().into_owned();
        assert_eq!(
            session(&path, None, &["sh", "-c", "exit 75"]).status.code(),
            Some(75)
        );
        assert_eq!(
            session(&path, None, &["sh", "-c", "exit 0"]).status.code(),
            Some(0)
        );
        // With no program there is nothing to run, which is a mistake in the unit and said so.
        let none = session(&path, None, &[]);
        assert_eq!(none.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&none.stderr).contains("usage"));
    }
    for dir in [with, none] {
        let _ = std::fs::remove_dir_all(dir);
    }
}
