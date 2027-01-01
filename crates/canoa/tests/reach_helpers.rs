//! `ReachPath` and `ReachClient` over a reach that keeps files in memory and answers HTTP from a table, so the helpers' own logic is
//! what the tests judge: the calls they make on the reach, the paging, the defaults, and the words a failure keeps.
#![cfg(feature = "reach")]

extern crate alloc;
use alloc::collections::BTreeMap;
use std::sync::Mutex;

use batey_net::http::{HttpHead, HttpReply, HttpRequest, ReachExchange, failure};
use canoa::environment::model::{
    DirEntryModel, ExecStart, FileStat, OpenModel, TerminalOpen, TimeModel,
};
use canoa::environment::{File, Process, Terminal};
use canoa::reach::{
    ConfigHeld, HostReach, HttpReplyExt, Listing, NoReach, PlaceInfo, ReachClient, ReachPath,
    ReachScope, ServiceOffer, WriteModel,
};
use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_api::guatiao::{Bytes, FromValue, Schema, Secret, ToValue};

#[derive(Default)]
struct Memory {
    files: Mutex<BTreeMap<String, Vec<u8>>>,
    sent: Mutex<Vec<HttpRequest>>,
    page: usize,
}

fn not_found(path: &str) -> ProviderError {
    failure("not_found", path)
}

impl HostReach for Memory {
    fn scope(&self) -> Result<ReachScope, ProviderError> {
        NoReach.scope()
    }
    fn places(&self) -> Result<Vec<PlaceInfo>, ProviderError> {
        NoReach.places()
    }
    fn spawn(&self, place: &str, start: ExecStart) -> Result<Object<dyn Process>, ProviderError> {
        NoReach.spawn(place, start)
    }
    fn open_terminal(
        &self,
        place: &str,
        request: TerminalOpen,
    ) -> Result<Object<dyn Terminal>, ProviderError> {
        NoReach.open_terminal(place, request)
    }
    fn stat(&self, _place: &str, path: &str, _follow: bool) -> Result<FileStat, ProviderError> {
        let files = self.files.lock().unwrap();
        if let Some(bytes) = files.get(path) {
            return Ok(FileStat::new("file", bytes.len() as u64));
        }
        let prefix = format!("{}/", path.trim_end_matches('/'));
        if files.keys().any(|each| each.starts_with(&prefix)) {
            return Ok(FileStat::new("dir", 0));
        }
        Err(not_found(path))
    }
    fn list(
        &self,
        _place: &str,
        path: &str,
        after: &str,
        max: u32,
    ) -> Result<Listing, ProviderError> {
        let prefix = format!("{}/", path.trim_end_matches('/'));
        let names: Vec<String> = self
            .files
            .lock()
            .unwrap()
            .keys()
            .filter_map(|each| each.strip_prefix(&prefix))
            .map(|rest| rest.split('/').next().unwrap().to_string())
            .collect();
        let size = if self.page > 0 {
            self.page
        } else {
            max as usize
        };
        let start: usize = after.parse().unwrap_or(0);
        let end = (start + size).min(names.len());
        let entries = names[start..end]
            .iter()
            .map(|name| DirEntryModel::new(name.clone(), None))
            .collect();
        Ok(Listing::new(
            entries,
            (end < names.len()).then(|| end.to_string()),
        ))
    }
    fn read_file(&self, _place: &str, path: &str, max_bytes: u64) -> Result<Bytes, ProviderError> {
        let files = self.files.lock().unwrap();
        let bytes = files.get(path).ok_or_else(|| not_found(path))?;
        if bytes.len() as u64 > max_bytes {
            return Err(failure("invalid", "too long"));
        }
        Ok(Bytes(bytes.clone()))
    }
    fn write_file(
        &self,
        _place: &str,
        path: &str,
        data: &[u8],
        _options: WriteModel,
    ) -> Result<(), ProviderError> {
        self.files
            .lock()
            .unwrap()
            .insert(path.to_string(), data.to_vec());
        Ok(())
    }
    fn open_file(
        &self,
        place: &str,
        path: &str,
        options: OpenModel,
    ) -> Result<Object<dyn File>, ProviderError> {
        NoReach.open_file(place, path, options)
    }
    fn create_dir(
        &self,
        place: &str,
        path: &str,
        parents: bool,
        mode: Option<u32>,
    ) -> Result<(), ProviderError> {
        NoReach.create_dir(place, path, parents, mode)
    }
    fn remove(&self, _place: &str, path: &str, recursive: bool) -> Result<(), ProviderError> {
        let mut files = self.files.lock().unwrap();
        if recursive {
            let prefix = format!("{path}/");
            files.retain(|each, _| each != path && !each.starts_with(&prefix));
            Ok(())
        } else {
            files
                .remove(path)
                .map(|_| ())
                .ok_or_else(|| not_found(path))
        }
    }
    fn rename(
        &self,
        _place: &str,
        from: &str,
        to: &str,
        _overwrite: bool,
    ) -> Result<(), ProviderError> {
        let mut files = self.files.lock().unwrap();
        let bytes = files.remove(from).ok_or_else(|| not_found(from))?;
        files.insert(to.to_string(), bytes);
        Ok(())
    }
    fn read_link(&self, place: &str, path: &str) -> Result<String, ProviderError> {
        NoReach.read_link(place, path)
    }
    fn symlink(
        &self,
        place: &str,
        target: &str,
        link: &str,
        dir: bool,
    ) -> Result<(), ProviderError> {
        NoReach.symlink(place, target, link, dir)
    }
    fn set_times(
        &self,
        place: &str,
        path: &str,
        a: Option<TimeModel>,
        m: Option<TimeModel>,
    ) -> Result<(), ProviderError> {
        NoReach.set_times(place, path, a, m)
    }
    fn set_mode(&self, place: &str, path: &str, mode: u32) -> Result<(), ProviderError> {
        NoReach.set_mode(place, path, mode)
    }
    fn fetch(&self, request: HttpRequest) -> Result<HttpReply, ProviderError> {
        let url = request.url.clone();
        let body = request.body.clone().map(|b| b.0).unwrap_or_default();
        self.sent.lock().unwrap().push(request);
        if url.contains("down") {
            return Err(failure("connect", "refused"));
        }
        let mut head = HttpHead::new(if url.contains("missing") { 404 } else { 200 }, "", url);
        head.headers.push(batey_net::http::Header::new(
            "Content-Type",
            "application/json",
        ));
        Ok(HttpReply::new(
            head,
            if body.is_empty() {
                br#"{"n":3}"#.to_vec()
            } else {
                body
            },
        ))
    }
    fn begin(&self, request: HttpRequest) -> Result<Object<dyn ReachExchange>, ProviderError> {
        NoReach.begin(request)
    }
    fn egress(&self, id: &str) -> Result<Object<dyn batey_net::egress::Egress>, ProviderError> {
        NoReach.egress(id)
    }
    fn secret(&self, id: &str) -> Result<Secret<String>, ProviderError> {
        NoReach.secret(id)
    }
    fn services(&self) -> Result<Vec<ServiceOffer>, ProviderError> {
        NoReach.services()
    }
    fn service(&self, name: &str) -> Result<ServiceOffer, ProviderError> {
        NoReach.service(name)
    }
    fn config(&self, path: &str) -> Result<ConfigHeld, ProviderError> {
        NoReach.config(path)
    }
}

#[test]
fn paths_join_and_split_in_the_syntax_of_their_place() {
    let reach = NoReach;
    let posix = ReachPath::here(&reach, "/home/me/");
    assert_eq!(posix.join("a").join("b.txt").as_str(), "/home/me/a/b.txt");
    assert_eq!(posix.join("/etc").as_str(), "/etc");
    assert_eq!(ReachPath::here(&reach, "/").join("x").as_str(), "/x");
    assert_eq!(posix.parent().unwrap().as_str(), "/home");
    assert_eq!(
        ReachPath::here(&reach, "/home").parent().unwrap().as_str(),
        "/"
    );
    assert!(ReachPath::here(&reach, "/").parent().is_none());
    assert_eq!(posix.file_name(), Some("me"));

    let windows = ReachPath::new(&reach, "box", r"C:\Users\me");
    assert_eq!(windows.join("a.txt").as_str(), r"C:\Users\me\a.txt");
    assert_eq!(
        ReachPath::new(&reach, "box", r"C:\").join("x").as_str(),
        r"C:\x"
    );
    assert_eq!(
        ReachPath::new(&reach, "box", r"C:\x")
            .parent()
            .unwrap()
            .as_str(),
        r"C:\"
    );
    assert!(ReachPath::new(&reach, "box", r"C:\").parent().is_none());
    assert_eq!(windows.to_string(), r"box:C:\Users\me");
}

#[test]
fn a_path_reads_writes_lists_and_says_when_it_is_not_there() {
    let reach = Memory {
        page: 2,
        ..Memory::default()
    };
    let dir = ReachPath::here(&reach, "/data");
    assert!(!dir.join("a.txt").exists().unwrap());
    dir.join("a.txt").write_string("one").unwrap();
    dir.join("b.txt").write(b"two").unwrap();
    dir.join("sub").join("c.txt").write(b"three").unwrap();
    assert_eq!(dir.join("a.txt").read_string().unwrap(), "one");
    assert!(dir.join("a.txt").is_file().unwrap() && !dir.join("a.txt").is_dir().unwrap());
    assert!(dir.is_dir().unwrap());

    // Two entries a page: the listing follows `next` to the end.
    let mut names: Vec<String> = dir
        .read_dir()
        .unwrap()
        .into_iter()
        .map(|e| e.name)
        .collect();
    names.sort();
    assert_eq!(names, ["a.txt", "b.txt", "sub"]);
    assert_eq!(dir.children().unwrap().len(), 3);

    let error = dir.join("nope").read().unwrap_err();
    assert!(
        error.message().starts_with("not_found"),
        "{}",
        error.message()
    );
    assert!(
        dir.join("a.txt")
            .read_up_to(1)
            .unwrap_err()
            .message()
            .starts_with("invalid")
    );

    dir.join("a.txt").rename(&dir.join("z.txt"), false).unwrap();
    assert!(!dir.join("a.txt").exists().unwrap() && dir.join("z.txt").exists().unwrap());
    dir.join("sub").remove_all().unwrap();
    assert!(!dir.join("sub").exists().unwrap());
    assert!(
        dir.rename(&ReachPath::new(&reach, "other", "/x"), false)
            .unwrap_err()
            .message()
            .starts_with("invalid")
    );
}

#[test]
fn a_file_that_is_not_text_is_invalid() {
    let reach = Memory::default();
    let file = ReachPath::here(&reach, "/blob");
    file.write(&[0xff, 0xfe]).unwrap();
    assert_eq!(file.read().unwrap(), [0xff, 0xfe]);
    assert!(
        file.read_string()
            .unwrap_err()
            .message()
            .starts_with("invalid")
    );
}

#[derive(ToValue, FromValue, Schema, Debug, PartialEq)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct Count {
    n: u32,
}

#[test]
fn a_client_carries_bytes_content_types_and_its_defaults() {
    let reach = Memory::default();
    let client = ReachClient::new(&reach)
        .header("Accept", "application/json")
        .timeout_ms(5_000)
        .redirects(3);

    let reply = client.get("https://example.org/list").unwrap();
    assert!(reply.ok());
    assert_eq!(reply.content_type(), Some("application/json"));
    assert_eq!(reply.json::<Count>().unwrap(), Count { n: 3 });

    let sound = [0u8, 255, 1, 2];
    let echoed = client
        .post_bytes("https://example.org/audio", "audio/wav", &sound)
        .unwrap();
    assert_eq!(echoed.body.0, sound);
    client
        .post_json("https://example.org/chat", r#"{"a":1}"#)
        .unwrap();
    client
        .post_value("https://example.org/typed", &Count { n: 9 })
        .unwrap();

    let sent = reach.sent.lock().unwrap();
    assert_eq!(sent.len(), 4);
    assert_eq!(sent[0].connect_timeout_ms, Some(5_000));
    assert_eq!(sent[0].max_redirects, 3);
    let header = |at: usize, name: &str| {
        sent[at]
            .headers
            .iter()
            .find(|h| h.name == name)
            .map(|h| h.value.expose().clone())
    };
    assert_eq!(header(0, "Accept").as_deref(), Some("application/json"));
    assert_eq!(header(1, "Content-Type").as_deref(), Some("audio/wav"));
    assert_eq!(sent[1].body.as_ref().unwrap().0, sound);
    assert_eq!(
        header(2, "Content-Type").as_deref(),
        Some("application/json")
    );
    assert_eq!(sent[3].body.as_ref().unwrap().0, br#"{"n":9}"#);
}

#[test]
fn a_status_is_a_reply_and_a_failed_request_keeps_its_word() {
    let reach = Memory::default();
    let client = ReachClient::new(&reach);
    let missing = client.get("https://example.org/missing").unwrap();
    assert!(!missing.ok() && missing.head.status == 404);
    assert!(
        missing
            .require_ok()
            .unwrap_err()
            .message()
            .starts_with("status: 404")
    );
    assert!(
        client
            .get("https://example.org/down")
            .unwrap_err()
            .message()
            .starts_with("connect")
    );
    assert!(
        client
            .via("nope")
            .unwrap_err()
            .message()
            .starts_with("not_found")
    );
}
