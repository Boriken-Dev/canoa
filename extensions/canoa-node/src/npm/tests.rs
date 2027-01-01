use std::io::{BufRead as _, BufReader, Write as _};
use std::net::TcpListener;
use std::thread;

use batey_net::settings::{NetworkSettings, ProxyChoice};

use super::*;

#[test]
fn requires_a_package_and_at_most_one_selector() {
    for uri in [
        "npm://@scope",
        "npm://name/other",
        "npm://@scope/name/path",
        "npm://name?version=^1.0.0",
        "npm://name?tag=next&version=1.0.0",
        "npm://user:token@host/package",
        "npm://%2e%2e",
    ] {
        let refusal = Package::parse(uri).unwrap_err();
        assert_eq!(refusal.kind, RefusalKind::RefusedPlace, "{uri}");
        assert!(!refusal.why.contains("token"));
    }
    let package = Package::parse("npm://@scope/name?version=1.2.3%2Btest").unwrap();
    assert_eq!(package.name, "@scope/name");
    assert_eq!(package.selector, "1.2.3+test");
    assert!(package.fixed);
}

#[test]
fn registry_tag_resolution_and_tarball_use_the_same_published_version() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let registry = Url::parse(&format!("http://{}/", listener.local_addr().unwrap())).unwrap();
    let tarball = format!("{registry}@scope/name/-/name-1.2.3.tgz");
    let body = format!(
        r#"{{"name":"@scope/name","version":"1.2.3","dist":{{"tarball":"{tarball}","integrity":"sha512-{}"}}}}"#,
        BASE64.encode(&[0xab; 64]),
    );
    let server = thread::spawn(move || {
        for endpoint in ["/@scope%2Fname/next", "/@scope%2Fname/1.2.3"] {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(core::time::Duration::from_secs(5)))
                .unwrap();
            let mut reader = BufReader::new(&stream);
            let mut request = String::new();
            reader.read_line(&mut request).unwrap();
            assert_eq!(request.split_whitespace().nth(1), Some(endpoint));
            loop {
                request.clear();
                if reader.read_line(&mut request).unwrap() == 0 || request.trim().is_empty() {
                    break;
                }
            }
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
    });
    let target = Target::own("npm://@scope/name?tag=next");
    let mut settings = NetworkSettings::default();
    settings.proxy = ProxyChoice::None;
    let read = Read::new(&canoa::network::from_settings(&settings).unwrap(), &target).unwrap();
    let package = Package::parse(&target.uri).unwrap();
    let fixed = package.resolve(&read, &registry, &target).unwrap();
    assert_eq!(fixed.uri, "npm://@scope/name?version=1.2.3");
    let package = Package::parse(&fixed.uri).unwrap();
    let meta = package.metadata(&read, &registry).unwrap();
    let opened = meta.open(&read, &registry, package.fixed).unwrap();
    assert_eq!(
        opened.stat.digests,
        [Digest::published("sha512", "ab".repeat(64))]
    );
    assert_eq!(opened.delivery.locator.unwrap().url, tarball);
    assert!(opened.stat.immutable);
    server.join().unwrap();
}

#[test]
fn rejects_off_registry_locators_and_cannot_list() {
    let target = Target::own("npm://name");
    let mut settings = NetworkSettings::default();
    settings.proxy = ProxyChoice::None;
    let read = Read::new(&canoa::network::from_settings(&settings).unwrap(), &target).unwrap();
    let meta = Metadata {
        name: "name".to_owned(),
        version: "1.2.3".to_owned(),
        dist: Distribution {
            tarball: "https://example.org/name.tgz".to_owned(),
            integrity: Some("sha512-YWJj".to_owned()),
            shasum: None,
        },
    };
    assert!(meta.stat(true).digests.is_empty());
    let error = meta
        .open(&read, &Url::parse(REGISTRY).unwrap(), true)
        .unwrap_err();
    assert_eq!(error.kind, RefusalKind::RefusedPlace);
    let error = NpmSource
        .list(ListRequest::of(target, 10), &canoa::reach::NoReach)
        .unwrap_err();
    assert_eq!(error.status, Status::GUATIAO_ERR_UNSUPPORTED);
}
