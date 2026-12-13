//! The `sdk_provider` kind: a vendor's client for an account type.
//!
//! The host holds no vendor's address, request shape, model or capability: a provider says them. It `describe`s itself (the
//! credential standards of the accounts it serves, how the host applies the key, the operations it implements) and `open`s an
//! [`Sdk`] object. The provider never sees the key and never opens a socket: every request goes through a [`LentHttp`] the host
//! gives it, which is bound to one address, applies the credential, goes through the person's network and refuses to leave the
//! address. That keeps "an account's key would leave it" in one place, and lets a script provider be an SDK.
//!
//! Nothing calls a provider directly: the host's `assist` service asks for an operation and fulfils it from whatever can.
//! The models are plain data, the same in every language.

pub mod contract;
mod openai_shape;
pub mod testing;

use crate::reach::HostReach;
use alloc::string::String;
use alloc::vec::Vec;

use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_api::guatiao::{Bytes, FromValue, Schema, ToValue, Value};
use coqui_acp_api::{CapabilitiesSource, ModelInfo};
use guatiao_intake::Screen;

pub use self::openai_shape::{Dialect, OpenAiShaped, SERVER_ID, Server, ServerSettings};

/// The name of the `sdk_provider` kind.
pub const KIND: &str = "sdk_provider";

/// The capability ids the host asks for. The set is open: a vendor may add one, and the host passes it through.
pub mod capability {
    /// Text in, text out.
    pub const CHAT: &str = "chat";
    /// Texts to vectors.
    pub const EMBED: &str = "embed";
    /// A query and passages to an order.
    pub const RERANK: &str = "rerank";
    /// A recording to text.
    pub const SPEECH_TO_TEXT: &str = "speech_to_text";
    /// Text to audio.
    pub const TEXT_TO_SPEECH: &str = "text_to_speech";
}

/// Message prefix of an error that means the key was refused, so the host can say the account needs a new sign-in.
pub const SIGNED_OUT_PREFIX: &str = "sign-in refused: ";

/// One operation a provider implements.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct Capability {
    /// A word of lower-case letters, digits and `_`.
    pub id: String,
    /// Whether the operation streams its answer. A fact of the operation, not of a model.
    #[map(default)]
    pub stream: bool,
    /// The most items one call takes (texts to embed, passages to rank), when the vendor limits it.
    pub max_batch: Option<u32>,
    /// The most bytes of items one call takes, when the vendor limits it.
    pub max_batch_bytes: Option<u64>,
}

impl Capability {
    /// The operation `id`, with no limit.
    #[must_use]
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            stream: false,
            max_batch: None,
            max_batch_bytes: None,
        }
    }

    /// The same operation answering as it goes: for `text_to_speech`, the sound comes through `Sdk::speak_stream`.
    #[must_use]
    pub fn streaming(mut self) -> Self {
        self.stream = true;
        self
    }
}

/// How the host applies the credential to a request: the header, and the word before the key (`Bearer`), if any.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct Auth {
    /// The header's name.
    #[map(default = default_header())]
    pub header: String,
    /// The scheme written before the key, with a space between; none sends the key alone.
    pub scheme: Option<String>,
}

fn default_header() -> String {
    "authorization".to_owned()
}

impl Auth {
    /// `Authorization: Bearer KEY`.
    #[must_use]
    pub fn bearer() -> Self {
        Self {
            header: default_header(),
            scheme: Some("Bearer".to_owned()),
        }
    }

    /// The key alone in the header `name`.
    #[must_use]
    pub fn header(name: impl Into<String>) -> Self {
        Self {
            header: name.into(),
            scheme: None,
        }
    }

    /// The value of the header for `key`.
    #[must_use]
    pub fn value(&self, key: &str) -> String {
        match &self.scheme {
            Some(scheme) => alloc::format!("{scheme} {key}"),
            None => key.to_owned(),
        }
    }
}

impl Default for Auth {
    fn default() -> Self {
        Self::bearer()
    }
}

/// What a provider is: from [`SdkProvider::describe`].
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct SdkInfo {
    /// 1 to 32 lower-case letters and digits: the offer of an account is `ID:ACCOUNT`, one of the person's own is `NAME`.
    pub id: String,
    /// What it is called.
    pub title: String,
    /// What it is, in a sentence.
    pub summary: String,
    /// Where the text goes, in a sentence or two, said before the person sets anything up.
    pub location: String,
    /// The credential standards of the accounts it serves; empty: it needs no account (a server by address).
    #[map(default)]
    pub standards: Vec<String>,
    /// The address it is pinned to; absent, the account's own model API address.
    pub address: Option<String>,
    /// Which credential of the account holds the key.
    pub credential: String,
    /// How the host applies the key.
    #[map(default)]
    pub auth: Auth,
    /// The operations it implements.
    #[map(default)]
    pub capabilities: Vec<Capability>,
    /// The settings it takes, as a guatiao schema of an object, for a provider with no account.
    pub schema: Option<Value>,
    /// How the schema is shown, as a guatiao-intake form.
    pub form: Option<Value>,
}

impl SdkInfo {
    /// A provider `id` called `title` serving the accounts of `standards`, with no operation yet.
    #[must_use]
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            summary: String::new(),
            location: String::new(),
            standards: Vec::new(),
            address: None,
            credential: String::new(),
            auth: Auth::bearer(),
            capabilities: Vec::new(),
            schema: None,
            form: None,
        }
    }

    /// This provider taking the settings `S` describes.
    ///
    /// # Errors
    ///
    /// When `S`'s schema or form cannot be written.
    pub fn taking<S: Schema + Screen>(mut self) -> Result<Self, ProviderError> {
        let (schema, form) = crate::settings::describe::<S>()?;
        self.schema = Some(schema);
        self.form = Some(form);
        Ok(self)
    }

    /// Whether it implements `capability`.
    #[must_use]
    pub fn can(&self, capability: &str) -> bool {
        self.capabilities.iter().any(|each| each.id == capability)
    }

    /// Why this description cannot be offered, or `None` when it can.
    #[must_use]
    pub fn problem(&self) -> Option<String> {
        let word = |text: &str, extra: bool| {
            (1..=32).contains(&text.len())
                && text.bytes().all(|byte| {
                    byte.is_ascii_lowercase() || byte.is_ascii_digit() || (extra && byte == b'_')
                })
        };
        if !word(&self.id, false) {
            return Some(alloc::format!(
                "the provider id {:?} is not 1 to 32 lower-case letters and digits",
                self.id
            ));
        }
        if self.title.trim().is_empty() {
            return Some(alloc::format!("the provider {} has no title", self.id));
        }
        if !self.standards.is_empty() && self.credential.trim().is_empty() {
            return Some(alloc::format!(
                "the provider {} serves accounts but names no credential",
                self.id
            ));
        }
        if self.auth.header.trim().is_empty() {
            return Some(alloc::format!(
                "the provider {} names no auth header",
                self.id
            ));
        }
        if let Some(address) = &self.address
            && !(address.starts_with("https://") || address.starts_with("http://"))
        {
            return Some(alloc::format!(
                "the provider {} is pinned to {address:?}, which is not an http or https address",
                self.id
            ));
        }
        for (at, each) in self.capabilities.iter().enumerate() {
            if !word(&each.id, true) {
                return Some(alloc::format!(
                    "the capability id {:?} is not lower-case letters, digits and _",
                    each.id
                ));
            }
            if self.capabilities[..at]
                .iter()
                .any(|seen| seen.id == each.id)
            {
                return Some(alloc::format!(
                    "the capability {} is declared twice",
                    each.id
                ));
            }
        }
        crate::settings::problem(self.schema.as_ref(), self.form.as_ref())
    }
}

/// What a host sends to [`SdkProvider::open`].
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct OpenRequest {
    /// The address the lent HTTP is bound to, which a provider reads to tell whether paths start with `/v1`. Never holds a key.
    pub address: String,
    /// The provider's own settings as a JSON object keyed by its schema's members; `{}` when it takes none.
    pub settings: String,
}

impl OpenRequest {
    /// A request for the address `address` with `settings`.
    #[must_use]
    pub fn new(address: impl Into<String>, settings: impl Into<String>) -> Self {
        Self {
            address: address.into(),
            settings: settings.into(),
        }
    }
}

/// One header of a request or an answer.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct Header {
    /// Its name.
    pub name: String,
    /// Its value. A provider never puts the key here: the host applies it.
    pub value: String,
}

impl Header {
    /// The header `name: value`.
    #[must_use]
    pub fn new(name: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            value: value.into(),
        }
    }
}

/// A request below the address the host lent.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct HttpRequest {
    /// `GET` or `POST`.
    pub method: String,
    /// The path and query below the address (`/embeddings`); never a URL.
    pub path: String,
    /// Headers beside the credential's (`content-type`, a version header).
    #[map(default)]
    pub headers: Vec<Header>,
    /// The body: bytes, so a recording or a multipart upload goes as it is (text is its UTF-8; see [`Multipart`] for an upload).
    pub body: Option<Bytes>,
    /// The most bytes of the answer to read, across the chunks of a streamed one; the host's limit when absent.
    pub max_bytes: Option<u64>,
    /// The seconds the request may take, from the call to the last byte of the answer; the host's limit when absent.
    pub timeout_secs: Option<u32>,
}

impl HttpRequest {
    /// A `POST` of the JSON `body` to `path`.
    #[must_use]
    pub fn post_json(path: impl Into<String>, body: impl Into<String>) -> Self {
        Self {
            method: "POST".to_owned(),
            path: path.into(),
            headers: alloc::vec![Header::new("content-type", "application/json")],
            body: Some(Bytes(body.into().into_bytes())),
            max_bytes: None,
            timeout_secs: None,
        }
    }

    /// A `POST` of `body` to `path` with the `content_type` header.
    #[must_use]
    pub fn post_bytes(
        path: impl Into<String>,
        content_type: impl Into<String>,
        body: Vec<u8>,
    ) -> Self {
        Self {
            method: "POST".to_owned(),
            path: path.into(),
            headers: alloc::vec![Header::new("content-type", content_type)],
            body: Some(Bytes(body)),
            max_bytes: None,
            timeout_secs: None,
        }
    }

    /// A `POST` of the `form` to `path` as `multipart/form-data`.
    #[must_use]
    pub fn post_multipart(path: impl Into<String>, form: Multipart) -> Self {
        let content_type = form.content_type();
        Self::post_bytes(path, content_type, form.finish())
    }

    /// A `GET` of `path`.
    #[must_use]
    pub fn get(path: impl Into<String>) -> Self {
        Self {
            method: "GET".to_owned(),
            path: path.into(),
            headers: Vec::new(),
            body: None,
            max_bytes: None,
            timeout_secs: None,
        }
    }
}

/// What a lent request answered, whatever its status.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct HttpReply {
    /// The status code.
    pub status: u16,
    /// The body, as the service sent it: bytes (see [`HttpReply::text`] for text).
    pub body: Bytes,
    /// The `content-type` header of the answer, when it had one.
    pub content_type: Option<String>,
}

impl HttpReply {
    /// An answer with `status` and `body` (text or bytes), with no content type.
    #[must_use]
    pub fn new(status: u16, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status,
            body: Bytes(body.into()),
            content_type: None,
        }
    }

    /// The same answer with its `content_type`.
    #[must_use]
    pub fn with_content_type(mut self, content_type: impl Into<String>) -> Self {
        self.content_type = Some(content_type.into());
        self
    }

    /// The body as text; a byte that is not UTF-8 is replaced.
    #[must_use]
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body.0).into_owned()
    }
}

/// A `multipart/form-data` body, built into bytes: text fields and files, in the order added.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Multipart {
    boundary: String,
    body: Vec<u8>,
}

impl Multipart {
    /// An empty form whose parts are separated by `boundary`, which no part may contain.
    #[must_use]
    pub fn new(boundary: impl Into<String>) -> Self {
        Self {
            boundary: boundary.into(),
            body: Vec::new(),
        }
    }

    /// The `content-type` header of the form.
    #[must_use]
    pub fn content_type(&self) -> String {
        alloc::format!("multipart/form-data; boundary={}", self.boundary)
    }

    /// Adds the text field `name`.
    #[must_use]
    pub fn text(mut self, name: &str, value: &str) -> Self {
        self.body.extend_from_slice(
            alloc::format!(
                "--{}\r\nContent-Disposition: form-data; name=\"{}\"\r\n\r\n{value}\r\n",
                self.boundary,
                Self::quoted(name)
            )
            .as_bytes(),
        );
        self
    }

    /// Adds the file `name` called `file_name`, of `content_type`, holding `data`.
    #[must_use]
    pub fn file(mut self, name: &str, file_name: &str, content_type: &str, data: &[u8]) -> Self {
        self.body.extend_from_slice(
            alloc::format!(
                "--{}\r\nContent-Disposition: form-data; name=\"{}\"; filename=\"{}\"\r\nContent-Type: {content_type}\r\n\r\n",
                self.boundary,
                Self::quoted(name),
                Self::quoted(file_name)
            )
            .as_bytes(),
        );
        self.body.extend_from_slice(data);
        self.body.extend_from_slice(b"\r\n");
        self
    }

    /// The finished body, closed with the last boundary.
    #[must_use]
    pub fn finish(mut self) -> Vec<u8> {
        self.body
            .extend_from_slice(alloc::format!("--{}--\r\n", self.boundary).as_bytes());
        self.body
    }

    fn quoted(value: &str) -> String {
        value
            .replace('\\', "\\\\")
            .replace('"', "%22")
            .replace(['\r', '\n'], " ")
    }
}

/// HTTP to the address of one account or server, made by the host: the credential applied, the person's network used, the answer
/// size limited, redirects refused, and nothing outside the address reachable. A transport failure is an error; a status is an
/// answer.
#[coqui_acp_api::guatiao::kind(object, name = "lent_http", crate = ::coqui_acp_api::guatiao)]
pub trait LentHttp: Send + Sync {
    /// Makes `request` below the address and answers the whole body.
    fn request(&self, request: HttpRequest) -> Result<HttpReply, ProviderError>;

    /// Makes `request` below the address and answers its body as it arrives: the status and headers first
    /// ([`LentBody::head`]), then the body a chunk at a time ([`LentBody::next`]). The same address, credential, network and
    /// time as [`request`](Self::request); `max_bytes` counts across the chunks.
    fn stream(&self, request: HttpRequest) -> Result<Object<dyn LentBody>, ProviderError>;
}

/// The status and headers of a streamed answer.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct BodyHead {
    /// The status code. A status is an answer: its body is read as any other.
    pub status: u16,
    /// The `content-type` header of the answer, when it had one.
    pub content_type: Option<String>,
    /// The headers, in the order they came.
    #[map(default)]
    pub headers: Vec<Header>,
}

impl BodyHead {
    /// A head with `status`, no content type and no other header.
    #[must_use]
    pub fn new(status: u16) -> Self {
        Self {
            status,
            content_type: None,
            headers: Vec::new(),
        }
    }

    /// The same head with its `content_type`.
    #[must_use]
    pub fn with_content_type(mut self, content_type: impl Into<String>) -> Self {
        self.content_type = Some(content_type.into());
        self
    }
}

/// One piece of a streamed answer's body.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct BodyChunk {
    /// The next bytes, never empty; none once the body is over.
    pub data: Option<Bytes>,
}

impl BodyChunk {
    /// A chunk of `data`.
    #[must_use]
    pub fn of(data: impl Into<Vec<u8>>) -> Self {
        Self {
            data: Some(Bytes(data.into())),
        }
    }

    /// The end of the body.
    #[must_use]
    pub fn end() -> Self {
        Self { data: None }
    }
}

/// The body of an answer being received: bytes come out a chunk at a time, in order, while the host is still receiving them. Every
/// body ends with its last byte read, an error, or [`stop`](LentBody::stop); dropping one is a stop.
#[coqui_acp_api::guatiao::kind(object, name = "lent_body", crate = ::coqui_acp_api::guatiao)]
pub trait LentBody: Send + Sync {
    /// The answer's status and headers, which are there when the body is handed out.
    fn head(&self) -> Result<BodyHead, ProviderError>;

    /// The next chunk, waiting until there is one; a chunk with no data is the end. An error says why the body could not be
    /// finished (the time ran out, the answer was longer than `max_bytes`, the connection broke); the chunks before it were answered
    /// first.
    fn next(&self) -> Result<BodyChunk, ProviderError>;

    /// Ends the body early and drops the connection; a later `next` answers the end.
    fn stop(&self) -> Result<(), ProviderError>;
}

/// One message of a chat.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct ChatMessage {
    /// `user` or `assistant`.
    pub role: String,
    /// What was said.
    pub content: String,
}

impl ChatMessage {
    /// The message `content` said by `role`.
    #[must_use]
    pub fn new(role: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            role: role.into(),
            content: content.into(),
        }
    }
}

/// A chat request: text in, text out.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct ChatRequest {
    /// The model.
    pub model: String,
    /// The instructions, apart from the conversation.
    pub system: Option<String>,
    /// The conversation, oldest first.
    pub messages: Vec<ChatMessage>,
    /// The most tokens of the answer.
    pub max_tokens: Option<u32>,
    /// The sampling temperature, for a model that takes one.
    pub temperature: Option<f32>,
    /// Whether the answer must be JSON.
    #[map(default)]
    pub json: bool,
}

impl ChatRequest {
    /// One user message to `model`.
    #[must_use]
    pub fn ask(model: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            model: model.into(),
            system: None,
            messages: alloc::vec![ChatMessage::new("user", text)],
            max_tokens: None,
            temperature: None,
            json: false,
        }
    }
}

/// A chat answer.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct ChatReply {
    /// The answer's text.
    pub text: String,
    /// Tokens read, when the service says.
    pub input_tokens: Option<u64>,
    /// Tokens written, when the service says.
    pub output_tokens: Option<u64>,
}

impl ChatReply {
    /// An answer of `text`.
    #[must_use]
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            input_tokens: None,
            output_tokens: None,
        }
    }
}

/// An embedding request.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct EmbedRequest {
    /// The model.
    pub model: String,
    /// The texts, one vector each.
    pub inputs: Vec<String>,
    /// The vector length asked for, for a model that allows it.
    pub dimensions: Option<u32>,
}

impl EmbedRequest {
    /// `inputs` by `model`.
    #[must_use]
    pub fn new(model: impl Into<String>, inputs: Vec<String>) -> Self {
        Self {
            model: model.into(),
            inputs,
            dimensions: None,
        }
    }
}

/// The vectors of an embedding request, in the order of its inputs, all of one length.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct EmbedReply {
    /// The vectors.
    pub vectors: Vec<Vec<f32>>,
    /// Tokens read, when the service says.
    pub input_tokens: Option<u64>,
}

impl EmbedReply {
    /// An answer of `vectors`.
    #[must_use]
    pub fn new(vectors: Vec<Vec<f32>>) -> Self {
        Self {
            vectors,
            input_tokens: None,
        }
    }
}

/// A rerank request.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct RerankRequest {
    /// The model.
    pub model: String,
    /// What is looked for.
    pub query: String,
    /// The passages to order.
    pub passages: Vec<String>,
    /// The most results wanted.
    pub top: Option<u32>,
}

impl RerankRequest {
    /// `passages` ordered for `query` by `model`.
    #[must_use]
    pub fn new(model: impl Into<String>, query: impl Into<String>, passages: Vec<String>) -> Self {
        Self {
            model: model.into(),
            query: query.into(),
            passages,
            top: None,
        }
    }
}

/// One passage of a rerank answer.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct Ranked {
    /// The passage's place in the request, from 0.
    pub index: u32,
    /// Its score; higher is better.
    pub score: f64,
}

impl Ranked {
    /// The passage `index` scored `score`.
    #[must_use]
    pub fn new(index: u32, score: f64) -> Self {
        Self { index, score }
    }
}

/// A rerank answer: the passages that matter, best first.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct RerankReply {
    /// The passages, best first; may be fewer than the request's.
    pub results: Vec<Ranked>,
}

impl RerankReply {
    /// An answer of `results`.
    #[must_use]
    pub fn new(results: Vec<Ranked>) -> Self {
        Self { results }
    }
}

/// Audio and how its bytes are written: a recording sent to be transcribed, or the sound a voice made.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct Audio {
    /// `pcm_s16le` (raw 16-bit little-endian samples, interleaved by channel), `wav`, `opus` or another word the two sides know.
    pub encoding: String,
    /// Samples a second; for a container (`wav`) what the container says, which the sender repeats.
    pub rate: u32,
    /// Interleaved channels.
    pub channels: u8,
    /// The audio itself, carried as bytes, not as a list.
    pub data: Bytes,
}

impl Audio {
    /// Sound of `encoding` at `rate` with `channels`, the bytes `data`.
    #[must_use]
    pub fn new(encoding: impl Into<String>, rate: u32, channels: u8, data: Vec<u8>) -> Self {
        Self {
            encoding: encoding.into(),
            rate,
            channels,
            data: Bytes(data),
        }
    }

    /// One channel of raw 16-bit little-endian samples at `rate`.
    #[must_use]
    pub fn pcm(rate: u32, data: Vec<u8>) -> Self {
        Self {
            encoding: "pcm_s16le".to_owned(),
            rate,
            channels: 1,
            data: Bytes(data),
        }
    }
}

/// A recording to turn into text (`speech_to_text`). The whole recording is sent at once: a live recording that shows partial text
/// as it goes is the `speech_provider` kind's, which stays.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct TranscribeRequest {
    /// The model; absent, the provider's own default.
    pub model: Option<String>,
    /// The recording.
    pub audio: Audio,
    /// The language spoken, a BCP 47 tag, when the person says.
    pub language: Option<String>,
    /// Words and names likely to be said.
    #[map(default)]
    pub vocabulary: Vec<String>,
}

impl TranscribeRequest {
    /// `audio` with nothing else said.
    #[must_use]
    pub fn new(audio: Audio) -> Self {
        Self {
            model: None,
            audio,
            language: None,
            vocabulary: Vec::new(),
        }
    }
}

/// What was said.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct TranscribeReply {
    /// The text.
    pub text: String,
    /// The language heard, a BCP 47 tag, when the service says.
    pub language: Option<String>,
    /// How long the recording was, when the service says.
    pub duration_ms: Option<u64>,
}

impl TranscribeReply {
    /// A transcript of `text`.
    #[must_use]
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            language: None,
            duration_ms: None,
        }
    }
}

/// Text to read aloud (`text_to_speech`). The whole sound comes back at once; a voice that plays as it is made is the
/// `speech_output` kind's, which stays.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct SpeakRequest {
    /// The model; absent, the provider's own default.
    pub model: Option<String>,
    /// What to say.
    pub text: String,
    /// The voice, as the provider names it.
    pub voice: Option<String>,
    /// The style, as the provider names it.
    pub style: Option<String>,
    /// Multiples of normal speed.
    pub speed: Option<f64>,
    /// The language of the text, a BCP 47 tag.
    pub language: Option<String>,
}

impl SpeakRequest {
    /// `text` in the provider's own voice.
    #[must_use]
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            model: None,
            text: text.into(),
            voice: None,
            style: None,
            speed: None,
            language: None,
        }
    }
}

/// The sound of a [`SpeakRequest`].
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct SpeakReply {
    /// The audio, in the encoding the provider chose.
    pub audio: Audio,
}

impl SpeakReply {
    /// An answer of `audio`.
    #[must_use]
    pub fn new(audio: Audio) -> Self {
        Self { audio }
    }
}

/// One piece of the sound of a [`SpeakRequest`] answered through [`AudioStream`].
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct SpeakChunk {
    /// The next audio, in the encoding the provider chose, which stays the same for the whole sound; none once the sound is over.
    pub audio: Option<Audio>,
}

impl SpeakChunk {
    /// A chunk of `audio`.
    #[must_use]
    pub fn of(audio: Audio) -> Self {
        Self { audio: Some(audio) }
    }

    /// The end of the sound.
    #[must_use]
    pub fn end() -> Self {
        Self { audio: None }
    }
}

/// `UNSUPPORTED`, naming the operation a provider did not describe. The host never calls one; this answers a caller that does.
#[must_use]
pub fn undeclared(operation: &str) -> ProviderError {
    crate::status::unsupported(alloc::format!(
        "this provider does not describe the operation {operation}"
    ))
}

/// An opened provider: every operation is called only if its capability was described.
#[coqui_acp_api::guatiao::kind(object, name = "sdk", crate = ::coqui_acp_api::guatiao)]
pub trait Sdk: Send + Sync {
    /// The models the account or server may use, each with the capabilities and limits the provider knows.
    fn models(&self) -> Result<coqui_acp_api::ModelListing, ProviderError>;

    /// A chat completion (`chat`).
    fn chat(&self, request: ChatRequest) -> Result<ChatReply, ProviderError>;

    /// Vectors of texts (`embed`).
    fn embed(&self, request: EmbedRequest) -> Result<EmbedReply, ProviderError>;

    /// An order of passages (`rerank`).
    fn rerank(&self, request: RerankRequest) -> Result<RerankReply, ProviderError>;

    /// A recording to text (`speech_to_text`).
    fn transcribe(&self, request: TranscribeRequest) -> Result<TranscribeReply, ProviderError>;

    /// Text to audio (`text_to_speech`).
    fn speak(&self, request: SpeakRequest) -> Result<SpeakReply, ProviderError>;

    /// Text to audio as it is made (`text_to_speech`, called only when the capability says `stream`): the sound comes out of the
    /// returned stream a chunk at a time, so playback can start before the last is made.
    fn speak_stream(&self, request: SpeakRequest)
    -> Result<Object<dyn AudioStream>, ProviderError>;
}

/// Sound being made: audio comes out a chunk at a time, in order, while the provider is still making it. Every stream ends with
/// the sound read to its end, an error, or [`stop`](AudioStream::stop); dropping one is a stop.
#[coqui_acp_api::guatiao::kind(object, name = "audio_stream", crate = ::coqui_acp_api::guatiao)]
pub trait AudioStream: Send + Sync {
    /// The next chunk, waiting until there is one; a chunk with no audio is the end. An error says why the provider could not
    /// finish; the chunks before it were answered first.
    fn next(&self) -> Result<SpeakChunk, ProviderError>;

    /// Ends the sound early: whatever the provider started is ended, and a later `next` answers the end.
    fn stop(&self) -> Result<(), ProviderError>;
}

/// A vendor's client for an account type.
#[coqui_acp_api::guatiao::kind(name = "sdk_provider", crate = ::coqui_acp_api::guatiao)]
pub trait SdkProvider: Send + Sync {
    /// What it is and what it implements. The same answer on every call, with nothing run and no connection opened.
    fn describe(&self) -> Result<SdkInfo, ProviderError>;

    /// Opens the client over `http`, which the provider owns from then on.
    fn open(
        &self,
        request: OpenRequest,
        http: Object<dyn LentHttp>,
        reach: &dyn HostReach,
    ) -> Result<Object<dyn Sdk>, ProviderError>;
}

/// The models of a listing that can do `capability`, and the ones that do not report any.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filtered {
    /// Models that report `capability`.
    pub offered: Vec<ModelInfo>,
    /// Models that report no capabilities at all: not offered by default, shown apart, and a typed id is always accepted.
    pub unreported: Vec<ModelInfo>,
}

/// Splits `models` for a consumer that needs `capability`: a model that reports capabilities and lacks it is left out.
#[must_use]
pub fn models_for(models: &[ModelInfo], capability: &str) -> Filtered {
    let mut out = Filtered::default();
    for model in models {
        if model.can(capability) {
            out.offered.push(model.clone());
        } else if !model.reports_capabilities() {
            out.unreported.push(model.clone());
        }
    }
    out
}

/// A model `id` that can do `capabilities`, from `source`.
#[must_use]
pub fn model(id: &str, capabilities: &[&str], source: CapabilitiesSource) -> ModelInfo {
    ModelInfo::new(id).with_capabilities(capabilities.iter().copied(), source)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info() -> SdkInfo {
        let mut info = SdkInfo::new("acme", "Acme");
        info.standards = alloc::vec!["acme-api".to_owned()];
        info.credential = "api_key".to_owned();
        info.capabilities = alloc::vec![Capability::new("chat")];
        info
    }

    #[test]
    fn a_description_with_what_a_host_needs_is_offered() {
        assert_eq!(info().problem(), None);
        assert!(info().can("chat") && !info().can("embed"));
    }

    #[test]
    fn a_description_missing_what_a_host_needs_says_what() {
        for (change, word) in [
            (
                (|i: &mut SdkInfo| i.id = "Acme-1".into()) as fn(&mut _),
                "lower-case",
            ),
            (|i| i.title = " ".into(), "title"),
            (|i| i.credential.clear(), "credential"),
            (|i| i.address = Some("ftp://x".into()), "http"),
            (|i| i.auth.header.clear(), "auth"),
            (|i| i.capabilities.push(Capability::new("chat")), "twice"),
            (
                |i| i.capabilities.push(Capability::new("Bad-Id")),
                "capability id",
            ),
        ] {
            let mut made = info();
            change(&mut made);
            assert!(
                made.problem().is_some_and(|why| why.contains(word)),
                "{word}: {:?}",
                made.problem()
            );
        }
    }

    #[test]
    fn the_credential_is_written_as_the_auth_says() {
        assert_eq!(Auth::bearer().value("k"), "Bearer k");
        assert_eq!(Auth::header("x-api-key").value("k"), "k");
    }

    #[test]
    fn an_auth_with_no_header_names_the_default_one() {
        let auth: Auth = crate::typed::from_json("{}").expect("read");
        assert_eq!(auth.header, "authorization");
        assert_eq!(auth.scheme, None);
        let auth: Auth = crate::typed::from_json(r#"{"scheme":"Token"}"#).expect("read");
        assert_eq!(
            auth,
            Auth {
                scheme: Some("Token".to_owned()),
                ..Auth::bearer()
            }
        );
    }

    #[test]
    fn models_are_filtered_by_what_they_report_and_the_rest_are_kept_apart() {
        let models = alloc::vec![
            model("e", &["embed"], CapabilitiesSource::Declared),
            model("c", &["chat", "tool_use"], CapabilitiesSource::Listed),
            ModelInfo::new("unknown"),
        ];
        let embed = models_for(&models, "embed");
        assert_eq!(embed.offered.len(), 1);
        assert_eq!(embed.offered[0].id, "e");
        assert_eq!(embed.unreported.len(), 1);
        assert_eq!(embed.unreported[0].id, "unknown");
        let chat = models_for(&models, "chat");
        assert_eq!(chat.offered[0].id, "c");
    }
}
