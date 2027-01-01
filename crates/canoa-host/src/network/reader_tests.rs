//! An account's usage read, made by coqui-acp's reader, leaves by the network in force on the calling thread: the route the
//! account carries, and the host's own when it has none. Loopback stand-ins only.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a test names what it uses from std"
)]

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::thread;

use batey_net::settings::{NetworkSettings, ProxyChoice};
use coqui_acp_api::guatiao::Status;
use coqui_acp_api::{AccountGrant, Credentials};
use coqui_acp_claude::account_usage::{ReadOptions, read_limits};
use coqui_acp_claude::accounts::OAUTH_TOKEN;
use guatiao::Secret;

use super::standins::StandInProxy;
use super::tests::{PASSWORD, USER};

fn grant() -> AccountGrant {
    AccountGrant::new("owner", OAUTH_TOKEN).credentials(Credentials::from_iter([(
        "token",
        "sk-ant-oat01-canary-5d81",
    )]))
}

#[test]
fn a_usage_read_leaves_by_the_route_of_the_calling_thread_and_directly_with_none() {
    super::reader::install();

    // The route's proxy accepts the login and refuses every tunnel: the read is refused there, and the proxy saw its CONNECT.
    let proxy = StandInProxy::start(USER, PASSWORD, None);
    let mut settings = NetworkSettings::default();
    settings.proxy = ProxyChoice::Proxy(format!("http://{}", proxy.addr));
    settings.proxy_user = Some(USER.to_owned());
    settings.proxy_password = Some(Secret::new(PASSWORD.to_owned()));
    let route = Arc::new(canoa::network::from_settings(&settings).expect("a network"));
    let options = ReadOptions::new().endpoint("https://usage.example.test");
    let refused = canoa::network::within(route, || read_limits(&grant(), &options))
        .expect_err("the route refuses the tunnel");
    assert_eq!(refused.status, Status::GUATIAO_ERR_INTERNAL);
    assert_eq!(
        proxy.allowed(USER, PASSWORD),
        ["usage.example.test:443"],
        "the read went to the route's proxy"
    );

    // With no route on the thread the same read goes straight to its address.
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let endpoint = format!("http://{}", listener.local_addr().expect("address"));
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("accept");
        let mut buffer = [0u8; 4096];
        let _ = stream.read(&mut buffer).expect("read");
        let body = r#"{"five_hour":{"utilization":12.5,"resets_at":"2026-11-16T20:00:00+00:00"}}"#;
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .expect("write");
    });
    let before = proxy.seen().len();
    let report =
        read_limits(&grant(), &ReadOptions::new().endpoint(endpoint)).expect("reads directly");
    server.join().expect("server");
    assert!(!report.buckets.is_empty());
    assert_eq!(proxy.seen().len(), before, "the proxy saw nothing more");
}
