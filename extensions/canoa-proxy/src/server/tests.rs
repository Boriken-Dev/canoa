//! The proxy against a real socket: a tunnel to an echo server, the credential, and an upstream proxy.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a test names what it uses from std"
)]

use std::io::BufReader;
use std::net::{TcpListener, TcpStream};
use std::thread;

use super::*;

/// A server that answers every byte it is sent with the same byte.
fn echo() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("binds");
    let port = listener.local_addr().expect("address").port();
    thread::spawn(move || {
        for connection in listener.incoming() {
            let Ok(mut stream) = connection else { return };
            thread::spawn(move || {
                let mut buffer = [0_u8; 256];
                while let Ok(read) = stream.read(&mut buffer) {
                    if read == 0 || stream.write_all(&buffer[..read]).is_err() {
                        return;
                    }
                }
            });
        }
    });
    port
}

/// What a client sees of a request to the proxy: the status line, and, once tunnelled, what the tunnel echoes of `hello`.
fn ask(proxy: u16, target: &str, authorization: Option<&str>) -> (String, Option<String>) {
    let mut stream = TcpStream::connect(("127.0.0.1", proxy)).expect("connects");
    let header = authorization
        .map(|value| format!("Proxy-Authorization: {value}\r\n"))
        .unwrap_or_default();
    write!(
        stream,
        "CONNECT {target} HTTP/1.1\r\nHost: {target}\r\n{header}\r\n"
    )
    .expect("writes");
    let mut reader = BufReader::new(stream.try_clone().expect("clones"));
    let mut status = String::new();
    reader.read_line(&mut status).expect("a status");
    let status = status.trim_end().to_owned();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).expect("a header") == 0 || line.trim_end().is_empty() {
            break;
        }
    }
    if !status.contains(" 200 ") {
        return (status, None);
    }
    stream.write_all(b"hello").expect("tunnel write");
    let mut echoed = [0_u8; 5];
    reader.read_exact(&mut echoed).expect("tunnel read");
    (status, Some(String::from_utf8_lossy(&echoed).into_owned()))
}

#[test]
fn a_client_with_the_credential_gets_a_tunnel_and_one_without_does_not() {
    let target = format!("127.0.0.1:{}", echo());
    let proxy = Server::start(0, Settings::new(Some("s3cret".into()))).expect("starts");
    let (status, echoed) = ask(proxy.port(), &target, Some(&basic(USER, "s3cret")));
    assert!(status.contains("200"), "{status}");
    assert_eq!(echoed.as_deref(), Some("hello"));
    for authorization in [
        None,
        Some(basic(USER, "wrong")),
        Some(basic("someone", "s3cret")),
    ] {
        let (status, echoed) = ask(proxy.port(), &target, authorization.as_deref());
        assert!(status.contains("407"), "{status}");
        assert_eq!(echoed, None);
    }
}

#[test]
fn only_connect_is_served_and_a_target_that_is_not_there_is_a_bad_gateway() {
    let proxy = Server::start(0, Settings::new(None)).expect("starts");
    let mut stream = TcpStream::connect(("127.0.0.1", proxy.port())).expect("connects");
    write!(stream, "GET http://127.0.0.1/ HTTP/1.1\r\nHost: x\r\n\r\n").expect("writes");
    let mut status = String::new();
    BufReader::new(stream)
        .read_line(&mut status)
        .expect("a status");
    assert!(status.contains("405"), "{status}");
    // A port nothing listens on: the listener is dropped first.
    let gone = TcpListener::bind("127.0.0.1:0").expect("binds");
    let port = gone.local_addr().expect("address").port();
    drop(gone);
    let (status, _) = ask(proxy.port(), &format!("127.0.0.1:{port}"), None);
    assert!(status.contains("502"), "{status}");
}

#[test]
fn a_tunnel_can_go_through_an_upstream_proxy_that_asks_for_a_password() {
    let target = format!("127.0.0.1:{}", echo());
    let upstream = Server::start(0, Settings::new(Some("up-pass".into()))).expect("starts");
    let address = format!("127.0.0.1:{}", upstream.port());
    let through = Server::start(
        0,
        Settings::new(None).through(Upstream::at(&address).logging_in(USER, "up-pass")),
    )
    .expect("starts");
    let (status, echoed) = ask(through.port(), &target, None);
    assert!(status.contains("200"), "{status}");
    assert_eq!(echoed.as_deref(), Some("hello"));
    let wrong = Server::start(
        0,
        Settings::new(None).through(Upstream::at(&address).logging_in(USER, "not-it")),
    )
    .expect("starts");
    let (status, _) = ask(wrong.port(), &target, None);
    assert!(status.contains("502"), "the upstream refused: {status}");
}

#[test]
fn a_credential_is_never_in_debug() {
    let settings = Settings::new(Some("s3cret".into()))
        .through(Upstream::at("h:1").logging_in(USER, "up-pass"));
    let text = format!("{settings:?}");
    assert!(
        !text.contains("s3cret") && !text.contains("up-pass"),
        "{text}"
    );
}
