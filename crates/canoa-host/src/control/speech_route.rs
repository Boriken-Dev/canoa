//! A speech provider that is given an account's key, whose calls leave by that account's network route.
//!
//! A provider reaches the network through [`Network::current`](canoa::network::Network::current) and never names a route. The host
//! runs each of its calls on the account's way, as `accounts/routed.rs` does for an account provider: what it sends leaves by the
//! route the person attached to the account, and by the host's when it has none. A route that does not open refuses the call with
//! the route's words, and nothing is sent by another way. A recording and an utterance keep the way they were started on.

use std::sync::Arc;

use canoa::content::ContentHost;
use canoa::reach::HostReach;
use canoa::speech::output::{
    OutputInfo, SayRequest, SpeechOutput, SpeechUtterance, VoiceList, VoiceQuery,
};
use canoa::speech::{
    AudioFormat, Heard, OpenRequest, SpeechInfo, SpeechProvider, SpeechSession, Transcript,
};
use coqui_acp_api::ProcessSpawner;
use coqui_acp_api::guatiao::library::{Object, ProviderError};

use crate::network::routes::{Way, account_way};

/// `inner`, run on the route of the account `account` (its id); `inner` itself for a provider given no account's key.
pub(super) fn recognizer(
    inner: Arc<dyn SpeechProvider>,
    account: Option<String>,
) -> Arc<dyn SpeechProvider> {
    match account {
        Some(account) => Arc::new(Recognizer { inner, account }),
        None => inner,
    }
}

/// As [`recognizer`], for a voice.
pub(super) fn voice(
    inner: Arc<dyn SpeechOutput>,
    account: Option<String>,
) -> Arc<dyn SpeechOutput> {
    match account {
        Some(account) => Arc::new(Voice { inner, account }),
        None => inner,
    }
}

/// The way of an account's work, looked up once and kept for what that work starts.
struct On {
    way: Way,
    account: String,
}

impl On {
    fn account(id: &str) -> Result<Self, ProviderError> {
        let way =
            account_way(id).map_err(|failure| canoa::status::unavailable(failure.to_string()))?;
        Ok(Self {
            way,
            account: id.to_owned(),
        })
    }

    fn run<T>(&self, call: impl FnOnce() -> T) -> T {
        self.way.run(&self.account, call)
    }

    fn reach(&self) -> crate::reach::Reach {
        crate::reach::account(&self.account)
    }
}

struct Recognizer {
    inner: Arc<dyn SpeechProvider>,
    account: String,
}

impl SpeechProvider for Recognizer {
    fn describe(&self) -> Result<SpeechInfo, ProviderError> {
        self.inner.describe()
    }

    fn open(
        &self,
        request: OpenRequest,
        spawner: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<Object<dyn SpeechSession>, ProviderError> {
        let on = On::account(&self.account)?;
        let inner = on.run(|| {
            self.inner
                .open(request, on.way.spawner(spawner), &on.reach())
        })?;
        Ok(Recording { inner, on }.into_object())
    }
}

struct Recording {
    inner: Object<dyn SpeechSession>,
    on: On,
}

impl SpeechSession for Recording {
    fn push(&self, audio: &[u8]) -> Result<Heard, ProviderError> {
        self.on.run(|| self.inner.push(audio))
    }

    fn finish(&self) -> Result<Transcript, ProviderError> {
        self.on.run(|| self.inner.finish())
    }

    fn cancel(&self) -> Result<(), ProviderError> {
        self.on.run(|| self.inner.cancel())
    }
}

struct Voice {
    inner: Arc<dyn SpeechOutput>,
    account: String,
}

impl SpeechOutput for Voice {
    fn describe(&self) -> Result<OutputInfo, ProviderError> {
        self.inner.describe()
    }

    fn voices(
        &self,
        query: VoiceQuery,
        spawner: Object<dyn ProcessSpawner>,
        content: Object<dyn ContentHost>,
        _reach: &dyn HostReach,
    ) -> Result<VoiceList, ProviderError> {
        let on = On::account(&self.account)?;
        on.run(|| {
            self.inner
                .voices(query, on.way.spawner(spawner), content, &on.reach())
        })
    }

    fn say(
        &self,
        request: SayRequest,
        spawner: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<Object<dyn SpeechUtterance>, ProviderError> {
        let on = On::account(&self.account)?;
        let inner = on.run(|| {
            self.inner
                .say(request, on.way.spawner(spawner), &on.reach())
        })?;
        Ok(Utterance { inner, on }.into_object())
    }
}

struct Utterance {
    inner: Object<dyn SpeechUtterance>,
    on: On,
}

impl SpeechUtterance for Utterance {
    fn format(&self) -> Result<AudioFormat, ProviderError> {
        self.on.run(|| self.inner.format())
    }

    fn read(&self, dst: &mut [u8], timeout_ms: u64) -> Result<i64, ProviderError> {
        self.on.run(|| self.inner.read(dst, timeout_ms))
    }

    fn stop(&self) -> Result<(), ProviderError> {
        self.on.run(|| self.inner.stop())
    }
}
