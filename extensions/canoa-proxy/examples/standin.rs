//! The program a daemon plan of `canoa-proxy` runs in tests (and the proxy a person may run in place of their own): a loopback
//! CONNECT proxy.
//!
//! `standin --listen 127.0.0.1:PORT [--upstream HOST:PORT [--upstream-user USER]]` listens, says `listening on 127.0.0.1:PORT` once
//! it does, takes the credential from `CANOA_PROXY_CREDENTIAL` (and the upstream proxy's password from
//! `CANOA_PROXY_UPSTREAM_PASSWORD`), and ends when its standard input ends, which is how it ends with the host that started it.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a program uses std"
)]

use std::io::{Read as _, Write as _};

use canoa_proxy::server::{Server, Settings, Upstream};

fn main() {
    let mut listen = String::from("127.0.0.1:0");
    let mut upstream: Option<String> = None;
    let mut upstream_user: Option<String> = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--listen" => listen = args.next().unwrap_or(listen),
            "--upstream" => upstream = args.next(),
            "--upstream-user" => upstream_user = args.next(),
            _ => {}
        }
    }
    let port: u16 = listen
        .rsplit(':')
        .next()
        .and_then(|port| port.parse().ok())
        .unwrap_or(0);
    let credential = std::env::var(canoa_proxy::CREDENTIAL_VARIABLE)
        .ok()
        .filter(|text| !text.is_empty());
    let mut settings = Settings::new(credential);
    if let Some(address) = upstream {
        let mut next = Upstream::at(address);
        if let Ok(password) = std::env::var(canoa_proxy::UPSTREAM_PASSWORD_VARIABLE) {
            next = next.logging_in(
                upstream_user.unwrap_or_else(|| canoa_proxy::server::USER.to_owned()),
                password,
            );
        }
        settings = settings.through(next);
    }
    let server = Server::start(port, settings).expect("listens on loopback");
    println!("listening on 127.0.0.1:{}", server.port());
    let _ = std::io::stdout().flush();
    let mut sink = [0_u8; 64];
    let mut input = std::io::stdin();
    while matches!(input.read(&mut sink), Ok(read) if read > 0) {}
}
