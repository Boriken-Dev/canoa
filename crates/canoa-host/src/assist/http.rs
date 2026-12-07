//! The HTTP the host lends an `sdk_provider`: bound to one address, the credential applied here and nowhere else, through the person's
//! network, redirects refused and the answer's size limited.

use alloc::sync::Arc;
use core::time::Duration;

use canoa::network::Network;
use canoa::sdk::{Auth, HttpReply, HttpRequest, LentHttp};
use coqui_acp_api::guatiao::library::ProviderError;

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

impl LentHttp for HostHttp {
    fn request(&self, request: HttpRequest) -> Result<HttpReply, ProviderError> {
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
        let mut response = match request.method.as_str() {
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
        let status = response.status().as_u16();
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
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
}

#[cfg(test)]
mod tests {
    use super::*;

    fn http(address: &str) -> HostHttp {
        HostHttp::new(
            address,
            Auth::bearer(),
            Some("secret".to_owned()),
            Network::current(),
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
            Network::current(),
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
