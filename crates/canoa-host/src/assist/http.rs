//! The HTTP the host lends an `sdk_provider`: bound to one address, the credential applied here and nowhere else, through the person's
//! network, redirects refused and the answer's size limited.

use alloc::sync::Arc;
use core::sync::atomic::{AtomicBool, Ordering};
use core::time::Duration;
use std::io::Read;
use std::sync::{Mutex, PoisonError};

use batey_net::network::Network;
use canoa::sdk::{Auth, BodyChunk, BodyHead, HttpReply, HttpRequest, LentBody, LentHttp};
use coqui_acp_api::guatiao::library::{Object, ProviderError};

/// The most bytes read from one answer, when the provider does not say.
const MAX_ANSWER: u64 = 256 * 1024 * 1024;

/// Headers a provider may not set: the host applies the credential.
fn is_credential_header(name: &str, auth: &Auth) -> bool {
    name.eq_ignore_ascii_case(&auth.header)
        || ["authorization", "x-api-key", "api-key", "cookie", "host"]
            .iter()
            .any(|held| name.eq_ignore_ascii_case(held))
}

/// HTTP below `address`, with `key` applied the way `auth` says.
pub(super) struct HostHttp {
    address: String,
    auth: Auth,
    key: Option<String>,
    network: Arc<Network>,
    timeout: Duration,
}

impl core::fmt::Debug for HostHttp {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter
            .debug_struct("HostHttp")
            .field("address", &self.address)
            .field("key", &self.key.as_ref().map(|_| "set"))
            .finish_non_exhaustive()
    }
}

impl HostHttp {
    pub(super) fn new(
        address: &str,
        auth: Auth,
        key: Option<String>,
        network: Arc<Network>,
        timeout: Duration,
    ) -> Self {
        Self {
            address: address.trim_end_matches('/').to_owned(),
            auth,
            key,
            network,
            timeout,
        }
    }

    /// The URL of `path` below the address, or why it is refused: a path is the part after the address and names nothing else.
    fn url_of(&self, path: &str) -> Result<String, ProviderError> {
        if !path.starts_with('/')
            || path.starts_with("//")
            || path.contains("://")
            || path.contains('\\')
        {
            return Err(canoa::status::bad_value(format!(
                "{path:?} is not a path below the address"
            )));
        }
        let url = format!("{}{path}", self.address);
        let (base, joined) = (url::Url::parse(&self.address), url::Url::parse(&url));
        match (base, joined) {
            (Ok(base), Ok(joined))
                if base.scheme() == joined.scheme()
                    && base.host_str() == joined.host_str()
                    && base.port_or_known_default() == joined.port_or_known_default()
                    && joined.path().starts_with(base.path().trim_end_matches('/')) =>
            {
                Ok(url)
            }
            _ => Err(canoa::status::bad_value(format!(
                "{path:?} leaves the address it was lent"
            ))),
        }
    }
}

/// The body of an answer whose head came and whose bytes are still arriving, counted against the most the request allowed.
struct HostBody {
    head: BodyHead,
    /// The address and path, for an error's message.
    place: String,
    limit: u64,
    stopped: AtomicBool,
    reader: Mutex<Option<(Box<dyn Read + Send>, u64)>>,
}

/// The most bytes one chunk holds.
const CHUNK: usize = 16 * 1024;

impl LentBody for HostBody {
    fn head(&self) -> Result<BodyHead, ProviderError> {
        Ok(self.head.clone())
    }

    fn next(&self) -> Result<BodyChunk, ProviderError> {
        let mut held = self.reader.lock().unwrap_or_else(PoisonError::into_inner);
        let Some((reader, total)) = held.as_mut() else {
            return Ok(BodyChunk::end());
        };
        let mut buffer = vec![0; CHUNK];
        let count = match reader.read(&mut buffer) {
            Ok(count) => count,
            Err(error) => {
                *held = None;
                return Err(canoa::status::internal(format!("{}: {error}", self.place)));
            }
        };
        if count == 0 || self.stopped.load(Ordering::Acquire) {
            *held = None;
            return Ok(BodyChunk::end());
        }
        *total += count as u64;
        if *total > self.limit {
            *held = None;
            return Err(canoa::status::internal(format!(
                "{}: the answer is longer than the {} bytes asked for",
                self.place, self.limit
            )));
        }
        buffer.truncate(count);
        Ok(BodyChunk::of(buffer))
    }

    fn stop(&self) -> Result<(), ProviderError> {
        self.stopped.store(true, Ordering::Release);
        if let Ok(mut held) = self.reader.try_lock() {
            *held = None;
        }
        Ok(())
    }
}

impl HostHttp {
    /// Sends `request` and answers once the head has come: the body is still to be read.
    fn send(
        &self,
        request: &HttpRequest,
    ) -> Result<ureq::http::Response<ureq::Body>, ProviderError> {
        let url = self.url_of(&request.path)?;
        let seconds = request.timeout_secs.map_or(self.timeout, |seconds| {
            Duration::from_secs(u64::from(seconds.max(1)))
        });
        let config = ureq::Agent::config_builder()
            .max_redirects(0)
            .http_status_as_error(false)
            .timeout_global(Some(seconds.min(self.timeout.max(Duration::from_secs(1)))))
            .build();
        let agent = self
            .network
            .agent(config)
            .map_err(|error| canoa::status::internal(format!("the network: {error}")))?;
        let failed = |error: ureq::Error| {
            canoa::status::internal(format!("{}{}: {error}", self.address, request.path))
        };
        let headers: Vec<(&str, String)> = request
            .headers
            .iter()
            .filter(|header| !is_credential_header(&header.name, &self.auth))
            .map(|header| (header.name.as_str(), header.value.clone()))
            .collect();
        let credential = self.key.as_ref().map(|key| self.auth.value(key));
        let response = match request.method.as_str() {
            "GET" => {
                let mut call = agent.get(&url);
                for (name, value) in &headers {
                    call = call.header(*name, value);
                }
                if let Some(value) = &credential {
                    call = call.header(self.auth.header.as_str(), value);
                }
                call.call().map_err(failed)?
            }
            "POST" => {
                let mut call = agent.post(&url);
                for (name, value) in &headers {
                    call = call.header(*name, value);
                }
                if let Some(value) = &credential {
                    call = call.header(self.auth.header.as_str(), value);
                }
                call.send(request.body.as_ref().map_or(&[][..], |body| &body.0[..]))
                    .map_err(failed)?
            }
            other => {
                return Err(canoa::status::bad_value(format!(
                    "the method {other:?} is not GET or POST"
                )));
            }
        };
        Ok(response)
    }
}

/// The `content-type` header of `response`, when it has one.
fn content_type_of(response: &ureq::http::Response<ureq::Body>) -> Option<String> {
    response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
}

impl LentHttp for HostHttp {
    fn request(&self, request: HttpRequest) -> Result<HttpReply, ProviderError> {
        let mut response = self.send(&request)?;
        let status = response.status().as_u16();
        let content_type = content_type_of(&response);
        let body = response
            .body_mut()
            .with_config()
            .limit(request.max_bytes.unwrap_or(MAX_ANSWER))
            .read_to_vec()
            .map_err(|error| {
                canoa::status::internal(format!("{}{}: {error}", self.address, request.path))
            })?;
        let mut reply = HttpReply::new(status, body);
        reply.content_type = content_type;
        Ok(reply)
    }

    fn stream(&self, request: HttpRequest) -> Result<Object<dyn LentBody>, ProviderError> {
        let response = self.send(&request)?;
        let mut head = BodyHead::new(response.status().as_u16());
        head.content_type = content_type_of(&response);
        head.headers = response
            .headers()
            .iter()
            .map(|(name, value)| {
                canoa::sdk::Header::new(name.as_str(), String::from_utf8_lossy(value.as_bytes()))
            })
            .collect();
        let reader: Box<dyn Read + Send> = Box::new(response.into_body().into_reader());
        Ok(HostBody {
            head,
            place: format!("{}{}", self.address, request.path),
            limit: request.max_bytes.unwrap_or(MAX_ANSWER),
            stopped: AtomicBool::new(false),
            reader: Mutex::new(Some((reader, 0))),
        }
        .into_object())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn http(address: &str) -> HostHttp {
        HostHttp::new(
            address,
            Auth::bearer(),
            Some("secret".to_owned()),
            canoa::network::current(),
            Duration::from_secs(5),
        )
    }

    #[test]
    fn a_path_stays_below_the_address_it_was_lent() {
        let http = http("https://api.example.test/v1/");
        assert_eq!(
            http.url_of("/models").expect("a path"),
            "https://api.example.test/v1/models"
        );
        for refused in ["https://evil.test/x", "//evil.test/x", "models", "/a\\b"] {
            assert!(http.url_of(refused).is_err(), "{refused}");
        }
        assert!(
            http.url_of("@evil.test/x").is_err(),
            "a path that does not start with a slash is not joined to the host"
        );
    }

    #[test]
    fn the_credential_headers_are_the_hosts_alone() {
        let auth = Auth::header("x-key");
        for name in ["X-Key", "Authorization", "cookie", "Host"] {
            assert!(is_credential_header(name, &auth), "{name}");
        }
        assert!(!is_credential_header("content-type", &auth));
    }

    #[test]
    fn a_debug_print_never_shows_the_key() {
        assert!(!format!("{:?}", http("http://h")).contains("secret"));
    }

    /// One request a loopback stand-in of OpenAI read.
    #[derive(Debug, Clone)]
    struct Seen {
        line: String,
        authorization: Option<String>,
        content_type: Option<String>,
        body: Vec<u8>,
    }

    /// A stand-in of OpenAI's audio endpoints on loopback: it answers only to `Bearer sk-good`, transcribes to "heard", and speaks
    /// four bytes that are not UTF-8. Returns the address and what it was asked.
    fn openai() -> (String, Arc<std::sync::Mutex<Vec<Seen>>>) {
        use std::io::{BufRead, BufReader, Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let address = format!("http://{}/v1", listener.local_addr().expect("an address"));
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = Arc::clone(&seen);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let mut reader = BufReader::new(stream.try_clone().expect("a clone"));
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 {
                    continue;
                }
                let (mut length, mut authorization, mut content_type) = (0, None, None);
                loop {
                    let mut header = String::new();
                    reader.read_line(&mut header).expect("a header");
                    let header = header.trim_end().to_owned();
                    if header.is_empty() {
                        break;
                    }
                    let Some((name, value)) = header.split_once(": ") else {
                        continue;
                    };
                    match name.to_ascii_lowercase().as_str() {
                        "content-length" => length = value.parse().expect("a length"),
                        "authorization" => authorization = Some(value.to_owned()),
                        "content-type" => content_type = Some(value.to_owned()),
                        _ => {}
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).expect("the body");
                let line = line.trim_end().to_owned();
                let signed = authorization.as_deref() == Some("Bearer sk-good");
                log.lock().expect("not poisoned").push(Seen {
                    line: line.clone(),
                    authorization,
                    content_type,
                    body,
                });
                let (status, kind, payload): (&str, &str, Vec<u8>) = if !signed {
                    (
                        "401 Unauthorized",
                        "application/json",
                        br#"{"error":{"message":"bad key"}}"#.to_vec(),
                    )
                } else if line.starts_with("POST /v1/audio/transcriptions ") {
                    (
                        "200 OK",
                        "application/json",
                        br#"{"text":"heard"}"#.to_vec(),
                    )
                } else if line.starts_with("POST /v1/audio/speech ") {
                    ("200 OK", "audio/pcm", vec![0, 159, 255, 1])
                } else {
                    ("404 Not Found", "application/json", b"{}".to_vec())
                };
                let head = format!(
                    "HTTP/1.1 {status}\r\ncontent-type: {kind}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                    payload.len()
                );
                stream.write_all(head.as_bytes()).expect("a head");
                stream.write_all(&payload).expect("a body");
            }
        });
        (address, seen)
    }

    fn client(
        address: &str,
        key: &str,
    ) -> coqui_acp_api::guatiao::library::Object<dyn canoa::sdk::Sdk> {
        use canoa::sdk::SdkProvider as _;
        let provider = canoa_openai::OpenAiSdk;
        let info = provider.describe().expect("described");
        let http = HostHttp::new(
            address,
            info.auth.clone(),
            Some(key.to_owned()),
            canoa::network::current(),
            Duration::from_secs(10),
        );
        provider
            .open(
                canoa::sdk::OpenRequest::new(address, "{}"),
                http.into_object(),
                &canoa::reach::NoReach,
            )
            .expect("opens")
    }

    #[test]
    fn a_recording_goes_to_openai_as_a_multipart_file_with_the_key_the_host_applies() {
        let (address, seen) = openai();
        let sdk = client(&address, "sk-good");
        let mut request = canoa::sdk::TranscribeRequest::new(canoa::sdk::Audio::pcm(
            16_000,
            vec![0, 255, 128, 1],
        ));
        request.model = Some("gpt-4o-transcribe".to_owned());
        assert_eq!(sdk.transcribe(request).expect("heard").text, "heard");
        let seen = seen.lock().expect("not poisoned");
        let sent = &seen[0];
        assert_eq!(sent.line, "POST /v1/audio/transcriptions HTTP/1.1");
        assert_eq!(sent.authorization.as_deref(), Some("Bearer sk-good"));
        let content_type = sent.content_type.as_deref().expect("a content type");
        let boundary = content_type
            .strip_prefix("multipart/form-data; boundary=")
            .expect("multipart");
        let text = String::from_utf8_lossy(&sent.body);
        assert!(text.starts_with(&format!("--{boundary}\r\n")), "{text:?}");
        assert!(text.contains("name=\"model\"\r\n\r\ngpt-4o-transcribe\r\n"));
        assert!(text.contains(
            "name=\"file\"; filename=\"audio.wav\"\r\nContent-Type: audio/wav\r\n\r\nRIFF"
        ));
        assert!(
            sent.body
                .windows(4)
                .any(|window| window == [0, 255, 128, 1]),
            "the samples arrive as the bytes they are"
        );
    }

    #[test]
    fn speech_comes_back_as_the_bytes_openai_sent() {
        let (address, seen) = openai();
        let sdk = client(&address, "sk-good");
        let mut request = canoa::sdk::SpeakRequest::new("hello");
        request.model = Some("tts-1".to_owned());
        request.voice = Some("alloy".to_owned());
        let reply = sdk.speak(request).expect("spoken");
        assert_eq!(reply.audio.data.0, [0, 159, 255, 1]);
        let seen = seen.lock().expect("not poisoned");
        assert_eq!(seen[0].content_type.as_deref(), Some("application/json"));
        let body: serde_json::Value = serde_json::from_slice(&seen[0].body).expect("JSON");
        assert_eq!(body["input"], "hello");
        assert_eq!(body["voice"], "alloy");
    }

    fn body_of(chunk: &BodyChunk) -> Vec<u8> {
        chunk.data.clone().expect("a chunk with data").0
    }

    #[test]
    fn a_streamed_body_reaches_the_reader_before_the_server_has_sent_the_last_part() {
        use super::super::parts_server::serve;
        let server = serve(
            "200 OK",
            "audio/pcm",
            vec![b"first part ".to_vec(), b"last part".to_vec()],
        );
        let body = http(&server.address)
            .stream(HttpRequest::post_json("/audio/speech", "{}"))
            .expect("a head");
        let head = body.head().expect("the head");
        assert_eq!(head.status, 200);
        assert_eq!(head.content_type.as_deref(), Some("audio/pcm"));
        assert!(
            head.headers
                .iter()
                .any(|each| each.name == "transfer-encoding" && each.value == "chunked")
        );
        // The server holds the second part until it is told to: a body read whole would wait here for the 20 seconds it is patient.
        let first = body.next().expect("a chunk");
        assert_eq!(body_of(&first), b"first part ");
        server.go_on();
        let last = body.next().expect("a chunk");
        assert_eq!(body_of(&last), b"last part");
        assert!(body.next().expect("the end").data.is_none());
        assert!(body.next().expect("still the end").data.is_none());
    }

    #[test]
    fn a_streamed_body_is_held_to_the_most_the_request_allows_across_its_chunks() {
        use super::super::parts_server::serve;
        let server = serve(
            "200 OK",
            "audio/pcm",
            vec![vec![1; 10], vec![2; 10], vec![3; 10]],
        );
        let mut request = HttpRequest::post_json("/audio/speech", "{}");
        request.max_bytes = Some(25);
        let body = http(&server.address).stream(request).expect("a head");
        assert_eq!(body_of(&body.next().expect("a chunk")), vec![1; 10]);
        server.go_on();
        assert_eq!(body_of(&body.next().expect("a chunk")), vec![2; 10]);
        server.go_on();
        let error = body.next().expect_err("the third part crosses the limit");
        assert!(
            error.to_string().contains("longer than the 25 bytes"),
            "{error}"
        );
        assert!(body.next().expect("ended").data.is_none());
    }

    #[test]
    fn a_stopped_body_ends_and_a_refused_one_still_carries_its_status() {
        use super::super::parts_server::serve;
        let server = serve("200 OK", "audio/pcm", vec![vec![7; 4], vec![8; 4]]);
        let body = http(&server.address)
            .stream(HttpRequest::post_json("/audio/speech", "{}"))
            .expect("a head");
        assert_eq!(body_of(&body.next().expect("a chunk")), vec![7; 4]);
        body.stop().expect("stopped");
        assert!(body.next().expect("the end").data.is_none());

        let server = serve(
            "401 Unauthorized",
            "application/json",
            vec![br#"{"error":"no"}"#.to_vec()],
        );
        let body = http(&server.address)
            .stream(HttpRequest::post_json("/audio/speech", "{}"))
            .expect("a head");
        assert_eq!(body.head().expect("the head").status, 401);
        assert_eq!(
            body_of(&body.next().expect("a chunk")),
            br#"{"error":"no"}"#
        );
    }

    #[test]
    fn a_stream_is_refused_a_path_that_leaves_the_address_as_a_request_is() {
        let result = http("http://127.0.0.1:9/v1").stream(HttpRequest::get("//evil.test/x"));
        assert!(result.is_err());
    }

    fn openai_over(address: &str) -> coqui_acp_api::guatiao::library::Object<dyn canoa::sdk::Sdk> {
        client(address, "sk-good")
    }

    #[test]
    fn openais_speech_streams_whole_samples_as_the_parts_arrive() {
        use super::super::parts_server::serve;
        // Five bytes, then three: the fifth is half a sample and waits for the sixth, which is in the next part.
        let server = serve(
            "200 OK",
            "audio/pcm",
            vec![vec![1, 2, 3, 4, 5], vec![6, 7, 8]],
        );
        let sdk = openai_over(&server.address);
        let mut request = canoa::sdk::SpeakRequest::new("hello");
        request.model = Some("tts-1".to_owned());
        let stream = sdk.speak_stream(request).expect("a stream");
        let first = stream.next().expect("a chunk").audio.expect("audio");
        assert_eq!(
            (first.encoding.as_str(), first.rate, first.channels),
            ("pcm_s16le", 24_000, 1)
        );
        assert_eq!(first.data.0, [1, 2, 3, 4]);
        server.go_on();
        let second = stream.next().expect("a chunk").audio.expect("audio");
        assert_eq!(second.data.0, [5, 6, 7, 8]);
        assert!(stream.next().expect("the end").audio.is_none());
    }

    #[test]
    fn a_speech_openai_refuses_says_to_sign_in_again_and_one_with_no_sound_is_an_error() {
        use super::super::parts_server::serve;
        let server = serve(
            "401 Unauthorized",
            "application/json",
            vec![br#"{"error":{"message":"bad key"}}"#.to_vec()],
        );
        let mut request = canoa::sdk::SpeakRequest::new("hi");
        request.model = Some("tts-1".to_owned());
        let error = openai_over(&server.address)
            .speak_stream(request.clone())
            .expect_err("refused")
            .to_string();
        assert!(error.contains(canoa::sdk::SIGNED_OUT_PREFIX), "{error}");
        assert!(error.contains("bad key"), "{error}");

        let server = serve("200 OK", "audio/pcm", vec![vec![9]]);
        let stream = openai_over(&server.address)
            .speak_stream(request)
            .expect("a stream");
        let error = stream.next().expect_err("a lone byte is no sample");
        assert!(error.to_string().contains("no audio"), "{error}");
    }

    #[test]
    fn a_key_openai_refuses_says_to_sign_in_again_for_both_operations() {
        let (address, _) = openai();
        let sdk = client(&address, "sk-bad");
        let mut hear =
            canoa::sdk::TranscribeRequest::new(canoa::sdk::Audio::pcm(8_000, vec![0; 4]));
        hear.model = Some("whisper-1".to_owned());
        let mut say = canoa::sdk::SpeakRequest::new("hi");
        say.model = Some("tts-1".to_owned());
        for error in [
            sdk.transcribe(hear).expect_err("refused").to_string(),
            sdk.speak(say).expect_err("refused").to_string(),
        ] {
            assert!(error.contains(canoa::sdk::SIGNED_OUT_PREFIX), "{error}");
        }
    }
}
