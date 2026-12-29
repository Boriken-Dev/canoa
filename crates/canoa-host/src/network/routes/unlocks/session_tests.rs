//! A session started on a connection that unlocked a route reaches the network through that lease, and through no other: not the
//! host's own use, not an account's, not a session of another connection. Taking the lease away refuses the session's next request.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a test names what it uses from std"
)]

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::Ordering;
use std::thread;
use std::time::Duration;

use canoa::profile_item::{RouteEffect, RouteRule};

use super::tests::{LIVE, RIGHT, answer, serial, state};
use super::*;
use crate::network::routes::{asks_unlock_in, held, resolve_owned_in};
use crate::network::session::{Services, SessionNetwork, start_with};
use crate::network::tests::Dir;

/// An origin that answers every connection with what it is sent, on loopback.
fn echo() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    thread::spawn(move || {
        while let Ok((mut stream, _)) = listener.accept() {
            thread::spawn(move || {
                let mut buffer = [0u8; 64];
                while let Ok(count) = stream.read(&mut buffer) {
                    if count == 0 || stream.write_all(&buffer[..count]).is_err() {
                        break;
                    }
                }
            });
        }
    });
    addr
}

/// A session of `owner`'s connection whose profile names the route `office` for everything, resolved as the host resolves it.
fn session_of(
    state: &State,
    owner: Option<&Owner>,
    bypass: &[&str],
) -> Result<SessionNetwork, String> {
    let mut asked = RouteEffect::new();
    asked.routes = vec![RouteRule::new("office")];
    asked.bypass = bypass.iter().map(|each| (*each).to_owned()).collect();
    start_with(&asked, None, &Services::default(), &|route| {
        resolve_owned_in(state, route.unwrap_or("system"), "session:test", owner)
    })
}

fn proxy_of(session: &SessionNetwork) -> (SocketAddr, String) {
    let url = session
        .variables
        .iter()
        .find(|(name, _)| name == "HTTPS_PROXY")
        .map(|(_, value)| value.clone())
        .expect("the programs are given the session's proxy");
    let (login, address) = url
        .strip_prefix("http://canoa:")
        .and_then(|rest| rest.split_once('@'))
        .expect("a login and an address");
    (address.parse().expect("an address"), login.to_owned())
}

/// What the session's proxy answers a program that asks for `target`.
fn connect(session: &SessionNetwork, target: SocketAddr) -> (TcpStream, String) {
    let (proxy, token) = proxy_of(session);
    let mut stream = TcpStream::connect(proxy).expect("the proxy listens");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("timeout");
    let login = data_encoding::BASE64.encode(format!("canoa:{token}").as_bytes());
    write!(
        stream,
        "CONNECT {target} HTTP/1.1\r\nHost: {target}\r\nProxy-Authorization: Basic {login}\r\n\r\n"
    )
    .expect("writes");
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if stream.read(&mut byte).expect("reads") == 0 {
            break;
        }
        head.push(byte[0]);
    }
    (stream, String::from_utf8_lossy(&head).into_owned())
}

fn echoes(stream: &mut TcpStream) -> bool {
    stream.write_all(b"ping").expect("writes");
    let mut back = [0u8; 4];
    stream.read_exact(&mut back).is_ok() && &back == b"ping"
}

fn agent_works(network: &Network) -> bool {
    network.agent(ureq::config::Config::default()).is_ok()
}

#[test]
fn a_session_of_the_connection_that_unlocked_a_route_reaches_its_destination_through_the_lease() {
    let _only = serial();
    let dir = Dir::new("lease-session");
    let state = state(&dir);
    let before = LIVE.load(Ordering::SeqCst);
    let mine = Owner::new("sha256:aa", 9101);
    unlock_in(&state, "office", &mine, answer(RIGHT)).expect("unlocks");
    let origin = echo();
    let session = session_of(&state, Some(&mine), &[]).expect("the connection's own lease opens");
    assert_eq!(
        LIVE.load(Ordering::SeqCst),
        before + 1,
        "the session uses the lease the connection opened and opens none of its own"
    );
    assert!(
        session.description.contains("proxy"),
        "{}",
        session.description
    );
    let (mut stream, head) = connect(&session, origin);
    assert!(head.starts_with("HTTP/1.1 200"), "{head}");
    assert!(echoes(&mut stream), "the bytes went through the lease");
    assert!(agent_works(&session.network), "the host's own requests too");
    drop(stream);
    drop(session);
    assert_eq!(
        LIVE.load(Ordering::SeqCst),
        before + 1,
        "the connection still holds its lease after the session ends"
    );
    lock(&mine, "office");
    assert_eq!(LIVE.load(Ordering::SeqCst), before, "the lease ended");
}

#[test]
fn another_connections_session_never_sees_the_lease_and_the_host_and_accounts_never_use_it() {
    let _only = serial();
    let dir = Dir::new("lease-others");
    let state = state(&dir);
    let before = LIVE.load(Ordering::SeqCst);
    let mine = Owner::new("sha256:aa", 9111);
    unlock_in(&state, "office", &mine, answer(RIGHT)).expect("unlocks");
    assert!(asks_unlock_in(&state, "office"));
    for other in [
        Owner::new("sha256:aa", 9112),
        Owner::new("sha256:bb", 9111),
        Owner::new("owner", 9111),
    ] {
        let refused = session_of(&state, Some(&other), &[])
            .map(|_| ())
            .expect_err("another connection holds nothing");
        assert!(refused.contains("unlocked"), "{other:?}: {refused}");
    }
    let unnamed = session_of(&state, None, &[])
        .map(|_| ())
        .expect_err("a session that names no connection");
    assert!(unnamed.contains("unlocked"), "{unnamed}");
    for scope in ["host", "account:work"] {
        let refused = resolve_owned_in(&state, "office", scope, None)
            .map(|_| ())
            .expect_err("the host's own use and an account's");
        assert!(refused.contains("unlocked"), "{scope}: {refused}");
        assert!(
            held(&state, "office", scope).is_err(),
            "{scope} opens nothing"
        );
    }
    assert_eq!(LIVE.load(Ordering::SeqCst), before + 1, "no other lease");
    // A session of the owning connection works meanwhile, and does not give the others a way in.
    let session = session_of(&state, Some(&mine), &[]).expect("its own");
    assert!(held(&state, "office", "host").is_err());
    drop(session);
    lock(&mine, "office");
}

#[test]
fn locking_the_route_takes_it_from_a_session_at_its_next_request() {
    let _only = serial();
    let dir = Dir::new("lease-lock");
    let state = state(&dir);
    let before = LIVE.load(Ordering::SeqCst);
    let mine = Owner::new("sha256:aa", 9121);
    unlock_in(&state, "office", &mine, answer(RIGHT)).expect("unlocks");
    let origin = echo();
    let session = session_of(&state, Some(&mine), &[]).expect("starts");
    let (mut open, head) = connect(&session, origin);
    assert!(head.starts_with("HTTP/1.1 200"), "{head}");
    assert!(agent_works(&session.network));
    assert!(lock(&mine, "office"));
    let (_, refused) = connect(&session, origin);
    assert!(
        refused.starts_with("HTTP/1.1 502"),
        "the program's next connection is refused: {refused}"
    );
    assert!(
        !agent_works(&session.network),
        "the host's own next request for the session is refused"
    );
    assert!(
        echoes(&mut open),
        "a connection already carrying bytes is not cut"
    );
    drop(open);
    drop(session);
    assert_eq!(
        LIVE.load(Ordering::SeqCst),
        before,
        "nothing holds the lease"
    );
}

#[test]
fn the_end_of_the_connection_takes_it_from_its_sessions_and_leaves_another_connections_alone() {
    let _only = serial();
    let dir = Dir::new("lease-end");
    let state = state(&dir);
    let before = LIVE.load(Ordering::SeqCst);
    let (first, second) = (Owner::new("sha256:aa", 9131), Owner::new("sha256:aa", 9132));
    unlock_in(&state, "office", &first, answer(RIGHT)).expect("unlocks");
    unlock_in(&state, "office", &second, answer(RIGHT)).expect("unlocks");
    let origin = echo();
    let leaving = session_of(&state, Some(&first), &[]).expect("starts");
    let staying = session_of(&state, Some(&second), &[]).expect("starts");
    end_link(9131);
    let (_, refused) = connect(&leaving, origin);
    assert!(refused.starts_with("HTTP/1.1 502"), "{refused}");
    assert!(!agent_works(&leaving.network));
    let (mut stream, head) = connect(&staying, origin);
    assert!(head.starts_with("HTTP/1.1 200"), "{head}");
    assert!(echoes(&mut stream));
    assert!(agent_works(&staying.network));
    drop(stream);
    drop(staying);
    drop(leaving);
    end_link(9132);
    assert_eq!(LIVE.load(Ordering::SeqCst), before);
}

#[test]
fn a_session_with_hosts_that_bypass_the_route_still_loses_it_when_the_route_is_locked() {
    let _only = serial();
    let dir = Dir::new("lease-bypass");
    let state = state(&dir);
    let mine = Owner::new("sha256:aa", 9141);
    unlock_in(&state, "office", &mine, answer(RIGHT)).expect("unlocks");
    let session = session_of(&state, Some(&mine), &["internal.example"]).expect("starts");
    assert!(
        agent_works(&session.network),
        "a copy of the lease's network"
    );
    lock(&mine, "office");
    assert!(
        !agent_works(&session.network),
        "the copy made for the bypass list is taken away with the lease"
    );
}

#[test]
fn answering_again_gives_the_next_session_the_new_lease_and_takes_the_old_one_from_the_first() {
    let _only = serial();
    let dir = Dir::new("lease-again");
    let state = state(&dir);
    let before = LIVE.load(Ordering::SeqCst);
    let mine = Owner::new("sha256:aa", 9151);
    unlock_in(&state, "office", &mine, answer(RIGHT)).expect("unlocks");
    let old = session_of(&state, Some(&mine), &[]).expect("starts");
    lock(&mine, "office");
    unlock_in(&state, "office", &mine, answer(RIGHT)).expect("unlocks again");
    let fresh = session_of(&state, Some(&mine), &[]).expect("starts");
    assert!(!agent_works(&old.network), "the old lease was taken back");
    assert!(
        agent_works(&fresh.network),
        "the lease opened again is not the revoked one"
    );
    drop(old);
    drop(fresh);
    lock(&mine, "office");
    assert_eq!(LIVE.load(Ordering::SeqCst), before);
}
