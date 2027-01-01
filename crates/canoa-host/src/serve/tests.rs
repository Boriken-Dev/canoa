use alloc::collections::BTreeSet;
use alloc::sync::Arc;
use std::ffi::OsString;
use std::sync::Mutex;

use coqui_peer::storage::Folder;
use coqui_peer_webcrypto::TrustStore;

use super::accounts::HARNESS_MAX_REQUESTS;
use super::admission::{page_grants, reaches_control, read_admitted, write_admitted};
use super::bind::provider_args;
use super::{Agents, harness_settings, keeps_key_in_environment, private_starter};
use crate::config::{Config, EntryKind};
use crate::{control, delegate, kind};

#[test]
fn the_admitted_keys_that_are_kept_are_those_the_store_still_accepts_and_the_secret_asked_for_since_is_respected()
 {
    use coqui_peer_webcrypto::KeyMaterial;
    let dir =
        crate::test_isolation::temp_dir().join(format!("canoa-admitted-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("trust")).expect("a folder");
    let store = TrustStore::open(Folder::at(dir.join("trust")));
    let key = |tag: u8| KeyMaterial::new("noise", "PUBLIC KEY", vec![tag; 32]).expect("a key");
    let (kept, taken_away) = (key(1), key(2));
    store.accept_key(&kept).expect("accepted");
    let db = crate::host_db::HostDb::open(Some(&dir)).expect("the state database");
    let keys = [kept.id(), taken_away.id()];

    assert!(
        read_admitted(&db, false, &store).is_empty(),
        "no row holds none"
    );
    for key in &keys {
        write_admitted(&db, false, key).expect("written");
    }
    assert_eq!(
        read_admitted(&db, false, &store),
        BTreeSet::from([kept.id()]),
        "a key the trust store no longer accepts is not held again"
    );
    assert!(
        read_admitted(&db, true, &store).is_empty(),
        "keys admitted when no secret was asked for are not held once one is"
    );
    write_admitted(&db, true, &kept.id()).expect("written");
    assert_eq!(
        read_admitted(&db, true, &store),
        BTreeSet::from([kept.id()])
    );
    assert_eq!(
        read_admitted(&db, false, &store),
        BTreeSet::from([kept.id()]),
        "a secret asked for then is more than is asked for now"
    );
    // A second handle on the same file, as another process of the home holds it, reads the same.
    let beside = crate::host_db::HostDb::open(Some(&dir)).expect("opened beside");
    assert_eq!(
        read_admitted(&beside, true, &store),
        BTreeSet::from([kept.id()])
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_admitted_page_is_given_the_services_only_when_one_has_something_to_give() {
    let grants = |text: &str| {
        let config = Config::from_str_in(text, std::path::Path::new("/canoa")).expect("parses");
        let services =
            crate::services::Services::new(crate::services::standin::TestHost::over(text, &[]));
        let given = page_grants(&config, &services);
        let offered = services
            .extras()
            .iter()
            .any(|extra| extra.offered(&given, false));
        (given, offered)
    };
    let account = "[host.services.mail.accounts.desktop]\nbackend = \"outlook\"\n";
    let (given, offered) = grants(account);
    assert!(given.contains(&control::Grant::Services) && offered);
    assert!(
        config_default().is_subset(&given),
        "what a browser key holds, it still holds"
    );
    let (given, offered) = grants("");
    assert!(!given.contains(&control::Grant::Services) && !offered);
    let (given, offered) = grants(&format!("[host.services.mail]\ntools = false\n{account}"));
    assert!(!given.contains(&control::Grant::Services) && !offered);
    let (given, _) = grants(&format!(
        "[host.native]\ncontrol = [\"ledger.read\"]\n{account}"
    ));
    assert!(given.contains(&control::Grant::Services));
}

fn config_default() -> BTreeSet<control::Grant> {
    crate::config::NativeConfig::default_control()
}

#[test]
fn a_tasks_connection_cannot_open_the_control_channel_and_this_process_can() {
    let task = delegate::ChildContext {
        principal: delegate::Principal::Owner,
        roots: Vec::new(),
        depth: 1,
        parent_session: None,
        env: delegate::TaskEnv::default(),
        task: None,
    };
    assert!(reaches_control(control::NAME, None));
    assert!(!reaches_control(control::NAME, Some(&task)));
    assert!(!reaches_control("Claude", None));
}

#[test]
fn a_built_in_harness_keeps_the_request_limit_the_host_always_had_unless_the_entry_sets_one() {
    let config = Config::from_str_in(
        "[host.agents.a]\nharness = \"claude\"\n[host.agents.b]\nharness = \"codex\"\nsettings = { max_requests = 8 }\n",
        std::path::Path::new("/canoa"),
    )
    .expect("parses");
    let limit = |name: &str| {
        let entry = config.entry(name).expect("there");
        let EntryKind::Harness {
            harness,
            executable,
            options,
            settings,
            ..
        } = &entry.kind
        else {
            panic!("a harness");
        };
        harness_settings(
            &crate::kind::registry(None).expect("bundled"),
            entry,
            harness,
            executable.as_ref(),
            options,
            settings.as_ref(),
        )
        .to_json()["max_requests"]
            .clone()
    };
    assert_eq!(limit("a"), serde_json::json!(HARNESS_MAX_REQUESTS));
    assert_eq!(limit("b"), serde_json::json!(8));
}

#[test]
fn a_harness_is_given_two_minutes_for_its_first_answer_unless_its_entry_says() {
    let config = Config::from_str_in(
        "[host.agents.a]\nharness = \"claude\"\n[host.agents.b]\nharness = \"codex\"\n\
         [host.agents.c]\nharness = \"claude\"\nsettings = { initialize_timeout_ms = 5000 }\n",
        std::path::Path::new("/canoa"),
    )
    .expect("parses");
    let registry = crate::kind::registry(None).expect("bundled");
    for (name, first) in [("a", 120_000), ("b", 120_000), ("c", 5_000)] {
        let entry = config.entry(name).expect("there");
        let EntryKind::Harness {
            harness,
            executable,
            options,
            settings,
            ..
        } = &entry.kind
        else {
            panic!("a harness");
        };
        let map = harness_settings(
            &registry,
            entry,
            harness,
            executable.as_ref(),
            options,
            settings.as_ref(),
        )
        .to_json();
        assert_eq!(
            map["initialize_timeout_ms"],
            serde_json::json!(first),
            "{name}"
        );
        // A later request keeps the provider's own limit.
        assert_eq!(map.get("request_timeout_ms"), None, "{name}");
    }
}

#[test]
fn opencodes_settings_are_its_program_and_its_limits_and_none_of_the_access_keys() {
    let config = Config::from_str_in(
        "[host.agents.o]
harness = \"opencode\"
executable = \"opencode\"
settings = { replay_max_bytes = 4096 }
",
        std::path::Path::new("/canoa"),
    )
    .expect("parses");
    let entry = config.entry("o").expect("there");
    let EntryKind::Harness {
        harness,
        executable,
        options,
        settings,
        ..
    } = &entry.kind
    else {
        panic!("a harness");
    };
    let map = harness_settings(
        &crate::kind::registry(None).expect("bundled"),
        entry,
        harness,
        executable.as_ref(),
        options,
        settings.as_ref(),
    );
    let map = map.to_json();
    assert_eq!(map["executable"], serde_json::json!("opencode"));
    assert_eq!(map["max_requests"], serde_json::json!(HARNESS_MAX_REQUESTS));
    assert_eq!(map["replay_max_bytes"], serde_json::json!(4096));
    for key in ["access", "allow_client_access", "allow_bypass", "modes"] {
        assert!(!map.contains_key(key), "{key} reached the stdio provider");
    }
}

#[test]
fn a_harness_whose_provider_declares_the_access_keys_is_given_them() {
    let config = Config::from_str_in(
        "[host.agents.c]\nharness = \"claude\"\n",
        std::path::Path::new("/canoa"),
    )
    .expect("parses");
    let entry = config.entry("c").expect("there");
    let EntryKind::Harness {
        harness,
        executable,
        options,
        settings,
        ..
    } = &entry.kind
    else {
        panic!("a harness");
    };
    let map = harness_settings(
        &crate::kind::registry(None).expect("bundled"),
        entry,
        harness,
        executable.as_ref(),
        options,
        settings.as_ref(),
    );
    let map = map.as_map();
    for key in ["access", "allow_client_access", "allow_bypass", "modes"] {
        assert!(map.contains_key(key), "{key} did not reach the provider");
    }
}

/// The settings `[host.warm]` makes of the entry `text` defines.
fn warmed(text: &str, warm: &str) -> serde_json::Map<String, serde_json::Value> {
    let config = Config::from_str_in(
        &format!(
            "{text}
[host.warm]
{warm}
"
        ),
        std::path::Path::new("/canoa"),
    )
    .expect("parses");
    let entry = config.entries.first().expect("an entry");
    let EntryKind::Harness {
        harness,
        executable,
        options,
        settings,
        ..
    } = &entry.kind
    else {
        panic!("a harness");
    };
    let registry = crate::kind::registry(None).expect("bundled");
    let map = harness_settings(
        &registry,
        entry,
        harness,
        executable.as_ref(),
        options,
        settings.as_ref(),
    );
    super::accounts::with_warm(&registry, harness, config.warm, map).to_json()
}

#[test]
fn host_warm_reaches_the_providers_that_declare_the_keys_and_the_entrys_own_settings_win() {
    let map = warmed(
        "[host.agents.c]
harness = \"claude\"
",
        "ahead = 2
idle = 60",
    );
    assert_eq!(map["warm_ahead"], serde_json::json!(2));
    assert_eq!(map["warm_idle_ms"], serde_json::json!(60_000));
    let own = warmed(
        "[host.agents.c]
harness = \"codex\"
settings = { warm_ahead = 0 }
",
        "ahead = 2",
    );
    assert_eq!(own["warm_ahead"], serde_json::json!(0), "the entry's own");
    assert_eq!(own["warm_idle_ms"], serde_json::json!(300_000));
    let stdio = warmed(
        "[host.agents.o]
harness = \"opencode\"
executable = \"opencode\"
",
        "ahead = 2",
    );
    assert!(
        !stdio.contains_key("warm_ahead"),
        "a provider that declares no such key is given none"
    );
}

#[test]
fn a_setting_is_declared_by_the_provider_that_takes_it_and_by_no_other() {
    assert!(matches!(
        crate::vendors::declares(None, "claude", "setting_sources"),
        Ok(true)
    ));
    assert!(matches!(
        crate::vendors::declares(None, "codex", "setting_sources"),
        Ok(false)
    ));
    assert!(matches!(
        crate::vendors::declares(None, "opencode", "modes"),
        Ok(false)
    ));
    assert!(matches!(
        crate::vendors::declares(None, "nobody", "modes"),
        Ok(false)
    ));
}

#[test]
fn stopping_the_host_ends_an_agent_started_for_a_reading_and_refuses_the_next() {
    let agents = Arc::new(Mutex::new(Agents::default()));
    let starter = private_starter(&agents, crate::config::DEFAULT_MAX_MESSAGE_BYTES);
    let (program, args): (OsString, Vec<OsString>) = if cfg!(windows) {
        (
            "ping".into(),
            vec!["-n".into(), "60".into(), "127.0.0.1".into()],
        )
    } else {
        ("sleep".into(), vec!["60".into()])
    };
    let (agent, _forget) = (starter.0)(&program, &args)
        .expect("it starts")
        .expect("the host is not stopping");
    assert_eq!(agents.lock().expect("lock").running.len(), 1);
    assert!(
        agent.try_status().expect("status").is_none(),
        "it is running"
    );
    super::end_all(&agents, None);
    let until = std::time::Instant::now() + core::time::Duration::from_secs(10);
    while agent.try_status().expect("status").is_none() && std::time::Instant::now() < until {
        std::thread::sleep(core::time::Duration::from_millis(50));
    }
    assert!(
        agent.try_status().expect("status").is_some(),
        "stopping the host ended it"
    );
    assert!(
        (starter.0)(&program, &args).expect("no error").is_none(),
        "none starts while the host stops"
    );
}

#[test]
fn a_provider_command_line_holds_no_setting() {
    let config = Config::from_str_in(
        "[host.providers.p]\nsource = \"s\"\nprovider = \"p\"\n[host.providers.p.source_settings]\npaths = [\"SECRET-1\"]\n[host.providers.p.settings]\nkey = \"SECRET-2\"\n",
        std::path::Path::new("/canoa"),
    )
    .expect("parses");
    let entry = &config.entries[0];
    let EntryKind::Provider {
        origin,
        provider,
        directory,
        max_sessions,
        ..
    } = &entry.kind
    else {
        panic!("a provider");
    };
    let args = provider_args(&[], entry, origin, provider, directory, *max_sessions);
    assert!(
        args.iter().any(|arg| arg == "--settings-on-stdin"),
        "{args:?}"
    );
    assert!(
        !args
            .iter()
            .any(|arg| arg.to_string_lossy().contains("SECRET")),
        "{args:?}"
    );
}

/// An offered account of the kind `k`, which keeps nothing in a directory.
fn offered(provides: &[&str], endpoint: bool) -> kind::Offered {
    let mut info = coqui_acp_api::AccountKindInfo::new("k", "K").provides(provides.iter().copied());
    if endpoint {
        info.endpoints =
            vec![coqui_acp_api::EndpointSlot::new(coqui_acp_api::MODEL_API).key("base_url")];
    }
    let account = crate::config::AccountConfig {
        owner: None,
        kind: "k".to_owned(),
        id: "id".to_owned(),
        settings: None,
        route: None,
        keeping: crate::config::AccountKeeping::default(),
    };
    ("a".to_owned(), account, info)
}

#[test]
fn a_key_another_provider_made_is_a_key_in_the_environment_whatever_its_kind_says_of_an_address() {
    // Its own provider's key says it by its address; an API standard's account made elsewhere says it by what it provides.
    let mut lists_k = coqui_acp_api::AccountCatalog::new();
    lists_k
        .kinds
        .push(coqui_acp_api::AccountKindInfo::new("k", "K"));
    let lists_nothing = coqui_acp_api::AccountCatalog::new();
    assert!(keeps_key_in_environment(
        &crate::makers::Makers::default(),
        &[offered(&["anthropic-api"], true)],
        ("claude", Some(&lists_k))
    ));
    assert!(!keeps_key_in_environment(
        &crate::makers::Makers::default(),
        &[offered(&["claude-code"], false)],
        ("claude", Some(&lists_k))
    ));
    assert!(keeps_key_in_environment(
        &crate::makers::Makers::default(),
        &[offered(&["anthropic-api"], false)],
        ("pi", Some(&lists_nothing))
    ));
    assert!(!keeps_key_in_environment(
        &crate::makers::Makers::default(),
        &[offered(&["pi"], false)],
        ("claude", Some(&lists_k))
    ));
}

/// A program `cargo build -p canoa-host --examples` made.
fn built_example(name: &str) -> std::path::PathBuf {
    let tests = std::env::current_exe().expect("the test knows where it is");
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    tests
        .ancestors()
        .skip(1)
        .map(|dir| dir.join("examples").join(&file))
        .find(|file| file.is_file())
        .expect("built by `cargo build -p canoa-host --examples`")
}

/// Claude Code is run inside the host, with a profile and without one: each way, a turn holds the host under its entry's name
/// for as long as it runs, the wait for the person's answer included.
#[test]
fn a_turn_of_a_harness_counts_while_it_waits_for_its_answer() {
    use cabuya::auth::{Identity, Method};
    use serde_json::{Value, json};

    crate::isolated();
    let dir = crate::test_isolation::temp_dir().join(format!("canoa-turns-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("work")).expect("a folder");
    let claude = dir.join(format!("claude{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(built_example("harness_standin"), &claude).expect("the stand-in is copied");
    let claude = claude.display();
    let config = Config::from_str_in(
        &format!(
            "[host.agents.counted-plain]\nharness = \"claude\"\nexecutable = '{claude}'\n\
             [host.agents.counted-profiled]\nharness = \"claude\"\nexecutable = '{claude}'\nprofiles = [\"main\"]\n\
             [host.profiles.main]\ncontext = {{ text = \"Context.\" }}\n"
        ),
        &dir,
    )
    .expect("a configuration");
    let identity = Identity::generate(Method::Noise).expect("a key");
    let store = crate::Home::at(&dir).store();
    let options = crate::ServeOptions::new("canoa").with_state_dir(&dir);
    let serving = crate::Serving::bind(&config, identity, store, &options).expect("bound");
    let (local, stopper) = (serving.local(), serving.stopper());
    let running = std::thread::spawn(move || serving.run());

    let cwd = dir.join("work").to_string_lossy().into_owned();
    let mut uncounted = Vec::new();
    for entry in ["counted-plain", "counted-profiled"] {
        let link = local.open(entry).expect("a link");
        let ask = |id: u64, method: &str, params: Value| {
            let message = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
            link.send(message.to_string().as_bytes()).expect("sent");
        };
        let next = |wanted: &dyn Fn(&Value) -> bool| -> Value {
            loop {
                let message = link
                    .receive(Some(core::time::Duration::from_secs(60)))
                    .expect("in time")
                    .expect("the link stays");
                let message: Value = serde_json::from_slice(&message).expect("JSON");
                if wanted(&message) {
                    return message;
                }
            }
        };
        let answer =
            |id: u64| next(&|message| message.get("method").is_none() && message["id"] == id);
        ask(
            1,
            "initialize",
            json!({"protocolVersion": 1, "clientCapabilities": {}}),
        );
        answer(1);
        ask(2, "session/new", json!({"cwd": cwd, "mcpServers": []}));
        let opened = answer(2);
        let session = &opened["result"]["sessionId"];
        assert!(session.is_string(), "{opened}");
        ask(
            3,
            "session/prompt",
            json!({"sessionId": session, "prompt": [{"type": "text", "text": "write it"}]}),
        );
        next(&|message| message["method"] == "session/request_permission");
        let activity = crate::activity::ledger().activity();
        let counted = activity.reasons.iter().any(|reason| {
            reason.kind == "turn"
                && reason
                    .detail
                    .as_deref()
                    .is_some_and(|names| names.split(", ").any(|name| name == entry))
        });
        if !counted {
            uncounted.push(format!("{entry}: {activity:?}"));
        }
        link.close();
    }
    stopper.stop();
    let _ = running.join();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(uncounted.is_empty(), "not counted: {uncounted:#?}");
}

/// An application's own host is stopped by its stopper and waited for, with no process that ends around it: a linked program
/// that reads nothing of an answer larger than a stream's window holds up neither.
/// A serving host with the echo agent on a loopback port, in a folder of its own.
fn echo_host(name: &str) -> (std::path::PathBuf, crate::Serving) {
    use cabuya::auth::{Identity, Method};

    crate::isolated();
    let dir = crate::test_isolation::temp_dir().join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("work")).expect("a folder");
    let agent = built_example("stdio_agent");
    let config = Config::from_str_in(
        &format!(
            "[host.agents.echo]\nprogram = '{}'\nlisten = \"127.0.0.1:0\"\n",
            agent.display()
        ),
        &dir,
    )
    .expect("a configuration");
    let identity = Identity::generate(Method::Noise).expect("a key");
    let store = TrustStore::open(Folder::at(dir.join("peers").join("peers")));
    let options = crate::ServeOptions::new(&agent).with_state_dir(&dir);
    let serving = crate::Serving::bind(&config, identity, store, &options).expect("bound");
    (dir, serving)
}

/// Stops `serving` and says how long [`crate::Serving::run`] took to return.
fn stop_time(serving: crate::Serving, before: impl FnOnce()) -> core::time::Duration {
    let stopper = serving.stopper();
    let (ran, returned) = std::sync::mpsc::channel();
    let running = std::thread::spawn(move || {
        serving.run();
        let _ = ran.send(());
    });
    before();
    let asked = std::time::Instant::now();
    // On its own thread, as this one is timing `run`: the call itself also waits for what other tests of this process keep ready.
    let stopping = std::thread::spawn(move || stopper.stop());
    returned
        .recv_timeout(core::time::Duration::from_secs(60))
        .expect("`run` returns");
    let took = asked.elapsed();
    running.join().expect("the serving thread");
    stopping.join().expect("the stopping thread");
    took
}

/// What a stop with nothing busy stays under: one that something holds waits its whole limit out. A stop also ends the programs
/// this process keeps ready, so a test that times one has a process of its own.
const IDLE_STOP: core::time::Duration = super::STOP_LIMIT;

/// The way in that an application, or a part of the host, keeps holds none of the host's files.
#[test]
fn a_way_in_that_is_kept_holds_none_of_the_hosts_files() {
    if !crate::own_process_tests::in_a_process_of_its_own(
        module_path!(),
        "a_way_in_that_is_kept_holds_none_of_the_hosts_files",
    ) {
        return;
    }
    let (dir, serving) = echo_host("canoa-kept-local");
    let local = serving.local();
    let took = stop_time(serving, || {});
    assert!(took < IDLE_STOP, "an idle host took {took:?} to stop");
    assert_eq!(local.entries(), ["echo"]);
    assert_eq!(local.open("echo").err(), Some(super::LocalError::Stopped));
    std::fs::remove_dir_all(&dir).expect("nothing of the folder is held");
}

/// A client that says nothing, before its handshake or after it, holds up no stop.
#[test]
fn a_stop_does_not_wait_for_a_client_that_says_nothing() {
    use std::io::{Read as _, Write as _};

    if !crate::own_process_tests::in_a_process_of_its_own(
        module_path!(),
        "a_stop_does_not_wait_for_a_client_that_says_nothing",
    ) {
        return;
    }
    let (dir, serving) = echo_host("canoa-silent-client");
    let address = serving.listening()[0]
        .url
        .strip_prefix("ws://")
        .expect("an address")
        .to_owned();
    let mut silent = Vec::new();
    let took = stop_time(serving, || {
        let unshaken = std::net::TcpStream::connect(&address).expect("connected");
        let mut unproven = std::net::TcpStream::connect(&address).expect("connected");
        unproven
            .write_all(
                format!(
                    "GET / HTTP/1.1\r\nHost: {address}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
                     Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
                )
                .as_bytes(),
            )
            .expect("sent");
        let mut answer = [0_u8; 12];
        unproven.read_exact(&mut answer).expect("answered");
        assert_eq!(&answer, b"HTTP/1.1 101");
        // Both are taken: one in its handshake, one in its proof.
        std::thread::sleep(core::time::Duration::from_millis(300));
        silent.extend([unshaken, unproven]);
    });
    assert!(
        took < IDLE_STOP,
        "a silent client held the stop for {took:?}"
    );
    std::fs::remove_dir_all(&dir).expect("nothing of the folder is held");
    drop(silent);
}

/// The longest an application waits for a host it closes.
const HOST_LEAVING: core::time::Duration = core::time::Duration::from_secs(8);

/// An agent in this process that never says it has ended takes no more than the stop's own limit.
#[test]
fn a_stop_waits_no_longer_than_its_limit_for_an_agent_that_never_ends() {
    let (dir, serving) = echo_host("canoa-stuck-agent");
    serving
        .shared
        .agents
        .lock()
        .expect("the agents")
        .running
        .insert(
            u64::MAX,
            super::Process::Translator(crate::inproc::InProcess::new()),
        );
    let took = stop_time(serving, || {});
    assert!(took < HOST_LEAVING, "the stop took {took:?}");
    std::fs::remove_dir_all(&dir).expect("nothing of the folder is held");
}

/// A program kept ready for a new chat that is slow to end holds up no stop: the rest of its end goes on by itself.
#[test]
fn a_stop_does_not_wait_out_a_slow_program_that_is_kept_ready() {
    use core::time::Duration;
    use std::time::Instant;

    use coqui_acp_harness::{Launch, Maker, WarmKey, WarmPolicy, WarmPool, Warmed};

    struct Slow(std::sync::mpsc::Sender<()>);

    impl Warmed for Slow {
        fn ready(&self) -> bool {
            true
        }

        fn stop(&self) {
            std::thread::sleep(Duration::from_secs(2));
            let _ = self.0.send(());
        }
    }

    let (ended, end) = std::sync::mpsc::channel();
    let ended = std::sync::Mutex::new(ended);
    let policy = WarmPolicy::new(1, Duration::from_secs(300));
    let key = WarmKey::new(&policy, &Launch::new("kept-ready"));
    let make: Maker<Slow> = Arc::new(move || Ok(Slow(ended.lock().expect("no panic").clone())));
    let pool = WarmPool::new();
    pool.fill(&key, &policy, &make);
    let until = Instant::now() + Duration::from_secs(10);
    while pool.ready(&key) == 0 {
        assert!(Instant::now() < until, "nothing was kept ready");
        std::thread::sleep(Duration::from_millis(10));
    }

    let asked = Instant::now();
    super::end_kept(Some(asked + Duration::from_millis(100)));
    let took = asked.elapsed();
    assert!(took < Duration::from_millis(1500), "it waited {took:?}");
    end.recv_timeout(Duration::from_secs(30))
        .expect("it was ended all the same");
}

/// A part of the end with no limit of its own still has the stop answered in time.
#[test]
fn a_stop_is_answered_in_time_whatever_is_busy() {
    let (_dir, serving) = echo_host("canoa-busy-stop");
    let shared = Arc::clone(&serving.shared);
    let stopper = serving.stopper();
    let (ran, returned) = std::sync::mpsc::channel();
    let running = std::thread::spawn(move || {
        serving.run();
        let _ = ran.send(());
    });
    // Held as a thread ending agents would hold it.
    let busy = shared.ending.lock().expect("no panic");
    let stopping = std::thread::spawn(move || stopper.stop());
    returned
        .recv_timeout(HOST_LEAVING)
        .expect("`run` returns within the time an application waits");
    drop(busy);
    stopping.join().expect("the stopping thread");
    running.join().expect("the serving thread");
}

#[test]
fn a_stop_returns_while_a_linked_program_reads_nothing_of_an_answer() {
    let (returned, _) = stopped_with_a_link_behind("canoa-unread", false);
    assert!(returned, "`run` did not return while the link was not read");
}

/// A linked program that is behind when the host stops, and reads, gets what was on its way to it.
#[test]
fn a_linked_program_that_reads_after_a_stop_gets_what_was_on_its_way() {
    let (returned, answered) = stopped_with_a_link_behind("canoa-behind", true);
    assert!(
        answered,
        "the answer behind the large one was dropped at the stop"
    );
    assert!(returned, "`run` did not return");
}

/// A host with the echo agent, and a link that asked for an answer larger than a stream's window and has read none of it when
/// the host's stopper is called; it is read from then on when `reads` says so. Says whether `run` returned, and whether the
/// answer to the turn, sent after the large one, reached the link.
fn stopped_with_a_link_behind(name: &str, reads: bool) -> (bool, bool) {
    use cabuya::auth::{Identity, Method};
    use cabuya::mux::{Limits, Mux, Side};
    use coqui_transport::Channel as _;
    use serde_json::{Value, json};

    crate::isolated();
    let dir = crate::test_isolation::temp_dir().join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("work")).expect("a folder");
    let agent = built_example("stdio_agent");
    let config = Config::from_str_in(
        &format!("[host.agents.echo]\nprogram = '{}'\n", agent.display()),
        &dir,
    )
    .expect("a configuration");
    let identity = Identity::generate(Method::Noise).expect("a key");
    let store = crate::Home::at(&dir).store();
    // The host starts a program entry through its own program, as `launch -- <program>`; the echo agent stands in for that too,
    // taking the line it is given and echoing what follows.
    let options = crate::ServeOptions::new(&agent).with_state_dir(&dir);
    let serving = crate::Serving::bind(&config, identity, store, &options).expect("bound");
    // The link below is asked for by this process, which is the host: a host takes none from itself unless it is the person's.
    let mut own = crate::activity::ledger().hold_own(crate::activity::kind::PROGRAM);
    own.for_person(std::process::id());
    let stopper = serving.stopper();
    let (ran, returned) = std::sync::mpsc::channel();
    let running = std::thread::spawn(move || {
        serving.run();
        let _ = ran.send(());
    });

    let cwd = dir.join("work").to_string_lossy().into_owned();
    let dialed = super::linked::dial(&crate::home::Home::at(&dir), |sealed| {
        Mux::run(sealed, Side::Dialed, Limits::default(), None, |mux| {
            let stream = mux.open("echo").expect("a link");
            let ask = |id: u64, method: &str, params: Value| {
                let message =
                    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
                stream.send(message.to_string().as_bytes()).expect("sent");
            };
            let answer = |id: u64| loop {
                let message = stream
                    .receive(Some(core::time::Duration::from_secs(60)))
                    .expect("in time");
                let Some(message) = message else {
                    panic!(
                        "the link ended before the answer to {id}: {:?}",
                        stream.end()
                    );
                };
                let message: Value = serde_json::from_slice(&message).expect("JSON");
                if message.get("method").is_none() && message["id"] == id {
                    assert!(message.get("error").is_none(), "{message}");
                    return message;
                }
            };
            ask(
                1,
                "initialize",
                json!({"protocolVersion": 1, "clientCapabilities": {}}),
            );
            answer(1);
            ask(2, "session/new", json!({"cwd": cwd, "mcpServers": []}));
            let opened = answer(2);
            let text = "x".repeat(1_500_000);
            ask(
                3,
                "session/prompt",
                json!({"sessionId": opened["result"]["sessionId"], "prompt": [{"type": "text", "text": text}]}),
            );
            // The echo fills what the stream holds, and the host waits to send the turn's answer after it.
            std::thread::sleep(core::time::Duration::from_secs(5));
            let stopping = std::thread::spawn(move || stopper.stop());
            let mut answered = false;
            if reads {
                // Long enough for the host to have looked at the stop.
                std::thread::sleep(core::time::Duration::from_millis(300));
                while let Ok(Some(message)) =
                    stream.receive(Some(core::time::Duration::from_secs(10)))
                {
                    let message: Value = serde_json::from_slice(&message).expect("JSON");
                    if message.get("method").is_none() && message["id"] == 3 {
                        answered = true;
                        break;
                    }
                }
            }
            let returned = returned
                .recv_timeout(core::time::Duration::from_secs(20))
                .is_ok();
            let _ = stopping.join();
            (returned, answered)
        })
    });
    let outcome = match dialed {
        Ok(outcome) => outcome,
        Err(super::linked::DialError::Refused(why)) => panic!("refused: {why}"),
        Err(super::linked::DialError::Failed(why)) => panic!("not linked: {why}"),
        Err(super::linked::DialError::NotListening) => panic!("nothing listens"),
    };
    // With the link gone a host still waiting on it ends too.
    let _ = running.join();
    let _ = std::fs::remove_dir_all(&dir);
    outcome
}
