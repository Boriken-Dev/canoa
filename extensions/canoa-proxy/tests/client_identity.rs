//! The proxy presenting a client identity: a loopback TLS service that requires a client certificate answers through the proxy for a
//! host an identity names and refuses without it, and every other host is carried byte for byte.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a test names what it uses from std"
)]

mod common;

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::thread;

use canoa_proxy::authority::Authority;
use canoa_proxy::identity::Identity;
use canoa_proxy::server::{Server, Settings};
use common::{authority, client, leaf};
use rustls::crypto::ring::default_provider;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName};
use rustls::server::WebPkiClientVerifier;
use rustls::{
    ClientConfig, ClientConnection, RootCertStore, ServerConfig, ServerConnection, StreamOwned,
};

const CREDENTIAL: &str = "test-credential";

/// A TLS service on loopback: its port, and the root a client trusts it by.
struct Service {
    port: u16,
    root: Vec<u8>,
}

/// A TLS service that says `secure hello`, and that asks the client for a certificate signed by `client_root` when it is given one.
fn service(client_root: Option<&[u8]>) -> Service {
    service_saying(client_root, "secure hello".to_owned())
}

/// The same service, which says `body`.
fn service_saying(client_root: Option<&[u8]>, body: String) -> Service {
    service_with(client_root, Some(body))
}

/// The same service, which sends back every byte as it reads it and never stops to read all of them first.
fn echoing_service(client_root: Option<&[u8]>) -> Service {
    service_with(client_root, None)
}

/// A service that says `body`, or, with none, echoes.
fn service_with(client_root: Option<&[u8]>, body: Option<String>) -> Service {
    let body = Arc::new(body);
    let (root, root_params, root_key) = authority("service root", 0);
    let made = leaf(
        "service",
        &["127.0.0.1", "localhost"],
        true,
        (&root_params, &root_key),
        0,
    );
    let provider = Arc::new(default_provider());
    let builder = ServerConfig::builder_with_provider(Arc::clone(&provider))
        .with_safe_default_protocol_versions()
        .expect("versions");
    let builder = match client_root {
        Some(client_root) => {
            let mut roots = RootCertStore::empty();
            roots
                .add(CertificateDer::from(client_root.to_vec()))
                .expect("a root");
            builder.with_client_cert_verifier(
                WebPkiClientVerifier::builder_with_provider(Arc::new(roots), provider)
                    .build()
                    .expect("a verifier"),
            )
        }
        None => builder.with_no_client_auth(),
    };
    let mut config = builder
        .with_single_cert(
            vec![CertificateDer::from(made.der)],
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(made.key)),
        )
        .expect("a certificate");
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    let config = Arc::new(config);
    let listener = TcpListener::bind("127.0.0.1:0").expect("binds");
    let port = listener.local_addr().expect("address").port();
    thread::spawn(move || {
        for connection in listener.incoming() {
            let Ok(socket) = connection else { return };
            let config = Arc::clone(&config);
            let body = Arc::clone(&body);
            thread::spawn(move || {
                let Ok(tls) = ServerConnection::new(config) else {
                    return;
                };
                let mut stream = StreamOwned::new(tls, socket);
                let Some(body) = body.as_ref() else {
                    let mut buffer = vec![0_u8; 16 * 1024];
                    while let Ok(read) = stream.read(&mut buffer) {
                        if read == 0 || stream.write_all(&buffer[..read]).is_err() {
                            break;
                        }
                    }
                    return;
                };
                let mut head = Vec::new();
                let mut byte = [0_u8; 1];
                while !head.ends_with(b"\r\n\r\n") {
                    match stream.read(&mut byte) {
                        Ok(1) => head.push(byte[0]),
                        _ => return,
                    }
                }
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                stream.conn.send_close_notify();
                let _ = stream.flush();
            });
        }
    });
    Service {
        port,
        root: root.der,
    }
}

/// The DER of the one certificate in `pem`.
fn der_of(pem: &str) -> Vec<u8> {
    let body: String = pem
        .lines()
        .filter(|line| !line.starts_with("-----"))
        .collect();
    data_encoding::BASE64
        .decode(body.as_bytes())
        .expect("base64")
}

fn identity_of(made: &common::Client) -> Identity {
    let mut text = String::new();
    for der in &made.chain {
        text.push_str(&common::pem("CERTIFICATE", der));
    }
    text.push_str(&common::pem("PRIVATE KEY", &made.key));
    Identity::from_pem(&text, "").expect("an identity")
}

fn authenticated() -> String {
    format!(
        "Proxy-Authorization: Basic {}\r\n",
        data_encoding::BASE64.encode(format!("canoa:{CREDENTIAL}").as_bytes())
    )
}

/// `GET /` of `host:port` through the proxy, over TLS that trusts `trusted`: the body, or why not.
fn fetch(proxy: u16, host: &str, port: u16, trusted: &[u8]) -> Result<String, String> {
    let mut socket = TcpStream::connect(("127.0.0.1", proxy)).map_err(|error| error.to_string())?;
    write!(
        socket,
        "CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n{}\r\n",
        authenticated()
    )
    .map_err(|error| error.to_string())?;
    let mut reader = BufReader::new(socket.try_clone().map_err(|error| error.to_string())?);
    let mut status = String::new();
    reader
        .read_line(&mut status)
        .map_err(|error| error.to_string())?;
    loop {
        let mut line = String::new();
        if reader
            .read_line(&mut line)
            .map_err(|error| error.to_string())?
            == 0
            || line.trim_end().is_empty()
        {
            break;
        }
    }
    if !status.contains(" 200 ") {
        let mut why = String::new();
        let _ = reader.read_to_string(&mut why);
        return Err(format!("{} {why}", status.trim_end()));
    }
    let mut roots = RootCertStore::empty();
    roots
        .add(CertificateDer::from(trusted.to_vec()))
        .map_err(|error| error.to_string())?;
    let config = ClientConfig::builder_with_provider(Arc::new(default_provider()))
        .with_safe_default_protocol_versions()
        .map_err(|error| error.to_string())?
        .with_root_certificates(roots)
        .with_no_client_auth();
    let name = ServerName::try_from(host.to_owned()).map_err(|error| error.to_string())?;
    let tls = ClientConnection::new(Arc::new(config), name).map_err(|error| error.to_string())?;
    let mut stream = StreamOwned::new(tls, socket);
    write!(
        stream,
        "GET / HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"
    )
    .map_err(|error| format!("{error}"))?;
    let mut reply = String::new();
    stream
        .read_to_string(&mut reply)
        .map_err(|error| format!("{error}"))?;
    reply
        .split("\r\n\r\n")
        .nth(1)
        .map(str::to_owned)
        .ok_or_else(|| format!("no body in {reply:?}"))
}

fn proxy_presenting(hosts: &[&str], made: &common::Client, service: &Service) -> (Server, Vec<u8>) {
    let hosts: Vec<String> = hosts.iter().map(|each| (*each).to_owned()).collect();
    let authority = Authority::derive(b"a secret the host made", &hosts).expect("an authority");
    let ours = der_of(authority.certificate_pem());
    let settings = Settings::new(Some(CREDENTIAL.to_owned()))
        .presenting(hosts, identity_of(made))
        .signing_with(authority)
        .trusting(CertificateDer::from(service.root.clone()));
    (Server::start(0, settings).expect("starts"), ours)
}

#[test]
fn a_service_that_requires_a_client_certificate_answers_through_the_proxy_with_the_identity() {
    let made = client("alice", 0);
    let service = service(Some(&made.root));
    let (proxy, ours) = proxy_presenting(&["127.0.0.1"], &made, &service);
    let body = fetch(proxy.port(), "127.0.0.1", service.port, &ours).expect("answered");
    assert_eq!(body, "secure hello");
}

#[test]
fn the_same_service_refuses_the_handshake_without_the_identity() {
    let made = client("alice", 0);
    let service = service(Some(&made.root));
    let proxy = Server::start(0, Settings::new(Some(CREDENTIAL.to_owned()))).expect("starts");
    let refused = fetch(proxy.port(), "127.0.0.1", service.port, &service.root);
    assert!(
        refused.is_err(),
        "answered without a certificate: {refused:?}"
    );
}

#[test]
fn a_service_that_does_not_trust_the_identitys_authority_refuses_it() {
    let made = client("alice", 0);
    let other = client("bob", 0);
    let service = service(Some(&other.root));
    let (proxy, ours) = proxy_presenting(&["127.0.0.1"], &made, &service);
    let refused = fetch(proxy.port(), "127.0.0.1", service.port, &ours);
    assert!(refused.is_err(), "{refused:?}");
}

#[test]
fn a_host_no_identity_names_is_carried_byte_for_byte_with_its_own_certificate() {
    let made = client("alice", 0);
    let open = service(None);
    // The proxy holds an identity for another host: this one is not ended here, so the program sees the service's own certificate.
    let (proxy, ours) = proxy_presenting(&["example.test"], &made, &open);
    let body = fetch(proxy.port(), "127.0.0.1", open.port, &open.root).expect("answered");
    assert_eq!(body, "secure hello");
    let substituted = fetch(proxy.port(), "127.0.0.1", open.port, &ours);
    assert!(
        substituted.is_err(),
        "the proxy ended the TLS of an unlisted host"
    );
}

#[test]
fn an_unlisted_host_sends_the_same_bytes_both_ways() {
    let made = client("alice", 0);
    let service = service(None);
    let (proxy, _) = proxy_presenting(&["example.test"], &made, &service);
    let echo = TcpListener::bind("127.0.0.1:0").expect("binds");
    let port = echo.local_addr().expect("address").port();
    thread::spawn(move || {
        let Ok((mut stream, _)) = echo.accept() else {
            return;
        };
        let mut buffer = [0_u8; 64];
        while let Ok(read) = stream.read(&mut buffer) {
            if read == 0 || stream.write_all(&buffer[..read]).is_err() {
                return;
            }
        }
    });
    let mut socket = TcpStream::connect(("127.0.0.1", proxy.port())).expect("connects");
    write!(
        socket,
        "CONNECT 127.0.0.1:{port} HTTP/1.1\r\nHost: x\r\n{}\r\n",
        authenticated()
    )
    .expect("writes");
    let mut reader = BufReader::new(socket.try_clone().expect("clones"));
    let mut line = String::new();
    reader.read_line(&mut line).expect("a status");
    assert!(line.contains(" 200 "), "{line}");
    reader.read_line(&mut String::new()).expect("blank");
    let bytes: Vec<u8> = (0..=255).collect();
    socket.write_all(&bytes).expect("writes");
    let mut back = vec![0_u8; bytes.len()];
    reader.read_exact(&mut back).expect("reads");
    assert_eq!(back, bytes);
}

#[test]
fn an_identity_with_no_authority_to_sign_with_is_refused_at_start() {
    let made = client("alice", 0);
    let settings = Settings::new(None).presenting(vec!["127.0.0.1".to_owned()], identity_of(&made));
    let error = Server::start(0, settings).expect_err("refused");
    assert!(error.to_string().contains("authority"), "{error}");
}

#[test]
fn the_authority_is_the_same_for_the_same_secret_and_vouches_only_for_its_hosts() {
    let hosts = vec!["127.0.0.1".to_owned(), "*.corp.example".to_owned()];
    let first = Authority::derive(b"one", &hosts).expect("made");
    let again = Authority::derive(b"one", &hosts).expect("made");
    let other = Authority::derive(b"two", &hosts).expect("made");
    let first_der = der_of(first.certificate_pem());
    shown_by(&again, &first_der, "127.0.0.1");
    let other_leaf = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        shown_by(&other, &first_der, "127.0.0.1")
    }));
    assert!(
        other_leaf.is_err(),
        "another secret's authority is trusted as this one"
    );

    let trusted = |authority: &Authority, host: &str| -> Result<(), String> {
        let mut roots = RootCertStore::empty();
        roots
            .add(CertificateDer::from(der_of(authority.certificate_pem())))
            .map_err(|error| error.to_string())?;
        let client = Arc::new(
            ClientConfig::builder_with_provider(Arc::new(default_provider()))
                .with_safe_default_protocol_versions()
                .map_err(|error| error.to_string())?
                .with_root_certificates(roots)
                .with_no_client_auth(),
        );
        let server = authority.answer(host)?;
        let name = ServerName::try_from(host.to_owned()).map_err(|error| error.to_string())?;
        let mut client = ClientConnection::new(client, name).map_err(|error| error.to_string())?;
        let mut server = ServerConnection::new(server).map_err(|error| error.to_string())?;
        for _ in 0..8 {
            let mut bytes = Vec::new();
            client
                .write_tls(&mut bytes)
                .map_err(|error| error.to_string())?;
            server
                .read_tls(&mut bytes.as_slice())
                .map_err(|error| error.to_string())?;
            server
                .process_new_packets()
                .map_err(|error| error.to_string())?;
            let mut back = Vec::new();
            server
                .write_tls(&mut back)
                .map_err(|error| error.to_string())?;
            client
                .read_tls(&mut back.as_slice())
                .map_err(|error| error.to_string())?;
            client
                .process_new_packets()
                .map_err(|error| error.to_string())?;
        }
        Ok(())
    };
    trusted(&first, "127.0.0.1").expect("a host it vouches for");
    trusted(&first, "api.corp.example").expect("a name under its wildcard");
    let refused = trusted(&first, "evil.example");
    assert!(refused.is_err(), "it vouched for a host it was not given");
}

#[test]
fn a_large_reply_arrives_whole_through_the_identity_and_through_an_upstream_proxy() {
    let made = client("alice", 0);
    let big: String = (0..600_000_u32)
        .map(|at| char::from(b'a' + u8::try_from(at % 26).expect("small")))
        .collect();
    let service = service_saying(Some(&made.root), big.clone());
    // A plain CONNECT proxy in front: the identity goes to the service through it.
    let front = Server::start(0, Settings::new(None)).expect("starts");
    let hosts = vec!["127.0.0.1".to_owned()];
    let authority = Authority::derive(b"a secret", &hosts).expect("an authority");
    let ours = der_of(authority.certificate_pem());
    let settings = Settings::new(Some(CREDENTIAL.to_owned()))
        .through(canoa_proxy::server::Upstream::at(format!(
            "127.0.0.1:{}",
            front.port()
        )))
        .presenting(hosts, identity_of(&made))
        .signing_with(authority)
        .trusting(CertificateDer::from(service.root.clone()));
    let proxy = Server::start(0, settings).expect("starts");
    let body = fetch(proxy.port(), "127.0.0.1", service.port, &ours).expect("answered");
    assert_eq!(body.len(), big.len());
    assert!(body == big, "the reply changed on the way");
}

/// The `standin` example the crate builds.
fn standin() -> std::path::PathBuf {
    let tests = std::env::current_exe().expect("a path");
    let profile = tests
        .ancestors()
        .skip(1)
        .find(|dir| dir.join("examples").is_dir())
        .expect("a test binary is under target/<profile>");
    let path = profile
        .join("examples")
        .join(format!("standin{}", std::env::consts::EXE_SUFFIX));
    assert!(
        path.exists(),
        "{} is built by `cargo build -p canoa-proxy --example standin`",
        path.display()
    );
    path
}

/// A running `standin` given one identity for `127.0.0.1`, and the folder it wrote what programs trust to.
struct Program {
    child: std::process::Child,
    port: u16,
    dir: std::path::PathBuf,
}

impl Program {
    fn start(name: &str, identity: &str, password: Option<&str>, service: &Service) -> Self {
        let dir = std::env::temp_dir().join(format!("canoa-proxy-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a folder");
        let root = dir.join("service-root.pem");
        std::fs::write(&root, common::pem("CERTIFICATE", &service.root)).expect("writes");
        // The identity is a file the host wrote, whose path is the variable: a variable could not hold a large one.
        let file = dir.join("identity");
        std::fs::write(&file, identity).expect("writes");
        let mut command = std::process::Command::new(standin());
        command
            .args(["--listen", "127.0.0.1:0", "--present", "127.0.0.1"])
            .arg("--trust-dir")
            .arg(&dir)
            .arg("--service-root")
            .arg(&root)
            .env(canoa_proxy::CREDENTIAL_VARIABLE, CREDENTIAL)
            .env(canoa_proxy::AUTHORITY_VARIABLE, "made once by the host")
            .env(canoa_proxy::identity_variable(0), &file)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null());
        if let Some(password) = password {
            command.env(canoa_proxy::identity_password_variable(0), password);
        }
        let mut child = command.spawn().expect("starts");
        let mut out = BufReader::new(child.stdout.take().expect("piped"));
        let mut line = String::new();
        out.read_line(&mut line).expect("a line");
        let port = canoa::host_daemon::port_in(canoa_proxy::READY_LINE, &line).expect("a port");
        Self { child, port, dir }
    }

    /// The authority's certificate the program wrote for programs to trust.
    fn authority(&self) -> Vec<u8> {
        der_of(&std::fs::read_to_string(self.dir.join("proxy-ca.pem")).expect("written"))
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn the_program_the_plan_runs_presents_an_identity_with_no_password_and_writes_what_programs_trust()
{
    let made = client("alice", 0);
    let service = service(Some(&made.root));
    let file = common::pkcs12(
        &made.chain,
        &made.key,
        "",
        p12_keystore::EncryptionAlgorithm::PbeWithHmacSha256AndAes256,
    );
    let program = Program::start(
        "empty",
        &data_encoding::BASE64.encode(&file),
        None,
        &service,
    );
    let body = fetch(
        program.port,
        "127.0.0.1",
        service.port,
        &program.authority(),
    )
    .expect("answered");
    assert_eq!(body, "secure hello");

    let roots = std::fs::read_to_string(program.dir.join("proxy-roots.pem")).expect("written");
    let only = std::fs::read_to_string(program.dir.join("proxy-ca.pem")).expect("written");
    assert!(
        roots.starts_with(&only),
        "the authority comes first in the roots file"
    );
    assert_eq!(only.matches("BEGIN CERTIFICATE").count(), 1);
}

#[test]
fn a_wrong_pkcs12_password_is_refused_by_name_to_whoever_asks_for_the_host() {
    let made = client("alice", 0);
    let service = service(Some(&made.root));
    let file = common::pkcs12(
        &made.chain,
        &made.key,
        "right",
        p12_keystore::EncryptionAlgorithm::PbeWithHmacSha256AndAes256,
    );
    let program = Program::start(
        "wrong",
        &data_encoding::BASE64.encode(&file),
        Some("wrong"),
        &service,
    );
    let refused = fetch(
        program.port,
        "127.0.0.1",
        service.port,
        &program.authority(),
    )
    .expect_err("refused");
    assert!(refused.contains("502"), "{refused}");
    assert!(refused.contains("password is wrong"), "{refused}");
}

#[test]
fn a_key_that_belongs_to_no_certificate_is_refused_by_name_to_whoever_asks_for_the_host() {
    let made = client("alice", 0);
    let other = client("mallory", 0);
    let service = service(Some(&made.root));
    let file = common::pkcs12(
        &made.chain,
        &other.key,
        "pw",
        p12_keystore::EncryptionAlgorithm::PbeWithHmacSha256AndAes256,
    );
    let program = Program::start(
        "mismatch",
        &data_encoding::BASE64.encode(&file),
        Some("pw"),
        &service,
    );
    let refused = fetch(
        program.port,
        "127.0.0.1",
        service.port,
        &program.authority(),
    )
    .expect_err("refused");
    assert!(refused.contains("differ"), "{refused}");
}

/// The certificates a program is shown when it connects to `host` and the authority answers.
fn shown_by(authority: &Authority, trusted: &[u8], host: &str) -> Vec<Vec<u8>> {
    let mut roots = RootCertStore::empty();
    roots
        .add(CertificateDer::from(trusted.to_vec()))
        .expect("a root");
    let config = Arc::new(
        ClientConfig::builder_with_provider(Arc::new(default_provider()))
            .with_safe_default_protocol_versions()
            .expect("versions")
            .with_root_certificates(roots)
            .with_no_client_auth(),
    );
    let name = ServerName::try_from(host.to_owned()).expect("a name");
    let mut client = ClientConnection::new(config, name).expect("begins");
    let mut server =
        ServerConnection::new(authority.answer(host).expect("answers")).expect("begins");
    for _ in 0..8 {
        let mut bytes = Vec::new();
        client.write_tls(&mut bytes).expect("writes");
        server.read_tls(&mut bytes.as_slice()).expect("reads");
        server.process_new_packets().expect("server");
        let mut back = Vec::new();
        server.write_tls(&mut back).expect("writes");
        client.read_tls(&mut back.as_slice()).expect("reads");
        client
            .process_new_packets()
            .expect("the client trusts what it is shown");
    }
    client
        .peer_certificates()
        .expect("a certificate")
        .iter()
        .map(|cert| cert.as_ref().to_vec())
        .collect()
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

#[test]
fn the_authority_and_the_certificates_it_signs_use_ecdsa_p256_which_schannel_reads() {
    const ECDSA_SHA256: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x04, 0x03, 0x02];
    const P256: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07];
    const ED25519: &[u8] = &[0x06, 0x03, 0x2b, 0x65, 0x70];
    let authority =
        Authority::derive(b"a secret", &["127.0.0.1".to_owned()]).expect("an authority");
    let ca = der_of(authority.certificate_pem());
    let leaf = shown_by(&authority, &ca, "127.0.0.1").remove(0);
    for (which, der) in [("authority", &ca), ("leaf", &leaf)] {
        assert!(
            contains(der, ECDSA_SHA256),
            "{which} is not signed with ECDSA/SHA-256"
        );
        assert!(contains(der, P256), "{which} has no P-256 key");
        assert!(!contains(der, ED25519), "{which} uses Ed25519");
    }
    // A certificate is signed afresh at each start, with the key the secret makes: what the first one vouched for, the next does.
    let again = Authority::derive(b"a secret", &["127.0.0.1".to_owned()]).expect("made");
    shown_by(&again, &ca, "127.0.0.1");
}

#[test]
fn a_client_uploading_four_mebibytes_while_the_service_echoes_does_not_deadlock_the_proxy() {
    let made = client("alice", 0);
    let service = echoing_service(Some(&made.root));
    let (proxy, ours) = proxy_presenting(&["127.0.0.1"], &made, &service);
    let port = proxy.port();
    let (done, finished) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let sent: Vec<u8> = (0..4 * 1024 * 1024_u32)
            .map(|at| u8::try_from(at % 251).expect("small"))
            .collect();
        let mut socket = TcpStream::connect(("127.0.0.1", port)).expect("connects");
        write!(
            socket,
            "CONNECT 127.0.0.1:{} HTTP/1.1
Host: x
{}
",
            service.port,
            authenticated()
        )
        .expect("writes");
        let mut reader = BufReader::new(socket.try_clone().expect("clones"));
        let mut status = String::new();
        reader.read_line(&mut status).expect("a status");
        assert!(status.contains(" 200 "), "{status}");
        reader.read_line(&mut String::new()).expect("blank");
        let mut roots = RootCertStore::empty();
        roots.add(CertificateDer::from(ours)).expect("a root");
        let config = ClientConfig::builder_with_provider(Arc::new(default_provider()))
            .with_safe_default_protocol_versions()
            .expect("versions")
            .with_root_certificates(roots)
            .with_no_client_auth();
        let tls = ClientConnection::new(
            Arc::new(config),
            ServerName::try_from("127.0.0.1".to_owned()).expect("a name"),
        )
        .expect("begins");
        let mut stream = StreamOwned::new(tls, socket);
        // Everything is written before anything is read: a proxy that stops reading the service while it writes to it stalls both.
        stream.write_all(&sent).expect("uploads");
        stream.flush().expect("flushes");
        let mut back = vec![0_u8; sent.len()];
        stream.read_exact(&mut back).expect("reads the echo");
        let _ = done.send(back == sent);
    });
    let same = finished
        .recv_timeout(std::time::Duration::from_secs(60))
        .expect("the upload finished within a minute");
    assert!(same, "the echo differs from what was sent");
}

#[test]
fn an_identity_of_six_hundred_kilobytes_reaches_the_program_and_is_presented() {
    // The identity, and a bundle of twenty-five other authorities of 30 000 bytes each: a file no environment variable could hold.
    let made = client("alice", 0);
    let service = service(Some(&made.root));
    let others: Vec<Vec<u8>> = (0..25)
        .map(|at| common::authority(&format!("other {at}"), 30_000).0.der)
        .collect();
    let file = common::pkcs12_with(
        &made.chain,
        &made.key,
        "big",
        p12_keystore::EncryptionAlgorithm::PbeWithHmacSha256AndAes256,
        &others,
    );
    let text = data_encoding::BASE64.encode(&file);
    assert!(
        text.len() > 600_000,
        "the identity is {} characters",
        text.len()
    );
    assert_eq!(
        canoa_proxy::identity::Identity::load(&text, "big")
            .expect("loads")
            .chain()
            .len(),
        3,
        "the bundle's other certificates are not part of the chain"
    );
    let program = Program::start("large", &text, Some("big"), &service);
    let body = fetch(
        program.port,
        "127.0.0.1",
        service.port,
        &program.authority(),
    )
    .expect("answered");
    assert_eq!(body, "secure hello");
}
