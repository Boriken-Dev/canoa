use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::thread::{self, JoinHandle};

use batey_net::settings::{NetworkSettings, ProxyChoice};

use super::*;

const SHA: &str = "0123456789abcdef0123456789abcdef01234567";
const TREE: &str = "76543210fedcba9876543210fedcba9876543210";
const DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn serve(replies: Vec<(&'static str, u16, String, String)>) -> (Url, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = Url::parse(&format!("http://{}/", listener.local_addr().unwrap())).unwrap();
    let handle = thread::spawn(move || {
        listener.set_nonblocking(true).unwrap();
        for (path, status, headers, body) in replies {
            let until = std::time::Instant::now() + core::time::Duration::from_secs(5);
            let mut stream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(error)
                        if error.kind() == std::io::ErrorKind::WouldBlock
                            && std::time::Instant::now() < until =>
                    {
                        thread::sleep(core::time::Duration::from_millis(5))
                    }
                    Err(error) => panic!("missing request for {path}: {error}"),
                }
            };
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(core::time::Duration::from_secs(5)))
                .unwrap();
            let mut request = String::new();
            let mut reader = BufReader::new(&stream);
            reader.read_line(&mut request).unwrap();
            assert_eq!(request.split_whitespace().nth(1), Some(path));
            let mut line = String::new();
            loop {
                line.clear();
                if reader.read_line(&mut line).unwrap() == 0 || line.trim().is_empty() {
                    break;
                }
            }
            write!(stream, "HTTP/1.1 {status} Test\r\nContent-Length: {}\r\nConnection: close\r\n{headers}\r\n{body}", body.len()).unwrap();
        }
    });
    (base, handle)
}

fn read(target: &Target) -> Read {
    let mut settings = NetworkSettings::default();
    settings.proxy = ProxyChoice::None;
    Read::new(&canoa::network::from_settings(&settings).unwrap(), target).unwrap()
}

#[test]
fn authority_and_path_are_distinct_and_custom_hosts_require_a_user_uri() {
    let target =
        Target::own("github://Forge.EXAMPLE:8443/org/project/docs/a%20b.txt?ref=feature%2Fone");
    let address = Address::parse(&target).unwrap();
    assert_eq!(address.api.as_str(), "https://forge.example:8443/api/v3");
    assert_eq!(address.path, ["docs", "a b.txt"]);
    assert_eq!(address.reference.as_deref(), Some("feature/one"));
    assert_eq!(
        Address::parse(&Target::own("repo://codeberg.org/org/repo"))
            .unwrap()
            .forge,
        address::Forge::Gitea
    );
    for uri in [
        "github://user:token@forge.example/org/repo",
        "github://org/repo/a%2Fb",
        "gitlab://org/repo/%2e%2e",
        "repo://example.org/org/repo",
        "gitea://example.org/org/repo",
    ] {
        let mut target = Target::named(uri);
        target.timeout_ms = 50;
        let error = Address::parse(&target).unwrap_err();
        assert_eq!(error.kind, RefusalKind::RefusedPlace, "{uri}");
        assert!(!error.why.contains("token"));
    }
}

#[test]
fn github_tree_pages_are_pinned_and_carry_blob_digests() {
    let target = Target::own("github://org/repo?ref=feature%2Fone");
    let mut address = Address::parse(&target).unwrap();
    let commit = format!(r#"{{"sha":"{SHA}","commit":{{"tree":{{"sha":"{TREE}"}}}}}}"#);
    let tree = format!(
        r#"{{"tree":[{{"path":"b.txt","type":"blob","sha":"{SHA}","mode":"100644","size":3}},{{"path":"a.txt","type":"blob","sha":"{TREE}","mode":"100644","size":5}}]}}"#
    );
    let (base, server) = serve(vec![
        (
            "/repos/org/repo/commits/feature%2Fone",
            200,
            String::new(),
            commit.clone(),
        ),
        (
            "/repos/org/repo/commits/0123456789abcdef0123456789abcdef01234567",
            200,
            String::new(),
            commit.clone(),
        ),
        (
            "/repos/org/repo/git/trees/76543210fedcba9876543210fedcba9876543210",
            200,
            String::new(),
            tree.clone(),
        ),
        (
            "/repos/org/repo/commits/0123456789abcdef0123456789abcdef01234567",
            200,
            String::new(),
            commit,
        ),
        (
            "/repos/org/repo/git/trees/76543210fedcba9876543210fedcba9876543210",
            200,
            String::new(),
            tree,
        ),
    ]);
    address.api = base;
    let mut request = ListRequest::of(target.clone(), 1);
    let read = read(&target);
    let first = repository::list(&read, &address, &request).unwrap();
    assert_eq!(first.entries[0].path, "a.txt");
    let stat = first.entries[0].stat.as_ref().unwrap();
    assert_eq!(
        stat.digests,
        [canoa::content::Digest::published("git_blob", TREE)]
    );
    assert_eq!(stat.revision.as_deref(), Some(SHA));
    assert!(!stat.immutable);
    request.cursor = first.next;
    let second = repository::list(&read, &address, &request).unwrap();
    assert_eq!(second.entries[0].path, "b.txt");
    assert!(second.next.is_none());
    server.join().unwrap();
}

#[test]
fn release_resolve_and_asset_pages_use_the_published_digest() {
    let target = Target::own("github-release://org/repo/latest/example.zip");
    let mut address = Address::parse(&target).unwrap();
    let release = r#"{"tag_name":"v1.0","id":42}"#.to_owned();
    let (base, server) = serve(vec![
        (
            "/repos/org/repo/releases/latest",
            200,
            String::new(),
            release.clone(),
        ),
        (
            "/repos/org/repo/releases/latest",
            200,
            String::new(),
            release,
        ),
        (
            "/repos/org/repo/releases/42/assets?per_page=100&page=1",
            200,
            "Link: </repos/org/repo/releases/42/assets?page=2>; rel=\"next\"\r\n".to_owned(),
            "[]".to_owned(),
        ),
        (
            "/repos/org/repo/releases/42/assets?per_page=100&page=2",
            200,
            String::new(),
            format!(r#"[{{"name":"example.zip","size":8,"digest":"sha256:{DIGEST}"}}]"#),
        ),
    ]);
    address.api = base;
    let read = read(&target);
    let fixed = releases::resolve(&read, &address, &target).unwrap();
    assert_eq!(fixed.uri, "github-release://org/repo/v1.0/example.zip");
    let request = OpenRequest::of(target, 10);
    let opened = releases::open(&read, &address, &request).unwrap();
    assert_eq!(
        opened.stat.digests,
        [canoa::content::Digest::published("sha256", DIGEST)]
    );
    assert_eq!(
        opened.delivery.locator.unwrap().url,
        "https://github.com/org/repo/releases/download/v1.0/example.zip"
    );
    server.join().unwrap();
}

#[test]
fn release_catalog_reads_receive_the_full_first_page_and_its_asset_digests() {
    let target = Target::own("github-release://org/repo");
    let mut address = Address::parse(&target).unwrap();
    let document = format!(
        r#"[{{"id":42,"tag_name":"v1.0","assets":[{{"name":"tool.zip","digest":"sha256:{DIGEST}"}}]}}]"#
    );
    let (base, server) = serve(vec![(
        "/repos/org/repo/releases?per_page=100&page=1",
        200,
        String::new(),
        document.clone(),
    )]);
    address.api = base;
    let opened = releases::open(&read(&target), &address, &OpenRequest::of(target, 1024)).unwrap();
    assert_eq!(opened.delivery.inline.unwrap().0, document.as_bytes());
    server.join().unwrap();
}

#[test]
fn remote_rate_limits_and_wrong_shapes_are_refusals() {
    let target = Target::own("gitlab://org/repo?ref=main");
    let mut address = Address::parse(&target).unwrap();
    let endpoint = "/projects/org%2Frepo/repository/commits/main";
    let (base, server) = serve(vec![
        (
            endpoint,
            403,
            "Retry-After: 15\r\n".to_owned(),
            String::new(),
        ),
        (
            endpoint,
            200,
            String::new(),
            r#"{"id":"not a SHA"}"#.to_owned(),
        ),
    ]);
    address.api = base;
    let read = read(&target);
    let limit = repository::revision(&read, &address).unwrap_err();
    assert_eq!(limit.kind, RefusalKind::RateLimited);
    assert_eq!(limit.retry_after_seconds, Some(15));
    assert_eq!(
        repository::revision(&read, &address).unwrap_err().kind,
        RefusalKind::BadReply
    );
    server.join().unwrap();
}
