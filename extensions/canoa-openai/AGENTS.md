# `canoa-openai` — API header

Header-file-style reference for `canoa-openai`, which offers OpenAI speech and SDK services. It ships inside the package and is self-contained. Development documentation lives with the source at <https://github.com/Boriken-Dev/canoa>.

MSRV Rust 1.89. Version `0.0.0-alpha.0`, not published (`publish = false`). Feature `testing`: `testing::MODELS` and `testing::OPENAPI`, what OpenAI answered for `GET /v1/models` and its API description, trimmed, as this crate's tests read them, for a host's tests. `#![forbid(unsafe_code)]`. Depends on `canoa` (features `speech`, `speech-builtin`, `sdk`), `coqui-acp-api`, `coqui-acp-openai`, `guatiao`, `guatiao-intake` and `serde_json`.

What a host loads is `library` (below). The host names none of it: it carries the library as it carries any other, reads the description through the `account_speech` kind, offers each of the person's accounts whose kind it names and lends the key while a recording runs.

## Exports

```rust
pub const LIBRARY: &str = "canoa-openai";   // the name `library` is registered under
pub const KIND: &str = "openai-api-key";     // the kind of account that holds an OpenAI API key
pub const SERVICE: &str = "openai";         // the service's id: an offer made of an account is `openai:NAME`
pub const ADDRESS: &str;                    // https://api.openai.com/v1: where an account's kind calls its model API when nothing moves it
pub const TRANSCRIPTIONS: &str;             // https://api.openai.com/v1/audio/transcriptions: where a recording is posted
pub const CREDENTIAL: &str = "api_key";     // the credential that holds the key

/// What a host links: handed to `Registry::register_local`.
pub fn library(host: guatiao::library::Host) -> Option<LibraryParts>;

pub struct OpenAiSpeech;   // an `account_speech`, id "openai_speech": one service, `openai`, for the standard `openai-api`; its `models` slot reads the key's models
pub struct OpenAiSpeechOutput;   // an `account_speech_output`, id "openai_speech_output": offers OpenAI's voices to `openai-api` accounts at OpenAI's own address
```

```rust
pub const SPEECH_PROVIDER: &str = "speech_say_openai";   // the voice provider's id, which a `[say.NAME]` table names
pub const SPEECH: &str;                 // https://api.openai.com/v1/audio/speech: where the text is posted
pub const STYLES: [&str; 4];            // calm, cheerful, serious, whisper, each `name=instruction`: Canoa's own wording
pub struct OpenAiVoices;                // a `speech_output`, id "speech_say_openai", built `From<OpenAiVoiceSettings>`
pub struct OpenAiVoiceSettings { pub api_key: Option<Secret<String>>, pub model: Option<String>, pub voice: Option<String>, pub models: Vec<String>, pub timeout_seconds: u32 }

pub mod description {                   // OpenAI's API description, read for speech
    pub const DESCRIPTION: &str;        // github://openai/openai-openapi/openapi.json?ref=main
    pub const REPOSITORY: &str;         // github://openai/openai-openapi/: the place the content host is declared to reach (any branch or tag)
    pub const MOST: u64;                // 32 MiB: the most the description is read for
    pub struct Speech { pub voices: Vec<String>, pub shutdowns: BTreeMap<String, String> }   // shutdowns: model id to YYYY-MM-DD
    pub fn read(document: &str) -> Result<Speech, String>;
    pub struct Transcription { pub models: Vec<String>, pub shutdowns: BTreeMap<String, String> }   // CreateTranscriptionRequest's `model`
    pub fn read_transcription(document: &str) -> Result<Transcription, String>;
}
```

## The service

`KIND`, `ADDRESS` and `CREDENTIAL` are re-exported from `coqui-acp-openai`.

`OpenAiSpeech::describe` answers one service: the accounts whose kind provides `openai-api` from OpenAI's own address (a key, not a ChatGPT sign-in, and not one whose settings move the address to a gateway) can call it. It lists no model, and its `endpoints` is `description::REPOSITORY`.

The models are `OpenAiSpeech::models`, which the host asks for each account it may offer (kept five minutes, thirty seconds when the listing failed):

- **`listed`** is every model id the account's key lists (`GET /v1/models` through the account's `openai_sdk`, by the account's own route). The call keeps the ones the description's `CreateTranscriptionRequest` names for `model` (`description::read_transcription`) and any id that says it transcribes (`gpt-*transcribe*`, `whisper-*`), once each, in the order the key lists them.
- **End dates** are the description's `x-openai-enum-deprecations` of that `model`, shown in the label (`whisper-1 (ends 2027-02-26)`); the models that carry none come first, so the first is one that stays (the host's default model).
- **The description out of reach** costs the dates and the models only it names, not the list: the key's own listing is what says which models it can use.
- **A key that lists no model that transcribes**, or an account whose listing failed, is an error with the reason; the host offers the account as not available and invents no list. No model is named in this crate.

## The voices

`OpenAiVoices` is `canoa`'s generic endpoint provider (`EndpointSay`) over OpenAI's address. It names no model and no voice, and refuses none:

- **Models** are the ones the account's key lists. The host asks the account's `sdk_provider` (`openai_sdk`, below) for `GET /v1/models` and writes the ids it says can turn text into speech into the `models` setting of the account's offer (`openai:NAME`), kept five minutes. `GET /v1/models` marks nothing (an id, a date, an owner), so the one rule that says which are speech models is `rule`'s id pattern (`tts-*` and `*-tts*`). A request that names no model uses `model`, else the first the key lists. A model not in the list is still sent.
- **Voices** are read when the host lists them: `voices` asks the host's content registry for `description::DESCRIPTION` (`github://openai/openai-openapi/openapi.json?ref=main`, within the repository declared in `OutputInfo::endpoints`) and takes every string `CreateSpeechRequest`'s `voice` enumerates, following its `$ref`s (`VoiceIdsShared` first, then the few the call takes besides). The host keeps the answer for `[host.content] ttl`. The same read gives each model's announced shutdown date (`x-openai-enum-deprecations` of `CreateSpeechRequest`'s `model`), shown beside the model: `tts-1 (ends 2027-01-06)`.
- **A voice typed by name is accepted**, and so is a pair OpenAI may not take. The call takes any string (custom voice ids too), and which voices work with which model is prose in OpenAI's documentation, not in its API description, so no restriction is encoded: `say` sends what was asked and OpenAI's own error (the first 300 bytes of its body) is the answer a person sees. Settings, Voice has a Voice by name field for it.
- **Offline, or the description out of reach**: `voices` fails with the reason, the host lists no voices and says why (`voices_problem`), and a typed voice still speaks.

`leaves` is `yes`, and `words` names api.openai.com and the key. `OpenAiSpeechOutput` describes the same service through `account_speech_output` so any matching `openai-api` key account at OpenAI's own address offers OpenAI's voices (`openai:NAME`) with its key lent from the account store when speaking and never written to `[say]`.

## Gotchas

- A ChatGPT sign-in and a key that a setting moves to another address are listed by the host as not offered, with the reason: Canoa has not measured sending audio to OpenAI with either.
- `describe` runs with nothing opened: the network is `models`'s, and the host's.

- What stays written in this crate, as OpenAI gives it in no form a program reads: `STYLES`, Canoa's own wording of what `instructions` asks of a model; and `rule`'s table of what a model does by its id (below). 
## The `sdk_provider`

`OpenAiSdk` (id `openai_sdk`, offer id `openai`, an offer made of an account is `openai:NAME`) serves the accounts whose kind provides `openai-api`, at the address their kind's model API setting says (OpenAI's own, or a gateway that speaks the shape: the offer is not pinned). It describes `chat`, `embed`, `speech_to_text` and `text_to_speech` (`transcribe` posts a multipart form to `/audio/transcriptions` and `speak` posts JSON to `/audio/speech`, answered as 24 kHz PCM, through the lent HTTP with bodies as bytes; the models are the ones the account lists, by the rule's capabilities, and `STYLES` is the table a style is looked up in); the host lends the HTTP and writes the key, and the crate sees neither. It is `canoa::sdk::OpenAiShaped` with a `Dialect` for OpenAI's own address (`max_completion_tokens`; no temperature for `gpt-5*` and the `o` series) and `rule`, the table that says what each model does, since `GET /v1/models` lists an id and an owner and nothing else, and OpenAI's API description names no capability of a model:

```rust
pub struct OpenAiSdk;                       // an `sdk_provider`
pub fn rule(model: ModelInfo) -> ModelInfo; // capabilities (declared) and limits by id; an id it does not know reports none
```

`text-embedding-*`: `embed`, with `dimensions` (1536, 3072 for `-3-large`), adjustable for `-3-*`, 8191 input tokens. `*transcribe*` and `whisper-*`: `speech_to_text`, `audio_input`. `tts-*` and `*-tts*`: `text_to_speech`, `audio_output` and, for every one but the `tts-` models (whose `instructions` OpenAI's documentation says do not work), the four styles. No voice is declared per model. `*realtime*` and `*-audio-*`: `audio_input`, `audio_output`. `gpt-*`, `chatgpt-*` and the `o` series: `chat`, `tool_use`, `structured_output`, with `reasoning` where the model takes no temperature and `image_input` for `gpt-4o`, `gpt-4.1` and `gpt-5`. A change in OpenAI's catalog is a release of this crate. The tests run the contract over recorded answers (`tests/fixtures/*.json`, readable, no key; `openapi.json` is OpenAI's API description trimmed to the speech call, and `models.json` a `GET /v1/models` answer); one `#[ignore]` test reads the real description.

## Spanish

`pub const SPANISH: &[(&str, &str)]` holds the `(English, Spanish)` pairs of the texts a person reads in what this crate describes (titles, help, field titles and descriptions, enum labels). `canoa-host` merges it with the other crates' tables (`canoa::texts`) and answers in Spanish where the application asks for it; a text with no word stays English, and a test of `canoa-host` fails for one a description says that no table has.
