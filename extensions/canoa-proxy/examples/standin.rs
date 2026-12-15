//! The program a daemon plan of `canoa-proxy` runs in tests (and the proxy a person may run in place of their own): a loopback
//! CONNECT proxy.
//!
//! `standin --listen 127.0.0.1:PORT [--upstream HOST:PORT [--upstream-user USER]] [--trust-dir DIR] [--service-root FILE]
//! [--present HOSTS]...` listens, says `listening on 127.0.0.1:PORT` once it does, takes the credential from
//! `CANOA_PROXY_CREDENTIAL` (and the upstream proxy's password from `CANOA_PROXY_UPSTREAM_PASSWORD`), and ends when its standard
//! input ends, which is how it ends with the host that started it.
//!
//! Each `--present HOSTS` (comma-separated hosts) names a client identity, the `n`th (from 0) being the text of the variable
//! `CANOA_PROXY_IDENTITY_n` (the path of a file that holds it) with its password, if it has one, in `CANOA_PROXY_IDENTITY_PASSWORD_n`. The proxy then ends the TLS of
//! those hosts with certificates of an authority made from `CANOA_PROXY_AUTHORITY`, whose certificate and the system's roots it
//! writes to `--trust-dir`, and presents the identity to them; `--service-root` is a PEM file of roots to trust for those services
//! besides the system's. An identity that cannot be used is said on the standard error, and a CONNECT to its hosts is answered
//! `502` with the cause.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a program uses std"
)]

use std::io::{Read as _, Write as _};

use canoa_proxy::authority::Authority;
use canoa_proxy::identity::Identity;
use canoa_proxy::server::{Server, Settings, Upstream};
use rustls::pki_types::CertificateDer;
use rustls::pki_types::pem::PemObject as _;

fn main() {
    let mut listen = String::from("127.0.0.1:0");
    let mut upstream: Option<String> = None;
    let mut upstream_user: Option<String> = None;
    let mut present: Vec<Vec<String>> = Vec::new();
    let mut trust_dir: Option<String> = None;
    let mut service_root: Option<String> = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--listen" => listen = args.next().unwrap_or(listen),
            "--upstream" => upstream = args.next(),
            "--upstream-user" => upstream_user = args.next(),
            "--trust-dir" => trust_dir = args.next(),
            "--service-root" => service_root = args.next(),
            "--present" => present.push(
                args.next()
                    .unwrap_or_default()
                    .split(',')
                    .map(str::to_owned)
                    .collect(),
            ),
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
    if !present.is_empty() {
        settings = with_identities(settings, present, trust_dir, service_root);
    }
    let server = Server::start(port, settings).expect("listens on loopback");
    println!("listening on 127.0.0.1:{}", server.port());
    let _ = std::io::stdout().flush();
    let mut sink = [0_u8; 64];
    let mut input = std::io::stdin();
    while matches!(input.read(&mut sink), Ok(read) if read > 0) {}
}

/// `settings` with each identity read, the authority made and its files written, as the options and variables say.
fn with_identities(
    mut settings: Settings,
    present: Vec<Vec<String>>,
    trust_dir: Option<String>,
    service_root: Option<String>,
) -> Settings {
    let Ok(secret) = std::env::var(canoa_proxy::AUTHORITY_VARIABLE) else {
        eprintln!("{} is not set", canoa_proxy::AUTHORITY_VARIABLE);
        std::process::exit(2);
    };
    let every: Vec<String> = present.iter().flatten().cloned().collect();
    let authority = Authority::derive(secret.as_bytes(), &every).unwrap_or_else(|error| {
        eprintln!("the authority could not be made: {error}");
        std::process::exit(2);
    });
    if let Some(dir) = trust_dir
        && let Err(error) = authority.write_trust_files(std::path::Path::new(&dir))
    {
        eprintln!("what programs trust could not be written to {dir}: {error}");
        std::process::exit(2);
    }
    if let Some(file) = service_root {
        for root in CertificateDer::pem_file_iter(&file).unwrap_or_else(|error| {
            eprintln!("{file} could not be read: {error}");
            std::process::exit(2);
        }) {
            match root {
                Ok(root) => settings = settings.trusting(root),
                Err(error) => {
                    eprintln!("{file} holds a certificate that could not be read: {error}");
                    std::process::exit(2);
                }
            }
        }
    }
    for (at, hosts) in present.into_iter().enumerate() {
        let text = std::env::var(canoa_proxy::identity_variable(at))
            .ok()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .unwrap_or_default();
        let password =
            std::env::var(canoa_proxy::identity_password_variable(at)).unwrap_or_default();
        settings = match Identity::load(&text, &password) {
            Ok(identity) => settings.presenting(hosts, identity),
            Err(error) => {
                eprintln!("the identity for {}: {error}", hosts.join(","));
                settings.refusing(hosts, error.to_string())
            }
        };
    }
    settings.signing_with(authority)
}
