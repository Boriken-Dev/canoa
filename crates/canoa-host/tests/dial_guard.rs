//! The guard that keeps a test from reaching a real server holds whichever comes first, a network or the test's isolation.
//!
//! The address a test dials is this machine's own on its first interface: a request to it is not loopback to the guard (its
//! exempt names are `localhost`, `127.0.0.1` and `::1`) and never leaves the computer, where a listener of the test's own answers.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

mod support;

use std::io::{Read as _, Write as _};
use std::net::{IpAddr, TcpListener, UdpSocket};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use canoa::network::{Network, guard};
use canoa::network::{NetworkSettings, ProxyChoice};
use coqui_syshttp::Route;

/// The variable that makes a run of this file the one that dials with the guard ending the process.
const CHILD: &str = "CANOA_DIAL_GUARD_CHILD";

/// This machine's address on the interface a route to the outside would use, found without sending a packet (a datagram socket
/// only chooses its local address when it is connected).
fn own_address() -> Option<IpAddr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    let address = socket.local_addr().ok()?.ip();
    (!address.is_loopback() && !address.is_unspecified()).then_some(address)
}

/// A listener, answering each connection and counting it.
fn listener(address: IpAddr) -> (u16, Arc<AtomicUsize>) {
    let socket = TcpListener::bind((address, 0)).expect("a listener");
    let port = socket.local_addr().expect("its address").port();
    let seen = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&seen);
    std::thread::spawn(move || {
        for mut stream in socket.incoming().flatten() {
            let mut buffer = [0_u8; 1024];
            drop(stream.read(&mut buffer));
            count.fetch_add(1, Ordering::SeqCst);
            drop(
                stream.write_all(
                    b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nok",
                ),
            );
        }
    });
    (port, seen)
}

fn get(network: &Network, url: &str) -> Result<(), String> {
    let agent = network
        .agent(ureq::Agent::config_builder().build())
        .map_err(|error| error.to_string())?;
    agent
        .get(url)
        .call()
        .map(|_| ())
        .map_err(|error| error.to_string())
}

fn caught_for(port: u16) -> Vec<guard::Dial> {
    guard::caught()
        .into_iter()
        .filter(|dial| dial.request.contains(&format!(":{port}")))
        .collect()
}

#[test]
fn a_network_made_before_the_isolation_goes_to_the_guard() {
    guard::record();
    let early = Network::current();
    support::memory_credentials();
    let route = early
        .resolver()
        .lookup("http://203.0.113.7:8080/")
        .expect("a route");
    assert!(
        matches!(route.first(), Some(Route::Proxy(_))),
        "an address that is not loopback goes {route:?}"
    );
    let Some(address) = own_address() else {
        return;
    };
    let (port, seen) = listener(address);
    drop(get(&early, &format!("http://{address}:{port}/")));
    assert_eq!(
        seen.load(Ordering::SeqCst),
        0,
        "the request went straight out"
    );
    assert_eq!(caught_for(port).len(), 1, "{:?}", guard::caught());
}

#[test]
fn a_network_made_after_the_isolation_goes_to_the_guard() {
    guard::record();
    support::memory_credentials();
    let Some(address) = own_address() else {
        return;
    };
    let (port, seen) = listener(address);
    drop(get(
        &Network::system(),
        &format!("http://{address}:{port}/"),
    ));
    let mut settings = NetworkSettings::default();
    settings.proxy = ProxyChoice::None;
    // No proxy at all is a setting the guard replaces: it is a request that leaves directly.
    let none = Network::new(&settings).expect("a network");
    drop(get(&none, &format!("http://{address}:{port}/")));
    assert_eq!(seen.load(Ordering::SeqCst), 0);
    assert_eq!(caught_for(port).len(), 2, "{:?}", guard::caught());
}

#[test]
fn a_request_to_loopback_is_not_caught() {
    guard::record();
    support::memory_credentials();
    let (port, seen) = listener("127.0.0.1".parse().expect("an address"));
    get(&Network::current(), &format!("http://127.0.0.1:{port}/")).expect("answered");
    get(&Network::system(), &format!("http://localhost:{port}/")).expect("answered");
    assert_eq!(seen.load(Ordering::SeqCst), 2);
    assert!(caught_for(port).is_empty(), "{:?}", guard::caught());
}

#[test]
fn a_proxy_on_loopback_a_test_made_is_kept() {
    guard::record();
    let (port, seen) = listener("127.0.0.1".parse().expect("an address"));
    let mut settings = NetworkSettings::default();
    settings.proxy = ProxyChoice::Proxy(format!("http://127.0.0.1:{port}"));
    let network = Network::new(&settings).expect("a network");
    drop(get(&network, "http://198.51.100.1:81/"));
    assert_eq!(
        seen.load(Ordering::SeqCst),
        1,
        "the stand-in proxy was asked"
    );
    assert!(caught_for(port).is_empty());
}

#[test]
fn a_thread_a_test_started_is_named_when_it_dials() {
    guard::record();
    support::memory_credentials();
    let Some(address) = own_address() else {
        return;
    };
    let (port, seen) = listener(address);
    let url = format!("http://{address}:{port}/");
    std::thread::Builder::new()
        .name("a-worker-of-the-test".into())
        .spawn(move || drop(get(&Network::current(), &url)))
        .expect("a thread")
        .join()
        .expect("it ends");
    assert_eq!(seen.load(Ordering::SeqCst), 0);
    let dials = caught_for(port);
    assert_eq!(dials.len(), 1, "{:?}", guard::caught());
    assert_eq!(dials[0].test.as_deref(), Some("a-worker-of-the-test"));
}

/// Dials, in the child process of `the_guard_ends_the_process_at_the_first_dial`; nothing in a run of its own.
#[test]
fn the_dial_of_the_child() {
    if std::env::var_os(CHILD).is_none() {
        return;
    }
    support::memory_credentials();
    let url = "http://203.0.113.7:8080/";
    drop(get(&Network::current(), url));
    std::thread::sleep(std::time::Duration::from_secs(30));
}

#[test]
fn the_guard_ends_the_process_at_the_first_dial_and_says_who() {
    let output = Command::new(std::env::current_exe().expect("this test's program"))
        .args([
            "--exact",
            "the_dial_of_the_child",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD, "1")
        .env_remove(guard::LOG_VARIABLE)
        .output()
        .expect("runs");
    let text = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "the process went on: {text}");
    assert!(
        text.contains("a test dialled out: CONNECT 203.0.113.7:8080")
            && text.contains("from the thread"),
        "{text}"
    );
}
