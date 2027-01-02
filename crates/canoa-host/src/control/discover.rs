//! `discover/nearby`: the agents this computer can find for a client that cannot search itself, such as a browser. The host
//! reads this user's descriptors (agents listening on loopback) and browses the link for `_acp-agent._tcp`; what comes back is
//! each record's claim, and the client's proof at connect is what decides whether it holds.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a search names what it uses from std"
)]

use std::sync::{Condvar, Mutex, PoisonError};
use std::time::Duration;

use agentic_peer::discovery::{self, DirectoryCheck};
use coqui_acp_api::guatiao::FromValue;
use serde::Serialize;
use serde_json::Value;

/// What `discover/nearby` takes.
#[derive(FromValue, Debug, Default)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct DiscoverParams {
    pub seconds: Option<u64>,
}

/// `discover/nearby`.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct DiscoverReply {
    candidates: Vec<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    directory: Option<&'static str>,
    #[serde(rename = "networkError", skip_serializing_if = "Option::is_none")]
    network_error: Option<String>,
}

/// The longest a search may be asked to take.
pub const MAX_SECONDS: u64 = 10;
/// How long a search takes when it is not told.
pub const DEFAULT_SECONDS: u64 = 3;

/// The search this process is running, if any, and the answer the last one gave. Each search opens a multicast socket and waits, so
/// a caller that arrives while one runs takes that one's answer instead of starting another.
struct Slot {
    running: bool,
    finished: u64,
    answer: DiscoverReply,
}

/// Shared single-flight discovery state so concurrent callers coalesce onto one mDNS socket.
static SLOT: Mutex<Slot> = Mutex::new(Slot {
    running: false,
    finished: 0,
    answer: DiscoverReply {
        candidates: Vec::new(),
        directory: None,
        network_error: None,
    },
});
/// Notifies callers waiting on the active mDNS discovery run in `SLOT`.
static DONE: Condvar = Condvar::new();

/// Ends the running search when dropped, so a search that panics frees the callers waiting on it.
struct Running(Option<DiscoverReply>);

impl Drop for Running {
    fn drop(&mut self) {
        let answer = self.0.take().unwrap_or_else(|| DiscoverReply {
            candidates: Vec::new(),
            directory: None,
            network_error: Some("the search failed".to_owned()),
        });
        let mut slot = SLOT.lock().unwrap_or_else(PoisonError::into_inner);
        slot.running = false;
        slot.finished += 1;
        slot.answer = answer;
        DONE.notify_all();
    }
}

/// Runs `run` unless a search is running, in which case this waits for that search and answers what it found.
fn shared(run: impl FnOnce() -> DiscoverReply) -> DiscoverReply {
    let mut slot = SLOT.lock().unwrap_or_else(PoisonError::into_inner);
    if slot.running {
        let seen = slot.finished;
        while slot.finished == seen {
            slot = DONE.wait(slot).unwrap_or_else(PoisonError::into_inner);
        }
        return slot.answer.clone();
    }
    slot.running = true;
    drop(slot);
    let mut running = Running(None);
    let answer = run();
    running.0 = Some(answer.clone());
    drop(running);
    answer
}

/// How long `asked` asks a search to take: `seconds`, cut to [`MAX_SECONDS`].
#[must_use]
pub(crate) fn wait_of(asked: &DiscoverParams) -> Duration {
    Duration::from_secs(
        asked
            .seconds
            .map_or(DEFAULT_SECONDS, |seconds| seconds.min(MAX_SECONDS)),
    )
}

/// `discover/nearby {seconds?}` -> `{"candidates": [{label, url, peer, method, source, webtransport, webtransportHash,
/// acpVersions, offers}], "directory"?, "networkError"?}`.
///
/// `directory` is `"shared"` when another user can change the descriptor folder (none of its descriptors were read) and
/// `"unchecked"` when this platform could not say (they were read). `networkError` says why the link could not be searched; the
/// descriptors are still read. A call that arrives while a search runs waits for it and answers what it found.
#[must_use]
pub(crate) fn nearby(asked: &DiscoverParams) -> DiscoverReply {
    search(wait_of(asked))
}

/// The search itself, for a caller that has already read its wait.
#[must_use]
pub fn search(wait: Duration) -> DiscoverReply {
    shared(|| {
        let found = discovery::discover_report(wait);
        report(
            &found.candidates,
            found.directory,
            found.network_error.as_deref(),
        )
    })
}

/// What a descriptor folder's check tells a client, or `None` when the folder is as private as it should be.
fn directory_word(check: DirectoryCheck) -> Option<&'static str> {
    match check {
        DirectoryCheck::SharedWithOthers => Some("shared"),
        DirectoryCheck::Private => None,
        // Every other finding, `NotChecked` included, means the folder was not shown to be this user's alone.
        _ => Some("unchecked"),
    }
}

fn report(
    candidates: &[discovery::Candidate],
    directory: Option<DirectoryCheck>,
    network_error: Option<&str>,
) -> DiscoverReply {
    DiscoverReply {
        candidates: candidates
            .iter()
            .take(discovery::MAX_CANDIDATES)
            .map(discovery::Candidate::to_json)
            .collect(),
        directory: directory.and_then(directory_word),
        network_error: network_error.map(|error| {
            error
                .chars()
                .filter(|c| !c.is_control())
                .take(200)
                .collect()
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::{BAD_PARAMS, params};
    use serde_json::json;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// The tests share the one slot: each runs alone.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

    fn parsed_wait(value: &Value) -> Result<Duration, (i32, String)> {
        params::read::<DiscoverParams>("discover/nearby", value).map(|asked| wait_of(&asked))
    }

    #[test]
    fn a_wait_is_a_whole_number_of_seconds_cut_to_the_most_a_search_takes() {
        assert_eq!(parsed_wait(&json!({})).unwrap(), Duration::from_secs(3));
        assert_eq!(
            parsed_wait(&json!({"seconds": null})).unwrap(),
            Duration::from_secs(3)
        );
        assert_eq!(
            parsed_wait(&json!({"seconds": 2})).unwrap(),
            Duration::from_secs(2)
        );
        assert_eq!(
            parsed_wait(&json!({"seconds": 3600})).unwrap(),
            Duration::from_secs(10)
        );
        for bad in [json!("soon"), json!(-1), json!(1.5), json!(true)] {
            let refused = parsed_wait(&json!({ "seconds": bad })).unwrap_err();
            assert_eq!(refused.0, BAD_PARAMS, "{bad}");
        }
    }

    #[test]
    fn a_caller_that_arrives_during_a_search_takes_its_answer_and_starts_none() {
        let _alone = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let runs = Arc::new(AtomicUsize::new(0));
        let (started, hold) = std::sync::mpsc::channel::<()>();
        let (release, wait) = std::sync::mpsc::channel::<()>();
        let leader = {
            let runs = Arc::clone(&runs);
            std::thread::spawn(move || {
                shared(|| {
                    runs.fetch_add(1, Ordering::SeqCst);
                    started.send(()).unwrap();
                    wait.recv().unwrap();
                    DiscoverReply {
                        candidates: vec![json!("leader")],
                        directory: None,
                        network_error: None,
                    }
                })
            })
        };
        hold.recv().unwrap();
        let follower = {
            let runs = Arc::clone(&runs);
            std::thread::spawn(move || {
                shared(|| {
                    runs.fetch_add(1, Ordering::SeqCst);
                    DiscoverReply {
                        candidates: vec![json!("follower")],
                        directory: None,
                        network_error: None,
                    }
                })
            })
        };
        std::thread::sleep(Duration::from_millis(200));
        release.send(()).unwrap();
        let led = leader.join().unwrap();
        let followed = follower.join().unwrap();
        assert_eq!(params::reply(&led), json!({"candidates": ["leader"]}));
        assert_eq!(
            followed, led,
            "the follower answers what the running search found"
        );
        assert_eq!(runs.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_search_that_panics_frees_the_next_caller() {
        let _alone = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let failed = std::thread::spawn(|| shared(|| panic!("the search failed")));
        assert!(failed.join().is_err());
        let next = shared(DiscoverReply::default);
        assert_eq!(params::reply(&next), json!({"candidates": []}));
    }

    /// A search's reply from a descriptor folder alone: the search of the link is mDNS, which no test on Windows starts.
    #[test]
    fn a_reply_lists_the_agents_of_a_descriptor_folder_and_says_when_it_was_not_checked() {
        let folder = crate::test_isolation::temp_dir()
            .join(format!("canoa-discover-reply-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a folder");
        #[cfg(unix)]
        std::fs::set_permissions(
            &folder,
            <std::fs::Permissions as std::os::unix::fs::PermissionsExt>::from_mode(0o700),
        )
        .expect("the folder is this user's alone");
        // A descriptor of an agent that does not listen is passed over.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a listener");
        let url = format!("ws://{}/acp", listener.local_addr().expect("its address"));
        std::fs::write(
            folder.join("nearby.json"),
            format!(
                r#"{{"txtvers":1,"proto":"acp","label":"Nearby","url":"{url}","method":"noise"}}"#
            ),
        )
        .expect("a descriptor");

        let read = discovery::read_descriptors(&folder);
        let reply = params::reply(&report(
            &read.candidates,
            Some(read.directory),
            Some("no\nlink"),
        ));
        std::fs::remove_dir_all(&folder).expect("removed");
        assert_eq!(reply["candidates"][0]["label"], "Nearby", "{reply}");
        assert_eq!(reply["candidates"][0]["url"], url.as_str(), "{reply}");
        assert_eq!(reply["networkError"], "nolink", "{reply}");
        // A folder the caller names is this user's own on Unix, and not shown to be on Windows.
        let directory = reply.get("directory").and_then(Value::as_str);
        assert_eq!(directory, cfg!(windows).then_some("unchecked"), "{reply}");
    }

    #[test]
    fn a_folder_not_shown_to_be_private_is_said_so() {
        assert_eq!(directory_word(DirectoryCheck::Private), None);
        assert_eq!(
            directory_word(DirectoryCheck::SharedWithOthers),
            Some("shared")
        );
        assert_eq!(
            directory_word(DirectoryCheck::NotChecked),
            Some("unchecked")
        );
    }
}
