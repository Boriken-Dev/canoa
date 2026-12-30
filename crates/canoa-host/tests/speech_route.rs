//! Speech that uses an account's key leaves by the account's route: a recording posted, a voice's audio and the models the key
//! lists. The host's own route and the account's are two stand-in proxies on loopback, so nothing can leave the computer. The
//! routes are the process's, so one host runs at a time.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

mod linked;
mod sealed;
mod support;

use std::io::{Read as _, Write as _};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use canoa_host::Link;
use linked::{Hosted, next, send};
use sealed::{App, Typed};
use serde_json::{Value, json};

/// The request lines a stand-in was asked: a `CONNECT` and what came through it each once.
type Asked = Arc<Mutex<Vec<String>>>;

/// The head of the next request on `stream` and its body, as far as they came.
fn request(stream: &mut TcpStream) -> String {
    let mut bytes = Vec::new();
    let mut chunk = [0_u8; 4096];
    loop {
        if let Some(end) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&bytes[..end]).to_ascii_lowercase();
            let length = head
                .lines()
                .find_map(|line| line.strip_prefix("content-length:"))
                .and_then(|value| value.trim().parse::<usize>().ok())
                .unwrap_or(0);
            if bytes.len() >= end + 4 + length {
                break;
            }
        }
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => bytes.extend_from_slice(&chunk[..n]),
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// A loopback address that is an origin and a proxy: asked to tunnel to loopback it answers for the origin itself, and asked for
/// any other host it refuses, so nothing is relayed.
fn standin() -> (SocketAddr, Asked) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = listener.local_addr().expect("its address");
    let asked = Asked::default();
    let kept = Arc::clone(&asked);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let kept = Arc::clone(&kept);
            std::thread::spawn(move || {
                let mut asked = request(&mut stream);
                let note = |asked: &str| {
                    let line = asked.lines().next().unwrap_or_default().to_owned();
                    kept.lock().expect("not poisoned").push(line);
                };
                note(&asked);
                if let Some(target) = asked.strip_prefix("CONNECT ") {
                    if !target.starts_with("127.0.0.1:") {
                        let _ = stream.write_all(
                            b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        );
                        return;
                    }
                    let _ = stream.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n");
                    asked = request(&mut stream);
                    note(&asked);
                }
                let (kind, body) = if asked.contains("/v1/audio/speech") {
                    ("audio/pcm", "\0\0\0\0")
                } else {
                    ("application/json", r#"{"text":"heard","data":[]}"#)
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            });
        }
    });
    (address, asked)
}

fn lines(asked: &Asked) -> Vec<String> {
    asked.lock().expect("not poisoned").clone()
}

fn saw(asked: &Asked, what: &str) -> bool {
    lines(asked).iter().any(|line| line.contains(what))
}

fn call(link: &Link, id: u64, method: &str, params: &Value) -> Result<Value, Value> {
    send(
        link,
        &json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}),
    );
    loop {
        let message = next(link).expect("an answer");
        if message["id"] == id && message.get("method").is_none() {
            return match message.get("error") {
                Some(error) => Err(error.clone()),
                None => Ok(message["result"].clone()),
            };
        }
    }
}

/// Makes the account `work` from a key typed sealed.
fn add_work(host: &Hosted, link: &Link) {
    let secret = host.local.link_secret().expect("the host minted a secret");
    let app = App::new(&secret[..]);
    send(
        link,
        &json!({"jsonrpc": "2.0", "id": 1, "method": "accounts/add",
            "params": {"name": "work", "provider": "openai_accounts", "method": "api-key"}}),
    );
    let typed = Typed::Fills(&[("api_key", "sk-test-0123456789")]);
    loop {
        let message = next(link).expect("progress");
        if message["method"] == "_coqui_acp/secret_request" {
            let result = app.answer(&message["params"], &typed).expect("typed");
            send(
                link,
                &json!({"jsonrpc": "2.0", "id": message["id"], "result": result}),
            );
        } else if message["id"] == 1 && message.get("method").is_none() {
            assert!(message.get("error").is_none(), "{message}");
            break;
        }
    }
}

/// A route that is a proxy at `proxy`, which loopback goes through too.
fn route(name: &str, proxy: SocketAddr) -> String {
    format!(
        "[network.routes.{name}]\nprovider = \"manual\"\nsettings = {{ all_proxy = \"http://{proxy}\", no_proxy = [\"<-loopback>\"] }}\n"
    )
}

/// A running host whose own route is one stand-in proxy, with the account `work` and two tables that lend its key.
struct Speaking {
    host: Hosted,
    link: Link,
    origin: (SocketAddr, Asked),
    hosts: Asked,
    accounts: Asked,
    _one: MutexGuard<'static, ()>,
}

impl Speaking {
    /// The host, with the account given the route `account_route` once it is made; none for no route.
    fn start(account_route: Option<&str>) -> Self {
        static ONE: Mutex<()> = Mutex::new(());
        let one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
        let origin = standin();
        let (host_proxy, hosts) = standin();
        let (account_proxy, accounts) = standin();
        let address = origin.0;
        let host = Hosted::start_with_setup(
            |_| {
                format!(
                    "[secrets]\naccounts = \"file\"\n\n[network]\nroute = \"hostway\"\n\n{}\n{}\n[speech.cloud]\nprovider = \"speech_endpoint\"\nurl = \"http://{address}/v1/audio/transcriptions\"\nmodel = \"whisper-1\"\naccount = \"work\"\n\n[say.cloud]\nprovider = \"speech_say_endpoint\"\nurl = \"http://{address}/v1/audio/speech\"\naccount = \"work\"\n",
                    route("hostway", host_proxy),
                    route("corp", account_proxy),
                )
            },
            &[],
        );
        let link = host.local.open("@control").expect("a link");
        add_work(&host, &link);
        if let Some(name) = account_route {
            let file = host.scratch.0.join("canoa.cfg");
            let mut text = std::fs::read_to_string(&file).expect("canoa.cfg");
            let at = text.find("[host.accounts.work]").expect("the account");
            let end = at + text[at..].find('\n').expect("a line") + 1;
            text.insert_str(end, &format!("route = \"{name}\"\n"));
            std::fs::write(&file, text).expect("written");
        }
        Self {
            host,
            link,
            origin,
            hosts,
            accounts,
            _one: one,
        }
    }

    /// Records a moment of silence with `[speech.cloud]` and asks for its text.
    fn dictate(&self) -> Result<Value, Value> {
        let opened = call(&self.link, 10, "speech/open", &json!({"provider": "cloud"}))?;
        let session = &opened["session"];
        call(
            &self.link,
            11,
            "speech/push",
            &json!({"session": session, "audio": "AAAAAAAAAAA="}),
        )?;
        call(
            &self.link,
            12,
            "speech/finish",
            &json!({"session": session}),
        )
    }

    fn say(&self) -> Result<Value, Value> {
        call(
            &self.link,
            20,
            "speech/say",
            &json!({"provider": "cloud", "text": "Hello."}),
        )
    }

    /// That `what` was asked of the account's proxy, and of neither the host's nor the origin itself.
    fn by_the_account(&self, what: &str, answer: &Result<Value, Value>) {
        assert!(
            saw(&self.accounts, what),
            "{what} did not leave by the account's route: {answer:?}, its proxy {:?}, the host's {:?}",
            lines(&self.accounts),
            lines(&self.hosts)
        );
        assert!(!saw(&self.hosts, what), "{:?}", lines(&self.hosts));
        assert!(
            lines(&self.origin.1).is_empty(),
            "{:?}",
            lines(&self.origin.1)
        );
    }
}

#[test]
fn a_recording_for_an_account_is_posted_by_its_route() {
    let speaking = Speaking::start(Some("corp"));
    let heard = speaking.dictate();
    speaking.by_the_account("POST /v1/audio/transcriptions", &heard);
    assert_eq!(heard.expect("heard")["text"], "heard");
    speaking.host.stop();
}

#[test]
fn a_voice_for_an_account_is_asked_by_its_route() {
    let speaking = Speaking::start(Some("corp"));
    let said = speaking.say();
    speaking.by_the_account("POST /v1/audio/speech", &said);
    said.expect("an utterance");
    speaking.host.stop();
}

#[test]
fn the_voice_models_of_an_accounts_key_are_listed_by_its_route() {
    let speaking = Speaking::start(Some("corp"));
    let listed = call(
        &speaking.link,
        30,
        "speech/voices",
        &json!({"provider": "openai:work"}),
    );
    // The stand-in refuses the tunnel to OpenAI, which is as far as the request goes.
    speaking.by_the_account("api.openai.com:443", &listed);
    speaking.host.stop();
}

#[test]
fn speech_for_an_account_whose_route_is_not_known_is_refused_by_name_and_sends_nothing() {
    let speaking = Speaking::start(Some("nowhere"));
    for refused in [speaking.dictate(), speaking.say()] {
        let why = refused.expect_err("refused").to_string();
        assert!(why.contains("route nowhere"), "{why}");
    }
    for asked in [&speaking.hosts, &speaking.accounts, &speaking.origin.1] {
        assert!(
            !lines(asked)
                .iter()
                .any(|line| line.contains("/v1/audio")
                    || line.contains(&speaking.origin.0.to_string())),
            "{:?}",
            lines(asked)
        );
    }
    speaking.host.stop();
}

#[test]
fn speech_for_an_account_without_a_route_leaves_by_the_hosts() {
    let speaking = Speaking::start(None);
    let heard = speaking.dictate();
    let said = speaking.say();
    for what in ["POST /v1/audio/transcriptions", "POST /v1/audio/speech"] {
        assert!(
            saw(&speaking.hosts, what),
            "{heard:?} {said:?} {:?}",
            lines(&speaking.hosts)
        );
    }
    assert!(lines(&speaking.accounts).is_empty());
    speaking.host.stop();
}
