//! A person's host in a container, reached over the link that is proved with the key made for its start: the controller is
//! given the person's slot, the slice of ids outside that is theirs and the key; the portal reaches the host only if it proves it
//! holds that key, and finds it again after the portal started anew.

use alloc::sync::Arc;
use canoa::reach::HostReach;
use core::sync::atomic::{AtomicBool, Ordering};
use core::time::Duration;
use std::collections::HashMap;
use std::net::TcpListener;
use std::sync::Mutex;
use std::thread;

use cabuya::auth::{self, Sealed};
use cabuya::link::{self, Accepted, Host as LinkHost, Options, Services};
use cabuya::mux::{LinkStream, Side};
use cabuya::peers::{MemoryPeers, NoEvents, PeerRecord, PeerStore as _};
use canoa::instance_controller::{
    Activity, ControllerInfo, InstanceController, Link, LinkKind, LinkSecret, Listed, Maps,
    RemoveStorage, Rights, Start, Started, State, Status, StatusOf, Stop, Storage, StorageState,
};
use coqui_acp_api::guatiao::library::ProviderError;
use coqui_transport::frame::LengthPrefix;
use coqui_transport::{Channel as _, StreamChannel};

use crate::portal::instance::{self, Instances};
use crate::portal::people::People;
use crate::portal::settings::InstanceSettings;
use crate::portal_link::introduction::{self, HostIndex, IntroductionAnswer, IntroductionRequest};
use crate::portal_link::{
    self, CONTROL_PROTOCOL, ENTRY_PROTOCOL, INTRODUCTION_PROTOCOL, LinkEnd, LinkKey, Target,
};

/// One stand-in instance: a listener that answers as a host does, to a caller that proves it holds the key.
struct Running {
    /// The key of the person the instance was made for, as a controller keeps instances by person.
    person_key: String,
    address: core::net::SocketAddr,
    key: LinkSecret,
    stopped: Arc<AtomicBool>,
}

/// A controller whose instances are threads that listen on loopback: what a container's address is, without a container.
struct Contained {
    started: Mutex<Vec<Start>>,
    running: Mutex<HashMap<String, Running>>,
}

impl Contained {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            started: Mutex::new(Vec::new()),
            running: Mutex::new(HashMap::new()),
        })
    }

    fn serve(listener: TcpListener, key: LinkKey, stopped: Arc<AtomicBool>) {
        listener.set_nonblocking(true).expect("nonblocking");
        thread::spawn(move || {
            while !stopped.load(Ordering::SeqCst) {
                let Ok((stream, _)) = listener.accept() else {
                    thread::sleep(Duration::from_millis(10));
                    continue;
                };
                let key = key.clone();
                thread::spawn(move || {
                    stream.set_nonblocking(false).expect("blocking");
                    let Ok(channel) = StreamChannel::start(stream, LengthPrefix::u32_le()) else {
                        return;
                    };
                    Self::answer(&channel, &key);
                    channel.close();
                });
            }
        });
    }

    /// The host's end of one link: the proof, then the three services as the host offers them, which answer as a stand-in.
    fn answer(channel: &StreamChannel, key: &LinkKey) {
        let Ok(proof) = portal_link::handed_proof(key, LinkEnd::Host) else {
            return;
        };
        let limits = portal_link::link_limits(1 << 20);
        let Ok(established) = auth::prove(
            &proof,
            channel,
            Duration::from_secs(5),
            portal_link::record_length(&limits),
        ) else {
            return;
        };
        let peer = established.peer.to_string();
        let sealed = Sealed::new(channel, established.session);
        let store = MemoryPeers::default();
        let granted = [INTRODUCTION_PROTOCOL, CONTROL_PROTOCOL, ENTRY_PROTOCOL]
            .into_iter()
            .fold(PeerRecord::new(&peer), PeerRecord::granting);
        store.put(&granted).expect("granted");
        let services = Services::default()
            .with(
                INTRODUCTION_PROTOCOL,
                introduction::handler(|request| match request {
                    IntroductionRequest::Activity => IntroductionAnswer::Activity {
                        activity: Activity::idle(5),
                    },
                    IntroductionRequest::Index => IntroductionAnswer::Index(HostIndex {
                        peer: "p".to_owned(),
                        method: "noise".to_owned(),
                        ..HostIndex::default()
                    }),
                    _ => IntroductionAnswer::Refused {
                        reason: "no".to_owned(),
                    },
                }),
            )
            .with(CONTROL_PROTOCOL, Box::new(echo))
            .with(ENTRY_PROTOCOL, Box::new(echo));
        let host = LinkHost {
            store: &store,
            services: &services,
            events: &NoEvents,
        };
        let mut options = Options::default();
        options.limits = limits;
        link::serve(&sealed, Side::Answered, options, None, &peer, &host);
        sealed.close();
    }
}

/// Answers each message with the stream's own name (an entry's, or `control`) and the message.
fn echo(stream: &dyn LinkStream, accepted: &Accepted) {
    let name = match accepted.protocol.as_str() {
        ENTRY_PROTOCOL => String::from_utf8_lossy(&accepted.metadata).into_owned(),
        _ => "control".to_owned(),
    };
    while let Ok(Some(message)) = stream.receive(None) {
        let mut reply = format!("{name}:").into_bytes();
        reply.extend_from_slice(&message);
        if stream.send(&reply).is_err() {
            break;
        }
    }
}

impl Drop for Contained {
    fn drop(&mut self) {
        for each in self.running.lock().expect("lock").values() {
            each.stopped.store(true, Ordering::SeqCst);
        }
    }
}

impl InstanceController for Contained {
    fn describe(&self) -> Result<ControllerInfo, ProviderError> {
        let mut info = ControllerInfo::new(
            "stand-in container",
            vec![Storage::Persistent, Storage::Instance],
            vec![LinkKind::Tcp],
        );
        info.maps = {
            let mut maps = Maps::default();
            maps.per_person = true;
            maps
        };
        Ok(info)
    }

    fn start(&self, request: Start, _reach: &dyn HostReach) -> Result<Started, ProviderError> {
        let secret = request.secret.clone().ok_or_else(|| {
            canoa::instance_controller::bad_value("a link over TCP needs its key")
        })?;
        let key = LinkKey::from_hex(&secret.hex).map_err(canoa::instance_controller::bad_value)?;
        let listener = TcpListener::bind("127.0.0.1:0").expect("bound");
        let address = listener.local_addr().expect("address");
        let stopped = Arc::new(AtomicBool::new(false));
        Self::serve(listener, key, Arc::clone(&stopped));
        let name = request.person.name.clone();
        self.running.lock().expect("lock").insert(
            name,
            Running {
                person_key: request.person.key.clone(),
                address,
                key: secret,
                stopped,
            },
        );
        self.started.lock().expect("lock").push(request);
        Ok(Started::at(Link::Tcp {
            address: address.ip().to_string(),
            port: address.port(),
        }))
    }

    fn stop(&self, request: Stop, _reach: &dyn HostReach) -> Result<(), ProviderError> {
        if let Some(each) = self.running.lock().expect("lock").remove(&request.name) {
            each.stopped.store(true, Ordering::SeqCst);
        }
        Ok(())
    }

    fn status(&self, request: StatusOf, _reach: &dyn HostReach) -> Result<Status, ProviderError> {
        let running = self.running.lock().expect("lock");
        let Some(each) = running
            .get(&request.name)
            .filter(|each| each.person_key == request.person_key)
        else {
            return Ok(Status::of(State::Absent));
        };
        let mut status = Status::of(State::Running);
        status.link = Some(Link::Tcp {
            address: each.address.ip().to_string(),
            port: each.address.port(),
        });
        status.secret = Some(each.key.clone());
        Ok(status)
    }

    fn list(&self, _reach: &dyn HostReach) -> Result<Vec<Listed>, ProviderError> {
        let started = self.started.lock().expect("lock");
        Ok(self
            .running
            .lock()
            .expect("lock")
            .keys()
            .filter_map(|name| {
                let start = started
                    .iter()
                    .rev()
                    .find(|start| start.person.name == *name)?;
                Some(Listed::new(
                    start.person.key.clone(),
                    name.clone(),
                    start.person.slot,
                    State::Running,
                    StorageState::new(Storage::Persistent, true),
                ))
            })
            .collect())
    }

    fn remove_storage(
        &self,
        _request: RemoveStorage,
        _reach: &dyn HostReach,
    ) -> Result<(), ProviderError> {
        Ok(())
    }
}

fn folder(tag: &str) -> std::path::PathBuf {
    let dir = crate::test_isolation::temp_dir()
        .join(format!("canoa-contained-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("made");
    dir
}

fn instances(
    controller: &Arc<Contained>,
    configure: impl FnOnce(&mut InstanceSettings),
    database: &std::path::Path,
) -> Arc<Instances> {
    idle_after(controller, Duration::from_secs(60), configure, database)
}

fn idle_after(
    controller: &Arc<Contained>,
    idle: Duration,
    configure: impl FnOnce(&mut InstanceSettings),
    database: &std::path::Path,
) -> Arc<Instances> {
    let mut settings = InstanceSettings::default();
    configure(&mut settings);
    let controller: Arc<dyn InstanceController> = controller.clone();
    let info = controller.describe().expect("described");
    let (_, store) = crate::portal::database::open(database).expect("the portal's database");
    let people = People::new(&settings, &info, store).expect("people");
    Instances::new(controller, idle, Duration::from_secs(5), 4, 10, people)
}

#[test]
fn a_host_over_tcp_is_started_with_a_slot_a_slice_of_ids_and_a_key_and_is_reached_by_proving_it() {
    let dir = folder("start");
    let controller = Contained::new();
    let people = instances(
        &controller,
        |settings| settings.rights = crate::portal::settings::RightsMode::Sudo,
        &dir.join("portal.sqlite3"),
    );
    let _alice = people.acquire("alice", 5000).expect("alice's host");
    let _bob = people.acquire("bob", 70_000).expect("bob's host");
    let started = controller.started.lock().expect("lock").clone();
    assert_eq!(started.len(), 2);
    let (a, b) = (&started[0], &started[1]);
    assert_eq!((a.person.slot, b.person.slot), (0, 1));
    assert_eq!(a.person.key, "uid:5000");
    assert_eq!(a.person.rights, Rights::Sudo);
    let (map_a, map_b) = (a.id_map.expect("a slice"), b.id_map.expect("a slice"));
    assert_eq!(map_a.outer_start, 2_200_000_000);
    assert_eq!(map_b.outer_start, 2_200_000_000 + u64::from(map_a.size));
    let (key_a, key_b) = (
        a.secret.clone().expect("a key"),
        b.secret.clone().expect("a key"),
    );
    assert_eq!(key_a.hex.len(), 64);
    assert_ne!(key_a, key_b, "each person's host has a key of its own");
    // The portal reaches the entry of the person's host through the link, proving itself, and the answer is theirs alone.
    let answer = people
        .with_target(
            "alice",
            5000,
            &Target::Entry("Claude".to_owned()),
            1 << 20,
            |channel| {
                channel.send(b"hello").expect("sent");
                channel
                    .receive(Some(Duration::from_secs(5)))
                    .expect("answered")
                    .expect("a message")
            },
        )
        .expect("connected");
    assert_eq!(answer, b"Claude:hello");
    let activity = people
        .activity("alice")
        .expect("the host says what it is doing");
    assert!(!activity.busy);
    assert_eq!(activity.idle_ms, 5);
    // The host did not need to be asked again to be known: a second use of the person's host is not a second start.
    drop(people.acquire("alice", 5000).expect("still there"));
    assert_eq!(controller.started.lock().expect("lock").len(), 2);
    std::fs::remove_dir_all(&dir).expect("cleaned");
}

#[test]
fn an_address_that_does_not_hold_the_key_is_not_the_persons_host() {
    let dir = folder("impostor");
    let controller = Contained::new();
    let people = instances(&controller, |_| {}, &dir.join("portal.sqlite3"));
    let _lease = people.acquire("alice", 5000).expect("alice's host");
    let real = controller.running.lock().expect("lock")["alice"].address;
    let secret = controller.running.lock().expect("lock")["alice"]
        .key
        .clone();
    let link = Link::Tcp {
        address: real.ip().to_string(),
        port: real.port(),
    };
    let reach = |link: &Link, secret: Option<&LinkSecret>| {
        instance::with_link(link, secret, &Target::Control, 1 << 20, |_| ())
    };
    // With the key made for this start the host answers; with any other the portal turns it away: it does not show the identity
    // that key makes.
    assert!(reach(&link, Some(&secret)).is_ok());
    let wrong = LinkSecret::new(LinkKey::random().expect("a key").to_hex());
    assert_eq!(
        reach(&link, Some(&wrong)).expect_err("another key").kind(),
        std::io::ErrorKind::PermissionDenied
    );
    assert_eq!(
        reach(&link, None).expect_err("no key").kind(),
        std::io::ErrorKind::PermissionDenied
    );
    // Another process that took the address (here, another stand-in on a new port that holds a different key) is refused by the
    // portal: it cannot show it holds this person's key.
    let squatter = TcpListener::bind("127.0.0.1:0").expect("bound");
    let squat = squatter.local_addr().expect("address");
    let stopped = Arc::new(AtomicBool::new(false));
    Contained::serve(
        squatter,
        LinkKey::random().expect("another key"),
        Arc::clone(&stopped),
    );
    let at_squatter = Link::Tcp {
        address: squat.ip().to_string(),
        port: squat.port(),
    };
    assert_eq!(
        reach(&at_squatter, Some(&secret))
            .expect_err("a host with another key")
            .kind(),
        std::io::ErrorKind::PermissionDenied
    );
    // A process that answers with bytes that are no proof at all does not pass either.
    let liar = TcpListener::bind("127.0.0.1:0").expect("bound");
    let lying = liar.local_addr().expect("address");
    thread::spawn(move || {
        if let Ok((mut stream, _)) = liar.accept() {
            let _ = std::io::Write::write_all(&mut stream, &[7_u8; 64]);
            let mut asked = [0_u8; 256];
            let _ = std::io::Read::read(&mut stream, &mut asked);
        }
    });
    let at_liar = Link::Tcp {
        address: lying.ip().to_string(),
        port: lying.port(),
    };
    assert!(reach(&at_liar, Some(&secret)).is_err());
    stopped.store(true, Ordering::SeqCst);
    std::fs::remove_dir_all(&dir).expect("cleaned");
}

#[test]
fn a_portal_that_started_anew_finds_the_host_and_its_key_from_the_controller() {
    let dir = folder("adopt");
    let controller = Contained::new();
    let database = dir.join("portal.sqlite3");
    let first = instances(&controller, |_| {}, &database);
    drop(first.acquire("alice", 5000).expect("alice's host"));
    drop(first);
    // A new portal knows nothing of the host but what the controller and the ledger say.
    let second = instances(&controller, |_| {}, &database);
    second.adopt();
    let answer = second
        .ask("alice", 5000, &IntroductionRequest::Index)
        .expect("the host answers the new portal");
    assert!(
        matches!(&answer, IntroductionAnswer::Index(index) if index.peer == "p"),
        "{answer:?}"
    );
    let again = second.acquire("alice", 5000).expect("the same host");
    drop(again);
    assert_eq!(
        controller.started.lock().expect("lock").len(),
        1,
        "the host was found, not started again"
    );
    // The person keeps their slot across portals; a new person gets the next.
    drop(second.acquire("carol", 6000).expect("carol's host"));
    let started = controller.started.lock().expect("lock").clone();
    assert_eq!(started[1].person.slot, 1);
    std::fs::remove_dir_all(&dir).expect("cleaned");
}

#[test]
fn a_portal_with_an_empty_database_will_not_bind_while_the_controller_lists_instances() {
    let dir = folder("unknown");
    let controller = Contained::new();
    let known = dir.join("portal.sqlite3");
    drop(
        instances(&controller, |_| {}, &known)
            .acquire("ana", 5000)
            .expect("ana's host"),
    );
    let listed = |controller: &Arc<Contained>| {
        let controller: Arc<dyn InstanceController> = controller.clone();
        controller
            .list(&crate::reach::host())
            .expect("listed")
            .len()
    };
    assert_eq!(listed(&controller), 1);
    let people = |database: &std::path::Path| {
        let controller: Arc<dyn InstanceController> = controller.clone();
        let info = controller.describe().expect("described");
        let (_, store) = crate::portal::database::open(database).expect("the portal's database");
        People::new(&InstanceSettings::default(), &info, store).expect("people")
    };
    // The database that made the host knows its person: the portal binds.
    people(&known).check_known(1).expect("a known person");
    // A new, empty database cannot tell whose the host is: the bind stops and says what to do.
    let why = people(&dir.join("empty.sqlite3"))
        .check_known(1)
        .expect_err("an empty database");
    assert!(why.contains("canoa portal people import"), "{why}");
    std::fs::remove_dir_all(&dir).expect("cleaned");
}

#[test]
fn a_ledger_with_no_slot_left_refuses_the_start_and_starts_nothing() {
    let dir = folder("full");
    let controller = Contained::new();
    let people = instances(
        &controller,
        |settings| settings.identity.people = 1,
        &dir.join("portal.sqlite3"),
    );
    drop(people.acquire("alice", 1).expect("the only slot"));
    let refused = people.acquire("bob", 2).expect_err("no room");
    assert!(refused.to_string().contains("full"), "{refused}");
    assert_eq!(controller.started.lock().expect("lock").len(), 1);
    std::fs::remove_dir_all(&dir).expect("cleaned");
}

/// Takes `address`, once whatever listened there has let go of it, for a process that answers a caller's proof with one of its own
/// that is not the host's: the portal sees a host that does not hold its key.
fn squat(address: core::net::SocketAddr) -> Arc<AtomicBool> {
    for _ in 0..100 {
        if let Ok(listener) = TcpListener::bind(address) {
            let stopped = Arc::new(AtomicBool::new(false));
            Contained::serve(
                listener,
                LinkKey::random().expect("a key of its own"),
                Arc::clone(&stopped),
            );
            return stopped;
        }
        thread::sleep(Duration::from_millis(20));
    }
    panic!("the address was not given up: {address}");
}

#[test]
fn a_name_the_directory_gives_to_another_account_does_not_reach_the_first_persons_host() {
    let dir = folder("renamed");
    let controller = Contained::new();
    let people = instances(&controller, |_| {}, &dir.join("portal.sqlite3"));
    drop(people.acquire("alice", 5000).expect("the first alice"));
    let reach = |uid| people.with_target("alice", uid, &Target::Control, 1 << 20, |_| ());
    assert!(reach(5000).is_ok());
    // The directory now calls another account alice. The portal made the first one's host for the first, and its link and key are
    // theirs: the new person is given a host of their own.
    drop(people.acquire("alice", 5001).expect("the second alice"));
    let started = controller.started.lock().expect("lock").clone();
    assert_eq!(started.len(), 2, "a host was started for the new account");
    assert_eq!(started[1].person.key, "uid:5001");
    assert_ne!(started[0].secret, started[1].secret);
    assert_eq!(started[1].person.slot, 1);
    assert!(reach(5001).is_ok(), "the new person reaches their own host");
    let first =
        reach(5000).expect_err("the first person's link is not kept for a host made for another");
    assert_eq!(first.kind(), std::io::ErrorKind::NotFound);
    std::fs::remove_dir_all(&dir).expect("cleaned");
}

#[test]
fn what_the_portal_knew_of_a_stopped_host_is_forgotten_so_a_squatter_at_its_address_locks_nobody_out()
 {
    let dir = folder("swept");
    let controller = Contained::new();
    let people = idle_after(
        &controller,
        Duration::ZERO,
        |_| {},
        &dir.join("portal.sqlite3"),
    );
    drop(people.acquire("alice", 5000).expect("alice's host"));
    let address = controller.running.lock().expect("lock")["alice"].address;
    assert_eq!(
        people.sweep(),
        vec!["alice".to_owned()],
        "the idle host was stopped"
    );
    // Whatever takes the address next holds a key of its own.
    let squatter = squat(address);
    let again = people
        .acquire("alice", 5000)
        .expect("alice is given a host again and is not refused for what took the address");
    drop(again);
    assert_eq!(controller.started.lock().expect("lock").len(), 2);
    squatter.store(true, Ordering::SeqCst);
    std::fs::remove_dir_all(&dir).expect("cleaned");
}

#[test]
fn a_host_that_is_gone_and_whose_address_something_else_took_is_started_again() {
    let dir = folder("squatted");
    let controller = Contained::new();
    let people = instances(&controller, |_| {}, &dir.join("portal.sqlite3"));
    drop(people.acquire("alice", 5000).expect("alice's host"));
    // The host is lost without the portal being told: the controller no longer has it, and another process holds its address.
    let lost = controller
        .running
        .lock()
        .expect("lock")
        .remove("alice")
        .expect("running");
    lost.stopped.store(true, Ordering::SeqCst);
    let squatter = squat(lost.address);
    drop(
        people
            .acquire("alice", 5000)
            .expect("a proof that fails is not the end: the host is started again"),
    );
    let started = controller.started.lock().expect("lock").clone();
    assert_eq!(started.len(), 2);
    assert_ne!(
        started[0].secret, started[1].secret,
        "with a key of its own"
    );
    assert!(people.activity("alice").is_some(), "and is reached");
    squatter.store(true, Ordering::SeqCst);
    std::fs::remove_dir_all(&dir).expect("cleaned");
}
