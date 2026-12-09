//! `assist/speak` with `stream`, `assist/audio` and `assist/stop`: the sound of a text as the backend makes it.
//!
//! `assist/speak` with `"stream": true` starts the sound with the backend the choice names (one that makes sound as it goes gives
//! its first chunk when it has it; one that makes it whole gives it as one chunk) and answers `{stream, backend}`. The client then
//! asks `assist/audio {stream}` for the next chunk as often as it wants one: each answer is a chunk (`audio` base64, `encoding`,
//! `rate`, `channels`) or the end (`done`), and playback starts at the first. `assist/stop {stream}` ends it early. The client pulls,
//! so one that plays slowly holds the backend back and nothing grows here; a stream nobody asks for in [`IDLE`] is ended.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "locks and the clock are std's"
)]

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use coqui_acp_api::guatiao::FromValue;
use serde::Serialize;
use serde_json::Value;

use super::params::{read, reply};
use super::{Caller, NOT_FOUND, REFUSED};
use crate::assist::AudioFlow;

type Outcome = Result<Value, (i32, String)>;

/// The streams one key may have open at once.
const MAX_PER_KEY: usize = 4;
/// The streams open at once, whoever opened them.
const MAX_OPEN: usize = 16;
/// How long a stream may go with no call before the host ends it, so a client that went away leaves no backend working.
pub(crate) const IDLE: Duration = Duration::from_secs(120);

/// What `assist/audio` takes.
#[derive(FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct AudioParams {
    /// The stream `assist/speak` opened.
    stream: String,
}

/// What `assist/stop` takes.
#[derive(FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct StopParams {
    /// The stream to end.
    stream: String,
}

/// `assist/audio`: the next chunk, or the end.
#[derive(Debug, Serialize)]
struct Chunk {
    /// The sound, base64; empty at the end.
    audio: String,
    encoding: String,
    rate: u32,
    channels: u8,
    /// Whether the sound is over: nothing more follows.
    done: bool,
    /// Why it ended in a failure, after the chunks it made.
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

/// `assist/stop`.
#[derive(Debug, Serialize)]
struct Stopped {}

/// One stream a client holds.
struct Held {
    owner: String,
    flow: Mutex<Box<dyn AudioFlow>>,
    /// Set by a stop while the flow is busy making a chunk: the chunk is dropped and the flow ended when it returns.
    stopped: AtomicBool,
    last: Mutex<Instant>,
}

/// The streams the host holds for clients.
#[derive(Default)]
pub(crate) struct Streams {
    open: Mutex<BTreeMap<String, Arc<Held>>>,
    next: AtomicU64,
}

impl core::fmt::Debug for Streams {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Streams").finish_non_exhaustive()
    }
}

impl Streams {
    fn held(&self) -> MutexGuard<'_, BTreeMap<String, Arc<Held>>> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keeps `flow` for the caller and answers its id.
    pub(super) fn open(
        &self,
        caller: &Caller,
        flow: Box<dyn AudioFlow>,
    ) -> Result<String, (i32, String)> {
        let owner = caller.owner().to_owned();
        let mut flow = Some(flow);
        let mut stale = Vec::new();
        let id = {
            let mut held = self.held();
            let old: Vec<String> = held
                .iter()
                .filter(|(_, each)| {
                    each.last
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .elapsed()
                        > IDLE
                })
                .map(|(id, _)| id.clone())
                .collect();
            stale.extend(old.iter().filter_map(|id| held.remove(id)));
            if held.len() >= MAX_OPEN
                || held.values().filter(|each| each.owner == owner).count() >= MAX_PER_KEY
            {
                None
            } else {
                let id = format!("audio-{}", self.next.fetch_add(1, Ordering::Relaxed) + 1);
                held.insert(
                    id.clone(),
                    Arc::new(Held {
                        owner,
                        flow: Mutex::new(flow.take().expect("the flow is kept once")),
                        stopped: AtomicBool::new(false),
                        last: Mutex::new(Instant::now()),
                    }),
                );
                Some(id)
            }
        };
        for each in stale {
            end(&each);
        }
        match id {
            Some(id) => Ok(id),
            None => {
                if let Some(mut refused) = flow {
                    refused.stop();
                }
                Err((REFUSED, "too many sounds are open; stop one".to_owned()))
            }
        }
    }

    fn find(&self, caller: &Caller, id: &str) -> Result<Arc<Held>, (i32, String)> {
        match self.held().get(id) {
            Some(held) if caller.reaches(&held.owner) => {
                *held.last.lock().unwrap_or_else(PoisonError::into_inner) = Instant::now();
                Ok(Arc::clone(held))
            }
            _ => Err((NOT_FOUND, "this host has no such sound".to_owned())),
        }
    }

    /// `assist/audio`, `assist/stop`.
    // typed-boundary: free-form a control method's parameters and answer are the JSON-RPC envelope, read into a struct on the first line
    pub(super) fn call(&self, caller: &Caller, method: &str, params: &Value) -> Outcome {
        match method {
            "assist/audio" => {
                let asked: AudioParams = read("assist/audio", params)?;
                let held = self.find(caller, &asked.stream)?;
                let made = held
                    .flow
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .next();
                if held.stopped.load(Ordering::SeqCst) {
                    end(&held);
                    return Ok(reply(&finished(None)));
                }
                let answer = match made {
                    Ok(Some(audio)) => Chunk {
                        audio: data_encoding::BASE64.encode(&audio.data.0),
                        encoding: audio.encoding,
                        rate: audio.rate,
                        channels: audio.channels,
                        done: false,
                        error: None,
                    },
                    Ok(None) => finished(None),
                    Err(why) => finished(Some(why)),
                };
                if answer.done {
                    self.held().remove(&asked.stream);
                    end(&held);
                }
                Ok(reply(&answer))
            }
            "assist/stop" => {
                let asked: StopParams = read("assist/stop", params)?;
                let held = self.find(caller, &asked.stream)?;
                self.held().remove(&asked.stream);
                end(&held);
                Ok(reply(&Stopped {}))
            }
            _ => Err((super::NO_METHOD, "this host has no such method".to_owned())),
        }
    }
}

fn finished(error: Option<String>) -> Chunk {
    Chunk {
        audio: String::new(),
        encoding: String::new(),
        rate: 0,
        channels: 0,
        done: true,
        error,
    }
}

/// Ends `held`: the flow is stopped now, or as soon as the chunk it is making comes back.
fn end(held: &Held) {
    held.stopped.store(true, Ordering::SeqCst);
    if let Ok(mut flow) = held.flow.try_lock() {
        flow.stop();
    }
}
