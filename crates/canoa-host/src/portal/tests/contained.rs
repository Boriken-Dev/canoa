//! A person's host in a container, reached over the link that is proved with the key made for its start: the controller is
//! given the person's slot, the slice of ids outside that is theirs and the key; the portal reaches the host only if it proves it
//! holds that key, and finds it again after the portal started anew.

use alloc::sync::Arc;
use canoa::reach::HostReach;
use core::sync::atomic::{AtomicBool, Ordering};
use core::time::Duration;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Mutex;
use std::thread;

use canoa::instance_controller::{
    ControllerInfo, InstanceController, Link, LinkKind, LinkSecret, Listed, Maps, RemoveStorage,
    Rights, Start, Started, State, Status, StatusOf, Stop, Storage, StorageState,
};
use coqui_acp_api::guatiao::library::ProviderError;
use coqui_transport::Channel as _;

use crate::link_proof::{self, Key, Target};
use crate::pipe::PipeChannel;
use crate::portal::instance::{self, Instances};
use crate::portal::people::People;
use crate::portal::settings::InstanceSettings;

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

    fn serve(listener: TcpListener, key: Key, stopped: Arc<AtomicBool>) {
        listener.set_nonblocking(true).expect("nonblocking");
        thread::spawn(move || {
            while !stopped.load(Ordering::SeqCst) {
                let Ok((mut stream, _)) = listener.accept() else {
                    thread::sleep(Duration::from_millis(10));
                    continue;
                };
                let key = key.clone();
                thread::spawn(move || {
                    stream.set_nonblocking(false).expect("blocking");
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                    let Ok((target, session)) =
                        link_proof::accept(&mut stream, &key, Duration::from_secs(5))
                    else {
                        return;
                    };
                    let _ = stream.set_read_timeout(None);
                    let Ok(sealed) = session.for_host(stream) else {
                        return;
                    };
                    match target {
                        Target::Entry(name) => {
                            let channel =
                                PipeChannel::over(crate::pipe::Wire::from(sealed), 1 << 20);
                            while let Ok(Some(message)) = channel.receive(None) {
                                let mut reply = format!("{name}:").into_bytes();
                                reply.extend_from_slice(&message);
                                if channel.send(&reply).is_err() {
                                    break;
                                }
                            }
                        }
                        _ => {
                            // One line, read to its end as the host's own introduction socket does: a host that answers and
                            // closes with bytes of the request unread resets the connection.
                            let mut request = Vec::new();
                            let mut byte = [0_u8; 1];
                            while (&sealed).read(&mut byte).is_ok_and(|read| read == 1)
                                && byte[0] != b'\n'
                            {
                                request.push(byte[0]);
                            }
                            let asked = String::from_utf8_lossy(&request);
                            let reply = if asked.contains("activity") {
                                r#"{"busy":false,"idle_ms":5,"reasons":[]}"#
                            } else {
                                r#"{"peer":"p","method":"noise","entries":[]}"#
                            };
                            let _ = (&sealed).write_all(reply.as_bytes());
                            sealed.finish();
                        }
                    }
                });
            }
        });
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
        let key = Key::from_hex(&secret.hex).map_err(canoa::instance_controller::bad_value)?;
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
    let dir = std::env::temp_dir().join(format!("canoa-contained-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("made");
    dir
}

fn instances(
    controller: &Arc<Contained>,
    configure: impl FnOnce(&mut InstanceSettings),
    ledger: &std::path::Path,
) -> Arc<Instances> {
    idle_after(controller, Duration::from_secs(60), configure, ledger)
}

fn idle_after(
    controller: &Arc<Contained>,
    idle: Duration,
    configure: impl FnOnce(&mut InstanceSettings),
    ledger: &std::path::Path,
) -> Arc<Instances> {
    let mut settings = InstanceSettings::default();
    settings.identity.ledger = Some(ledger.to_path_buf());
    configure(&mut settings);
    let controller: Arc<dyn InstanceController> = controller.clone();
    let info = controller.describe().expect("described");
    let people = People::new(&settings, &info).expect("people");
    Instances::new(controller, idle, Duration::from_secs(5), 4, 10, people)
}

#[test]
fn a_host_over_tcp_is_started_with_a_slot_a_slice_of_ids_and_a_key_and_is_reached_by_proving_it() {
    let dir = folder("start");
    let controller = Contained::new();
    let people = instances(
        &controller,
        |settings| settings.rights = crate::portal::settings::RightsMode::Sudo,
        &dir.join("people.jsonl"),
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
    let wire = people
        .connect("alice", 5000, &Target::Entry("Claude".to_owned()))
        .expect("connected");
    let channel = PipeChannel::over(wire, 1 << 20);
    channel.send(b"hello").expect("sent");
    assert_eq!(
        channel
            .receive(Some(Duration::from_secs(5)))
            .expect("answered")
            .expect("a message"),
        b"Claude:hello"
    );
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
    let people = instances(&controller, |_| {}, &dir.join("people.jsonl"));
    let _lease = people.acquire("alice", 5000).expect("alice's host");
    let real = controller.running.lock().expect("lock")["alice"].address;
    let secret = controller.running.lock().expect("lock")["alice"]
        .key
        .clone();
    let link = Link::Tcp {
        address: real.ip().to_string(),
        port: real.port(),
    };
    // With the key made for this start the host answers; with any other it is turned away and says nothing.
    assert!(instance::open(&link, Some(&secret), &Target::Introduction).is_ok());
    let wrong = LinkSecret::new(Key::random().expect("a key").to_hex());
    let refused = instance::open(&link, Some(&wrong), &Target::Introduction)
        .map(drop)
        .expect_err("another key");
    assert!(
        matches!(
            refused.kind(),
            std::io::ErrorKind::PermissionDenied
                | std::io::ErrorKind::UnexpectedEof
                | std::io::ErrorKind::ConnectionReset
        ),
        "{refused:?}"
    );
    assert_eq!(
        instance::open(&link, None, &Target::Introduction)
            .map(drop)
            .expect_err("no key")
            .kind(),
        std::io::ErrorKind::PermissionDenied
    );
    // Another process that took the address (here, another stand-in on a new port that holds a different key) is refused by the
    // portal: it cannot show it holds this person's key.
    let squatter = TcpListener::bind("127.0.0.1:0").expect("bound");
    let squat = squatter.local_addr().expect("address");
    let stopped = Arc::new(AtomicBool::new(false));
    Contained::serve(
        squatter,
        Key::random().expect("another key"),
        Arc::clone(&stopped),
    );
    let at_squatter = Link::Tcp {
        address: squat.ip().to_string(),
        port: squat.port(),
    };
    assert!(instance::open(&at_squatter, Some(&secret), &Target::Introduction).is_err());
    // A host that proves itself to the portal with a key it made up does not pass either: the portal checks the host's proof.
    let liar = TcpListener::bind("127.0.0.1:0").expect("bound");
    let lying = liar.local_addr().expect("address");
    thread::spawn(move || {
        if let Ok((mut stream, _)) = liar.accept() {
            let _ = stream.write_all(&[7_u8; 16]);
            let mut asked = [0_u8; 256];
            let _ = stream.read(&mut asked);
            let _ = stream.write_all(&[0_u8; 32]);
        }
    });
    let at_liar = Link::Tcp {
        address: lying.ip().to_string(),
        port: lying.port(),
    };
    assert_eq!(
        instance::open(&at_liar, Some(&secret), &Target::Introduction)
            .map(drop)
            .expect_err("a made-up proof")
            .kind(),
        std::io::ErrorKind::PermissionDenied
    );
    stopped.store(true, Ordering::SeqCst);
    std::fs::remove_dir_all(&dir).expect("cleaned");
}

#[test]
fn a_portal_that_started_anew_finds_the_host_and_its_key_from_the_controller() {
    let dir = folder("adopt");
    let controller = Contained::new();
    let ledger = dir.join("people.jsonl");
    let first = instances(&controller, |_| {}, &ledger);
    drop(first.acquire("alice", 5000).expect("alice's host"));
    drop(first);
    // A new portal knows nothing of the host but what the controller and the ledger say.
    let second = instances(&controller, |_| {}, &ledger);
    second.adopt();
    let answer = second
        .ask("alice", 5000, r#"{"op":"index"}"#)
        .expect("the host answers the new portal");
    assert_eq!(answer["peer"], "p");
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
fn a_ledger_with_no_slot_left_refuses_the_start_and_starts_nothing() {
    let dir = folder("full");
    let controller = Contained::new();
    let people = instances(
        &controller,
        |settings| settings.identity.people = 1,
        &dir.join("people.jsonl"),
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
    let stopped = Arc::new(AtomicBool::new(false));
    for _ in 0..100 {
        if let Ok(listener) = TcpListener::bind(address) {
            listener.set_nonblocking(true).expect("nonblocking");
            let stopped = Arc::clone(&stopped);
            let done = Arc::clone(&stopped);
            thread::spawn(move || {
                while !stopped.load(Ordering::SeqCst) {
                    let Ok((mut stream, _)) = listener.accept() else {
                        thread::sleep(Duration::from_millis(10));
                        continue;
                    };
                    thread::spawn(move || {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                        let _ = stream.write_all(&[7_u8; 16]);
                        let mut asked = [0_u8; 256];
                        let _ = stream.read(&mut asked);
                        let _ = stream.write_all(&[0_u8; 32]);
                    });
                }
            });
            return done;
        }
        thread::sleep(Duration::from_millis(20));
    }
    panic!("the address was not given up: {address}");
}

#[test]
fn a_name_the_directory_gives_to_another_account_does_not_reach_the_first_persons_host() {
    let dir = folder("renamed");
    let controller = Contained::new();
    let people = instances(&controller, |_| {}, &dir.join("people.jsonl"));
    drop(people.acquire("alice", 5000).expect("the first alice"));
    assert!(people.connect("alice", 5000, &Target::Introduction).is_ok());
    // The directory now calls another account alice. The portal made the first one's host for the first, and its link and key are
    // theirs: the new person is given a host of their own.
    drop(people.acquire("alice", 5001).expect("the second alice"));
    let started = controller.started.lock().expect("lock").clone();
    assert_eq!(started.len(), 2, "a host was started for the new account");
    assert_eq!(started[1].person.key, "uid:5001");
    assert_ne!(started[0].secret, started[1].secret);
    assert_eq!(started[1].person.slot, 1);
    assert!(
        people.connect("alice", 5001, &Target::Introduction).is_ok(),
        "the new person reaches their own host"
    );
    let first = people
        .connect("alice", 5000, &Target::Introduction)
        .map(drop)
        .expect_err("the first person's link is not kept for a host made for another");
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
        &dir.join("people.jsonl"),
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
    let people = instances(&controller, |_| {}, &dir.join("people.jsonl"));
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
