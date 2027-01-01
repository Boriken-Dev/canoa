//! A file a store names is downloaded through the content registry: a scheme an extension registers serves a download as it serves
//! a catalog, each file is held to the digest its source states, an address outside the places a download may come from is refused
//! with the places listed, and a cancel stops one. The extension's scheme, `vault:`, and the publisher behind it are stand-ins on a
//! loopback address.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a test names what it uses from std"
)]

use canoa::reach::HostReach;
use std::io::{Read as _, Write as _};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use canoa::content::{
    ContentInfo, ContentSourceProvider, Delivery, Digest, ListAnswer, ListRequest, OpenAnswer,
    OpenRequest, Opened, ResolveAnswer, SchemeInfo, Stat, StatAnswer, Target,
};
use canoa::store::{Check, FetchRequest, InstallTools};
use coqui_acp_api::guatiao::Provider;
use coqui_acp_api::guatiao::library::{ProviderError, Registry};
use sha2::{Digest as _, Sha256};

use super::http_tests::{Answer, Origin};
use super::tools::{HttpTransport, LocalTools};
use crate::content::Content;
use crate::store::sources::Fetching;
use crate::store::tools::ToolsLimits;

/// What every file of the stand-in holds: a run that repeats every 251 bytes, so a part of it is not mistaken for another.
fn pattern(length: usize) -> Vec<u8> {
    (0..length).map(|at| (at % 251) as u8).collect()
}

fn sha256(bytes: &[u8]) -> String {
    data_encoding::HEXLOWER.encode(&Sha256::digest(bytes))
}

/// The one file the publisher serves and the one it serves another with.
const BIG: usize = 3 << 20;
const PARTS: usize = (5 << 19) + 17;

static PUBLISHER: LazyLock<Origin> = LazyLock::new(|| {
    Origin::start(|asked| Answer {
        status: 200,
        etag: None,
        body: match asked.path.as_str() {
            "/big.bin" => pattern(BIG),
            _ => pattern(7),
        },
        delay: Duration::ZERO,
    })
});

/// Set by the stand-in when a part past the first is asked for: the person's cancel, arriving while a file is being handed over.
static CANCEL: LazyLock<Arc<AtomicBool>> = LazyLock::new(Arc::default);

/// What the stand-in's `resuming.bin` does: cancels on the second part it is asked for while this is set, and notes where each part
/// it hands over starts.
static STOP_ON_SECOND: AtomicBool = AtomicBool::new(true);
static RESUME_CANCEL: LazyLock<Arc<AtomicBool>> = LazyLock::new(Arc::default);
static STARTS: std::sync::Mutex<Vec<u64>> = std::sync::Mutex::new(Vec::new());

/// An extension's scheme: `vault://box/NAME`.
#[derive(Default, Provider)]
#[provider(ContentSourceProvider, id = "vault", crate = ::coqui_acp_api::guatiao)]
struct Vault;

impl ContentSourceProvider for Vault {
    fn describe(&self) -> Result<ContentInfo, ProviderError> {
        let mut info = ContentInfo::new("vault", "A stand-in vault")
            .serving(SchemeInfo::new("vault", "Vault", "vault://box/name").ranging());
        // Where the files it names are served from.
        info.endpoints = vec![PUBLISHER.url.clone()];
        Ok(info)
    }

    fn stat(&self, _target: Target, _reach: &dyn HostReach) -> Result<StatAnswer, ProviderError> {
        Ok(StatAnswer::found(Stat::file()))
    }

    fn list(
        &self,
        _request: ListRequest,
        _reach: &dyn HostReach,
    ) -> Result<ListAnswer, ProviderError> {
        Err(canoa::status::unsupported("nothing to list"))
    }

    fn open(
        &self,
        request: OpenRequest,
        _reach: &dyn HostReach,
    ) -> Result<OpenAnswer, ProviderError> {
        let name = request
            .target
            .uri
            .strip_prefix("vault://box/")
            .unwrap_or_default();
        Ok(OpenAnswer::found(match name {
            "small.txt" => Opened::inline(Stat::file(), b"a few words".to_vec()),
            // At the publisher's address, with no digest stated.
            "big.bin" => Opened::new(
                Stat::file(),
                Delivery::at(format!("{}/big.bin", PUBLISHER.url)),
            ),
            // At the publisher's address, with the digest it states for a file that never changes.
            "stated.bin" | "liar.bin" => {
                let mut stat = Stat::file();
                stat.immutable = true;
                let of = if name == "stated.bin" {
                    pattern(BIG)
                } else {
                    pattern(BIG + 1)
                };
                stat.digests = vec![Digest::published("sha256", sha256(&of))];
                Opened::new(stat, Delivery::at(format!("{}/big.bin", PUBLISHER.url)))
            }
            // A file the stand-in hands over a part at a time.
            "parts.bin" | "cancelling.bin" | "resuming.bin" => {
                let mut stat = Stat::file().sized(PARTS as u64);
                stat.ranges = true;
                match request.range {
                    Some(range) => {
                        let (start, length) = (range.start, range.length);
                        if name == "cancelling.bin" && start > 0 {
                            CANCEL.store(true, Ordering::SeqCst);
                        }
                        if name == "resuming.bin" {
                            STARTS.lock().expect("lock").push(start);
                            if start > 0 && STOP_ON_SECOND.load(Ordering::SeqCst) {
                                RESUME_CANCEL.store(true, Ordering::SeqCst);
                            }
                        }
                        let start = usize::try_from(start).unwrap_or(usize::MAX).min(PARTS);
                        let length = usize::try_from(length.unwrap_or(u64::MAX))
                            .unwrap_or(usize::MAX)
                            .min(usize::try_from(request.max_inline).unwrap_or(usize::MAX));
                        let end = start.saturating_add(length).min(PARTS);
                        Opened::inline(stat, pattern(PARTS)[start..end].to_vec())
                    }
                    None => Opened::new(stat, Delivery::default()),
                }
            }
            other => {
                return Ok(OpenAnswer::refused(canoa::content::Refusal::new(
                    canoa::content::RefusalKind::NotFound,
                    format!("the vault holds no {other}"),
                )));
            }
        }))
    }

    fn resolve(
        &self,
        _target: Target,
        _reach: &dyn HostReach,
    ) -> Result<ResolveAnswer, ProviderError> {
        Err(canoa::status::unsupported("no revisions"))
    }
}

coqui_acp_api::guatiao::local_providers!(
    id = "canoa-standin-vault",
    version = "0",
    providers = [Vault]
);

fn registry() -> Arc<Registry> {
    let mut registry = Registry::new("canoa", "0");
    let loading = registry
        .register_local("vault", library)
        .expect("registers");
    assert!(loading.loaded().is_some());
    Arc::new(registry)
}

fn content() -> Content {
    let network = Arc::new(canoa::network::with_resolver(
        crate::network::tests::direct(),
        coqui_syshttp::tls::TlsBuilder::default(),
    ));
    let mut content = Content::built_in(
        Fetching::over(Arc::new(HttpTransport::on(network)), ToolsLimits::default()),
        None,
    );
    content.add(Some("vault_ext"), &registry());
    content
}

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let dir = crate::test_isolation::temp_dir()
            .join(format!("canoa-download-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a folder");
        Self(dir)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn tools(folder: &Folder, endpoints: &[&str]) -> LocalTools {
    let network = Arc::new(canoa::network::with_resolver(
        crate::network::tests::direct(),
        coqui_syshttp::tls::TlsBuilder::default(),
    ));
    LocalTools::new(
        Arc::new(HttpTransport::on(network)),
        endpoints.iter().map(|each| (*each).to_owned()).collect(),
    )
    .through(content())
    .loopback_http(true)
    .granted(&folder.0)
}

fn request(uri: &str, check: Check) -> FetchRequest {
    FetchRequest::new(uri, "file.bin", check, 16 << 20)
}

fn sha(bytes: &[u8]) -> Check {
    Check::Sha256 {
        value: sha256(bytes),
    }
}

#[test]
fn an_extensions_scheme_serves_a_download_inline_and_the_digest_it_names_is_the_one_held() {
    let folder = Folder::new("inline");
    let tools = tools(&folder, &["vault://box"]);
    let fetched = tools
        .fetch(request("vault://box/small.txt", sha(b"a few words")))
        .expect("downloaded");
    assert_eq!(fetched.bytes, 11);
    assert_eq!(
        std::fs::read(folder.0.join("file.bin")).expect("written"),
        b"a few words"
    );
    let log = tools.fetch_log();
    assert_eq!(log.lock().expect("lock")[0].uri, "vault://box/small.txt");

    let refused = tools
        .fetch(FetchRequest::new(
            "vault://box/small.txt",
            "wrong.bin",
            sha(b"something else"),
            1024,
        ))
        .expect_err("the digest is another");
    assert!(
        refused.message().contains("checksum mismatch"),
        "{}",
        refused.message()
    );
    assert!(
        !folder.0.join("wrong.bin").exists(),
        "a file that does not match is not kept"
    );
}

#[test]
fn a_file_the_scheme_places_at_an_address_is_fetched_by_the_host_and_checked_as_it_is_written() {
    let folder = Folder::new("locator");
    let tools = tools(&folder, &["vault://box"]);
    let fetched = tools
        .fetch(request("vault://box/big.bin", sha(&pattern(BIG))))
        .expect("downloaded");
    assert_eq!(fetched.bytes, BIG as u64);
    assert_eq!(fetched.sha256, sha256(&pattern(BIG)));
    assert!(
        PUBLISHER.asked() >= 1,
        "the host fetched it from the publisher the scheme named"
    );

    let refused = tools
        .fetch(FetchRequest::new(
            "vault://box/big.bin",
            "bad.bin",
            sha(b"not this"),
            16 << 20,
        ))
        .expect_err("a mismatch");
    assert!(refused.message().contains("checksum mismatch"));
    assert!(!folder.0.join("bad.bin").exists());
}

#[test]
fn a_file_whose_item_states_no_digest_is_held_to_the_one_its_unchanging_address_states() {
    let folder = Folder::new("stated");
    // Nothing is allowed to go unchecked here, so a file that is taken has been checked against the scheme's digest.
    let tools = tools(&folder, &["vault://box"]);
    let unchecked = || Check::Unverified {
        why: "the catalog states none".to_owned(),
    };
    tools
        .fetch(request("vault://box/stated.bin", unchecked()))
        .expect("held to the digest the scheme states");
    assert_eq!(
        std::fs::metadata(folder.0.join("file.bin"))
            .expect("kept")
            .len(),
        BIG as u64
    );

    let refused = tools
        .fetch(FetchRequest::new(
            "vault://box/liar.bin",
            "liar.bin",
            unchecked(),
            16 << 20,
        ))
        .expect_err("the scheme's digest is not the file's");
    assert!(refused.message().contains("checksum mismatch"));
    assert!(!folder.0.join("liar.bin").exists());

    // An address that states none leaves the file unchecked, which this host does not allow.
    let none = tools
        .fetch(FetchRequest::new(
            "vault://box/big.bin",
            "none.bin",
            unchecked(),
            16 << 20,
        ))
        .expect_err("nothing checks it");
    assert!(
        none.message().contains("nothing checks"),
        "{}",
        none.message()
    );
}

#[test]
fn a_file_the_scheme_hands_over_a_part_at_a_time_is_whole_and_checked() {
    let folder = Folder::new("parts");
    let tools = tools(&folder, &["vault://box"]);
    let fetched = tools
        .fetch(request("vault://box/parts.bin", sha(&pattern(PARTS))))
        .expect("downloaded");
    assert_eq!(fetched.bytes, PARTS as u64);
    assert_eq!(
        std::fs::read(folder.0.join("file.bin")).expect("written"),
        pattern(PARTS)
    );
}

#[test]
fn a_cancel_while_a_file_is_handed_over_stops_the_download_and_keeps_nothing() {
    let folder = Folder::new("cancel");
    CANCEL.store(false, Ordering::SeqCst);
    let tools = tools(&folder, &["vault://box"]).cancelled_by(Arc::clone(&CANCEL));
    let stopped = tools
        .fetch(request("vault://box/cancelling.bin", sha(&pattern(PARTS))))
        .expect_err("cancelled");
    assert_eq!(
        stopped.status,
        coqui_acp_api::guatiao::Status::GUATIAO_ERR_GONE
    );
    assert!(
        !folder.0.join("file.bin").exists(),
        "a cancelled download is not kept"
    );
}

#[test]
fn an_address_outside_the_places_a_download_may_come_from_is_refused_with_the_places_listed() {
    let folder = Folder::new("places");
    let tools = tools(&folder, &["vault://box", "https://downloads.example"]);
    let outside = tools
        .fetch(request("vault://elsewhere/small.txt", sha(b"a few words")))
        .expect_err("not one of the places");
    let said = outside.message();
    assert!(
        said.contains("vault://elsewhere") && said.contains("not one of the store's endpoints"),
        "{said}"
    );
    assert!(
        said.contains("vault://box") && said.contains("https://downloads.example"),
        "the places are named: {said}"
    );

    let web = tools
        .fetch(request("https://mirror.example/file.bin", sha(b"x")))
        .expect_err("not one of the places");
    assert!(
        web.message().contains("https://downloads.example"),
        "{}",
        web.message()
    );

    // A scheme nobody serves is refused with what is offered, not tried.
    let nobody = LocalTools::new(
        Arc::new(HttpTransport::default()),
        vec!["nobody://box".to_owned()],
    )
    .through(content())
    .granted(&folder.0)
    .fetch(request("nobody://box/x", sha(b"x")))
    .expect_err("no provider");
    assert!(
        nobody.message().contains("no provider offers nobody:"),
        "{}",
        nobody.message()
    );
}

#[test]
fn a_redirect_from_the_address_a_scheme_names_to_a_place_it_did_not_name_is_refused() {
    let elsewhere = Origin::start(|_| Answer {
        status: 200,
        etag: None,
        body: b"secret".to_vec(),
        delay: Duration::ZERO,
    });
    let target = elsewhere.url.clone();
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let base = format!(
        "http://127.0.0.1:{}",
        listener.local_addr().expect("addr").port()
    );
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut buffer = [0_u8; 1024];
            let _ = stream.read(&mut buffer);
            let reply = format!(
                "HTTP/1.1 302 Found\r\nLocation: {target}/x.bin\r\nContent-Length: 0\r\n\r\n"
            );
            let _ = stream.write_all(reply.as_bytes());
        }
    });
    let folder = Folder::new("redirect");
    // The address itself is one of the places; where it sends the host is not.
    let tools = tools(&folder, &[&base]);
    let refused = tools
        .fetch(request(&format!("{base}/x.bin"), sha(b"secret")))
        .expect_err("a redirect off the places");
    assert!(
        refused
            .message()
            .contains("not one of the store's endpoints"),
        "{}",
        refused.message()
    );
    assert_eq!(
        elsewhere.asked(),
        0,
        "the place it was sent to was never asked"
    );
}

/// A publisher that cuts the first answer off halfway, serves a range as the standard says when it honours one, and counts the
/// ranges it was asked for. `bodies[n]` is what the n-th request gets (the last when there are fewer).
struct Flaky {
    url: String,
    ranges: Arc<std::sync::Mutex<Vec<u64>>>,
    asked: Arc<std::sync::atomic::AtomicUsize>,
}

fn flaky(bodies: Vec<Vec<u8>>, honour: bool) -> Flaky {
    use std::io::BufRead as _;
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let url = format!(
        "http://127.0.0.1:{}",
        listener.local_addr().expect("addr").port()
    );
    let ranges = Arc::new(std::sync::Mutex::new(Vec::new()));
    let asked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (seen, counted) = (Arc::clone(&ranges), Arc::clone(&asked));
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (bodies, seen, counted) = (bodies.clone(), Arc::clone(&seen), Arc::clone(&counted));
            std::thread::spawn(move || {
                let mut reader = std::io::BufReader::new(stream.try_clone().expect("clone"));
                let mut writer = stream;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 {
                        return;
                    }
                    let mut range = None;
                    loop {
                        let mut header = String::new();
                        reader.read_line(&mut header).expect("header");
                        if header.trim().is_empty() {
                            break;
                        }
                        if let Some(value) = header
                            .to_ascii_lowercase()
                            .strip_prefix("range: bytes=")
                            .and_then(|rest| rest.trim().strip_suffix('-').map(str::to_owned))
                        {
                            range = value.parse::<u64>().ok();
                        }
                    }
                    let index = counted.fetch_add(1, Ordering::SeqCst);
                    let body = &bodies[index.min(bodies.len() - 1)];
                    let from = match range {
                        Some(start) if honour && (start as usize) < body.len() => {
                            seen.lock().expect("lock").push(start);
                            start as usize
                        }
                        Some(start) => {
                            seen.lock().expect("lock").push(start);
                            0
                        }
                        None => 0,
                    };
                    let head = if from > 0 {
                        format!(
                            "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {from}-{}/{}\r\n\r\n",
                            body.len() - from,
                            body.len() - 1,
                            body.len()
                        )
                    } else {
                        format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len())
                    };
                    let _ = writer.write_all(head.as_bytes());
                    let rest = &body[from..];
                    if index == 0 {
                        // The connection drops halfway through the first answer.
                        let _ = writer.write_all(&rest[..rest.len() / 2]);
                        let _ = writer.flush();
                        return;
                    }
                    let _ = writer.write_all(rest);
                }
            });
        }
    });
    Flaky { url, ranges, asked }
}

fn resuming(folder: &Folder, base: &str) -> LocalTools {
    tools(folder, &[base]).resume_in(folder.0.join("partial"))
}

fn kept(folder: &Folder) -> Vec<u64> {
    std::fs::read_dir(folder.0.join("partial"))
        .map(|entries| {
            entries
                .flatten()
                .filter(|entry| entry.path().extension().is_some_and(|e| e == "part"))
                .map(|entry| entry.metadata().map_or(0, |meta| meta.len()))
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn a_download_cut_off_halfway_goes_on_from_its_last_byte_and_the_whole_file_is_checked() {
    let data = pattern(BIG);
    let server = flaky(vec![data.clone()], true);
    let folder = Folder::new("resume");
    let tools = resuming(&folder, &server.url);
    let uri = format!("{}/f.bin", server.url);
    let cut = tools
        .fetch(request(&uri, sha(&data)))
        .expect_err("the connection dropped");
    assert!(
        cut.message().contains("download failed"),
        "{}",
        cut.message()
    );
    let part = kept(&folder);
    assert_eq!(part.len(), 1, "the part is kept");
    assert!(part[0] > 0 && part[0] < BIG as u64, "{part:?}");
    assert!(!folder.0.join("file.bin").exists());

    let fetched = tools.fetch(request(&uri, sha(&data))).expect("resumed");
    assert_eq!(fetched.bytes, BIG as u64);
    assert_eq!(fetched.sha256, sha256(&data));
    assert_eq!(
        std::fs::read(folder.0.join("file.bin")).expect("kept"),
        data
    );
    assert_eq!(
        *server.ranges.lock().expect("lock"),
        vec![part[0]],
        "it asked for the bytes after the ones kept, and no others"
    );
    assert!(kept(&folder).is_empty(), "nothing is left behind");
}

#[test]
fn a_publisher_that_ignores_the_range_is_started_over_and_the_file_still_checked() {
    let data = pattern(BIG);
    let server = flaky(vec![data.clone()], false);
    let folder = Folder::new("ignored");
    let tools = resuming(&folder, &server.url);
    let uri = format!("{}/f.bin", server.url);
    tools
        .fetch(request(&uri, sha(&data)))
        .expect_err("the connection dropped");
    let fetched = tools
        .fetch(request(&uri, sha(&data)))
        .expect("started over");
    assert_eq!(fetched.bytes, BIG as u64);
    assert_eq!(
        std::fs::read(folder.0.join("file.bin")).expect("kept"),
        data
    );
    assert_eq!(
        server.ranges.lock().expect("lock").len(),
        1,
        "it asked for a range and was answered with the whole file"
    );
    assert!(kept(&folder).is_empty());
}

#[test]
fn a_part_kept_for_another_digest_is_not_spliced_to_a_changed_source() {
    let (old, new) = (pattern(BIG), pattern(BIG + 5));
    let server = flaky(vec![old.clone(), new.clone()], true);
    let folder = Folder::new("changed");
    let tools = resuming(&folder, &server.url);
    let uri = format!("{}/f.bin", server.url);
    tools
        .fetch(request(&uri, sha(&old)))
        .expect_err("the connection dropped");
    assert_eq!(kept(&folder).len(), 1);
    // The item now states the digest of the file as it is now.
    let fetched = tools.fetch(request(&uri, sha(&new))).expect("started over");
    assert_eq!(fetched.bytes, (BIG + 5) as u64);
    assert_eq!(std::fs::read(folder.0.join("file.bin")).expect("kept"), new);
    assert!(
        server.ranges.lock().expect("lock").is_empty(),
        "no range was asked for: the kept part was another file's"
    );
}

#[test]
fn a_source_that_changed_under_the_digest_it_stated_is_refused_and_nothing_is_kept() {
    let (old, new) = (pattern(BIG), pattern(BIG + 5));
    let server = flaky(vec![old.clone(), new], true);
    let folder = Folder::new("spliced");
    let tools = resuming(&folder, &server.url);
    let uri = format!("{}/f.bin", server.url);
    tools
        .fetch(request(&uri, sha(&old)))
        .expect_err("the connection dropped");
    let refused = tools
        .fetch(request(&uri, sha(&old)))
        .expect_err("the file is not the one the digest names");
    assert!(
        refused.message().contains("checksum mismatch"),
        "{}",
        refused.message()
    );
    assert!(kept(&folder).is_empty());
    assert!(!folder.0.join("file.bin").exists());
    assert_eq!(
        server.asked.load(Ordering::SeqCst),
        3,
        "the resumed file did not match, so the whole file was fetched once more"
    );
}

#[test]
fn a_cancelled_download_of_another_scheme_goes_on_with_ranges_of_that_scheme() {
    let folder = Folder::new("resume-parts");
    RESUME_CANCEL.store(false, Ordering::SeqCst);
    STOP_ON_SECOND.store(true, Ordering::SeqCst);
    STARTS.lock().expect("lock").clear();
    let tools = tools(&folder, &["vault://box"])
        .resume_in(folder.0.join("partial"))
        .cancelled_by(Arc::clone(&RESUME_CANCEL));
    let stopped = tools
        .fetch(request("vault://box/resuming.bin", sha(&pattern(PARTS))))
        .expect_err("cancelled");
    assert_eq!(
        stopped.status,
        coqui_acp_api::guatiao::Status::GUATIAO_ERR_GONE
    );
    let part = kept(&folder);
    assert_eq!(part.len(), 1, "the part is kept");
    assert!(part[0] >= 1 << 20, "{part:?}");

    RESUME_CANCEL.store(false, Ordering::SeqCst);
    STOP_ON_SECOND.store(false, Ordering::SeqCst);
    STARTS.lock().expect("lock").clear();
    let fetched = tools
        .fetch(request("vault://box/resuming.bin", sha(&pattern(PARTS))))
        .expect("resumed");
    assert_eq!(fetched.bytes, PARTS as u64);
    assert_eq!(
        std::fs::read(folder.0.join("file.bin")).expect("kept"),
        pattern(PARTS)
    );
    let starts = STARTS.lock().expect("lock").clone();
    assert_eq!(starts.first(), Some(&part[0]), "{starts:?}");
    assert!(!starts.contains(&0), "{starts:?}");
}
