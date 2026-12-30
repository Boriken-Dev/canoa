//! The providers over a vault in memory with settings of the test's own: never the person's.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "files are std's"
)]

use core::time::Duration;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, LazyLock};

use canoa::network::{Network, NetworkSettings, ProxyChoice};
use canoa::reach::NoReach;
use canoa::secret_provider::{Keeping, LockState, Named, SecretProvider, Unlocking};
use canoa_guacara::{GuacaraSecrets, Offered, SWITCHES, built_in, offered};
use coqui_acp_api::ProcessSpawner;
use coqui_acp_api::guatiao::library::{Object, ProviderError, Registry};
use coqui_acp_api::guatiao::{Alloc, Status, Value};
use coqui_acp_harness::LocalSpawner;
use serde_json::json;

const MARKER: &str = "s3cret-marker";

static BUILT_IN: LazyLock<Arc<Registry>> = LazyLock::new(|| built_in().expect("registered"));

fn provider(id: &str) -> Offered {
    let found = offered(&BUILT_IN).into_iter().find(|each| each.id() == id);
    found.expect("offered")
}

fn settings(text: &serde_json::Value) -> Value {
    guatiao_serde::adapt::to_value_in(text, Alloc::rust()).expect("a value")
}

/// A vault in memory as the host makes one: anew for each call. `name` keeps the vaults of the tests apart.
fn open(name: &str, password: Option<&str>) -> GuacaraSecrets {
    open_with(name, password, &[])
}

/// The same with these switches on.
fn open_with(name: &str, password: Option<&str>, on: &[&str]) -> GuacaraSecrets {
    let field = |name: &str, value: &str| json!({"name": name, "value": value});
    let user = json!({"name": "username", "value": "ana", "kind": "text", "public": true});
    let mut table = json!({"items": [
        {"id": "mail", "title": "Work mail", "kind": "login",
         "fields": [user, field("password", MARKER), field("pin", "4711")]},
        {"id": "half#50%", "kind": "token", "fields": [field("token", "odd-name")]},
        {"id": "logon", "kind": "session", "fields": [field("token", MARKER)]},
        {"id": name, "kind": "session", "fields": []},
    ]});
    if let Some(password) = password {
        table["password"] = password.into();
    }
    for switch in on {
        table[*switch] = true.into();
    }
    let vault = provider("guacara-guacara_secrets_memory").open(name, None, &settings(&table));
    vault.expect("opens")
}

fn spawner() -> Object<dyn ProcessSpawner> {
    LocalSpawner::new().into_object()
}

fn get(vault: &GuacaraSecrets, name: &str) -> Result<Option<String>, ProviderError> {
    let held = vault.get(Named::new(name), spawner(), &NoReach)?;
    Ok(held.value.map(|value| value.expose().clone()))
}

fn put(vault: &GuacaraSecrets, name: &str, value: &str) -> Result<(), ProviderError> {
    vault.put(Keeping::new(name, value), spawner(), &NoReach)
}

fn forget(vault: &GuacaraSecrets, name: &str) -> Result<(), ProviderError> {
    vault.forget(Named::new(name), spawner(), &NoReach)
}

fn state(vault: &GuacaraSecrets) -> LockState {
    vault.lock(spawner(), &NoReach).expect("an answer").state
}

fn status<T: core::fmt::Debug>(answer: Result<T, ProviderError>) -> Status {
    let error = answer.expect_err("refused");
    assert!(
        !format!("{error:?}").contains(MARKER),
        "an error with a value"
    );
    error.status
}

#[test]
fn every_provider_of_the_kind_is_offered_with_its_own_settings() {
    let mut ids: Vec<String> = offered(&BUILT_IN).iter().map(Offered::id).collect();
    ids.sort();
    let own = [
        "bitwarden",
        "file",
        "guacara_secrets_memory",
        "remote",
        "system",
    ];
    assert_eq!(ids, own.map(|id| format!("guacara-{id}")));
    for each in offered(&BUILT_IN) {
        assert_eq!(each.info().problem(), None, "{}", each.id());
        assert!(!each.info().needs_person);
        assert!(each.schema().is_some(), "{}", each.id());
    }
    assert!(!provider("guacara-bitwarden").info().can_store);
    assert!(provider("guacara-file").info().can_store);
}

#[test]
fn a_secret_setting_comes_from_another_entry_and_the_identity_from_the_host() {
    let home = Path::new("home");
    for each in offered(&BUILT_IN) {
        let schema = serde_json::to_value(guatiao_serde::Serializable::from(
            each.schema().expect("a schema"),
        ))
        .expect("text");
        let properties = schema["properties"].as_object().expect("settings");
        for (name, field) in properties {
            assert_eq!(
                field["x-sensitive"] == true,
                field["x-from-secret"] == true,
                "{} {name}",
                each.id()
            );
        }
        let settled = each.settled(home);
        assert_eq!(settled.is_some(), each.reaches_out(), "{}", each.id());
        if let Some((setting, file)) = settled {
            assert!(!properties.contains_key(setting), "it is not asked for");
            assert!(Path::new(&file).starts_with(home));
        }
    }
    assert!(provider("guacara-remote").reaches_out());
    assert!(!provider("guacara-file").reaches_out());
}

#[test]
fn settings_that_are_refused_say_so_without_their_value() {
    let far = provider("guacara-remote");
    let refused = far.check(&settings(&json!({"address": "127.0.0.1:1"})));
    assert!(refused.expect_err("no id").contains("peer"));
    let refused = far.check(&settings(&json!({"adress": MARKER})));
    let why = refused.expect_err("no such setting");
    assert!(why.contains("adress") && !why.contains(MARKER), "{why}");
}

#[test]
fn an_item_is_read_by_its_name_and_a_field_after_it() {
    let vault = open("read", None);
    assert_eq!(get(&vault, "mail").unwrap().as_deref(), Some(MARKER));
    assert_eq!(get(&vault, "mail#pin").unwrap().as_deref(), Some("4711"));
    let odd = get(&vault, "half%2350%").unwrap();
    assert_eq!(odd.as_deref(), Some("odd-name"));
}

#[test]
fn an_item_that_is_absent_a_field_that_is_absent_and_a_locked_vault_stay_apart() {
    let vault = open("apart", None);
    assert_eq!(get(&vault, "nothing").unwrap(), None);
    // Never an empty value.
    let field = status(get(&vault, "mail#nothing"));
    assert_eq!(field, Status::GUATIAO_ERR_BAD_VALUE);
    let locked = open("apart", Some("open-sesame"));
    assert_eq!(status(get(&locked, "mail")), Status::GUATIAO_ERR_GONE);
    assert_eq!(status(get(&locked, "nothing")), Status::GUATIAO_ERR_GONE);
}

#[test]
fn a_session_of_a_computer_is_not_given_and_not_listed() {
    let vault = open("session", None);
    assert_eq!(status(get(&vault, "logon")), Status::GUATIAO_ERR_BAD_VALUE);
    let names = vault.names(spawner(), &NoReach).unwrap();
    assert!(
        names.names.is_empty(),
        "nothing is the host's yet: {names:?}"
    );
    let others: Vec<(&str, Option<&str>)> = names
        .others
        .iter()
        .map(|other| (other.name.as_str(), other.summary.as_deref()))
        .collect();
    assert_eq!(
        others,
        [("half%2350%", None), ("mail", Some("Work mail, ana"))]
    );
    assert!(!format!("{names:?}").contains(MARKER));
    for (name, _) in others {
        assert!(
            get(&vault, name).unwrap().is_some(),
            "{name} is read by the name it is listed by"
        );
    }
}

#[test]
fn what_the_host_keeps_is_listed_as_its_own_replaced_and_forgotten() {
    put(&open("keeps", None), "github token", "one").unwrap();
    put(&open("keeps", None), "github token", "two").unwrap();
    let vault = open("keeps", None);
    assert_eq!(get(&vault, "github token").unwrap().as_deref(), Some("two"));
    let names = vault.names(spawner(), &NoReach).unwrap();
    assert_eq!(names.names, ["github token"]);
    assert_eq!(names.others.len(), 2);
    forget(&vault, "github token").unwrap();
    assert_eq!(get(&vault, "github token").unwrap(), None);
    forget(&vault, "github token").unwrap();
}

#[test]
fn an_item_of_the_persons_is_neither_replaced_nor_forgotten() {
    let vault = open("persons", None);
    for refused in [
        put(&vault, "mail", "other"),
        put(&vault, "mail#pin", "1"),
        forget(&vault, "mail"),
    ] {
        assert_eq!(status(refused), Status::GUATIAO_ERR_BAD_VALUE);
    }
    assert_eq!(get(&vault, "mail").unwrap().as_deref(), Some(MARKER));
}

#[test]
fn a_session_is_used_and_listed_where_the_entry_says_so() {
    let vault = open_with("sessions on", None, &["use_sessions"]);
    assert_eq!(get(&vault, "logon").unwrap().as_deref(), Some(MARKER));
    let names = vault.names(spawner(), &NoReach).unwrap();
    assert!(names.others.iter().any(|other| other.name == "logon"));
    assert_eq!(
        status(put(&vault, "logon", "other")),
        Status::GUATIAO_ERR_BAD_VALUE,
        "that is the other switch"
    );
}

#[test]
fn an_item_of_the_persons_is_replaced_and_forgotten_where_the_entry_says_so() {
    let vault = open_with("others on", None, &["change_others"]);
    put(&vault, "mail", "other").unwrap();
    put(&vault, "mail#pin", "1").unwrap();
    assert_eq!(get(&vault, "mail").unwrap().as_deref(), Some("other"));
    assert_eq!(get(&vault, "mail#pin").unwrap().as_deref(), Some("1"));
    let names = vault.names(spawner(), &NoReach).unwrap();
    assert!(names.names.is_empty(), "it is still not the host's");
    assert_eq!(
        status(put(&vault, "nothing#pin", "1")),
        Status::GUATIAO_ERR_BAD_VALUE
    );
    assert_eq!(
        status(forget(&vault, "logon")),
        Status::GUATIAO_ERR_BAD_VALUE,
        "a session is the other switch's"
    );
    forget(&vault, "mail").unwrap();
    assert_eq!(get(&vault, "mail").unwrap(), None);
}

#[test]
fn what_is_held_back_says_which_setting_lets_it_and_the_form_has_it() {
    let vault = open("held back", None);
    let why =
        |answer: Result<(), ProviderError>| answer.expect_err("held back").message().to_owned();
    assert!(why(put(&vault, "mail", "x")).contains("change_others"));
    assert!(why(get(&vault, "logon").map(drop)).contains("use_sessions"));
    for each in offered(&BUILT_IN) {
        let schema = guatiao_serde::Serializable::from(each.schema().expect("a schema"));
        let schema = serde_json::to_value(schema).expect("text");
        for switch in SWITCHES {
            let field = &schema["properties"][switch.name];
            let has = each.reaches_out() || switch.name != "ask_for_agents";
            assert_eq!(
                field["default"] == false,
                has,
                "{} {}",
                each.id(),
                switch.name
            );
        }
    }
    let far = provider("guacara-remote");
    assert!(!far.asks_for_agents(&settings(&json!({}))));
    assert!(far.asks_for_agents(&settings(&json!({"ask_for_agents": true}))));
    let wrong = provider("guacara-file").check(&settings(&json!({"use_sessions": "yes"})));
    assert!(wrong.expect_err("not a word").contains("use_sessions"));
}

#[test]
fn a_vault_unlocked_for_one_call_is_open_for_the_next_and_not_for_other_settings() {
    let vault = || open("unlocked", Some("open-sesame"));
    let lock = vault().lock(spawner(), &NoReach).unwrap();
    assert_eq!(lock.state, LockState::Locked);
    assert!(lock.takes_secret);
    let wrong = vault().unlock(Unlocking::with("guess"), spawner(), &NoReach);
    assert_eq!(status(wrong), Status::GUATIAO_ERR_BAD_VALUE);
    assert_eq!(state(&vault()), LockState::Locked);
    let right = Unlocking::with("open-sesame");
    vault().unlock(right, spawner(), &NoReach).unwrap();
    assert_eq!(state(&vault()), LockState::Unlocked);
    assert_eq!(get(&vault(), "mail").unwrap().as_deref(), Some(MARKER));
    let other = open("unlocked too", Some("open-sesame"));
    assert_eq!(state(&other), LockState::Locked);
}

/// A file of the test's own, removed with its folder.
struct Dir(std::path::PathBuf);

impl Dir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("canoa-guacara-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a directory");
        Self(dir)
    }

    fn vault(&self, place: &str, file: &str) -> GuacaraSecrets {
        let path = self.0.join(file).to_string_lossy().into_owned();
        let vault = provider("guacara-file").open(
            place,
            None,
            &settings(&json!({"path": path, "create": true})),
        );
        vault.expect("opens")
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_sealed_file_is_made_by_the_password_it_is_first_unlocked_with() {
    let dir = Dir::new("made");
    let vault = || dir.vault("made", "mine.sealed");
    let lock = vault().lock(spawner(), &NoReach).unwrap();
    assert!(lock.state == LockState::Locked && lock.takes_secret && lock.makes_store);
    assert!(!dir.0.join("mine.sealed").exists(), "asking makes nothing");
    let empty = vault().unlock(Unlocking::with(""), spawner(), &NoReach);
    empty.expect_err("no password");
    assert!(!dir.0.join("mine.sealed").exists());
    vault()
        .unlock(Unlocking::with("open-sesame"), spawner(), &NoReach)
        .unwrap();
    assert_eq!(state(&vault()), LockState::Unlocked);
    put(&vault(), "api", MARKER).unwrap();
    assert_eq!(get(&vault(), "api").unwrap().as_deref(), Some(MARKER));

    // Closed, it is a vault like any other: the password opens it and makes nothing.
    canoa_guacara::close("made");
    let lock = vault().lock(spawner(), &NoReach).unwrap();
    assert!(lock.state == LockState::Locked && lock.takes_secret && !lock.makes_store);
    let wrong = vault().unlock(Unlocking::with("guess"), spawner(), &NoReach);
    assert_eq!(status(wrong), Status::GUATIAO_ERR_BAD_VALUE);
    vault()
        .unlock(Unlocking::with("open-sesame"), spawner(), &NoReach)
        .unwrap();
    assert_eq!(get(&vault(), "api").unwrap().as_deref(), Some(MARKER));
}

#[test]
fn an_entry_whose_settings_change_lets_go_of_the_vault_it_had_open() {
    let dir = Dir::new("changed");
    let open = |place: &str, file: &str| dir.vault(place, file);
    open("mine", "one.sealed")
        .unlock(Unlocking::with("open-sesame"), spawner(), &NoReach)
        .unwrap();
    assert_eq!(state(&open("mine", "one.sealed")), LockState::Unlocked);
    assert_eq!(
        state(&open("another", "one.sealed")),
        LockState::Locked,
        "what one entry has open is not open for another"
    );
    assert_eq!(state(&open("mine", "two.sealed")), LockState::Locked);
    assert_eq!(state(&open("mine", "one.sealed")), LockState::Locked);
}

#[test]
fn the_vault_used_longest_ago_is_the_one_let_go_when_there_are_too_many() {
    // The vaults in use are the whole program's: another test's could take the place of one of these.
    let own = "CANOA_TEST_MANY_VAULTS";
    if std::env::var_os(own).is_none() {
        let test = std::thread::current().name().expect("named").to_owned();
        let run = std::process::Command::new(std::env::current_exe().expect("this program"))
            .args(["--exact", &test, "--nocapture"])
            .env(own, "1")
            .output()
            .expect("runs");
        let said = String::from_utf8_lossy(&run.stdout);
        assert!(run.status.success() && said.contains("1 passed"), "{said}");
        return;
    }
    let vault = |at: usize| open(&format!("many-{at}"), Some("open-sesame"));
    for at in 0..32 {
        let opened = vault(at).unlock(Unlocking::with("open-sesame"), spawner(), &NoReach);
        opened.expect("unlocked");
    }
    // The first is used again, so the second is now the one used longest ago.
    assert_eq!(state(&vault(0)), LockState::Unlocked);
    assert_eq!(state(&vault(32)), LockState::Locked, "one more, and new");
    for at in [0, 2, 31] {
        assert_eq!(state(&vault(at)), LockState::Unlocked, "{at}");
    }
    assert_eq!(state(&vault(1)), LockState::Locked, "it was let go");
}

#[test]
fn a_machine_is_named_by_any_address_it_can_be_reached_at() {
    let far = provider("guacara-remote");
    let peer = format!("sha256:{}", "0".repeat(64));
    let check = |address: &str| far.check(&settings(&json!({"address": address, "peer": peer})));
    for address in [
        "tcp://vault.example.org:7722",
        "vault.example.org:7722",
        "ws://vault.example.org:7722",
        "wss://vault.example.org/vaults",
        "webtransport://vault.example.org:7722",
        "serial://COM3",
    ] {
        assert_eq!(check(address), Ok(()), "{address}");
    }
    for address in ["ftp://vault.example.org", "tcp://vault.example.org"] {
        assert!(check(address).is_err(), "{address}");
    }
    assert_eq!(far.address_setting(), Some("address"));
    assert_eq!(provider("guacara-file").address_setting(), None);
}

/// A proxy that says what it was asked, and answers that the sign-in is refused.
fn proxy() -> (String, Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = format!("http://{}", listener.local_addr().expect("bound"));
    let (told, asked) = channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let mut seen = String::new();
            let mut part = [0_u8; 4096];
            loop {
                let count = stream.read(&mut part).unwrap_or(0);
                seen.push_str(&String::from_utf8_lossy(&part[..count]));
                if count == 0 || seen.contains("deviceIdentifier=") {
                    break;
                }
                if seen.starts_with("CONNECT") && seen.ends_with("\r\n\r\n") {
                    let _ = stream.write_all(b"HTTP/1.1 200 OK\r\n\r\n");
                }
            }
            let _ = stream.write_all(
                b"HTTP/1.1 400 Bad Request\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{}",
            );
            let _ = told.send(seen);
        }
    });
    (address, asked)
}

#[test]
fn a_server_is_reached_through_the_network_of_whoever_asks_and_sees_one_device() {
    let dir = Dir::new("device");
    let (address, asked) = proxy();
    let mut through = NetworkSettings::default();
    through.proxy = ProxyChoice::Proxy(address);
    through.no_proxy = Some(Vec::new());
    let network = Arc::new(Network::new(&through).expect("a network"));
    let entry = settings(&json!({
        "server": "http://vault.example.test", "allow_http": true, "email": "ana@example.test",
        "password": MARKER, "client_id": "user.1", "client_secret": "key",
    }));
    let bitwarden = provider("guacara-bitwarden");
    bitwarden.check(&entry).expect("good settings");
    let file = dir.0.join("guacara-installation");
    assert!(!file.exists(), "a check keeps nothing");
    let device = |place: &str| {
        let vault = bitwarden.open(place, Some(&dir.0), &entry).expect("opens");
        let refused = Network::within(Arc::clone(&network), || vault.names(spawner(), &NoReach));
        let why = refused.expect_err("the sign-in is refused");
        assert!(!why.message().contains(MARKER), "{}", why.message());
        let seen = asked.recv_timeout(Duration::from_secs(10)).expect("asked");
        assert!(seen.contains("vault.example.test"), "{seen}");
        let (_, after) = seen.split_once("deviceIdentifier=").expect("an id");
        after.chars().take(36).collect::<String>()
    };
    let first = device("one");
    let kept = std::fs::read_to_string(&file).expect("kept");
    assert_eq!(first, kept.trim());
    assert_eq!(first, device("two"), "another start of the program");
}

/// A server whose sign-in ends with `answer`, and how many sign-ins it had.
fn signs_in_with(answer: &'static str) -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = format!("http://{}", listener.local_addr().expect("bound"));
    let count = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&count);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let mut seen = String::new();
            let mut part = [0_u8; 4096];
            let is_whole = |seen: &str| {
                seen.split_once("\r\n\r\n").is_some_and(|(head, body)| {
                    let head = head.to_ascii_lowercase();
                    let length = head.split("content-length:").nth(1);
                    let length = length.and_then(|rest| rest.lines().next()?.trim().parse().ok());
                    body.len() >= length.unwrap_or(0)
                })
            };
            while !is_whole(&seen) {
                match stream.read(&mut part) {
                    Ok(count) if count > 0 => {
                        seen.push_str(&String::from_utf8_lossy(&part[..count]));
                    }
                    _ => break,
                }
            }
            let (status, body) = if seen.contains("/connect/token") {
                counted.fetch_add(1, Ordering::SeqCst);
                ("400 Bad Request", answer)
            } else {
                ("200 OK", r#"{"kdf":0,"kdfIterations":600000}"#)
            };
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    (address, count)
}

#[test]
fn what_does_not_finish_the_sign_in_is_sent_once_however_often_the_page_asks() {
    let mut direct = NetworkSettings::default();
    direct.proxy = ProxyChoice::None;
    let network = Arc::new(Network::new(&direct).expect("a network"));
    let texts = canoa::texts::in_language("es", canoa_guacara::SPANISH);
    let spanish = canoa::texts::table(&texts, "es").expect("Spanish");
    let is_exact = |text: &str| spanish.contains_key(text);
    let two_step =
        r#"{"error":"invalid_grant","twoFactorProviders":["0"],"twoFactorProviders2":{"0":null}}"#;
    for (place, answer, says) in [
        ("two-step", two_step, "with an API key"),
        (
            "wrong",
            r#"{"error":"invalid_grant"}"#,
            "does not open the vault",
        ),
        (
            "key",
            r#"{"error":"invalid_client"}"#,
            "refused the API key",
        ),
    ] {
        let (server, count) = signs_in_with(answer);
        let mut entry = json!({
            "server": server, "allow_http": true, "email": "ana@example.test", "password": MARKER,
        });
        if place == "key" {
            entry["client_id"] = "user.1".into();
            entry["client_secret"] = "key".into();
        }
        let entry = settings(&entry);
        let sign_ins = || count.load(Ordering::SeqCst);
        Network::within(Arc::clone(&network), || {
            for _ in 0..2 {
                // The host opens the entry anew for each question.
                let vault = || {
                    let opened = provider("guacara-bitwarden").open(place, None, &entry);
                    opened.expect("opens")
                };
                let listed = vault().names(spawner(), &NoReach).expect_err("locked");
                assert!(listed.message().contains(says), "{}", listed.message());
                assert!(is_exact(listed.message()), "{}", listed.message());
                for _ in 0..2 {
                    let lock = vault().lock(spawner(), &NoReach).expect("an answer");
                    assert_eq!(lock.state, LockState::Locked);
                    assert!(lock.takes_secret, "the person can unlock it");
                    let why = lock.why.expect("a reason");
                    assert!(why.contains(says) && is_exact(&why), "{why}");
                }
            }
            assert_eq!(sign_ins(), 1, "{place}");
            let asked = provider("guacara-bitwarden").open(place, None, &entry);
            let typed = asked
                .expect("opens")
                .unlock(Unlocking::with(MARKER), spawner(), &NoReach);
            assert_eq!(
                status(typed) == Status::GUATIAO_ERR_BAD_VALUE,
                place == "wrong"
            );
            assert_eq!(sign_ins(), 2, "the person asked for it");
        });
    }
}

#[test]
fn an_entry_that_names_a_machine_says_what_this_program_is_known_as_there() {
    let dir = Dir::new("known");
    let far = provider("guacara-remote");
    let known = |entry: serde_json::Value| far.known_as(&dir.0, &settings(&entry));
    assert_eq!(
        known(json!({})),
        None,
        "on this computer the system says who asks"
    );
    assert!(!dir.0.join("guacara-identity.pem").exists());
    let there =
        json!({"address": "tcp://127.0.0.1:1", "peer": format!("sha256:{}", "0".repeat(64))});
    let id = known(there.clone()).expect("a machine").expect("a key");
    assert!(id.starts_with("sha256:"), "{id}");
    assert_eq!(known(there.clone()), Some(Ok(id.clone())), "it stays");
    let mut own = there;
    own["identity"] = dir.0.join("own.pem").to_string_lossy().into();
    assert_ne!(
        known(own),
        Some(Ok(id)),
        "a key the entry names is the one it shows"
    );
    assert!(
        provider("guacara-file")
            .known_as(&dir.0, &settings(&json!({})))
            .is_none()
    );
}

/// Each text a person can be shown has a Spanish word: a text with a value in it is looked up by its key.
#[test]
fn what_the_settings_say_is_said_in_spanish_too() {
    let texts = canoa::texts::in_language("es", canoa_guacara::SPANISH);
    let table = canoa::texts::table(&texts, "es").expect("Spanish");
    let mut missing = Vec::new();
    for vaults in offered(&BUILT_IN) {
        if vaults.id().ends_with("_memory") {
            continue;
        }
        let info = vaults.info();
        let help = info.description.as_deref();
        let shown = canoa::texts::of_description(&info.title, help, vaults.schema(), None);
        missing.extend(shown.into_iter().filter(|text| {
            !table.contains_key(text) && !canoa::texts::is_literal(text) && text != "Bitwarden"
        }));
    }
    assert!(missing.is_empty(), "no Spanish for {missing:#?}");
    let not = "the setting use_sessions is true or false";
    assert!(canoa::texts::said(table, not).is_some_and(|said| said.contains("use_sessions")));
}
