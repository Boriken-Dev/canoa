use std::io::{BufRead as _, BufReader, Write as _};
use std::net::TcpListener;
use std::thread;

use batey_net::settings::{NetworkSettings, ProxyChoice};

use super::*;

const SHA: &str = "0123456789abcdef0123456789abcdef01234567";
const LFS: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

#[test]
fn models_datasets_and_spaces_have_distinct_api_and_download_paths() {
    let base = Url::parse(ORIGIN).unwrap();
    assert_eq!(
        model_index(&base, "hf://openai?search=whisper")
            .unwrap()
            .as_str(),
        "https://huggingface.co/api/models?author=openai&search=whisper"
    );
    assert!(model_index(&base, "hf://openai/whisper-tiny?ref=main").is_none());
    assert!(model_index(&base, "hf://openai?author=another-owner").is_none());
    for (uri, group, download) in [
        (
            "hf://owner/name/voice%20a",
            "models",
            "/owner/name/resolve/",
        ),
        (
            "hf://datasets/owner/name/voice%20a",
            "datasets",
            "/datasets/owner/name/resolve/",
        ),
        (
            "hf://spaces/owner/name/voice%20a",
            "spaces",
            "/spaces/owner/name/resolve/",
        ),
    ] {
        let repo = Repo::parse(uri).unwrap();
        assert_eq!(repo.api(&base).path(), format!("/api/{group}/owner/name"));
        assert_eq!(
            repo.locator(&base, SHA).path(),
            format!("{download}{SHA}/voice%20a")
        );
    }
    for uri in [
        "hf://owner:secret@host/name",
        "hf://datasets/owner",
        "hf://owner/name/a%2Fb",
        "hf://owner/name/%2e%2e",
        "hf://owner/name?ref=main&ref=other",
    ] {
        let why = Repo::parse(uri).unwrap_err();
        assert_eq!(why.kind, RefusalKind::RefusedPlace, "{uri}");
        assert!(!why.why.contains("secret"));
    }
}

#[test]
fn tree_continuations_keep_the_commit_and_distinguish_lfs_and_blob_digests() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = Url::parse(&format!("http://{}/", listener.local_addr().unwrap())).unwrap();
    let tree = format!("/api/datasets/owner/name/tree/{SHA}/docs");
    let page = format!("{tree}?recursive=false&expand=false");
    let server = thread::spawn(move || {
        for (path, headers, body) in [
            (
                "/api/datasets/owner/name/revision/main".to_owned(),
                String::new(),
                format!(r#"{{"sha":"{SHA}"}}"#),
            ),
            (
                page.clone(),
                format!("Link: <{tree}?cursor=next%3D>; rel=\"next\"\r\n"),
                format!(r#"[{{"type":"file","path":"docs/meta.json","oid":"{SHA}","size":8}}]"#),
            ),
            (
                format!("{page}&cursor=next%3D"),
                String::new(),
                format!(
                    r#"[{{"type":"file","path":"docs/model.bin","oid":"{SHA}","size":130,"lfs":{{"oid":"{LFS}","size":2048}}}}]"#
                ),
            ),
        ] {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(core::time::Duration::from_secs(5)))
                .unwrap();
            let mut reader = BufReader::new(&stream);
            let mut request = String::new();
            reader.read_line(&mut request).unwrap();
            assert_eq!(request.split_whitespace().nth(1), Some(path.as_str()));
            loop {
                request.clear();
                if reader.read_line(&mut request).unwrap() == 0 || request.trim().is_empty() {
                    break;
                }
            }
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n{headers}\r\n{body}",
                body.len()
            )
            .unwrap();
        }
    });
    let target = Target::own("hf://datasets/owner/name/docs?ref=main");
    let mut settings = NetworkSettings::default();
    settings.proxy = ProxyChoice::None;
    let read = Read::new(&canoa::network::from_settings(&settings).unwrap(), &target).unwrap();
    let hub = Hub {
        repo: Repo::parse(&target.uri).unwrap(),
        read: &read,
        base: &base,
    };
    let mut request = ListRequest::of(target, 1);
    let first = hub.list(&request).unwrap();
    assert_eq!(first.entries[0].path, "meta.json");
    assert_eq!(
        first.entries[0].stat.as_ref().unwrap().digests,
        [Digest::published("git_blob", SHA)]
    );
    request.cursor = first.next;
    let second = hub.list(&request).unwrap();
    assert_eq!(second.entries[0].path, "model.bin");
    let stat = second.entries[0].stat.as_ref().unwrap();
    assert_eq!(stat.size, Some(2048));
    assert_eq!(stat.revision.as_deref(), Some(SHA));
    assert_eq!(stat.digests, [Digest::published("sha256", LFS)]);
    assert!(second.next.is_none());
    server.join().unwrap();
}
