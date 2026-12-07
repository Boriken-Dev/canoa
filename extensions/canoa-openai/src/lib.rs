//! OpenAI speech and SDK services for Canoa.
//!
//! [`library`] is what a Canoa host loads: an `account_speech` provider that says which accounts those are (a kind that provides the
//! OpenAI API at OpenAI's own address), where a recording is posted and which credential holds the key. The host names none of it.
//!
//! No model or voice is written here: the host lists the models from `GET /v1/models` with the account's key, and the voices and
//! the models' end dates are read from OpenAI's API description, which OpenAI changes on its own schedule.
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::collections::BTreeMap;

pub mod description;
/// What OpenAI answered, as this crate's tests read it, for a host's tests to serve on loopback.
#[cfg(feature = "testing")]
pub mod testing {
    /// `GET /v1/models` for a key that can use two models that transcribe.
    pub const MODELS: &str = include_str!("../tests/fixtures/models.json");
    /// OpenAI's API description, trimmed.
    pub const OPENAPI: &str = include_str!("../tests/fixtures/openapi.json");
}
mod sdk;
mod voices;

pub use coqui_acp_openai::{ADDRESS, CREDENTIAL, KIND};
pub use sdk::{OpenAiSdk, rule};

pub use voices::{OpenAiVoiceSettings, OpenAiVoices, SPEECH, SPEECH_PROVIDER, STYLES};

use canoa::content::ContentHost;
use canoa::reach::HostReach;
use canoa::speech::account::{
    AccountSpeech, AccountSpeechInfo, AccountSpeechModel, AccountSpeechService,
};
use canoa::speech::output::account::{
    AccountSpeechOutput, AccountSpeechOutputInfo, AccountSpeechOutputService,
};
use coqui_acp_api::guatiao::Provider;
use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_api::standard;

/// The name this crate's library is registered under.
pub const LIBRARY: &str = "canoa-openai";

/// The id of the service, which an offer made of an account is named after (`openai:NAME`).
pub const SERVICE: &str = "openai";

/// Where a recording is posted.
pub const TRANSCRIPTIONS: &str = "https://api.openai.com/v1/audio/transcriptions";

/// OpenAI's speech-to-text, for the accounts that hold an API key.
#[derive(Default, Debug, Clone, Copy, Provider)]
#[provider(AccountSpeech, id = "openai_speech", crate = ::coqui_acp_api::guatiao)]
pub struct OpenAiSpeech;

impl AccountSpeech for OpenAiSpeech {
    fn describe(&self) -> Result<AccountSpeechInfo, ProviderError> {
        let mut service = AccountSpeechService::new(
            SERVICE,
            "OpenAI",
            standard::OPENAI_API,
            ADDRESS,
            TRANSCRIPTIONS,
            CREDENTIAL,
        );
        service.summary = "Speech to text by OpenAI's service.".to_owned();
        service.location = "The audio goes over the internet to api.openai.com, and OpenAI's terms say what it does with it.".to_owned();
        service.endpoints = vec![description::REPOSITORY.to_owned()];
        Ok(AccountSpeechInfo::new(vec![service]))
    }

    fn models(
        &self,
        service: String,
        listed: Vec<String>,
        content: Object<dyn ContentHost>,
        _reach: &dyn HostReach,
    ) -> Result<Vec<AccountSpeechModel>, ProviderError> {
        if service != SERVICE {
            return Err(canoa::status::unsupported(format!(
                "this library has no service {service}"
            )));
        }
        // The description names the models the call takes and when each ends. A description out of reach costs the end dates and
        // the models it alone names, not the list: the key's own listing is what says which models it can use.
        let transcription = content
            .open_json(description::DESCRIPTION, description::MOST)
            .map_err(|error| error.to_string())
            .and_then(|document| description::read_transcription(&document));
        let (named, shutdowns) = match transcription {
            Ok(read) => (read.models, read.shutdowns),
            Err(_) => (Vec::new(), BTreeMap::new()),
        };
        let mut models: Vec<AccountSpeechModel> = Vec::new();
        for id in listed {
            let takes = named.contains(&id) || sdk::transcribes(&id);
            if takes && !models.iter().any(|model| model.id == id) {
                let label = shutdowns
                    .get(&id)
                    .map_or_else(|| id.clone(), |date| format!("{id} (ends {date})"));
                models.push(AccountSpeechModel::new(id, label));
            }
        }
        // The ones OpenAI says are ending go last, so the first is one that stays.
        models.sort_by_key(|model| shutdowns.contains_key(&model.id));
        if models.is_empty() {
            return Err(canoa::status::unavailable(
                "the account's key lists no model that transcribes",
            ));
        }
        Ok(models)
    }
}

/// OpenAI's text-to-speech description, for the accounts that hold an API key.
#[derive(Default, Debug, Clone, Copy, Provider)]
#[provider(AccountSpeechOutput, id = "openai_speech_output", crate = ::coqui_acp_api::guatiao)]
pub struct OpenAiSpeechOutput;

impl AccountSpeechOutput for OpenAiSpeechOutput {
    fn describe(&self) -> Result<AccountSpeechOutputInfo, ProviderError> {
        let mut service = AccountSpeechOutputService::new(
            SERVICE,
            "OpenAI",
            standard::OPENAI_API,
            ADDRESS,
            SPEECH,
            CREDENTIAL,
            SPEECH_PROVIDER,
        );
        service.summary = "Text to speech by OpenAI's voices.".to_owned();
        service.location = "The text goes over the internet to api.openai.com with your key, and OpenAI's terms say what it does with it.".to_owned();
        Ok(AccountSpeechOutputInfo::new(vec![service]))
    }
}

// What this crate offers as a library the host links: handed to `Registry::register_local`, the same way a loaded library is read.
coqui_acp_api::guatiao::local_providers!(
    id = "canoa-openai",
    version = env!("CARGO_PKG_VERSION"),
    providers = [OpenAiSpeech, OpenAiVoices, OpenAiSpeechOutput, OpenAiSdk]
);

mod texts;

pub use texts::SPANISH;

#[cfg(test)]
mod tests {
    use coqui_acp_api::guatiao::library::Registry;

    use super::*;

    #[test]
    fn the_description_is_one_service_a_host_can_offer_that_lists_no_model_of_its_own() {
        let info = OpenAiSpeech.describe().expect("described");
        assert_eq!(info.problem(), None);
        let [service] = info.services.as_slice() else {
            panic!("one service: {info:?}");
        };
        assert_eq!(service.id, SERVICE);
        assert_eq!(service.standard, "openai-api");
        assert_eq!(service.address, ADDRESS);
        assert_eq!(service.url, TRANSCRIPTIONS);
        assert_eq!(service.credential, "api_key");
        assert!(
            service.models.is_empty(),
            "the models are the key's to list"
        );
        assert_eq!(service.endpoints, [description::REPOSITORY]);
    }

    #[test]
    fn the_library_offers_the_provider() {
        let mut registry = Registry::new("canoa", env!("CARGO_PKG_VERSION"));
        let loading = registry
            .register_local(LIBRARY, library)
            .expect("registers");
        assert!(loading.loaded().is_some(), "accepted");
        assert!(
            registry
                .offer::<dyn AccountSpeech>("openai_speech")
                .is_some()
        );
        assert!(
            registry
                .offer::<dyn canoa::speech::output::SpeechOutput>(SPEECH_PROVIDER)
                .is_some()
        );
        assert!(
            registry
                .offer::<dyn AccountSpeechOutput>("openai_speech_output")
                .is_some()
        );
        let output = OpenAiSpeechOutput.describe().expect("described");
        assert_eq!(output.problem(), None);
        assert_eq!(output.services[0].id, SERVICE);
        assert_eq!(output.services[0].provider, SPEECH_PROVIDER);
    }

    use std::sync::Mutex;

    use canoa::content::{Listing, NoContent, Resolved, Stat};
    use coqui_acp_api::guatiao::{Bytes, Status};

    /// The host with OpenAI's description recorded, or with nothing reachable.
    struct Recorded(Result<&'static str, &'static str>, Mutex<Vec<String>>);

    impl ContentHost for Recorded {
        fn stat(&self, uri: &str) -> Result<Stat, ProviderError> {
            NoContent.stat(uri)
        }
        fn list(&self, uri: &str, max: u32) -> Result<Listing, ProviderError> {
            NoContent.list(uri, max)
        }
        fn open_text(&self, uri: &str, _max: u64) -> Result<String, ProviderError> {
            self.1.lock().expect("lock").push(uri.to_owned());
            match self.0 {
                Ok(text) => Ok(text.to_owned()),
                Err(why) => Err(ProviderError::new(Status::GUATIAO_ERR_INTERNAL, why)),
            }
        }
        fn open_json(&self, uri: &str, max: u64) -> Result<String, ProviderError> {
            self.open_text(uri, max)
        }
        fn open_bytes(&self, uri: &str, max: u64) -> Result<Bytes, ProviderError> {
            NoContent.open_bytes(uri, max)
        }
        fn resolve(&self, uri: &str) -> Result<Resolved, ProviderError> {
            NoContent.resolve(uri)
        }
        fn child(&self, base: &str, name: &str) -> Result<String, ProviderError> {
            NoContent.child(base, name)
        }
    }

    fn listed(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| (*id).to_owned()).collect()
    }

    fn models_of(
        listed: Vec<String>,
        description: Result<&'static str, &'static str>,
    ) -> Result<Vec<(String, String)>, ProviderError> {
        OpenAiSpeech
            .models(
                SERVICE.to_owned(),
                listed,
                Recorded(description, Mutex::default()).into_object(),
                &canoa::reach::NoReach,
            )
            .map(|models| {
                models
                    .into_iter()
                    .map(|model| (model.id, model.label))
                    .collect()
            })
    }

    #[test]
    fn a_key_that_lists_two_transcription_models_is_offered_those_two() {
        let models = models_of(
            listed(&[
                "gpt-5-mini",
                "gpt-4o-transcribe",
                "tts-1",
                "text-embedding-3-small",
                "gpt-transcribe",
            ]),
            Ok(description::tests::RECORDED),
        )
        .expect("listed");
        let ids: Vec<&str> = models.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(ids, ["gpt-transcribe", "gpt-4o-transcribe"]);
    }

    #[test]
    fn a_models_end_date_from_the_description_shows_in_its_label_and_the_ones_that_stay_come_first()
    {
        let models = models_of(
            listed(&["whisper-1", "gpt-4o-mini-transcribe", "gpt-transcribe"]),
            Ok(description::tests::RECORDED),
        )
        .expect("listed");
        assert_eq!(
            models,
            [
                ("gpt-transcribe".to_owned(), "gpt-transcribe".to_owned()),
                (
                    "whisper-1".to_owned(),
                    "whisper-1 (ends 2027-02-26)".to_owned()
                ),
                (
                    "gpt-4o-mini-transcribe".to_owned(),
                    "gpt-4o-mini-transcribe (ends 2027-02-26)".to_owned()
                ),
            ]
        );
    }

    #[test]
    fn a_description_out_of_reach_costs_the_dates_and_not_the_models_the_key_lists() {
        let models = models_of(
            listed(&["whisper-1", "gpt-4o", "gpt-new-transcribe"]),
            Err("the network is down"),
        )
        .expect("listed");
        let ids: Vec<&str> = models.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(ids, ["whisper-1", "gpt-new-transcribe"]);
        assert!(models.iter().all(|(id, label)| id == label));
    }

    #[test]
    fn a_key_that_lists_no_transcription_model_says_so_and_another_service_is_not_this_ones() {
        let why = models_of(
            listed(&["gpt-4o", "tts-1"]),
            Ok(description::tests::RECORDED),
        )
        .expect_err("none");
        assert!(
            why.to_string().contains("no model that transcribes"),
            "{why}"
        );
        let other = OpenAiSpeech
            .models(
                "acme".to_owned(),
                listed(&["whisper-1"]),
                Recorded(Ok("{}"), Mutex::default()).into_object(),
                &canoa::reach::NoReach,
            )
            .expect_err("not ours");
        assert_eq!(other.status, Status::GUATIAO_ERR_UNSUPPORTED);
    }
}
