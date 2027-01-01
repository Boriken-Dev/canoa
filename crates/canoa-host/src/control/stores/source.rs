//! `store/source_check`: whether what an install would fetch from answers, by the route the install takes.
//!
//! Asked for one opened offer, never for a list and never at start. The places are the ones the program's store declares for this
//! platform, else the files an install would fetch; each is asked for its first byte and no more. The answer is a report: an
//! install is not held back by it, and a file that answers is still checked as it is downloaded.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::{Duration, Instant};

use canoa::store::{Action, Platform, StoreInfo};
use coqui_acp_api::guatiao::{FromValue, ToValue};
use serde_json::Value;

use super::{Failed, NOT_FOUND, Stores};
use crate::control::BAD_PARAMS;
use crate::control::files::Files;
use crate::control::params::{read, reply};
use crate::control::typed_wire::Typed;
use crate::store::tools::LocalTools;

/// How long a check waits for the list of an install's files, and again for the files, before it says nothing answered.
const WAIT: Duration = Duration::from_secs(5);
/// How long a place that answered is taken at its word, so reopening an offer asks nobody.
const KEPT_FOR: Duration = Duration::from_secs(60);
/// The most places one check asks.
const PLACES: usize = 3;

/// The place answered.
pub(crate) const REACHED: &str = "reached";
/// The place answered with a refusal, or the request to it failed.
pub(crate) const FAILED: &str = "failed";
/// Nothing was heard within a [`WAIT`].
pub(crate) const NO_ANSWER: &str = "no_answer";
/// There is nothing to ask: the offer fetches no file.
pub(crate) const UNKNOWN: &str = "unknown";

/// What `store/source_check` takes: a program's store, or a type and one of its models.
#[derive(FromValue, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(super) struct SourceParams {
    /// The id of the program's store.
    pub provider: Option<String>,
    /// The id of the Store type of the model.
    #[map(rename = "type")]
    pub type_id: Option<String>,
    /// The model's id.
    pub model: Option<String>,
}

/// What `store/source_check` answers.
#[derive(ToValue, FromValue, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(super) struct SourceCheck {
    /// [`REACHED`], [`FAILED`], [`NO_ANSWER`] or [`UNKNOWN`].
    pub state: String,
    /// The host and port asked, when one was.
    pub source: Option<String>,
    /// Why it failed, in words.
    pub detail: Option<String>,
    /// How many seconds were waited, for [`NO_ANSWER`].
    pub seconds: Option<u64>,
}

impl SourceCheck {
    fn new(state: &str) -> Self {
        Self {
            state: state.to_owned(),
            source: None,
            detail: None,
            seconds: None,
        }
    }

    fn at(mut self, source: Option<String>) -> Self {
        self.source = source;
        self
    }

    fn because(mut self, why: impl Into<String>) -> Self {
        self.detail = Some(why.into());
        self
    }
}

/// The answers of the last [`KEPT_FOR`], by what was asked.
#[derive(Debug, Default)]
pub(super) struct Checked(Mutex<BTreeMap<String, (Instant, SourceCheck)>>);

impl Checked {
    fn get(&self, key: &str) -> Option<SourceCheck> {
        let held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        held.get(key)
            .filter(|(at, _)| at.elapsed() < KEPT_FOR)
            .map(|(_, check)| check.clone())
    }

    fn keep(&self, key: String, check: SourceCheck) {
        let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        held.retain(|_, (at, _)| at.elapsed() < KEPT_FOR);
        held.insert(key, (Instant::now(), check));
    }
}

/// The places a store declares for this platform: those with no platform, and those for this one.
fn declared(info: &StoreInfo) -> Vec<String> {
    let here = Platform::new(std::env::consts::OS, std::env::consts::ARCH);
    info.sources
        .iter()
        .filter(|source| {
            source
                .platform
                .as_ref()
                .is_none_or(|platform| *platform == here)
        })
        .map(|source| source.uri.clone())
        .collect()
}

/// The host and port of `uri`, which is all of it that is said: a path or a query may hold what is nobody's business.
fn place_of(uri: &str) -> Option<String> {
    let (_, rest) = uri.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    (!host.is_empty()).then(|| host.to_owned())
}

/// Asks each place (one a host, at most [`PLACES`]) for its first byte; the first that does not answer is the answer.
fn ask(tools: &LocalTools, uris: &[String]) -> SourceCheck {
    let mut asked: Vec<Option<String>> = Vec::new();
    for uri in uris {
        let place = place_of(uri);
        if asked.contains(&place) || asked.len() >= PLACES {
            continue;
        }
        if let Err(why) = tools.first_byte(uri) {
            return SourceCheck::new(FAILED).at(place).because(why.message());
        }
        asked.push(place);
    }
    match asked.into_iter().next() {
        Some(place) => SourceCheck::new(REACHED).at(place),
        None => SourceCheck::new(UNKNOWN),
    }
}

/// What a check's thread says to the one that waits for it.
enum Heard {
    /// The files to ask for are known; they have a [`WAIT`] of their own.
    Listed,
    Answer(SourceCheck),
}

/// Runs `check` on a thread of its own and waits [`WAIT`] for it, and again once it has said the files are listed: a place that
/// says nothing holds no request open.
fn within(check: impl FnOnce(&dyn Fn()) -> SourceCheck + Send + 'static) -> SourceCheck {
    let (send, receive) = mpsc::channel();
    let began = Instant::now();
    let started = std::thread::Builder::new()
        .name("source-check".into())
        .spawn(move || {
            let answer = check(&|| drop(send.send(Heard::Listed)));
            drop(send.send(Heard::Answer(answer)));
        });
    if let Err(error) = started {
        return SourceCheck::new(UNKNOWN).because(error.to_string());
    }
    loop {
        match receive.recv_timeout(WAIT) {
            Ok(Heard::Listed) => {}
            Ok(Heard::Answer(answer)) => return answer,
            Err(_) => {
                let mut none = SourceCheck::new(NO_ANSWER);
                none.seconds = Some(began.elapsed().as_secs());
                return none;
            }
        }
    }
}

impl Stores {
    /// `store/source_check`.
    // typed-boundary: free-form the control channel's reply, written from a derived struct by `reply`; the params are read through `read`
    pub(crate) fn source_check(&self, params: &Value, files: &Files) -> Result<Value, Failed> {
        let asked: SourceParams = read("store/source_check", params)?;
        let (key, check) = match (&asked.provider, &asked.type_id, &asked.model) {
            (Some(provider), None, None) => self.program_check(provider)?,
            (None, Some(_), Some(model)) => self.model_check(params, model, files)?,
            _ => {
                return Err((
                    BAD_PARAMS,
                    "name a provider, or a type and a model".to_owned(),
                ));
            }
        };
        let answer = match self.checked.get(&key) {
            Some(answer) => answer,
            None => {
                let answer = within(check);
                // Anything but an answer is asked again: the person may have mended their network meanwhile.
                if answer.state == REACHED {
                    self.checked.keep(key, answer.clone());
                }
                answer
            }
        };
        Ok(reply(&Typed(answer)))
    }

    fn program_check(&self, provider: &str) -> Result<(String, Check), Failed> {
        let (provider, store) = self.store_named(provider)?;
        let programs = Arc::clone(&self.programs);
        let key = provider.clone();
        let check: Check = Box::new(move |listed| {
            let info = match store.describe() {
                Ok(info) => info,
                Err(why) => return SourceCheck::new(UNKNOWN).because(why.message()),
            };
            let mut uris = declared(&info);
            if uris.is_empty() {
                // The publisher's list is read by the same route, so a list that does not answer is what an install would meet.
                match programs.plan_to_read(&provider, &*store, Action::Install, None, None) {
                    Ok(plan) => uris = plan.downloads.into_iter().map(|file| file.uri).collect(),
                    Err(why) => return SourceCheck::new(FAILED).because(why.to_string()),
                }
                listed();
            }
            ask(&programs.tools_within(&info, WAIT), &uris)
        });
        Ok((key, check))
    }

    // typed-boundary: free-form the request as `model_type` takes it for every model method, which reads the type from it
    fn model_check(
        &self,
        params: &Value,
        model: &str,
        files: &Files,
    ) -> Result<(String, Check), Failed> {
        let held = self.model_type(params)?;
        let (rows, from) = self.rows_with_catalogs(held, false, files)?;
        let row = rows
            .models
            .iter()
            .find(|row| row.id == model)
            .ok_or_else(|| {
                (
                    NOT_FOUND,
                    format!("{} lists no model {model}", held.info.title),
                )
            })?;
        let uris: Vec<String> = row.files.iter().map(|file| file.uri.clone()).collect();
        let extra = from.endpoints.get(model).cloned().unwrap_or_default();
        let info = self
            .type_store(&held.type_id)
            .filter(|_| self.speech_store(&held.type_id).is_some())
            .and_then(|(_, store)| store.describe().ok());
        let mut endpoints = info.map_or_else(|| held.info.endpoints.clone(), |info| info.endpoints);
        endpoints.extend(extra);
        let tools = self.programs.tools_for(&endpoints, WAIT);
        Ok((
            format!("{}/{model}", held.type_id),
            Box::new(move |_| ask(&tools, &uris)),
        ))
    }
}

type Check = Box<dyn FnOnce(&dyn Fn()) -> SourceCheck + Send>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_host_and_port_of_a_place_are_said() {
        assert_eq!(
            place_of("https://ana:pw@example.test:8443/a/b?token=1"),
            Some("example.test:8443".to_owned())
        );
        assert_eq!(place_of("not an address"), None);
    }

    #[test]
    fn a_check_that_says_nothing_in_time_is_no_answer() {
        let (_hold, held) = mpsc::channel::<()>();
        let answer = within(move |_| {
            let _ = held.recv();
            SourceCheck::new(REACHED)
        });
        assert_eq!(answer.state, NO_ANSWER);
        assert!(answer.seconds >= Some(WAIT.as_secs()));
    }

    #[test]
    fn a_slow_list_leaves_the_files_their_own_wait() {
        let most = WAIT * 7 / 10;
        let answer = within(move |listed| {
            std::thread::sleep(most);
            listed();
            std::thread::sleep(most);
            SourceCheck::new(REACHED)
        });
        assert_eq!(answer.state, REACHED);
    }
}
