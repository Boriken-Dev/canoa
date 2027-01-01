//! A request whose read is interrupted goes on waiting for its reply.
//!
//! Linux ends a socket read that has a timeout with `EINTR` when a signal reaches its thread, whatever the handler's flags, and
//! also when the process is stopped and continued, which is what this test does: it needs no handler. It has a test binary of
//! its own, with one test, since the stop reaches every thread of the process.
#![cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64"),
    feature = "network"
))]

use core::time::Duration;
use std::io::{BufRead as _, BufReader, Write as _};
use std::net::{TcpListener, TcpStream};
use std::process::Command;
use std::time::Instant;

use batey_net::settings::{NetworkSettings, ProxyChoice};

/// Whether a thread of this process is blocked in the system call that reads a socket.
fn reading_a_socket() -> bool {
    let recvfrom = if cfg!(target_arch = "x86_64") {
        "45 "
    } else {
        "207 "
    };
    std::fs::read_dir("/proc/self/task")
        .unwrap()
        .filter_map(Result::ok)
        .filter_map(|task| std::fs::read_to_string(task.path().join("syscall")).ok())
        .any(|line| line.starts_with(recvfrom))
}

/// Stops and continues this process while the client waits for the reply this is about to send.
fn interrupt_the_waiting_client() {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !reading_a_socket() {
        assert!(Instant::now() < deadline, "the request never waited");
        std::thread::sleep(Duration::from_millis(5));
    }
    let status = Command::new("sh")
        .args([
            "-c",
            "kill -s STOP \"$1\"; sleep 0.2; kill -s CONT \"$1\"",
            "sh",
            &std::process::id().to_string(),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

/// Reads a request head and answers it after an interruption.
fn answer(stream: &TcpStream, reply: &[u8]) {
    let mut reader = BufReader::new(stream);
    let mut head = String::new();
    while reader.read_line(&mut head).unwrap() > 0 && !head.ends_with("\r\n\r\n") {}
    if head.is_empty() {
        // The client gave up, which its own result reports.
        return;
    }
    interrupt_the_waiting_client();
    // Gone when the client gave up, which its own result reports.
    let _ = (&*stream).write_all(reply);
}

/// GETs `url` through `proxy` from a server on `listener` that gives `replies`, one for each request head it reads.
fn get(
    listener: TcpListener,
    proxy: ProxyChoice,
    url: &str,
    replies: &'static [&'static [u8]],
) -> Result<String, ureq::Error> {
    let server = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        for reply in replies {
            answer(&stream, reply);
        }
        stream
    });
    let mut settings = NetworkSettings::default();
    settings.proxy = proxy;
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .build();
    let agent = canoa::network::from_settings(&settings)
        .unwrap()
        .agent(config)
        .unwrap();
    let body = agent
        .get(url)
        .call()
        .and_then(|reply| reply.into_body().read_to_string());
    // Held open until the client has read, then closed with the server's end of the connection.
    drop(server.join());
    body
}

const OK: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok";
const TUNNEL: &[u8] = b"HTTP/1.1 200 Connection established\r\n\r\n";

#[test]
fn a_read_interrupted_by_stopping_the_process_still_gets_its_reply() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    let direct = get(listener, ProxyChoice::None, &url, &[OK]);
    assert_eq!(direct.map_err(|error| error.to_string()), Ok("ok".into()));

    // The same while the proxy's answer to `CONNECT` is awaited.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let proxy = format!("http://{}", listener.local_addr().unwrap());
    let proxied = get(
        listener,
        ProxyChoice::Proxy(proxy),
        "http://mail.invalid/",
        &[TUNNEL, OK],
    );
    assert_eq!(proxied.map_err(|error| error.to_string()), Ok("ok".into()));
}
