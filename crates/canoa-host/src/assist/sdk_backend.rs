//! The backend made of an `sdk_provider`: one for each of the person's accounts a provider serves (`openai:work`), and one for each
//! server the person offers by address (`[sdk.NAME]`).
//!
//! The host holds none of a vendor's address, models or request shapes: the provider's description says which accounts it serves and
//! how the key is applied, and the account's own model API address is where the calls go. The key is read from the account store (or
//! from the variable a table names) when a request is made, put on the request by [`HostHttp`] and never given to the provider.

use alloc::sync::Arc;
use canoa::brand::CONFIG_FILE;
use core::time::Duration;
use std::collections::BTreeSet;
use std::path::PathBuf;

use batey_net::network::Network;
use canoa::sdk::{LentHttp as _, OpenRequest, SIGNED_OUT_PREFIX, SdkInfo, SdkProvider, Server};
use coqui_acp_api::guatiao::library::Registry;
use coqui_acp_api::{AccountKindInfo, EndpointSlot, MODEL_API, ModelListing};

use super::http::HostHttp;
use super::{Answer, AudioFlow, Backend, Call, Failure, Operation};
use crate::accounts::matching::Catalogs;
use crate::config::{AccountConfig, Config, Layers, SdkTable};

/// Where a request's key comes from.
#[derive(Clone)]
enum KeySource {
    /// The server asks for none.
    None,
    /// The variable a table names.
    Env(String),
    /// A credential of an account the host keeps.
    Account {
        layers: Layers,
        home: PathBuf,
        /// The account's name when the offer was made, which may be another's by now.
        name: String,
        /// Its id, which its settings, its route and its credentials go by.
        id: String,
        /// Its kind, which says where its service is.
        kind: Box<AccountKindInfo>,
        credential: String,
    },
}

/// Which provider answers.
#[derive(Clone)]
enum Source {
    /// The one the host carries.
    Server,
    /// One a loaded library offers.
    Library(Arc<Registry>, String),
}

/// One offer: a provider over an address, with a key.
pub(super) struct SdkBackend {
    id: String,
    title: String,
    location: String,
    info: SdkInfo,
    source: Source,
    address: String,
    key: KeySource,
    settings: String,
    /// What the offer does: the provider's operations, narrowed by what the person said the server does.
    can: BTreeSet<String>,
}

impl core::fmt::Debug for SdkBackend {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter
            .debug_struct("SdkBackend")
            .field("id", &self.id)
            .field("address", &self.address)
            .finish_non_exhaustive()
    }
}

impl SdkBackend {
    fn with_provider<T>(&self, f: impl FnOnce(&dyn SdkProvider) -> T) -> Result<T, Failure> {
        match &self.source {
            Source::Server => Ok(f(&Server)),
            Source::Library(registry, id) => {
                let offer = registry
                    .offers::<dyn SdkProvider>()
                    .find(|offer| offer.id() == id)
                    .ok_or_else(|| {
                        Failure::new(format!("the provider {id} is no longer loaded"))
                    })?;
                let instance = offer
                    .default_instance()
                    .ok_or_else(|| Failure::new(format!("the provider {id} cannot be built")))?;
                Ok(f(instance))
            }
        }
    }

    /// The key a call carries, the network it leaves by and the reach the provider is lent: for an account all three are of the
    /// account that has the offer's id now, at the address the offer was made for, or the call is refused.
    fn goes_by(
        &self,
        network: &Arc<Network>,
    ) -> Result<(Option<String>, Arc<Network>, crate::reach::Reach), Failure> {
        let hosts = |key| Ok((key, Arc::clone(network), crate::reach::host()));
        match &self.key {
            KeySource::None => hosts(None),
            KeySource::Env(name) => match std::env::var(name) {
                Ok(key) if !key.is_empty() => hosts(Some(key)),
                _ => Err(Failure::new(format!("the variable {name} is not set"))),
            },
            KeySource::Account {
                layers,
                home,
                name,
                id,
                kind,
                credential,
            } => {
                let config = Config::load_layers(layers)
                    .map_err(|error| Failure::new(format!("{CONFIG_FILE}: {error}")))?;
                let (name, account) = config
                    .accounts
                    .iter()
                    .find(|(_, account)| account.id == *id)
                    .ok_or_else(|| Failure {
                        why: format!("the account {name} is gone: add it again"),
                        signed_out: true,
                    })?;
                if account.kind != kind.id
                    || address_of(kind, account).as_deref() != Some(self.address.as_str())
                {
                    return Err(Failure::new(format!(
                        "the account {name} has moved to another address since it was offered: try again"
                    )));
                }
                let key = crate::control::speech_accounts::read_credential(
                    &config, home, name, credential,
                )
                .map_err(|why| Failure {
                    why,
                    signed_out: true,
                })?;
                crate::network::routes::on_account(id, |way| {
                    (
                        Some(key),
                        Arc::clone(way.network().unwrap_or(network)),
                        crate::reach::account(id),
                    )
                })
                .map_err(|why| Failure::new(why.to_string()))
            }
        }
    }

    fn open(
        &self,
        network: &Arc<Network>,
        timeout: Duration,
    ) -> Result<coqui_acp_api::guatiao::library::Object<dyn canoa::sdk::Sdk>, Failure> {
        let (key, network, reach) = self.goes_by(network)?;
        let http = HostHttp::new(&self.address, self.info.auth.clone(), key, network, timeout);
        let request = OpenRequest::new(&self.address, &self.settings);
        self.with_provider(|provider| provider.open(request, http.into_object(), &reach))?
            .map_err(failure)
    }
}

/// The sound an `sdk_provider` makes as it goes, with the client it came from kept open until the sound ends.
struct SdkFlow {
    stream: coqui_acp_api::guatiao::library::Object<dyn canoa::sdk::AudioStream>,
    _sdk: coqui_acp_api::guatiao::library::Object<dyn canoa::sdk::Sdk>,
}

impl AudioFlow for SdkFlow {
    fn next(&mut self) -> Result<Option<canoa::sdk::Audio>, String> {
        self.stream
            .next()
            .map(|chunk| chunk.audio)
            .map_err(|error| error.to_string())
    }

    fn stop(&mut self) {
        let _ = self.stream.stop();
    }
}

fn failure(error: coqui_acp_api::guatiao::library::ProviderError) -> Failure {
    let why = error.to_string();
    Failure {
        signed_out: why.contains(SIGNED_OUT_PREFIX),
        why,
    }
}

impl Backend for SdkBackend {
    fn id(&self) -> &str {
        &self.id
    }

    fn title(&self) -> &str {
        &self.title
    }

    fn location(&self) -> &str {
        &self.location
    }

    fn kind(&self) -> &'static str {
        match self.key {
            KeySource::Account { .. } => "account",
            _ => "server",
        }
    }

    fn address(&self) -> Option<&str> {
        Some(&self.address)
    }

    fn serves(&self, operation: Operation) -> bool {
        self.can.contains(operation.capability())
    }

    fn streams(&self, operation: Operation) -> bool {
        operation == Operation::Speak
            && self.can.contains(canoa::sdk::capability::TEXT_TO_SPEECH)
            && self
                .info
                .capabilities
                .iter()
                .any(|each| each.id == canoa::sdk::capability::TEXT_TO_SPEECH && each.stream)
    }

    fn speak_stream(
        &self,
        network: &Arc<Network>,
        request: canoa::sdk::SpeakRequest,
        timeout: Duration,
    ) -> Result<Box<dyn AudioFlow>, Failure> {
        let sdk = self.open(network, timeout)?;
        let stream = sdk.speak_stream(request).map_err(failure)?;
        Ok(Box::new(SdkFlow { stream, _sdk: sdk }))
    }

    fn serve(
        &self,
        network: &Arc<Network>,
        call: Call,
        timeout: Duration,
    ) -> Result<Answer, Failure> {
        let sdk = self.open(network, timeout)?;
        match call {
            Call::Complete(request) => sdk.chat(request).map(Answer::Complete),
            Call::Embed(request) => sdk.embed(request).map(Answer::Embed),
            Call::Rerank(request) => sdk.rerank(request).map(Answer::Rerank),
            Call::Transcribe(request) => sdk.transcribe(request).map(Answer::Transcribe),
            Call::Speak(request) => sdk.speak(request).map(Answer::Speak),
        }
        .map_err(failure)
    }

    fn models(&self, network: &Arc<Network>) -> Result<ModelListing, Failure> {
        self.open(network, Duration::from_secs(30))?
            .models()
            .map_err(failure)
    }
}

/// The slot of `kind` that says where its model API is called.
fn model_api(kind: &AccountKindInfo) -> Option<&EndpointSlot> {
    kind.endpoints.iter().find(|slot| slot.purpose == MODEL_API)
}

/// Where `account`'s model API is called: the setting the kind's slot names, else the slot's default.
fn address_of(kind: &AccountKindInfo, account: &AccountConfig) -> Option<String> {
    let slot = model_api(kind)?;
    slot.key
        .as_deref()
        .and_then(|key| account.settings.as_ref()?.text(key))
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .or(slot.default.as_deref())
        .map(|address| address.trim_end_matches('/').to_owned())
}

fn same(one: &str, other: &str) -> bool {
    one.trim().trim_end_matches('/') == other.trim().trim_end_matches('/')
}

/// The providers the libraries describe.
fn providers(registries: &[Arc<Registry>]) -> Vec<(SdkInfo, Source)> {
    let mut found: Vec<(SdkInfo, Source)> = vec![];
    if let Ok(info) = Server.describe() {
        found.push((info, Source::Server));
    }
    for registry in registries {
        for offer in registry.offers::<dyn SdkProvider>() {
            let id = offer.id().to_owned();
            let Some(instance) = offer.default_instance() else {
                tracing::warn!(provider = id.as_str(), "its sdk provider cannot be built");
                continue;
            };
            let Ok(info) = instance.describe() else {
                tracing::warn!(
                    provider = id.as_str(),
                    "its sdk provider cannot be described"
                );
                continue;
            };
            if let Some(problem) = info.problem() {
                tracing::warn!(
                    provider = id.as_str(),
                    "its sdk provider is not offered: {problem}"
                );
                continue;
            }
            if found.iter().any(|(each, _)| each.id == info.id) {
                tracing::warn!(
                    provider = id.as_str(),
                    "the sdk provider {} is already offered",
                    info.id
                );
                continue;
            }
            found.push((info, Source::Library(Arc::clone(registry), id)));
        }
    }
    found
}

/// Every backend the person's accounts and `[sdk.NAME]` tables make, with the providers `registries` carry. `layers` and `home` say
/// where the accounts' keys are read from; with none, no account is offered.
pub(crate) fn backends_of(
    config: &Config,
    registries: &[Arc<Registry>],
    accounts: Option<(&Layers, &std::path::Path)>,
) -> Vec<Arc<dyn Backend>> {
    let providers = providers(registries);
    let mut made: Vec<Arc<dyn Backend>> = Vec::new();
    if let Some((layers, home)) = accounts {
        let kinds = Catalogs::new(config);
        for (name, account) in &config.accounts {
            let beside = kinds.kinds_beside(&account.kind);
            let Some(kind) = beside.iter().find(|kind| kind.id == account.kind) else {
                continue;
            };
            for (info, source) in &providers {
                if !info
                    .standards
                    .iter()
                    .any(|standard| kind.provides.contains(standard))
                {
                    continue;
                }
                let Some(address) = address_of(kind, account) else {
                    continue;
                };
                if info
                    .address
                    .as_deref()
                    .is_some_and(|pinned| !same(pinned, &address))
                {
                    tracing::info!(
                        "the account {name} is not offered to {}: its key is for {address}, which the provider is not measured at",
                        info.id
                    );
                    continue;
                }
                made.push(Arc::new(SdkBackend {
                    id: format!("{}:{name}", info.id),
                    title: format!("{}, account {name}", info.title),
                    location: info.location.clone(),
                    can: info
                        .capabilities
                        .iter()
                        .map(|each| each.id.clone())
                        .collect(),
                    info: info.clone(),
                    source: source.clone(),
                    address,
                    key: KeySource::Account {
                        layers: layers.clone(),
                        home: home.to_path_buf(),
                        name: name.clone(),
                        id: account.id.clone(),
                        kind: Box::new(kind.clone()),
                        credential: info.credential.clone(),
                    },
                    settings: "{}".to_owned(),
                }));
            }
        }
    }
    for (name, table) in &config.assist.sdk {
        match table_backend(name, table, &providers) {
            Ok(backend) => made.push(Arc::new(backend)),
            Err(why) => tracing::warn!("[sdk.{name}] is not offered: {why}"),
        }
    }
    made
}

/// The capabilities that need the person's word for a server at an address.
const VOICE: [&str; 2] = [
    canoa::sdk::capability::SPEECH_TO_TEXT,
    canoa::sdk::capability::TEXT_TO_SPEECH,
];

fn table_backend(
    name: &str,
    table: &SdkTable,
    providers: &[(SdkInfo, Source)],
) -> Result<SdkBackend, String> {
    let (info, source) = providers
        .iter()
        .find(|(info, _)| info.id == table.provider)
        .ok_or_else(|| format!("no provider {} is loaded", table.provider))?;
    if !info.standards.is_empty() {
        return Err(format!(
            "{} serves the accounts of a standard, not an address",
            info.id
        ));
    }
    let address = table
        .address
        .clone()
        .ok_or_else(|| "it names no address".to_owned())?;
    let declared: Option<BTreeSet<String>> = table
        .settings
        .get("capabilities")
        .and_then(serde_json::Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|each| each.as_str().map(str::to_owned))
                .collect()
        });
    let mut can: BTreeSet<String> = info
        .capabilities
        .iter()
        .map(|each| each.id.clone())
        .collect();
    match &declared {
        Some(declared) => can.retain(|each| declared.contains(each)),
        // A server the person did not describe is taken for a text server: the audio endpoints are offered only when named.
        None if info.id == canoa::sdk::SERVER_ID => {
            can.retain(|each| !VOICE.contains(&each.as_str()))
        }
        None => {}
    }
    Ok(SdkBackend {
        id: name.to_owned(),
        title: format!("{} at {address}", info.title),
        location: info.location.clone(),
        info: info.clone(),
        source: source.clone(),
        address,
        key: table
            .key_env
            .clone()
            .map_or(KeySource::None, KeySource::Env),
        settings: table.settings.to_string(),
        can,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assist::Assist;
    use crate::assist::tests_support::registries;

    /// The carried libraries describe an OpenAI provider for the accounts of `openai-api`, and none of it is the host's.
    #[test]
    fn the_carried_openai_provider_is_described_for_the_accounts_of_its_standard() {
        let found = providers(&registries());
        let (info, _) = found
            .iter()
            .find(|(info, _)| info.id == "openai")
            .expect("openai");
        assert_eq!(info.standards, ["openai-api"]);
        assert!(info.can("chat") && info.can("embed") && !info.can("rerank"));
        assert!(found.iter().any(|(info, _)| info.id == "server"));
    }

    #[test]
    fn a_table_names_a_server_and_narrows_what_it_does_to_what_the_person_said() {
        let config = crate::Config::from_str_in(
            "[sdk.local]\nprovider = \"server\"\naddress = \"http://127.0.0.1:60570\"\nkey_env = \"LOCAL_KEY\"\ncapabilities = [\"embed\"]\n\
             [sdk.nowhere]\nprovider = \"no-such-provider\"\naddress = \"http://127.0.0.1:1\"\n\
             [sdk.bare]\nprovider = \"server\"\n\
             [sdk.account]\nprovider = \"openai\"\naddress = \"http://127.0.0.1:2\"\n",
            std::path::Path::new("."),
        )
        .expect("a configuration");
        let backends = backends_of(&config, &registries(), None);
        let ids: Vec<&str> = backends.iter().map(|each| each.id()).collect();
        assert_eq!(
            ids,
            ["local"],
            "a table with no provider, no address or an account's provider is not offered"
        );
        assert!(backends[0].serves(Operation::Embed));
        assert!(!backends[0].serves(Operation::Complete));
        assert!(!backends[0].serves(Operation::Rerank));
        let service = Assist::new(
            backends,
            indexmap::IndexMap::new(),
            core::time::Duration::from_secs(1),
        );
        assert_eq!(
            service.first(Operation::Embed, "default").as_deref(),
            Some("local")
        );
    }

    /// A loopback server that answers the two audio endpoints; returns its address.
    fn audio_server() -> String {
        use std::io::{BufRead, BufReader, Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let address = format!("http://{}/v1", listener.local_addr().expect("an address"));
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let mut reader = BufReader::new(stream.try_clone().expect("a clone"));
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 {
                    continue;
                }
                let mut length = 0;
                loop {
                    let mut header = String::new();
                    reader.read_line(&mut header).expect("a header");
                    let header = header.trim_end().to_ascii_lowercase();
                    if header.is_empty() {
                        break;
                    }
                    if let Some(value) = header.strip_prefix("content-length: ") {
                        length = value.parse().expect("a length");
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).expect("the body");
                let (kind, payload): (&str, Vec<u8>) =
                    if line.starts_with("POST /v1/audio/transcriptions ") {
                        (
                            "application/json",
                            br#"{"text":"from the server"}"#.to_vec(),
                        )
                    } else if line.starts_with("POST /v1/audio/speech ") {
                        ("audio/pcm", vec![1, 2, 3, 4])
                    } else {
                        ("application/json", b"{}".to_vec())
                    };
                let head = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: {kind}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                    payload.len()
                );
                stream.write_all(head.as_bytes()).expect("a head");
                stream.write_all(&payload).expect("a body");
            }
        });
        address
    }

    /// A table that names the audio capabilities offers `transcribe` and `speak` and reaches the server's audio endpoints; one that
    /// says nothing of audio, or names only text, does not.
    #[test]
    fn a_table_that_says_the_server_has_audio_transcribes_and_speaks() {
        let address = audio_server();
        let config = crate::Config::from_str_in(
            &format!(
                "[sdk.voice]\nprovider = \"server\"\naddress = \"{address}\"\ncapabilities = [\"speech_to_text\", \"text_to_speech\"]\n\
                 [sdk.text]\nprovider = \"server\"\naddress = \"{address}\"\ncapabilities = [\"chat\"]\n\
                 [sdk.plain]\nprovider = \"server\"\naddress = \"{address}\"\n"
            ),
            std::path::Path::new("."),
        )
        .expect("a configuration");
        let backends = backends_of(&config, &registries(), None);
        let find = |id: &str| backends.iter().find(|each| each.id() == id).expect(id);
        assert!(find("voice").serves(Operation::Transcribe));
        assert!(find("voice").serves(Operation::Speak));
        assert!(!find("voice").serves(Operation::Complete));
        for id in ["text", "plain"] {
            assert!(!find(id).serves(Operation::Transcribe), "{id}");
            assert!(!find(id).serves(Operation::Speak), "{id}");
        }
        assert!(find("plain").serves(Operation::Complete));
        let network = canoa::network::current();
        let mut hear =
            canoa::sdk::TranscribeRequest::new(canoa::sdk::Audio::pcm(16_000, vec![0; 8]));
        hear.model = Some("whisper-1".to_owned());
        let answer = find("voice")
            .serve(&network, Call::Transcribe(hear), Duration::from_secs(10))
            .expect("heard");
        assert!(matches!(answer, Answer::Transcribe(reply) if reply.text == "from the server"));
        let mut say = canoa::sdk::SpeakRequest::new("hello");
        say.model = Some("tts-1".to_owned());
        let answer = find("voice")
            .serve(&network, Call::Speak(say), Duration::from_secs(10))
            .expect("spoken");
        assert!(matches!(answer, Answer::Speak(reply) if reply.audio.data.0 == [1, 2, 3, 4]));
    }

    /// A server that lists no models, and the head of each request it was sent.
    fn listing_server() -> (String, Arc<std::sync::Mutex<Vec<String>>>) {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let address = format!("http://{}/v1", listener.local_addr().expect("an address"));
        let heads = Arc::<std::sync::Mutex<Vec<String>>>::default();
        let kept = Arc::clone(&heads);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let mut reader = BufReader::new(stream.try_clone().expect("a clone"));
                let mut head = String::new();
                while !head.ends_with("\r\n\r\n") && reader.read_line(&mut head).unwrap_or(0) > 0 {}
                kept.lock().expect("a lock").push(head);
                let _ = stream.write_all(
                    b"HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 11\r\nconnection: close\r\n\r\n{\"data\":[]}",
                );
            }
        });
        (address, heads)
    }

    /// An offer made of an account outlives the account: canoa.cfg may give its name to another, with another key.
    #[test]
    fn an_offer_sends_the_key_of_its_own_account_to_its_own_address_or_nothing() {
        let (address, heads) = listing_server();
        let dir = crate::network::tests::Dir::new("sdk-account");
        let file = dir.0.join("canoa.cfg");
        let write = |name: &str, id: &str, address: &str| {
            std::fs::write(
                &file,
                format!(
                    "[secrets]\naccounts = \"file\"\n[host.accounts.{name}]\nkind = \"k\"\nid = \"{id}\"\nsettings = {{ base_url = \"{address}\" }}\n"
                ),
            )
            .expect("written");
        };
        write("work", "id-1", &address);
        let layers = Layers::only(&file);
        let config = Config::load_layers(&layers).expect("a configuration");
        let store = crate::accounts::Accounts::open(&config, &dir.0).expect("a store");
        for (id, key) in [("id-1", "first-key"), ("id-2", "second-key")] {
            let mut record = crate::accounts::Record::default();
            record.parts.insert(
                "api_key".to_owned(),
                coqui_acp_api::guatiao::Secret::new(key.to_owned()),
            );
            store.save(id, &record).expect("saved");
        }
        let (info, source) = providers(&registries())
            .into_iter()
            .find(|(info, _)| info.id == "openai")
            .expect("openai");
        let mut kind = AccountKindInfo::new("k", "A key");
        kind.endpoints = vec![EndpointSlot::new(MODEL_API).key("base_url")];
        let backend = SdkBackend {
            id: "openai:work".to_owned(),
            title: info.title.clone(),
            location: info.location.clone(),
            can: BTreeSet::new(),
            info,
            source,
            address: address.clone(),
            key: KeySource::Account {
                layers,
                home: dir.0.clone(),
                name: "work".to_owned(),
                id: "id-1".to_owned(),
                kind: Box::new(kind),
                credential: "api_key".to_owned(),
            },
            settings: "{}".to_owned(),
        };
        let network = canoa::network::current();
        let sent = || core::mem::take(&mut *heads.lock().expect("a lock"));

        backend.models(&network).expect("listed");
        // Its name is the person's to change; the account is the same.
        write("office", "id-1", &address);
        backend.models(&network).expect("listed");
        let both = sent();
        assert_eq!(both.len(), 2);
        assert!(
            both.iter().all(|head| head.contains("first-key")),
            "{both:?}"
        );

        write("work", "id-2", &address);
        let gone = backend.models(&network).expect_err("another account");
        assert!(gone.why.contains("gone"), "{}", gone.why);
        write("work", "id-1", "http://127.0.0.1:9/v1");
        let moved = backend.models(&network).expect_err("another address");
        assert!(moved.why.contains("another address"), "{}", moved.why);
        assert_eq!(sent(), Vec::<String>::new());
    }

    fn say(text: &str) -> canoa::sdk::SpeakRequest {
        let mut request = canoa::sdk::SpeakRequest::new(text);
        request.model = Some("tts-1".to_owned());
        request
    }

    /// The read-aloud of OpenAI's provider is streamed by the service that asks for it: the first sound is handed on while the server
    /// still holds the rest back.
    #[test]
    fn openais_read_aloud_streams_through_the_assist_route() {
        use crate::assist::parts_server::serve;
        let found = providers(&registries());
        let (info, source) = found
            .into_iter()
            .find(|(info, _)| info.id == "openai")
            .expect("openai");
        let server = serve(
            "200 OK",
            "audio/pcm",
            vec![vec![1, 0, 2, 0], vec![3, 0, 4, 0]],
        );
        let backend = SdkBackend {
            id: "openai:work".to_owned(),
            title: info.title.clone(),
            location: info.location.clone(),
            can: info
                .capabilities
                .iter()
                .map(|each| each.id.clone())
                .collect(),
            info,
            source,
            address: server.address.clone(),
            key: KeySource::None,
            settings: "{}".to_owned(),
        };
        assert!(backend.streams(Operation::Speak));
        let service = Assist::new(
            vec![Arc::new(backend)],
            indexmap::IndexMap::new(),
            Duration::from_secs(30),
        );
        let mut done = service
            .speak_stream(
                &canoa::network::current(),
                "default",
                &say("hello"),
                Duration::from_secs(10),
            )
            .expect("started");
        assert_eq!(done.backend, "openai:work");
        let first = done.value.next().expect("a chunk").expect("audio");
        assert_eq!((first.encoding.as_str(), first.rate), ("pcm_s16le", 24_000));
        assert_eq!(first.data.0, [1, 0, 2, 0]);
        server.go_on();
        assert_eq!(
            done.value.next().expect("a chunk").expect("audio").data.0,
            [3, 0, 4, 0]
        );
        assert!(done.value.next().expect("the end").is_none());
    }

    /// A server the person names by address speaks the same shape, so its speech streams the same way.
    #[test]
    fn a_servers_speech_streams_through_the_assist_route_when_the_person_says_it_speaks() {
        use crate::assist::parts_server::serve;
        let server = serve("200 OK", "audio/pcm", vec![vec![5, 0], vec![6, 0]]);
        let config = crate::Config::from_str_in(
            &format!(
                "[sdk.voice]\nprovider = \"server\"\naddress = \"{}\"\ncapabilities = [\"text_to_speech\"]\n",
                server.address
            ),
            std::path::Path::new("."),
        )
        .expect("a configuration");
        let service = Assist::new(
            backends_of(&config, &registries(), None),
            indexmap::IndexMap::new(),
            Duration::from_secs(30),
        );
        let mut done = service
            .speak_stream(
                &canoa::network::current(),
                "voice",
                &say("hi"),
                Duration::from_secs(10),
            )
            .expect("started");
        assert_eq!(done.backend, "voice");
        assert_eq!(
            done.value.next().expect("a chunk").expect("audio").data.0,
            [5, 0]
        );
        server.go_on();
        assert_eq!(
            done.value.next().expect("a chunk").expect("audio").data.0,
            [6, 0]
        );
        assert!(done.value.next().expect("the end").is_none());
    }

    /// One real call to OpenAI through the OpenAI provider, over the host's own HTTP, with the key from the variable.
    #[test]
    #[ignore = "needs a real OpenAI API key in CANOA_TEST_OPENAI_KEY and spends a few tokens"]
    fn a_real_openai_key_lists_models_with_their_capabilities_and_embeds() {
        let found = providers(&registries());
        let (info, source) = found
            .into_iter()
            .find(|(info, _)| info.id == "openai")
            .expect("openai");
        let backend = SdkBackend {
            id: "openai:real".to_owned(),
            title: info.title.clone(),
            location: info.location.clone(),
            can: info
                .capabilities
                .iter()
                .map(|each| each.id.clone())
                .collect(),
            info,
            source,
            address: "https://api.openai.com/v1".to_owned(),
            key: KeySource::Env("CANOA_TEST_OPENAI_KEY".to_owned()),
            settings: "{}".to_owned(),
        };
        let network = canoa::network::current();
        let models = backend.models(&network).expect("listed").models;
        let embed = canoa::sdk::models_for(&models, "embed");
        assert!(!embed.offered.is_empty(), "{models:?}");
        let answer = backend
            .serve(
                &network,
                Call::Embed(canoa::sdk::EmbedRequest::new(
                    &embed.offered[0].id,
                    vec!["a canoe on a river".to_owned()],
                )),
                Duration::from_secs(30),
            )
            .expect("embedded");
        assert!(matches!(answer, Answer::Embed(reply) if reply.vectors.len() == 1));
    }
}
