//! Accounts in the built `canoa`: an account made by signing in to a stand-in for Claude Code, held by one connection at a
//! time, its renewals stored and its losses marked, with a canary credential followed through everything the host writes.
//! The stores are the file store here, in a directory of the test's; the operating system's has its own test beside the code.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

mod support;

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use canoa_host::{ACCOUNT_META, MODEL_META};
use serde_json::{Value, json};
use support::{
    Host, Scratch, WAIT, antigravity_entry, cwd, example, host_command, quoted, with_link,
};

const CANARY: &str = "CANARY";

/// The variables that sign an agent in by themselves.
const KEYS: [&str; 5] = [
    "ANTHROPIC_API_KEY",
    "CLAUDE_CODE_OAUTH_TOKEN",
    "ANTHROPIC_AUTH_TOKEN",
    "CODEX_API_KEY",
    "OPENAI_API_KEY",
];

/// A scratch directory holding a stand-in named `claude`, a canoa.cfg with one entry and an account made by signing in.
struct Fixture {
    scratch: Scratch,
    config: PathBuf,
    record: PathBuf,
}

/// The entry's `account_settings` as `Fixture::bare` writes it: usage and models are read from a loopback address nothing
/// listens on, so a fixture that names no stand-in of its own never reaches the vendor's service.
const SETTINGS: &str =
    "account_settings = { renew_poll_ms = 100, usage_endpoint = \"http://127.0.0.1:9\" }";

impl Fixture {
    /// A canoa.cfg with the entry `Claude` and no account yet.
    fn bare() -> Self {
        let scratch = Scratch::new();
        let claude = scratch
            .0
            .join(format!("claude{}", std::env::consts::EXE_SUFFIX));
        std::fs::copy(example("harness_standin", false), &claude).expect("the stand-in is copied");
        let config = scratch.0.join("canoa.cfg");
        std::fs::write(
            &config,
            format!(
                "[secrets]\naccounts = \"file\"\n\n[host.agents.Claude]\nharness = \"claude\"\nexecutable = {}\naccount_settings = {{ renew_poll_ms = 100, usage_endpoint = \"http://127.0.0.1:9\" }}\n{}",
                quoted(&claude.to_string_lossy()),
                antigravity_entry(&scratch.0, &claude)
            ),
        )
        .expect("canoa.cfg is written");
        let record = scratch.0.join("record.jsonl");
        Self {
            scratch,
            config,
            record,
        }
    }

    /// As [`Fixture::bare`], with the account `work` signed in by the stand-in and offered by the entry.
    fn signed_in() -> Self {
        Self::signed_in_at(model_api())
    }

    /// As [`Fixture::signed_in`], with the account's models and limits read from `endpoint`.
    fn signed_in_at(endpoint: &str) -> Self {
        let fixture = Self::unlisted();
        let cfg = std::fs::read_to_string(&fixture.config).expect("canoa.cfg");
        std::fs::write(
            &fixture.config,
            cfg.replace(
                SETTINGS,
                &format!(
                    "accounts = [\"work\"]\naccount_settings = {{ renew_poll_ms = 100, usage_endpoint = \"{endpoint}\" }}"
                ),
            ),
        )
        .expect("the entry offers the account");
        fixture
    }

    /// As [`Fixture::signed_in`], with the entry listing no account.
    fn unlisted() -> Self {
        let fixture = Self::bare();
        let added = fixture.canoa(
            &[
                "accounts",
                "add",
                "work",
                "--provider",
                "claude_accounts",
                "--method",
                "subscription",
            ],
            Some("123456#stand-in\n"),
        );
        assert!(added.status.success(), "{}", text(&added.stderr));
        assert_eq!(text(&added.stdout).trim(), "added work (claude-login)");
        fixture
    }

    fn home(&self) -> PathBuf {
        self.scratch.0.join("home")
    }

    /// `canoa ARGS --config canoa.cfg` on this fixture's home, with `input` on its standard input.
    fn canoa(&self, args: &[&str], input: Option<&str>) -> Output {
        self.canoa_on(args, input, false)
    }

    /// As [`Fixture::canoa`]; `busless` leaves the process no session bus, as a service has none, and the real credential
    /// store, which it cannot reach.
    fn canoa_on(&self, args: &[&str], input: Option<&str>, busless: bool) -> Output {
        self.canoa_env(args, input, busless, &[])
    }

    /// As [`Fixture::canoa_on`], with `set` added to the program's environment. No key that signs an agent in comes from the shell
    /// that runs the tests.
    fn canoa_env(
        &self,
        args: &[&str],
        input: Option<&str>,
        busless: bool,
        set: &[(&str, &str)],
    ) -> Output {
        let mut command = host_command();
        for name in KEYS {
            command.env_remove(name);
        }
        command.envs(set.iter().copied());
        // Where each program keeps its login is a folder of the test's own, never the person's.
        command
            .env("HOME", self.scratch.0.join("user"))
            .env("USERPROFILE", self.scratch.0.join("user"))
            .env("PI_CODING_AGENT_DIR", self.pi_home());
        if busless {
            command
                .env_remove("DBUS_SESSION_BUS_ADDRESS")
                .env_remove("GUACARA_NO_REAL_STORE")
                .env("XDG_RUNTIME_DIR", &self.scratch.0);
        }
        let mut child = command
            .args(args)
            .arg("--config")
            .arg(&self.config)
            .env("AGENTIC_PEER_HOME", self.home())
            .env("CLAUDE_CONFIG_DIR", self.claude_home())
            .env("CODEX_HOME", self.codex_home())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("canoa runs");
        let mut stdin = child.stdin.take().expect("its input");
        if let Some(input) = input {
            // A process that ends before it reads its input (it refused something first) closes the pipe: that is
            // its answer, whose status and standard error the caller's assertion prints, not a failure to write.
            match stdin.write_all(input.as_bytes()) {
                Ok(()) => {}
                Err(failure) if failure.kind() == std::io::ErrorKind::BrokenPipe => {}
                Err(failure) => {
                    let _ = child.kill();
                    let ended = child.wait_with_output().expect("canoa ends");
                    panic!(
                        "input not written: {failure}; canoa ended {:?}: {}",
                        ended.status,
                        text(&ended.stderr)
                    );
                }
            }
        }
        drop(stdin);
        child.wait_with_output().expect("canoa ends")
    }

    /// The accounts canoa.cfg names, as `accounts list --format json` prints them: the automatic `local` of each harness that has a
    /// login of its own follows them, and `local_accounts` has those.
    fn listed(&self) -> Vec<Value> {
        let mut rows = self.rows();
        rows.retain(|row| row["automatic"] == false);
        rows
    }

    /// Where Claude Code keeps its own login for the programs these tests run: a folder of the test's, never the person's.
    fn claude_home(&self) -> PathBuf {
        self.scratch.0.join("claude_home")
    }

    fn codex_home(&self) -> PathBuf {
        self.scratch.0.join("codex_home")
    }

    fn pi_home(&self) -> PathBuf {
        self.scratch.0.join("pi_home")
    }

    /// Puts a login where Claude Code and Codex each keep theirs, so both are signed in on this computer.
    fn sign_in_programs(&self) {
        for (home, file) in [
            (self.claude_home(), ".credentials.json"),
            (self.codex_home(), "auth.json"),
            (self.pi_home(), "auth.json"),
        ] {
            std::fs::create_dir_all(&home).expect("a home");
            std::fs::write(home.join(file), "{\"fixture\":true}").expect("a login");
        }
    }

    fn rows(&self) -> Vec<Value> {
        let listed = self.canoa(&["accounts", "list", "--format", "json"], None);
        assert!(listed.status.success(), "{}", text(&listed.stderr));
        text(&listed.stdout)
            .lines()
            .map(|line| serde_json::from_str(line).expect("one JSON object per line"))
            .collect()
    }

    fn account(&self) -> Value {
        self.listed().remove(0)
    }

    /// Serves the entry, logging to `host.log` in the scratch directory.
    fn serve(self) -> (Host, PathBuf, PathBuf, PathBuf) {
        self.serve_with_keys(true)
    }

    /// As [`Fixture::serve`]; with `keys` false the host's environment holds no key that signs an agent in.
    fn serve_with_keys(self, keys: bool) -> (Host, PathBuf, PathBuf, PathBuf) {
        self.serve_as(keys, &[])
    }

    /// As [`Fixture::serve`], with `more` added to the host's environment, which the stand-in programs read.
    fn serve_as(self, keys: bool, more: &[(&str, &str)]) -> (Host, PathBuf, PathBuf, PathBuf) {
        let config = std::fs::read_to_string(&self.config).expect("canoa.cfg");
        let record = self.record.clone();
        let mut env = vec![
            ("CLAUDE_CONFIG_DIR", self.claude_home().into_os_string()),
            ("CODEX_HOME", self.codex_home().into_os_string()),
            ("STANDIN_RECORD", record.clone().into_os_string()),
            ("STANDIN_ENV", "ANTHROPIC_API_KEY".into()),
        ];
        if keys {
            env.push(("ANTHROPIC_API_KEY", "a-key-the-account-must-clear".into()));
            env.push((
                "CLAUDE_CODE_OAUTH_TOKEN",
                "a-token-the-account-must-clear".into(),
            ));
        }
        env.extend(more.iter().map(|(name, value)| (*name, (*value).into())));
        let (host, log) = Host::start_logged(self.scratch, &config, 1, &env);
        let cfg = host.scratch.0.join("canoa.cfg");
        (host, log, record, cfg)
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn records(file: &Path) -> Vec<Value> {
    std::fs::read_to_string(file)
        .unwrap_or_default()
        .lines()
        .map(|line| serde_json::from_str(line).expect("one JSON line"))
        .collect()
}

/// The login file a connection's provider placed for the account, wherever its directory is under the home.
fn login_file(home: &Path) -> Option<PathBuf> {
    std::fs::read_dir(home.join("accounts"))
        .ok()?
        .flatten()
        .map(|entry| entry.path().join("state").join(".credentials.json"))
        .find(|path| path.exists())
}

fn rotated(number: u32, lasts_hours: u64) -> String {
    let ends = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("a time")
        .as_millis()
        + u128::from(lasts_hours) * 3_600_000;
    json!({"claudeAiOauth": {
        "accessToken": format!("CANARY-access-{number}"),
        "refreshToken": format!("CANARY-refresh-{number}"),
        "expiresAt": u64::try_from(ends).expect("fits"),
        "scopes": ["user:inference"],
        "subscriptionType": "max",
    }})
    .to_string()
}

fn waits_for(what: &str, mut done: impl FnMut() -> bool) {
    let until = Instant::now() + WAIT;
    while !done() {
        assert!(Instant::now() < until, "{what}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn initialize_as_work(
    rpc: &support::Rpc<'_, coqui_transport_web::websocket::Channel>,
) -> Result<Value, Value> {
    rpc.request(
        "initialize",
        json!({"protocolVersion": 1, "clientCapabilities": {}, "_meta": {ACCOUNT_META: "work"}}),
    )
}

/// A start on the account `work` that names `model`, as the app's start does.
fn initialize_with_model(
    rpc: &support::Rpc<'_, coqui_transport_web::websocket::Channel>,
    model: Value,
) -> Result<Value, Value> {
    rpc.request(
        "initialize",
        json!({"protocolVersion": 1, "clientCapabilities": {},
            "_meta": {ACCOUNT_META: "work", MODEL_META: model}}),
    )
}

#[test]
fn a_start_names_the_account_and_a_model_it_lists_and_any_other_is_refused_naming_both() {
    let fixture = Fixture::signed_in();
    let (host, _log, _record, _cfg) = fixture.serve();
    let client = support::key();
    host.pair(&client);
    let listed = with_link(host.url("Claude"), &client, host.peer, |rpc| {
        initialize_with_model(rpc, json!("standin-small")).expect("a model the account lists")
    })
    .expect("served");
    assert_eq!(
        listed["_meta"][ACCOUNT_META],
        json!({"name": "work", "kind": "claude-login"}),
        "{listed}"
    );
    let refused = with_link(host.url("Claude"), &client, host.peer, |rpc| {
        initialize_with_model(rpc, json!("not-a-model")).expect_err("a model it does not list")
    })
    .expect("served");
    assert_eq!(refused["code"], -32602, "{refused}");
    let why = refused["message"].as_str().expect("a reason");
    assert!(
        why.contains("\"work\"")
            && why.contains("\"not-a-model\"")
            && why.contains("standin-small"),
        "{why}"
    );
    let bad = with_link(host.url("Claude"), &client, host.peer, |rpc| {
        initialize_with_model(rpc, json!(3)).expect_err("not text")
    })
    .expect("served");
    assert_eq!(bad["code"], -32602, "{bad}");
    // A start that names none is as it always was.
    with_link(host.url("Claude"), &client, host.peer, |rpc| {
        initialize_as_work(rpc).expect("no model named")
    })
    .expect("served");
}

/// What a start on the account `work` launches: the arguments of every process the stand-in recorded while a connection that named
/// `model` (or none) opened a session. Tried again until the account is free, since the host lets go of it a moment after the
/// previous connection's link closes.
fn launched_args(
    host: &Host,
    client: &cabuya::auth::Identity,
    record: &Path,
    dir: &str,
    model: Option<&str>,
) -> Vec<Vec<String>> {
    let seen = std::cell::Cell::new(0);
    waits_for("the account is free for the next start", || {
        seen.set(records(record).len());
        with_link(host.url("Claude"), client, host.peer, |rpc| {
            let meta = match model {
                Some(model) => json!({ACCOUNT_META: "work", MODEL_META: model}),
                None => json!({ACCOUNT_META: "work"}),
            };
            let started = rpc.request(
                "initialize",
                json!({"protocolVersion": 1, "clientCapabilities": {}, "_meta": meta}),
            );
            started.is_ok()
                && rpc
                    .request("session/new", json!({"cwd": dir, "mcpServers": []}))
                    .is_ok()
        })
        .unwrap_or(false)
    });
    records(record)
        .iter()
        .skip(seen.get())
        .filter(|line| line["harness"] == "claude")
        .map(|line| {
            line["args"]
                .as_array()
                .expect("its arguments")
                .iter()
                .map(|arg| arg.as_str().unwrap_or_default().to_owned())
                .collect()
        })
        .collect()
}

#[test]
fn the_model_a_start_names_is_the_one_its_harness_is_launched_on_and_another_connection_keeps_its_default()
 {
    let fixture = Fixture::signed_in();
    let (host, _log, record, _cfg) = fixture.serve();
    let client = support::key();
    host.pair(&client);
    let dir = cwd(&host.scratch);
    let named = launched_args(&host, &client, &record, &dir, Some("standin-small"));
    assert!(
        named
            .iter()
            .any(|args| args.iter().any(|arg| arg == "--model=standin-small")),
        "the connection that named a model launched the harness on it: {named:?}"
    );
    let default = launched_args(&host, &client, &record, &dir, None);
    assert!(
        !default.is_empty()
            && default
                .iter()
                .all(|args| !args.iter().any(|arg| arg.starts_with("--model"))),
        "a connection that named none launched the harness on its own default: {default:?}"
    );
}

#[test]
fn starts_that_name_a_model_and_starts_that_name_none_alternate_on_the_one_instance() {
    let fixture = Fixture::signed_in();
    let (host, _log, record, _cfg) = fixture.serve();
    let client = support::key();
    host.pair(&client);
    let dir = cwd(&host.scratch);
    let models = |args: &[Vec<String>]| -> Vec<bool> {
        args.iter()
            .map(|args| args.iter().any(|arg| arg == "--model=standin-small"))
            .collect()
    };
    for named in [true, false, true] {
        let model = named.then_some("standin-small");
        let launched = launched_args(&host, &client, &record, &dir, model);
        assert!(!launched.is_empty(), "a harness was launched");
        // Another process of the start (the account's model listing) takes no model: the session's is the one that decides.
        let on = models(&launched);
        assert!(
            if named {
                on.contains(&true)
            } else {
                !on.contains(&true)
            },
            "named={named}: {launched:?}"
        );
    }
}

/// A loopback stand-in for Anthropic's `GET /v1/models`, answering every request with the one model the stand-in Claude Code
/// resolves its `standin-small` to. It lives as long as the test process.
fn model_api() -> &'static str {
    static ADDRESS: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    ADDRESS.get_or_init(serve_model_api)
}

fn serve_model_api() -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = format!("http://{}", listener.local_addr().expect("its address"));
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut bytes = Vec::new();
            let mut chunk = [0_u8; 1024];
            while !bytes.windows(4).any(|window| window == b"\r\n\r\n") {
                match std::io::Read::read(&mut stream, &mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => bytes.extend_from_slice(&chunk[..n]),
                }
            }
            let body = json!({
                "data": [{"id": "claude-standin-1-2", "type": "model", "display_name": "Standin 1.2"}],
                "has_more": false,
                "last_id": "claude-standin-1-2",
            })
            .to_string();
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    address
}

/// A fixture whose Claude entry offers the pool `both`, of the accounts `work` and `work2`, which are logins the stand-in made.
fn with_a_pool(accounts: &str) -> Fixture {
    let fixture = Fixture::unlisted();
    let models = model_api();
    let added = fixture.canoa(
        &[
            "accounts",
            "add",
            "work2",
            "--provider",
            "claude_accounts",
            "--method",
            "subscription",
        ],
        Some("123456#stand-in\n"),
    );
    assert!(added.status.success(), "{}", text(&added.stderr));
    let cfg = std::fs::read_to_string(&fixture.config).expect("canoa.cfg");
    std::fs::write(
        &fixture.config,
        format!(
            "{}\n[host.pools.both]\nstandard = \"claude-code\"\naccounts = [\"work\", \"work2\"]\n",
            cfg.replace(
                SETTINGS,
                &format!(
                    "accounts = [{accounts}]\naccount_settings = {{ renew_poll_ms = 100, usage_endpoint = \"{models}\" }}"
                ),
            )
        ),
    )
    .expect("the entry offers the pool");
    fixture
}

fn initialize_on(
    rpc: &support::Rpc<'_, coqui_transport_web::websocket::Channel>,
    account: &str,
    model: Option<&str>,
) -> Result<Value, Value> {
    let mut meta = json!({ ACCOUNT_META: account });
    if let Some(model) = model {
        meta[MODEL_META] = json!(model);
    }
    rpc.request(
        "initialize",
        json!({"protocolVersion": 1, "clientCapabilities": {}, "_meta": meta}),
    )
}

#[test]
fn a_session_that_names_the_hosts_pool_of_one_account_still_starts() {
    // Nothing lists a pool of one account, but a session that names it runs on its account.
    let fixture = offering("api-key", "sk-test-key-0000\n", "");
    let (host, _log, _record, _cfg) = fixture.serve();
    let client = support::key();
    host.pair(&client);
    let answer = with_link(host.url("Claude"), &client, host.peer, |rpc| {
        initialize_on(rpc, "any-anthropic-api", None).expect("a pool of one starts")
    })
    .expect("served");
    assert_eq!(
        answer["_meta"][ACCOUNT_META]["pool"], "any-anthropic-api",
        "{answer}"
    );
    assert_eq!(answer["_meta"][ACCOUNT_META]["name"], "one", "{answer}");
}

#[test]
fn closing_a_pool_link_makes_its_account_available_to_the_next_link() {
    let fixture = with_a_pool("\"both\"");
    let (host, _log, _record, _cfg) = fixture.serve();
    let client = support::key();
    host.pair(&client);
    let url = host.url("Claude");
    with_link(url, &client, host.peer, |first| {
        let one = initialize_on(first, "both", None).expect("the first account");
        assert_eq!(one["_meta"][ACCOUNT_META]["name"], "work", "{one}");
        // Prove the next peer first so the account is requested as soon as the second link closes.
        let next = with_link(url, &client, host.peer, |next| {
            with_link(url, &client, host.peer, |second| {
                let two = initialize_on(second, "both", None).expect("the other account");
                assert_eq!(two["_meta"][ACCOUNT_META]["name"], "work2", "{two}");
            })
            .expect("served");
            initialize_on(next, "both", None).expect("the closed link's account")
        })
        .expect("served");
        assert_eq!(next["_meta"][ACCOUNT_META]["name"], "work2", "{next}");
        assert_eq!(next["_meta"][ACCOUNT_META]["pool"], "both", "{next}");
        let reopened = with_link(url, &client, host.peer, |reopened| {
            initialize_on(reopened, "both", None).expect("the account on a new link")
        })
        .expect("served");
        assert_eq!(
            reopened["_meta"][ACCOUNT_META]["name"], "work2",
            "{reopened}"
        );
    })
    .expect("served");
}

#[test]
fn a_session_on_a_pool_runs_on_the_first_of_its_accounts_that_is_free_and_says_which() {
    let fixture = with_a_pool("\"both\"");
    let (host, _log, _record, _cfg) = fixture.serve();
    let client = support::key();
    host.pair(&client);
    let url = host.url("Claude").to_owned();
    let on = |answer: &Value| {
        (
            answer["_meta"][ACCOUNT_META]["name"]
                .as_str()
                .map(str::to_owned),
            answer["_meta"][ACCOUNT_META]["pool"]
                .as_str()
                .map(str::to_owned),
        )
    };
    with_link(&url, &client, host.peer, |first| {
        let one = initialize_on(first, "both", None).expect("the pool starts");
        assert_eq!(
            on(&one),
            (Some("work".to_owned()), Some("both".to_owned())),
            "{one}"
        );
        // The first account is held by the first connection, so the next takes the pool's other.
        with_link(&url, &client, host.peer, |second| {
            let two = initialize_on(second, "both", None).expect("the pool's other account");
            assert_eq!(
                on(&two),
                (Some("work2".to_owned()), Some("both".to_owned())),
                "{two}"
            );
            // With both held nothing is left, and the refusal says why for each.
            let none = with_link(&url, &client, host.peer, |third| {
                initialize_on(third, "both", None).expect_err("none left")
            })
            .expect("served");
            assert_eq!(none["code"], -32602, "{none}");
            let why = none["message"].as_str().expect("a reason");
            assert!(
                why.contains("both")
                    && why.contains("work")
                    && why.contains("work2")
                    && why.contains("holds"),
                "{why}"
            );
        })
        .expect("served");
    })
    .expect("served");
    // A start that names no account runs on the entry's first, which is the pool.
    let answer = with_link(&url, &client, host.peer, |rpc| {
        rpc.initialize().expect("the entry's first account starts")
    })
    .expect("served");
    assert_eq!(on(&answer).1.as_deref(), Some("both"), "{answer}");
}

#[test]
fn a_session_on_a_pool_names_a_model_and_only_an_account_that_lists_it_takes_it() {
    let fixture = with_a_pool("\"both\"");
    let (host, _log, _record, _cfg) = fixture.serve();
    let client = support::key();
    host.pair(&client);
    let url = host.url("Claude").to_owned();
    let listed = with_link(&url, &client, host.peer, |rpc| {
        initialize_on(rpc, "both", Some("standin-small")).expect("a model they list")
    })
    .expect("served");
    assert_eq!(listed["_meta"][ACCOUNT_META]["pool"], "both", "{listed}");
    let refused = with_link(&url, &client, host.peer, |rpc| {
        initialize_on(rpc, "both", Some("no-such-model")).expect_err("no account lists it")
    })
    .expect("served");
    let why = refused["message"].as_str().expect("a reason");
    assert!(
        why.contains("both")
            && why.contains("no-such-model")
            && why.contains("work2")
            && why.contains("standin-small"),
        "{why}"
    );
}

#[test]
fn the_hosts_any_pool_holds_the_accounts_the_entry_offers_and_a_pool_it_does_not_name_is_not_chosen()
 {
    let fixture = with_a_pool("\"work\", \"work2\"");
    let (host, _log, _record, _cfg) = fixture.serve();
    let client = support::key();
    host.pair(&client);
    let url = host.url("Claude").to_owned();
    // The entry names the accounts and not the pool: the host's own pool of their standard is there for a key with no grant, and
    // the person's pool, which the entry does not name, is not.
    let any = with_link(&url, &client, host.peer, |rpc| {
        initialize_on(rpc, "any-claude-code", None).expect("the host's own pool")
    })
    .expect("served");
    assert_eq!(
        any["_meta"][ACCOUNT_META]["pool"], "any-claude-code",
        "{any}"
    );
    assert_eq!(any["_meta"][ACCOUNT_META]["name"], "work", "{any}");
    let other = with_link(&url, &client, host.peer, |rpc| {
        initialize_on(rpc, "both", None).expect_err("the entry does not name that pool")
    })
    .expect("served");
    assert!(
        other["message"]
            .as_str()
            .is_some_and(|why| why.contains("does not offer")),
        "{other}"
    );
}

#[test]
fn signing_in_makes_an_account_whose_credential_is_in_the_store_and_not_in_canoa_cfg() {
    let fixture = Fixture::bare();
    let added = fixture.canoa(
        &[
            "accounts",
            "add",
            "work",
            "--provider",
            "claude_accounts",
            "--method",
            "subscription",
        ],
        Some("123456#stand-in\n"),
    );
    let (out, err) = (text(&added.stdout), text(&added.stderr));
    assert!(added.status.success(), "{err}");
    assert_eq!(out.trim(), "added work (claude-login)");
    // The page the CLI printed is shown to the person, and the code they typed is not.
    assert!(
        err.contains("https://claude.com/cai/oauth/authorize"),
        "{err}"
    );
    assert!(!err.contains("123456"), "{err}");

    let cfg = std::fs::read_to_string(&fixture.config).expect("canoa.cfg");
    assert!(
        cfg.contains("[host.accounts.work]\nkind = \"claude-login\"\nid = \""),
        "{cfg}"
    );
    assert!(!cfg.contains(CANARY) && !cfg.contains("123456"), "{cfg}");

    let account = fixture.account();
    assert_eq!(account["name"], "work");
    assert_eq!(account["state"], "signed in");
    assert_eq!(account["revision"], 1);
    // Nothing of the sign-in's directory is left, and the stored record holds no plaintext.
    let accounts = fixture.home().join("accounts");
    assert!(
        !accounts.join("login").exists()
            || std::fs::read_dir(accounts.join("login"))
                .expect("lists")
                .next()
                .is_none()
    );
    for file in std::fs::read_dir(&accounts).expect("lists").flatten() {
        if file.path().is_file() {
            let bytes = std::fs::read(file.path()).expect("reads");
            assert!(
                !String::from_utf8_lossy(&bytes).contains(CANARY),
                "{}",
                file.path().display()
            );
        }
    }

    // A name that exists, and a second sign-in's refusal, change nothing.
    let again = fixture.canoa(
        &[
            "accounts",
            "add",
            "work",
            "--provider",
            "claude_accounts",
            "--method",
            "subscription",
        ],
        Some("1\n"),
    );
    assert!(!again.status.success());
    assert_eq!(fixture.listed().len(), 1);
}

#[test]
fn the_login_each_harness_has_is_listed_after_the_accounts_of_canoa_cfg() {
    let fixture = Fixture::signed_in();
    fixture.sign_in_programs();
    let rows = fixture.rows();
    assert_eq!(rows[0]["name"], "work", "{rows:?}");
    assert_eq!(rows[0]["automatic"], false);
    let locals: Vec<&Value> = rows.iter().filter(|row| row["automatic"] == true).collect();
    assert!(
        ["claude", "codex", "pi"].iter().all(|harness| locals
            .iter()
            .any(|row| row["fits"] == json!([harness])
                && row["name"] == "local"
                && row["id"] == format!("local:{harness}"))),
        "{rows:?}"
    );
    let listing = fixture.canoa(&["accounts", "list"], None);
    assert!(
        text(&listing.stdout)
            .contains("local claude_accounts harness-login signed in where it runs"),
        "{}",
        text(&listing.stdout)
    );
    let removed = fixture.canoa(&["accounts", "remove", "local"], None);
    assert!(!removed.status.success());
    assert!(
        text(&removed.stderr).contains("automatic account"),
        "{}",
        text(&removed.stderr)
    );
}

#[test]
#[cfg_attr(
    target_os = "macos",
    ignore = "Claude Code keeps its login in the Keychain there, so its local account is always listed"
)]
fn a_harness_nobody_is_signed_in_to_has_no_local_account_until_someone_is() {
    let fixture = Fixture::signed_in();
    let named = |rows: &[Value], harness: &str| {
        rows.iter()
            .any(|row| row["automatic"] == true && row["fits"] == json!([harness]))
    };
    let rows = fixture.rows();
    assert!(
        !named(&rows, "claude") && !named(&rows, "codex"),
        "{rows:?}"
    );
    let listing = fixture.canoa(&["accounts", "list"], None);
    assert!(
        !text(&listing.stdout).contains("claude_accounts harness-login"),
        "{}",
        text(&listing.stdout)
    );
    // An empty file is no login.
    std::fs::create_dir_all(fixture.claude_home()).expect("a home");
    std::fs::write(fixture.claude_home().join(".credentials.json"), "").expect("empty");
    assert!(!named(&fixture.rows(), "claude"));
    // Signing in is seen the next time the list is read.
    fixture.sign_in_programs();
    let rows = fixture.rows();
    // Pi's own provider looks in its folder, which is the test's, and finds its login there.
    assert!(
        named(&rows, "claude") && named(&rows, "codex") && named(&rows, "pi"),
        "{rows:?}"
    );
}

#[test]
#[cfg_attr(
    target_os = "macos",
    ignore = "Claude Code keeps its login in the Keychain there, so its local account is always listed"
)]
fn a_session_that_would_run_on_local_is_told_nobody_is_signed_in_until_someone_is() {
    // Whether the host keeps an account the entry does not list or none at all, a session that names none has the harness's own
    // login, and with none of it there is nothing to run on.
    for fixture in [Fixture::unlisted(), Fixture::bare()] {
        let claude_home = fixture.claude_home();
        let marker = fixture.scratch.0.to_string_lossy().into_owned();
        let (host, _log, _record, _cfg) = fixture.serve_with_keys(false);
        let client = support::key();
        host.pair(&client);
        let start = |rpc: &support::Rpc<'_, coqui_transport_web::websocket::Channel>| {
            rpc.request(
                "initialize",
                json!({"protocolVersion": 1, "clientCapabilities": {}}),
            )
        };
        let refused = with_link(host.url("Claude"), &client, host.peer, |rpc| {
            start(rpc).expect_err("no login to run on")
        })
        .expect("served");
        let why = refused["message"].as_str().expect("a reason");
        assert!(
            why.contains("nobody is signed in to claude") && why.contains("Accounts"),
            "{refused}"
        );
        // The provider's reason says what it looked at, never where.
        assert!(
            !why.contains(&marker) && !why.contains("CANARY"),
            "{refused}"
        );
        // The host looks again at each start, so a login made meanwhile is used without restarting it.
        std::fs::create_dir_all(&claude_home).expect("a home");
        std::fs::write(claude_home.join(".credentials.json"), "{\"fixture\":true}")
            .expect("a login");
        with_link(host.url("Claude"), &client, host.peer, |rpc| {
            start(rpc).expect("starts on the login that is there now")
        })
        .expect("served");
    }
}

/// What a program's own provider answers is the program's, and no value or path of the test's environment is in what the host says of
/// it: the variable's name is, the key and the folders are not.
#[test]
#[cfg_attr(
    target_os = "macos",
    ignore = "Claude Code keeps its login in the Keychain there, so its local account is always listed"
)]
fn what_the_host_says_of_a_login_holds_no_value_and_no_path() {
    const VALUE: &str = "CANARY-env-key-value";
    let fixture = Fixture::bare();
    let json = ["accounts", "list", "--format", "json"];
    let keyed = [("ANTHROPIC_API_KEY", VALUE)];
    let marker = fixture.claude_home().to_string_lossy().into_owned();
    // A key, and the folders the logins would be in, which are the test's: the listing names the variable.
    let listed = fixture.canoa_env(&json, None, false, &keyed);
    let plain = fixture.canoa_env(&["accounts", "list"], None, false, &keyed);
    // No login at all: Claude Code is signed out and Codex is looked for in a folder with nothing in it.
    let none = fixture.canoa_env(&json, None, false, &[]);
    for output in [&listed, &plain, &none] {
        for said in [text(&output.stdout), text(&output.stderr)] {
            assert!(!said.contains(VALUE) && !said.contains(&marker), "{said}");
        }
    }
    assert!(claude_local(&rows_in(&listed)).is_some());
    assert!(claude_local(&rows_in(&none)).is_none());
}

/// A program whose login the provider cannot look for is listed with the provider's reason, since the login may be there; one whose
/// login it found has no such note.
#[test]
fn a_login_the_provider_cannot_look_for_is_listed_with_its_reason() {
    let fixture = Fixture::bare();
    fixture.sign_in_programs();
    // Codex keeps its login in the operating system's keyring when its config says so, and the provider never reads a keyring's
    // secret nor tells an entry it does not find from one that is not there: this folder is the test's, so there is none.
    std::fs::write(
        fixture.codex_home().join("config.toml"),
        "cli_auth_credentials_store = \"keyring\"\n",
    )
    .expect("a config");
    std::fs::remove_file(fixture.codex_home().join("auth.json")).expect("no file");
    // A program that is not installed has no such row, so Codex is on this test's PATH, as a stand-in the host never runs.
    let bin = fixture.scratch.0.join("bin");
    std::fs::create_dir_all(&bin).expect("a folder");
    for name in ["codex", "codex.exe", "codex.cmd"] {
        let path = bin.join(name);
        std::fs::write(&path, b"").expect("a stand-in program");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                .expect("executable");
        }
    }
    let mut paths = vec![bin];
    paths.extend(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    ));
    let path = std::env::join_paths(paths).expect("a PATH");
    let path = path.to_string_lossy();
    let with_codex = [("PATH", &*path)];
    let listed = fixture.canoa_env(
        &["accounts", "list", "--format", "json"],
        None,
        false,
        &with_codex,
    );
    assert!(listed.status.success(), "{}", text(&listed.stderr));
    let rows = rows_in(&listed);
    let codex = rows
        .iter()
        .find(|row| row["automatic"] == true && row["fits"] == json!(["codex"]))
        .expect("an account that could not be looked for is listed");
    let why = codex["note"].as_str().expect("the provider's reason");
    assert!(!why.is_empty(), "{codex}");
    assert!(
        !why.contains(&*fixture.scratch.0.to_string_lossy()),
        "{why}"
    );
    assert_eq!(codex["via"], Value::Null, "{codex}");
    // Claude Code's file is there, so it says nothing.
    let claude = claude_local(&rows).expect("signed in");
    assert_eq!(claude["note"], Value::Null, "{claude}");
    let text_form = fixture.canoa_env(&["accounts", "list"], None, false, &with_codex);
    assert!(
        text(&text_form.stdout).contains(why),
        "{}",
        text(&text_form.stdout)
    );
}

/// Antigravity keeps its login in the operating system's keyring or in files, and the entry of these tests reads the files of a
/// folder of the test's own with the keyring off, so whether its account is listed is the folder's and never the machine's: with
/// nothing stored there it is not, on a machine where the person is signed in as on one where they are not, and with a login file
/// it is.
#[test]
fn antigravitys_account_is_listed_by_the_login_in_the_tests_folder_and_never_the_keyrings() {
    let fixture = Fixture::bare();
    let json = ["accounts", "list", "--format", "json"];
    let antigravity = |rows: &[Value]| {
        rows.iter()
            .find(|row| row["automatic"] == true && row["fits"] == json!(["antigravity"]))
            .cloned()
    };
    let none = fixture.canoa_env(&json, None, false, &[]);
    assert!(none.status.success(), "{}", text(&none.stderr));
    assert!(
        antigravity(&rows_in(&none)).is_none(),
        "a keyring was asked: {}",
        text(&none.stdout)
    );
    let gemini = fixture.scratch.0.join("agy-home").join(".gemini");
    std::fs::write(
        gemini.join("jetski-standalone-oauth-token"),
        json!({
            "token": {"access_token": "CANARY-access", "token_type": "Bearer",
                      "refresh_token": "CANARY-refresh", "expiry": "0001-01-01T00:00:00Z"},
            "auth_method": "consumer",
            "id_token_email": "a@example.test",
            "project_id": "fixture-project",
            "user_tier": "g1-pro-tier",
            "tier_display_name": "Stored Plan"
        })
        .to_string(),
    )
    .expect("a stored login");
    let found = fixture.canoa_env(&json, None, false, &[]);
    let row = antigravity(&rows_in(&found)).expect("the stored login is listed");
    assert_eq!(row["note"], Value::Null, "{row}");
    for said in [text(&found.stdout), text(&found.stderr)] {
        assert!(!said.contains("CANARY"), "{said}");
    }
}

/// Listing the accounts asks each bundled harness's provider whether its program is signed in, and Antigravity's looks in the
/// operating system's keyring unless its entry says `keyring = false`. A keyring is the person's: no test asks it, not even for whether
/// an entry is there. So a test file that lists accounts (or reads the usage of a login) names an Antigravity entry that reads a folder
/// of its own, or says why it never reaches one.
#[test]
fn no_test_that_lists_accounts_leaves_antigravitys_keyring_on() {
    // The files that list accounts without reaching Antigravity's provider, and why.
    let exempt = [
        ("accounts.rs", "this test"),
        ("native.rs", "its accounts/list is a call the relay denies"),
        (
            "codex_accounts.rs",
            "it reads the usage of Codex's login alone",
        ),
    ];
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let mut leaving = Vec::new();
    for file in std::fs::read_dir(&folder).expect("the tests folder") {
        let path = file.expect("a file").path();
        let name = path
            .file_name()
            .expect("a name")
            .to_string_lossy()
            .into_owned();
        if path.extension().is_none_or(|extension| extension != "rs")
            || exempt.iter().any(|(each, _)| *each == name)
        {
            continue;
        }
        let source = std::fs::read_to_string(&path).expect("a test");
        let lists = [
            "\"accounts/list\"",
            "\"accounts\", \"list\"",
            "\"usage/read\"",
            "\"usage/limits\"",
        ]
        .iter()
        .any(|call| source.contains(call));
        if lists && !source.contains("antigravity_entry(") && !source.contains("keyring = false") {
            leaving.push(name);
        }
    }
    assert!(
        leaving.is_empty(),
        "these tests list accounts and so ask Antigravity's keyring: {leaving:?}"
    );
}

/// The rows `accounts list --format json` printed.
fn rows_in(output: &Output) -> Vec<Value> {
    text(&output.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).expect("one JSON object per line"))
        .collect()
}

/// The `local` row of Claude Code among `rows`.
fn claude_local(rows: &[Value]) -> Option<Value> {
    rows.iter()
        .find(|row| row["automatic"] == true && row["fits"] == json!(["claude"]))
        .cloned()
}

/// A key the environment holds is a login of its own: listed as the account `local` and saying which variable it is, never its
/// value.
#[test]
fn a_key_in_the_environment_is_the_local_account_and_names_its_variable_and_never_its_value() {
    const VALUE: &str = "CANARY-env-key-value";
    let fixture = Fixture::bare();
    let json = ["accounts", "list", "--format", "json"];
    let keyed = [("ANTHROPIC_API_KEY", VALUE)];
    // With the key set and no login file, the row is there and says how it signs in.
    let listed = fixture.canoa_env(&json, None, false, &keyed);
    assert!(listed.status.success(), "{}", text(&listed.stderr));
    let row = claude_local(&rows_in(&listed)).expect("a key is a login");
    assert_eq!(row["via"], "environment key (ANTHROPIC_API_KEY)", "{row}");
    assert_eq!(row["id"], "local:claude", "{row}");
    let plain = fixture.canoa_env(&["accounts", "list"], None, false, &keyed);
    assert!(
        text(&plain.stdout).contains("environment key (ANTHROPIC_API_KEY)"),
        "{}",
        text(&plain.stdout)
    );
    for output in [&listed, &plain] {
        assert!(!text(&output.stdout).contains(VALUE) && !text(&output.stderr).contains(VALUE));
    }
    // A key with a login file too is the key: it is what the program takes.
    fixture.sign_in_programs();
    let both = fixture.canoa_env(&json, None, false, &keyed);
    assert_eq!(
        claude_local(&rows_in(&both)).expect("listed")["via"],
        "environment key (ANTHROPIC_API_KEY)"
    );
    // The login file alone is the login the program keeps for itself, with no `via`.
    let file_only = fixture.canoa_env(&json, None, false, &[]);
    assert_eq!(
        claude_local(&rows_in(&file_only)).expect("listed")["via"],
        Value::Null
    );
    // A variable that is set and empty is no key.
    std::fs::remove_file(fixture.claude_home().join(".credentials.json")).expect("removed");
    let empty = fixture.canoa_env(&json, None, false, &[("ANTHROPIC_API_KEY", "")]);
    assert!(claude_local(&rows_in(&empty)).is_none());
}

/// A host started with the key and no login file runs a session on it, and nothing it logs holds the value.
#[test]
fn a_session_starts_on_a_key_in_the_environment_with_no_login_file() {
    let fixture = Fixture::bare();
    let (host, log, _record, _cfg) = fixture.serve();
    let client = support::key();
    host.pair(&client);
    with_link(host.url("Claude"), &client, host.peer, |rpc| {
        rpc.request(
            "initialize",
            json!({"protocolVersion": 1, "clientCapabilities": {}}),
        )
        .expect("a key is a login to run on")
    })
    .expect("served");
    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(!logged.contains("a-key-the-account-must-clear"), "{logged}");
}

#[test]
fn a_code_the_cli_refuses_makes_no_account() {
    let fixture = Fixture::bare();
    let claude_dir = fixture.scratch.0.clone();
    let _ = claude_dir;
    // An empty code is refused by the stand-in as the real command line refuses one.
    let added = fixture.canoa(
        &[
            "accounts",
            "add",
            "work",
            "--provider",
            "claude_accounts",
            "--method",
            "subscription",
        ],
        Some("\n"),
    );
    assert!(!added.status.success());
    assert!(fixture.listed().is_empty());
    let cfg = std::fs::read_to_string(&fixture.config).expect("canoa.cfg");
    assert!(!cfg.contains("accounts."), "{cfg}");
}

#[test]
fn the_method_is_named_from_the_providers_list() {
    let fixture = Fixture::bare();
    let added = fixture.canoa(
        &["accounts", "add", "work", "--provider", "claude_accounts"],
        None,
    );
    assert_eq!(added.status.code(), Some(2));
    let err = text(&added.stderr);
    assert!(
        err.contains("subscription") && !err.contains("api-key"),
        "{err}"
    );
}

#[test]
fn a_rotating_account_is_held_by_one_connection_and_free_again_when_it_ends() {
    let fixture = Fixture::signed_in();
    let (host, _log, _record, _cfg) = fixture.serve();
    let client = support::key();
    host.pair(&client);
    let dir = cwd(&host.scratch);
    let (ready, ready_rx) = mpsc::channel();
    let (release, release_rx) = mpsc::channel::<()>();
    let (url, peer) = (host.url("Claude").to_owned(), host.peer);
    std::thread::scope(|scope| {
        let (client, dir, url) = (&client, &dir, &url);
        let first = scope.spawn(move || {
            with_link(url, client, peer, |rpc| {
                let initialized = initialize_as_work(rpc).expect("the first connection holds it");
                assert_eq!(
                    initialized["_meta"][ACCOUNT_META],
                    json!({"name": "work", "kind": "claude-login"}),
                    "{initialized}"
                );
                rpc.request("session/new", json!({"cwd": dir, "mcpServers": []}))
                    .expect("a session opens");
                // A second session on a connection that holds a rotating account is refused, naming why.
                let second = rpc
                    .request("session/new", json!({"cwd": dir, "mcpServers": []}))
                    .expect_err("a second session");
                assert_eq!(second["code"], -32602, "{second}");
                assert!(
                    second["message"]
                        .as_str()
                        .is_some_and(|m| m.contains("one session at a time")),
                    "{second}"
                );
                ready.send(()).expect("told");
                release_rx.recv_timeout(WAIT * 2).expect("released");
            })
        });
        ready_rx
            .recv_timeout(WAIT)
            .expect("the first connection is up");
        // Another connection choosing it is refused before anything starts.
        let refused = with_link(host.url("Claude"), client, host.peer, |rpc| {
            initialize_as_work(rpc).expect_err("the account is held")
        })
        .expect("served");
        assert_eq!(refused["code"], -32602, "{refused}");
        let why = refused["message"].as_str().expect("a reason");
        assert!(why.contains("holds it") && !why.contains(CANARY), "{why}");
        release.send(()).expect("release");
        first.join().expect("the first ended").expect("served");
    });
    // Once it has ended the account is free: the provider is given a moment to say it has let go of it.
    waits_for(
        "the account is free after the first connection ends",
        || {
            with_link(host.url("Claude"), &client, host.peer, |rpc| {
                initialize_as_work(rpc).is_ok()
            })
            .unwrap_or(false)
        },
    );
}

#[test]
fn a_rotated_login_is_stored_and_a_deleted_one_marks_the_account_for_a_sign_in() {
    let fixture = Fixture::signed_in();
    let probe = fixture.canoa(&["accounts", "list"], None);
    assert!(text(&probe.stdout).contains("signed in"));
    let (host, _log, record, cfg) = fixture.serve();
    let client = support::key();
    host.pair(&client);
    let dir = cwd(&host.scratch);
    let list = || -> Value {
        let out = host_command()
            .args(["accounts", "list", "--format", "json", "--config"])
            .arg(&cfg)
            .env("AGENTIC_PEER_HOME", host.home())
            .output()
            .expect("canoa runs");
        serde_json::from_str(text(&out.stdout).lines().next().expect("an account")).expect("JSON")
    };
    with_link(host.url("Claude"), &client, host.peer, |rpc| {
        initialize_as_work(rpc).expect("held");
        rpc.request("session/new", json!({"cwd": dir, "mcpServers": []}))
            .expect("a session opens");
        let started = records(&record);
        assert_eq!(
            started[0]["login"], "1",
            "the harness started on the stored login: {started:?}"
        );
        let names = started[0]["env_names"].as_array().expect("names");
        for credential in [
            "ANTHROPIC_API_KEY",
            "CLAUDE_CODE_OAUTH_TOKEN",
            "ANTHROPIC_AUTH_TOKEN",
        ] {
            assert!(
                !names.contains(&json!(credential)),
                "{credential} reached the harness"
            );
        }
        let config = started[0]["config"]
            .as_str()
            .expect("its configuration directory");
        assert!(Path::new(config).starts_with(host.home()), "{config}");

        // The harness refreshes its login while the connection runs: the newer copy is stored.
        let file = login_file(&host.home()).expect("the login file the provider placed");
        let before = list()["revision"].as_u64();
        std::fs::write(&file, rotated(2, 16)).expect("rotated");
        waits_for("the rotated login is stored", || {
            list()["revision"].as_u64() > before
        });
        let stored = list()["revision"].clone();
        assert_eq!(list()["state"], "in use");

        // A login older than the stored one, as an older copy coming back would be, replaces nothing.
        std::fs::write(&file, rotated(1, 1)).expect("an older login");
        std::thread::sleep(Duration::from_millis(1500));
        assert_eq!(list()["revision"], stored, "{}", list());

        // The harness loses its login: the account needs a sign-in, and the copy the host holds stays.
        std::fs::remove_file(&file).expect("deleted");
        waits_for("the loss is marked", || list()["state"] == "needs sign-in");
    })
    .expect("served");
    waits_for("the next connection can hold the account", || {
        with_link(host.url("Claude"), &client, host.peer, |rpc| {
            if initialize_as_work(rpc).is_err() {
                return false;
            }
            rpc.request("session/new", json!({"cwd": dir, "mcpServers": []}))
                .is_ok()
        })
        .unwrap_or(false)
    });
    let starts: Vec<String> = records(&record)
        .iter()
        .filter_map(|line| line["login"].as_str().map(str::to_owned))
        .collect();
    assert_eq!(
        starts.last().map(String::as_str),
        Some("2"),
        "the next start used the stored copy, not the lost one: {starts:?}"
    );
    assert_eq!(list()["state"], "needs sign-in");
    // The files the provider placed went with the connections.
    assert!(
        login_file(&host.home()).is_none() || {
            let file = login_file(&host.home()).expect("a file");
            std::fs::read_to_string(file).is_ok_and(|t| t.contains("CANARY-access-2"))
        }
    );
}

#[test]
fn a_canary_credential_is_in_no_configuration_log_argument_or_message() {
    let fixture = Fixture::signed_in();
    let (host, log, record, cfg) = fixture.serve();
    let client = support::key();
    host.pair(&client);
    let dir = cwd(&host.scratch);
    let mut seen = Vec::new();
    with_link(host.url("Claude"), &client, host.peer, |rpc| {
        seen.push(initialize_as_work(rpc).expect("held").to_string());
        seen.push(
            rpc.request("session/new", json!({"cwd": dir, "mcpServers": []}))
                .expect("a session opens")
                .to_string(),
        );
        let file = login_file(&host.home()).expect("the login file");
        assert!(
            std::fs::read_to_string(&file)
                .expect("reads")
                .contains(CANARY)
        );
        std::fs::write(&file, rotated(2, 16)).expect("rotated");
        std::thread::sleep(Duration::from_millis(1500));
        seen.extend(rpc.updates.borrow().iter().map(Value::to_string));
    })
    .expect("served");
    waits_for("the connection is over", || {
        !login_file(&host.home()).is_some_and(|f| f.exists())
    });
    let log = std::fs::read_to_string(&log).expect("the host's log");
    let listed = host_command()
        .args(["accounts", "list", "--config"])
        .arg(&cfg)
        .env("AGENTIC_PEER_HOME", host.home())
        .output()
        .expect("runs");
    let record = std::fs::read_to_string(&record).expect("the stand-in's record");
    let config = std::fs::read_to_string(&cfg).expect("canoa.cfg");
    // Everything the host left on disk, the account store and its directories included (the host has no ledger of its own:
    // the session ledger is the app's, and takes only what the app is shown, which the messages above are).
    let mut on_disk = String::new();
    let mut found = vec![host.scratch.0.clone()];
    while let Some(path) = found.pop() {
        for entry in std::fs::read_dir(&path).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                found.push(path);
            } else if path.extension().is_some_and(|e| e == "exe")
                || path.file_name().is_some_and(|n| n == "claude")
            {
                // The stand-in's own program holds the canary as text, to write it into a login.
            } else if let Ok(bytes) = std::fs::read(&path) {
                assert!(
                    !String::from_utf8_lossy(&bytes).contains(CANARY),
                    "the canary is in {}",
                    path.display()
                );
                on_disk.push_str(&path.to_string_lossy());
            }
        }
    }
    assert!(
        on_disk.contains("accounts"),
        "the walk found the accounts directory: {on_disk}"
    );
    for (place, content) in [
        ("canoa.cfg", config),
        ("the host's log", log),
        ("the harness's arguments and environment names", record),
        ("what the client saw", seen.join("\n")),
        (
            "accounts list",
            text(&listed.stdout) + &text(&listed.stderr),
        ),
    ] {
        assert!(!content.contains(CANARY), "the canary is in {place}");
    }
}

#[test]
fn a_credential_written_in_canoa_cfg_is_refused_naming_its_key() {
    // A key of the account table itself.
    let fixture = Fixture::bare();
    let cfg = std::fs::read_to_string(&fixture.config).expect("canoa.cfg");
    std::fs::write(
        &fixture.config,
        format!("{cfg}\n[host.accounts.work]\nkind = \"anthropic-api-key\"\nid = \"x\"\napi_key = \"CANARY-in-clear\"\n"),
    )
    .expect("written");
    let refused = fixture.canoa(&["accounts", "list"], None);
    let err = text(&refused.stderr);
    assert_eq!(refused.status.code(), Some(2), "{err}");
    assert!(err.contains("api_key") && !err.contains(CANARY), "{err}");

    // A credential among the settings, which the provider's own schema marks as one.
    let fixture = Fixture::bare();
    let cfg = std::fs::read_to_string(&fixture.config).expect("canoa.cfg");
    let cfg = cfg.replace(
        SETTINGS,
        "accounts = [\"work\"]\naccount_settings = { renew_poll_ms = 100, usage_endpoint = \"http://127.0.0.1:9\" }",
    );
    std::fs::write(
        &fixture.config,
        format!("{cfg}\n[host.accounts.work]\nkind = \"anthropic-api-key\"\nid = \"x\"\nsettings = {{ api_key = \"CANARY-in-clear\" }}\n"),
    )
    .expect("written");
    let served = host_command()
        .args(["serve", "--config"])
        .arg(&fixture.config)
        .env("AGENTIC_PEER_HOME", fixture.home())
        .stdin(Stdio::null())
        .output()
        .expect("canoa runs");
    let err = text(&served.stderr);
    assert!(!served.status.success(), "{err}");
    assert!(
        err.contains("api_key") && err.contains("credential") && !err.contains(CANARY),
        "{err}"
    );
}

#[test]
fn an_account_is_removed_with_its_credential_and_its_block() {
    let fixture = Fixture::signed_in();
    // An entry that offers it keeps it.
    let kept = fixture.canoa(&["accounts", "remove", "work"], None);
    assert!(!kept.status.success());
    assert!(
        text(&kept.stderr).contains("offers work"),
        "{}",
        text(&kept.stderr)
    );
    let cfg = std::fs::read_to_string(&fixture.config).expect("canoa.cfg");
    std::fs::write(&fixture.config, cfg.replace("accounts = [\"work\"]\n", ""))
        .expect("not offered");

    let removed = fixture.canoa(&["accounts", "remove", "work"], None);
    assert!(removed.status.success(), "{}", text(&removed.stderr));
    assert!(fixture.listed().is_empty());
    let cfg = std::fs::read_to_string(&fixture.config).expect("canoa.cfg");
    assert!(
        !cfg.contains("accounts.work") && cfg.contains("[host.agents.Claude]"),
        "{cfg}"
    );
    let accounts = fixture.home().join("accounts");
    let leftovers: Vec<_> = std::fs::read_dir(&accounts)
        .map(|entries| entries.flatten().map(|e| e.file_name()).collect())
        .unwrap_or_default();
    assert!(
        leftovers
            .iter()
            .all(|name| name.to_string_lossy() == "login"),
        "{leftovers:?}"
    );
}

#[test]
fn signing_in_again_replaces_the_stored_login() {
    let fixture = Fixture::signed_in();
    let again = fixture.canoa(&["accounts", "login", "work"], Some("654321#stand-in\n"));
    assert!(again.status.success(), "{}", text(&again.stderr));
    assert_eq!(fixture.account()["revision"], 2);
}

/// A fixture whose entry offers one account made by `method` (a pasted code for `subscription`, a typed key for `api-key`),
/// with `extra` lines in the entry.
fn offering(method: &str, input: &str, extra: &str) -> Fixture {
    let fixture = Fixture::bare();
    let added = fixture.canoa(
        &[
            "accounts",
            "add",
            "one",
            "--provider",
            if method == "api-key" {
                "anthropic_accounts"
            } else {
                "claude_accounts"
            },
            "--method",
            method,
        ],
        Some(input),
    );
    assert!(added.status.success(), "{}", text(&added.stderr));
    let mut cfg = std::fs::read_to_string(&fixture.config).expect("canoa.cfg");
    if method == "api-key" {
        // The key's models and limits are read from a loopback address nothing listens on, never from Anthropic.
        let at = cfg.find("[host.accounts.one]").expect("the account");
        let end = at + cfg[at..].find('\n').expect("a line") + 1;
        cfg.insert_str(end, "settings = { base_url = \"http://127.0.0.1:9\" }\n");
    }
    std::fs::write(
        &fixture.config,
        cfg.replace(
            SETTINGS,
            &format!("accounts = [\"one\"]\n{extra}account_settings = {{ renew_poll_ms = 100, usage_endpoint = \"http://127.0.0.1:9\" }}"),
        ),
    )
    .expect("the entry offers the account");
    fixture
}

/// The `--setting-sources` argument each start of the stand-in was given, after one session on the account `one`.
fn setting_sources_of(fixture: Fixture) -> Vec<String> {
    let (host, _log, record, _cfg) = fixture.serve();
    let client = support::key();
    host.pair(&client);
    let dir = cwd(&host.scratch);
    with_link(host.url("Claude"), &client, host.peer, |rpc| {
        rpc.request(
            "initialize",
            json!({"protocolVersion": 1, "clientCapabilities": {}, "_meta": {ACCOUNT_META: "one"}}),
        )
        .expect("initialized on the account");
        rpc.request("session/new", json!({"cwd": dir, "mcpServers": []}))
            .expect("a session opens");
    })
    .expect("served");
    waits_for("the stand-in started", || !records(&record).is_empty());
    records(&record)
        .iter()
        .filter_map(|each| each["args"].as_array())
        .flatten()
        .filter_map(Value::as_str)
        .filter(|arg| arg.starts_with("--setting-sources"))
        .map(str::to_owned)
        .collect()
}

#[test]
fn an_entry_offering_an_api_key_loads_no_settings_file_so_a_repository_cannot_move_the_key() {
    let sources = setting_sources_of(offering("api-key", "sk-test-key-0000\n", ""));
    assert!(!sources.is_empty());
    assert!(
        sources.iter().all(|arg| arg == "--setting-sources="),
        "{sources:?}"
    );
}

#[test]
fn an_entry_offering_a_login_keeps_the_providers_own_choice_of_settings() {
    let sources = setting_sources_of(offering("subscription", "123456#stand-in\n", ""));
    assert!(
        sources.iter().all(|arg| arg != "--setting-sources="),
        "{sources:?}"
    );
}

#[test]
fn an_entrys_own_setting_sources_win_over_that_default() {
    let sources = setting_sources_of(offering(
        "api-key",
        "sk-test-key-0000\n",
        "setting_sources = [\"project\"]\n",
    ));
    assert!(
        sources.iter().all(|arg| arg == "--setting-sources=project"),
        "{sources:?}"
    );
    assert!(!sources.is_empty());
}

/// A host with no session bus keeps an account in sealed files by itself, with `[secrets] accounts` left at its default.
#[cfg(target_os = "linux")]
#[test]
fn a_host_with_no_session_bus_signs_an_account_in_and_keeps_it_in_files() {
    let fixture = Fixture::bare();
    let cfg = std::fs::read_to_string(&fixture.config).expect("canoa.cfg");
    std::fs::write(
        &fixture.config,
        cfg.replace(
            "[secrets]
accounts = \"file\"
",
            "[host]
",
        ),
    )
    .expect("canoa.cfg without accounts");
    let added = fixture.canoa_on(
        &[
            "accounts",
            "add",
            "work",
            "--provider",
            "claude_accounts",
            "--method",
            "subscription",
        ],
        Some("123456#stand-in\n"),
        true,
    );
    assert!(added.status.success(), "{}", text(&added.stderr));
    let listed = fixture.canoa_on(&["accounts", "list"], None, true);
    let out = text(&listed.stdout);
    assert!(
        out.contains("work claude_accounts claude-login signed in"),
        "{out}"
    );
    assert!(
        out.contains("non-default: [secrets] accounts is auto and "),
        "{out}"
    );
    let vault = fixture.home().join("secrets").join("vault.guacara");
    assert!(vault.is_file(), "the login is in the home's own vault");
}

#[test]
fn an_account_offered_while_the_host_serves_is_there_for_the_next_connection() {
    let (host, log, _record, cfg) = Fixture::unlisted().serve();
    let client = support::key();
    host.pair(&client);
    let start = || {
        with_link(host.url("Claude"), &client, host.peer, |rpc| {
            initialize_as_work(rpc)
        })
        .expect("served")
    };
    let not_offered = |answer: Result<Value, Value>| {
        let refused = answer.expect_err("not offered");
        assert!(
            refused["message"]
                .as_str()
                .is_some_and(|why| why.contains("does not offer")),
            "{refused}"
        );
    };
    not_offered(start());
    let before = std::fs::read_to_string(&cfg).expect("canoa.cfg");
    let offering = before.replace(SETTINGS, &format!("accounts = [\"work\"]\n{SETTINGS}"));
    assert_ne!(offering, before);
    std::fs::write(&cfg, &offering).expect("offered");
    let taken = start().expect("a start on the account offered meanwhile");
    assert_eq!(
        taken["_meta"][ACCOUNT_META],
        json!({"name": "work", "kind": "claude-login"}),
        "{taken}"
    );
    // Nothing starts while canoa.cfg cannot be read; the log says the offer stays.
    std::fs::write(&cfg, "[host.agents.Claude\n").expect("half written");
    start().expect_err("no route is known");
    let said = std::fs::read_to_string(&log).expect("the log");
    assert!(
        said.contains("the accounts offered stay as they were"),
        "{said}"
    );
    // Taken off, it is offered no more.
    std::fs::write(&cfg, &before).expect("taken off");
    not_offered(start());
}

#[test]
fn a_key_trusted_with_accounts_runs_a_session_on_an_account_the_entry_does_not_list() {
    let (trusted, other) = (support::key(), support::key());
    let fixture = Fixture::unlisted();
    let mut cfg = std::fs::read_to_string(&fixture.config).expect("canoa.cfg");
    cfg.push_str(&format!(
        "
[host.control]
grants = {{ \"{}\" = [\"accounts\"] }}
",
        trusted.peer_id()
    ));
    std::fs::write(&fixture.config, cfg).expect("canoa.cfg");
    let (host, _log, _record, _cfg) = fixture.serve();
    host.pair(&trusted);
    host.pair(&other);
    // A key with no grant for accounts is turned away, as an entry that lists none has always done.
    let refused = with_link(host.url("Claude"), &other, host.peer, |rpc| {
        initialize_as_work(rpc).expect_err("not listed")
    })
    .expect("served");
    assert!(
        refused["message"]
            .as_str()
            .is_some_and(|why| why.contains("does not offer")),
        "{refused}"
    );
    // The trusted key chooses it, and the connection reports it.
    let chosen = with_link(host.url("Claude"), &trusted, host.peer, |rpc| {
        initialize_as_work(rpc).expect("an account of the provider")
    })
    .expect("served");
    assert_eq!(
        chosen["_meta"][ACCOUNT_META],
        json!({"name": "work", "kind": "claude-login"}),
        "{chosen}"
    );
    // It may also run on the login the program has where it runs, which `null` says.
    let own = with_link(host.url("Claude"), &trusted, host.peer, |rpc| {
        rpc.request(
            "initialize",
            json!({"protocolVersion": 1, "clientCapabilities": {}, "_meta": {ACCOUNT_META: null}}),
        )
        .expect("the machine's login")
    })
    .expect("served");
    assert!(own["_meta"].get(ACCOUNT_META).is_none(), "{own}");
}

/// A fixture whose `anthropic_accounts` provider made the account `one` from a key, and whose entry `Pi` runs the Pi stand-in and
/// offers it; `extra` is more of canoa.cfg. The names of what each start of Pi was given are in `pi.log` of the scratch.
fn pi_on_a_claude_key(extra: &str) -> Fixture {
    let fixture = Fixture::bare();
    let added = fixture.canoa(
        &[
            "accounts",
            "add",
            "one",
            "--provider",
            "anthropic_accounts",
            "--method",
            "api-key",
        ],
        Some("sk-test-key-0000\n"),
    );
    assert!(added.status.success(), "{}", text(&added.stderr));
    let pi = fixture
        .scratch
        .0
        .join(format!("pi{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(example("fake_pi", false), &pi).expect("the Pi stand-in is copied");
    let mut cfg = std::fs::read_to_string(&fixture.config).expect("canoa.cfg");
    cfg.push_str(&format!(
        "\n[host.agents.Pi]\nharness = \"pi\"\nexecutable = {}\naccounts = [\"one\"]\n{extra}",
        quoted(&pi.to_string_lossy())
    ));
    std::fs::write(&fixture.config, cfg).expect("canoa.cfg");
    fixture
}

#[test]
fn an_account_says_which_standards_it_provides() {
    let fixture = Fixture::signed_in();
    assert_eq!(fixture.account()["types"], json!(["claude-code"]));
    let fixture = offering("api-key", "sk-test-key-0000\n", "");
    assert_eq!(fixture.account()["types"], json!(["anthropic-api"]));
}

#[test]
fn a_pi_session_runs_on_an_anthropic_key_that_coqui_acp_anthropic_made() {
    let fixture = pi_on_a_claude_key("");
    let scratch = fixture.scratch.0.clone();
    let log = scratch.join("pi.log");
    // The key's models are asked of its vendor's own address, which Pi cannot be moved from: the host's proxy is a loopback address nothing listens on, so the list is not read and the session goes on. It is the host's setting, not a variable, which the test guard would not follow.
    let config = format!(
        "{}\n[network]\nroute = \"dead\"\n[network.routes.dead]\nprovider = \"manual\"\nsettings = {{ all_proxy = \"http://127.0.0.1:9\" }}\n",
        std::fs::read_to_string(&fixture.config).expect("canoa.cfg")
    );
    let env = vec![
        ("COQUI_ACP_FAKE_PI_LOG", log.clone().into_os_string()),
        ("HTTPS_PROXY", "http://127.0.0.1:9".into()),
        ("https_proxy", "http://127.0.0.1:9".into()),
    ];
    let (host, _log) = Host::start_logged(fixture.scratch, &config, 3, &env);
    let client = support::key();
    host.pair(&client);
    let dir = cwd(&host.scratch);
    let answer = with_link(host.url("Pi"), &client, host.peer, |rpc| {
        let answer = rpc
            .request(
                "initialize",
                json!({"protocolVersion": 1, "clientCapabilities": {}, "_meta": {ACCOUNT_META: "one"}}),
            )
            .expect("initialized on the account");
        rpc.request("session/new", json!({"cwd": dir, "mcpServers": []}))
            .expect("a session opens");
        answer
    })
    .expect("served");
    assert_eq!(
        answer["_meta"][ACCOUNT_META],
        json!({"name": "one", "kind": "anthropic-api-key"}),
        "{answer}"
    );
    waits_for("Pi started", || !records(&log).is_empty());
    let names: Vec<String> = records(&log)
        .iter()
        .filter_map(|each| each["env_names"].as_array())
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    assert!(
        names.contains(&"ANTHROPIC_API_KEY".to_owned()),
        "Pi was given the key in the variable it reads: {names:?}"
    );
    assert!(
        names.contains(&"PI_CODING_AGENT_DIR".to_owned()),
        "and a directory of its own for the account: {names:?}"
    );
}

#[test]
fn an_entry_that_lists_an_account_its_harness_takes_no_standard_of_does_not_start_and_says_why() {
    // A Claude subscription provides `claude-code`, which only Claude Code takes.
    let fixture = Fixture::unlisted();
    let codex = fixture
        .scratch
        .0
        .join(format!("codex{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(example("harness_standin", false), &codex).expect("copied");
    let mut cfg = std::fs::read_to_string(&fixture.config).expect("canoa.cfg");
    cfg.push_str(&format!(
        "\n[host.agents.Codex]\nharness = \"codex\"\nexecutable = {}\naccounts = [\"work\"]\n",
        quoted(&codex.to_string_lossy())
    ));
    std::fs::write(&fixture.config, cfg).expect("canoa.cfg");
    let output = fixture.canoa(&["serve"], None);
    assert!(!output.status.success());
    let said = text(&output.stderr);
    assert!(
        said.contains("account work cannot run on codex")
            && said.contains("claude-code")
            && said.contains("codex, openai-api"),
        "{said}"
    );
}

// The model option of a session on an account is that account's list, whoever the vendor is.

/// The models the stand-in Claude Code lists beside `standin-small`: the first resolves to what the account's own list holds, the
/// second to what it does not.
const MORE: &str = "standin-medium=claude-standin-1-2,standin-large=claude-standin-2-0";

/// The model option of a `session/new` answer or of the answer to a choice.
fn model_option(answer: &Value) -> &Value {
    answer["configOptions"]
        .as_array()
        .expect("options")
        .iter()
        .find(|option| option["category"] == "model")
        .unwrap_or_else(|| panic!("a model option in {answer}"))
}

/// The values of the choices of a model option, in the order they are offered.
fn choices_of(option: &Value) -> Vec<String> {
    option["options"]
        .as_array()
        .expect("choices")
        .iter()
        .filter_map(|each| each["value"].as_str())
        .map(str::to_owned)
        .collect()
}

/// The label of the choice `value` of a model option.
fn label_of(option: &Value, value: &str) -> String {
    option["options"]
        .as_array()
        .expect("choices")
        .iter()
        .find(|each| each["value"] == value)
        .and_then(|each| each["name"].as_str())
        .unwrap_or_else(|| panic!("a choice {value} in {option}"))
        .to_owned()
}

/// Opens a session of the entry `entry` (on the account `work`, when `account` says) and runs `then` on its link and its answer.
fn open_session<T>(
    (host, client): (&Host, &cabuya::auth::Identity),
    (entry, account): (&str, Option<&str>),
    then: impl FnOnce(&support::Rpc<'_, coqui_transport_web::websocket::Channel>, &Value) -> T,
) -> T {
    let dir = cwd(&host.scratch);
    with_link(host.url(entry), client, host.peer, |rpc| {
        let meta = match account {
            Some(account) => json!({ACCOUNT_META: account}),
            None => json!({}),
        };
        rpc.request(
            "initialize",
            json!({"protocolVersion": 1, "clientCapabilities": {}, "_meta": meta}),
        )
        .expect("initialized");
        let opened = rpc
            .request("session/new", json!({"cwd": dir, "mcpServers": []}))
            .expect("a session opens");
        then(rpc, &opened)
    })
    .expect("served")
}

fn set_model(
    rpc: &support::Rpc<'_, coqui_transport_web::websocket::Channel>,
    opened: &Value,
    value: &str,
) -> Result<Value, Value> {
    rpc.request(
        "session/set_config_option",
        json!({"sessionId": opened["sessionId"], "configId": "model", "value": value}),
    )
}

/// A loopback stand-in for Anthropic's model list that keeps the head of every request it is asked.
fn recording_model_api() -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = format!("http://{}", listener.local_addr().expect("its address"));
    let heads = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let kept = std::sync::Arc::clone(&heads);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut bytes = Vec::new();
            let mut chunk = [0_u8; 1024];
            while !bytes.windows(4).any(|window| window == b"\r\n\r\n") {
                match std::io::Read::read(&mut stream, &mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => bytes.extend_from_slice(&chunk[..n]),
                }
            }
            kept.lock()
                .expect("a lock")
                .push(String::from_utf8_lossy(&bytes).into_owned());
            let body = json!({
                "data": [{"id": "claude-standin-1-2", "type": "model", "display_name": "Standin 1.2"}],
                "has_more": false,
                "last_id": "claude-standin-1-2",
            })
            .to_string();
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    (address, heads)
}

#[test]
fn a_session_on_an_account_at_its_vendors_address_offers_the_models_the_account_lists_and_no_other()
{
    let fixture = Fixture::signed_in();
    let (host, _log, _record, _cfg) = fixture.serve_as(
        true,
        &[
            ("STANDIN_DEFAULT_MODEL", "1"),
            ("STANDIN_MORE_MODELS", MORE),
        ],
    );
    let client = support::key();
    host.pair(&client);
    let (offered, current, default_label) =
        open_session((&host, &client), ("Claude", Some("work")), |_, opened| {
            let option = model_option(opened);
            (
                choices_of(option),
                option["currentValue"].clone(),
                label_of(option, "default"),
            )
        });
    // Claude Code offers four; the account's own list holds what three of them resolve to.
    assert_eq!(offered, ["standin-small", "default", "standin-medium"]);
    assert_eq!(current, "default");
    assert!(
        !default_label.contains("not one"),
        "the agent's own choice stands for the listed default and is not marked: {default_label}"
    );
}

#[test]
fn a_model_the_account_does_not_list_is_refused_naming_the_account_before_the_agent_hears_of_it() {
    let fixture = Fixture::signed_in();
    let (host, _log, record, _cfg) = fixture.serve_as(
        true,
        &[
            ("STANDIN_DEFAULT_MODEL", "1"),
            ("STANDIN_MORE_MODELS", MORE),
        ],
    );
    let client = support::key();
    host.pair(&client);
    open_session((&host, &client), ("Claude", Some("work")), |rpc, opened| {
        let refused = set_model(rpc, opened, "standin-large").expect_err("not a model it lists");
        assert_eq!(refused["code"], -32602, "{refused}");
        let why = refused["message"].as_str().expect("a reason");
        assert!(
            why.contains("account \"work\"")
                && why.contains("\"standin-large\"")
                && why.contains("standin-medium"),
            "{why}"
        );
        set_model(rpc, opened, "standin-medium").expect("a model it lists is taken");
    });
    let asked: Vec<String> = records(&record)
        .iter()
        .filter(|line| line["control"] == "set_model")
        .map(|line| line["request"].to_string())
        .collect();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert!(asked[0].contains("standin-medium"), "{asked:?}");
}

#[test]
fn what_the_agent_says_after_a_choice_is_narrowed_to_the_accounts_list_too() {
    let fixture = Fixture::signed_in();
    let (host, _log, _record, _cfg) = fixture.serve_as(
        true,
        &[
            ("STANDIN_DEFAULT_MODEL", "1"),
            ("STANDIN_MORE_MODELS", MORE),
        ],
    );
    let client = support::key();
    host.pair(&client);
    let later = open_session((&host, &client), ("Claude", Some("work")), |rpc, opened| {
        set_model(rpc, opened, "standin-medium").expect("a model it lists is taken")
    });
    let option = model_option(&later);
    assert_eq!(option["currentValue"], "standin-medium", "{later}");
    assert_eq!(
        choices_of(option),
        ["standin-small", "default", "standin-medium"]
    );
}

#[test]
fn the_model_in_use_stays_in_the_option_and_is_said_not_to_be_listed() {
    // No `default` in the account's list, which is where a session that names no model starts.
    let fixture = Fixture::signed_in();
    let (host, _log, _record, _cfg) = fixture.serve();
    let client = support::key();
    host.pair(&client);
    let (offered, current, label) =
        open_session((&host, &client), ("Claude", Some("work")), |_, opened| {
            let option = model_option(opened);
            (
                choices_of(option),
                option["currentValue"].clone(),
                label_of(option, "default"),
            )
        });
    assert_eq!(offered, ["standin-small", "default"]);
    assert_eq!(current, "default");
    assert!(label.contains("not one account \"work\" lists"), "{label}");
}

#[test]
fn a_list_that_cannot_be_read_keeps_the_agents_options_says_so_once_and_refuses_nothing() {
    let fixture = Fixture::signed_in_at("http://127.0.0.1:9");
    let (host, _log, _record, _cfg) = fixture.serve_as(
        true,
        &[
            ("STANDIN_DEFAULT_MODEL", "1"),
            ("STANDIN_MORE_MODELS", MORE),
        ],
    );
    let client = support::key();
    host.pair(&client);
    open_session((&host, &client), ("Claude", Some("work")), |rpc, opened| {
        let option = model_option(opened);
        assert_eq!(
            choices_of(option),
            [
                "standin-small",
                "default",
                "standin-medium",
                "standin-large"
            ],
            "today's options"
        );
        let said = option["description"].as_str().expect("a description");
        assert!(
            said.contains("Could not read the models account \"work\" lists"),
            "{said}"
        );
        let taken = set_model(rpc, opened, "standin-large").expect("nothing is refused");
        let option = model_option(&taken);
        assert_eq!(option["currentValue"], "standin-large");
        assert!(
            option
                .get("description")
                .is_none_or(|text| !text.as_str().unwrap_or_default().contains("Could not read")),
            "it is said once: {option}"
        );
    });
}

#[test]
fn the_list_is_asked_only_when_a_session_shows_its_models_and_with_the_accounts_own_credential() {
    let (address, heads) = recording_model_api();
    let fixture = Fixture::signed_in_at(&address);
    let (host, _log, _record, _cfg) = fixture.serve();
    let client = support::key();
    host.pair(&client);
    let asked = || -> Vec<String> {
        heads
            .lock()
            .expect("a lock")
            .iter()
            .filter(|head| head.starts_with("GET /v1/models"))
            .cloned()
            .collect()
    };
    // A connection that starts on the account and shows no model asks nothing.
    with_link(host.url("Claude"), &client, host.peer, |rpc| {
        initialize_as_work(rpc).expect("initialized on the account");
    })
    .expect("served");
    assert!(asked().is_empty(), "{:?}", asked());
    open_session((&host, &client), ("Claude", Some("work")), |_, _| ());
    let asked = asked();
    assert!(!asked.is_empty(), "the list was asked");
    assert!(
        asked.iter().all(|head| head
            .to_ascii_lowercase()
            .contains("authorization: bearer canary-access-1")),
        "each ask carries the account's own login: {asked:?}"
    );
}

// When the list is asked, how often, what it takes of the program, and how long a session waits for it.

/// The milliseconds since the Unix epoch, which the host, the stand-ins and the test share.
fn now_ms() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("a time")
        .as_millis()
}

/// A loopback stand-in for the account's model list that keeps the head of every request with the moment it came, and, while it is
/// held, answers none.
struct Api {
    address: String,
    asked: std::sync::Arc<std::sync::Mutex<Vec<(String, u128)>>>,
    answered: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    open: std::sync::Arc<(std::sync::Mutex<bool>, std::sync::Condvar)>,
}

impl Api {
    /// A list of the one model the stand-in Claude Code resolves its `standin-small` to, that answers at once, or, with `held`,
    /// only after [`Api::release`].
    fn start(held: bool) -> Self {
        Self::listing(held, &["claude-standin-1-2"])
    }

    /// As [`Api::start`], listing `ids`.
    fn listing(held: bool, ids: &[&str]) -> Self {
        Self::listing_after(held, ids, 0)
    }

    /// As [`Api::listing`], answering `after` milliseconds after the request is read.
    fn listing_after(held: bool, ids: &[&str], after: u64) -> Self {
        use std::sync::atomic::Ordering;
        let ids: Vec<String> = ids.iter().map(|id| (*id).to_owned()).collect();
        use std::sync::{Arc, Condvar, Mutex};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let address = format!("http://{}", listener.local_addr().expect("its address"));
        let asked = Arc::new(Mutex::new(Vec::new()));
        let answered = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let open = Arc::new((Mutex::new(!held), Condvar::new()));
        let (kept, counted, gate) = (Arc::clone(&asked), Arc::clone(&answered), Arc::clone(&open));
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let (kept, counted, gate) =
                    (Arc::clone(&kept), Arc::clone(&counted), Arc::clone(&gate));
                let ids = ids.clone();
                std::thread::spawn(move || {
                    let mut bytes = Vec::new();
                    let mut chunk = [0_u8; 1024];
                    while !bytes.windows(4).any(|window| window == b"\r\n\r\n") {
                        match std::io::Read::read(&mut stream, &mut chunk) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => bytes.extend_from_slice(&chunk[..n]),
                        }
                    }
                    kept.lock()
                        .expect("a lock")
                        .push((String::from_utf8_lossy(&bytes).into_owned(), now_ms()));
                    let (lock, released) = &*gate;
                    let mut open = lock.lock().expect("a lock");
                    while !*open {
                        open = released.wait(open).expect("a lock");
                    }
                    drop(open);
                    std::thread::sleep(Duration::from_millis(after));
                    let data: Vec<Value> = ids
                        .iter()
                        .map(|id| json!({"id": id, "object": "model", "type": "model", "display_name": id}))
                        .collect();
                    let body = json!({"object": "list", "data": data, "has_more": false,
                        "last_id": ids.last()})
                    .to_string();
                    let _ = write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    counted.fetch_add(1, Ordering::SeqCst);
                });
            }
        });
        Self {
            address,
            asked,
            answered,
            open,
        }
    }

    /// The moments the list was asked, in order.
    fn lists(&self) -> Vec<u128> {
        self.asked
            .lock()
            .expect("a lock")
            .iter()
            .filter(|(head, _)| head.starts_with("GET /v1/models"))
            .map(|(_, at)| *at)
            .collect()
    }

    /// Lets the held requests be answered, and every later one.
    fn release(&self) {
        let (lock, released) = &*self.open;
        *lock.lock().expect("a lock") = true;
        released.notify_all();
    }

    /// How many requests were answered.
    fn answered(&self) -> usize {
        self.answered.load(std::sync::atomic::Ordering::SeqCst)
    }
}

/// What a run of the host that stands on the stand-in `api` was started with.
fn on_api(api: &Api, more: &[(&str, &str)]) -> (Host, PathBuf) {
    let (host, _log, record, _cfg) = Fixture::signed_in_at(&api.address).serve_as(true, more);
    (host, record)
}

/// Opens a session on the account `work` of the entry `Claude` once the account is free (the host lets go of it a moment after the
/// previous connection's link closes), and runs `then` on its link and its answer.
fn session_when_free<T>(
    host_and_client: (&Host, &cabuya::auth::Identity),
    then: impl FnOnce(&support::Rpc<'_, coqui_transport_web::websocket::Channel>, &Value) -> T,
) -> T {
    session_on(host_and_client, "work", then)
}

/// As [`session_when_free`], on the account `account`.
fn session_on<T>(
    (host, client): (&Host, &cabuya::auth::Identity),
    account: &str,
    then: impl FnOnce(&support::Rpc<'_, coqui_transport_web::websocket::Channel>, &Value) -> T,
) -> T {
    let dir = cwd(&host.scratch);
    let mut then = Some(then);
    let mut result = None;
    waits_for("the account is free for the next session", || {
        let opened = with_link(host.url("Claude"), client, host.peer, |rpc| {
            let meta = json!({ACCOUNT_META: account});
            rpc.request(
                "initialize",
                json!({"protocolVersion": 1, "clientCapabilities": {}, "_meta": meta}),
            )
            .ok()?;
            let opened = rpc
                .request("session/new", json!({"cwd": dir, "mcpServers": []}))
                .ok()?;
            Some(then.take().expect("run once")(rpc, &opened))
        });
        result = opened.ok().flatten();
        result.is_some()
    });
    result.expect("a session opened")
}

/// How many times the stand-in recorded `key`.
fn recorded(record: &Path, key: &str) -> usize {
    records(record)
        .iter()
        .filter(|line| line.get(key).is_some())
        .count()
}

#[test]
fn the_list_is_asked_when_the_session_is_requested_beside_the_agent_and_not_when_its_answer_comes()
{
    // The agent that runs the session answers its start 2.5 s late and the account's service answers the list 1.5 s late: asked
    // beside each other, the list is asked before the agent has answered. (An account of a login holds the login's files
    // for a program at a time, so the listing waits for the session's program; a key does not.)
    let api = Api::listing_after(false, &["claude-standin-1-2"], 1500);
    let fixture = claude_on_a_key(&api);
    let (host, _log, record, _cfg) =
        fixture.serve_as(true, &[("STANDIN_SESSION_DELAY_MS", "2500")]);
    let client = support::key();
    host.pair(&client);
    let requested = now_ms();
    session_on((&host, &client), "one", |_, _| ());
    let initialized: u128 = records(&record)
        .iter()
        .find_map(|line| line["initialized_at_ms"].as_str()?.parse().ok())
        .expect("the agent answered its start");
    let asked = api.lists();
    assert!(!asked.is_empty(), "the list was asked");
    assert!(
        asked[0] < initialized,
        "requested at {requested}, the list was asked at {} and the agent answered at {initialized}: it is asked beside the agent's work, not after its answer",
        asked[0]
    );
}

#[test]
fn a_second_connection_on_the_account_is_answered_from_the_list_the_first_read() {
    let api = Api::start(false);
    let (host, record) = on_api(
        &api,
        &[
            ("STANDIN_DEFAULT_MODEL", "1"),
            ("STANDIN_MORE_MODELS", MORE),
        ],
    );
    let client = support::key();
    host.pair(&client);
    let began = Instant::now();
    let first = session_when_free((&host, &client), |_, opened| {
        choices_of(model_option(opened))
    });
    eprintln!(
        "TIMING first session on the account opened in {:?}",
        began.elapsed()
    );
    let starts = recorded(&record, "harness");
    let began = Instant::now();
    let second = session_when_free((&host, &client), |_, opened| {
        choices_of(model_option(opened))
    });
    eprintln!(
        "TIMING second session on the account opened in {:?}",
        began.elapsed()
    );
    assert_eq!(first, second, "both sessions are narrowed to the list");
    assert_eq!(first, ["standin-small", "default", "standin-medium"]);
    assert_eq!(
        api.lists().len(),
        1,
        "the second connection asked the account's service nothing"
    );
    assert_eq!(
        recorded(&record, "harness") - starts,
        1,
        "and started only the program its session runs on, none to list"
    );
}

#[test]
fn the_ask_for_the_scope_runs_no_version_of_the_program() {
    let api = Api::start(false);
    let (host, record) = on_api(&api, &[("STANDIN_RECORD_VERSION", "1")]);
    let client = support::key();
    host.pair(&client);
    session_when_free((&host, &client), |_, _| ());
    list_asked(&api, 1);
    // The program the session runs on may say its version once; the scope's ask says none.
    assert!(
        recorded(&record, "version_asked") <= 1,
        "the scope uses no version, so none was asked for it"
    );
}

/// The longest a session may take to open when the list is held back, with the stand-ins: the bound and the program's start.
const OPENS_WITHIN: Duration = Duration::from_secs(7);

#[test]
fn a_list_held_back_costs_a_session_the_bound_and_is_kept_for_the_next_connection_when_it_comes() {
    let api = Api::start(true);
    let (host, _record) = on_api(
        &api,
        &[
            ("STANDIN_DEFAULT_MODEL", "1"),
            ("STANDIN_MORE_MODELS", MORE),
        ],
    );
    let client = support::key();
    host.pair(&client);
    let began = Instant::now();
    let (opened_in, said, offered) = session_when_free((&host, &client), |_, opened| {
        let took = began.elapsed();
        let option = model_option(opened);
        let said = option["description"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let offered = choices_of(option);
        // The list comes after the session is open: its answer is kept for the next connection.
        api.release();
        (took, said, offered)
    });
    eprintln!("TIMING session with a held-back list opened in {opened_in:?}");
    assert!(
        opened_in < OPENS_WITHIN,
        "the session waited {opened_in:?} for a list that was held back"
    );
    assert!(
        said.contains("Could not read the models account \"work\" lists")
            && said.contains("in time"),
        "{said}"
    );
    assert!(
        offered.iter().any(|id| id == "standin-large"),
        "the agent's own options stand: {offered:?}"
    );
    waits_for("the held list was answered", || api.answered() >= 1);
    // The kept list is put away a moment after it is answered.
    std::thread::sleep(Duration::from_secs(1));
    let later = session_when_free((&host, &client), |_, opened| {
        choices_of(model_option(opened))
    });
    assert_eq!(
        later,
        ["standin-small", "default", "standin-medium"],
        "the next connection is scoped by the list that came late"
    );
    assert_eq!(api.lists().len(), 1, "and asked nothing");
}

/// Signs the account `work` in again with `canoa accounts login`, as a person does while the host runs; true when it was done.
fn login_again(scratch: &Path) -> bool {
    let mut command = host_command();
    for name in KEYS {
        command.env_remove(name);
    }
    let mut child = command
        .args(["accounts", "login", "work", "--config"])
        .arg(scratch.join("canoa.cfg"))
        .env("HOME", scratch.join("user"))
        .env("USERPROFILE", scratch.join("user"))
        .env("PI_CODING_AGENT_DIR", scratch.join("pi_home"))
        .env("AGENTIC_PEER_HOME", scratch.join("home"))
        .env("CLAUDE_CONFIG_DIR", scratch.join("claude_home"))
        .env("CODEX_HOME", scratch.join("codex_home"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("canoa runs");
    let mut stdin = child.stdin.take().expect("its input");
    let _ = stdin.write_all(b"654321#stand-in\n");
    drop(stdin);
    child
        .wait_with_output()
        .expect("canoa ends")
        .status
        .success()
}

#[test]
fn an_account_signed_in_again_is_asked_for_its_list_anew() {
    let api = Api::start(false);
    let (host, _record) = on_api(&api, &[]);
    let client = support::key();
    host.pair(&client);
    session_when_free((&host, &client), |_, _| ());
    session_when_free((&host, &client), |_, _| ());
    assert_eq!(api.lists().len(), 1, "the same login is listed once");
    // The host lets go of the account a moment after a connection ends, and signing in waits for it.
    waits_for("the account is signed in again", || {
        login_again(&host.scratch.0)
    });
    session_when_free((&host, &client), |_, _| ());
    list_asked(&api, 2);
    assert_eq!(api.lists().len(), 2, "a login made again is listed anew");
}

/// Waits until the service was asked for its list `times` times: a session is answered after a few seconds with the list or
/// without it, and the host goes on asking behind it.
fn list_asked(api: &Api, times: usize) {
    waits_for("the account's service is asked for its list", || {
        api.lists().len() >= times
    });
}

/// A canoa.cfg with the entry `Claude` on the stand-in, offering the Anthropic key account `one`, whose models are asked of `api`.
fn claude_on_a_key(api: &Api) -> Fixture {
    let fixture = Fixture::bare();
    let added = fixture.canoa(
        &[
            "accounts",
            "add",
            "one",
            "--provider",
            "anthropic_accounts",
            "--method",
            "api-key",
        ],
        Some("sk-ant-test-key-0000\n"),
    );
    assert!(added.status.success(), "{}", text(&added.stderr));
    let mut cfg = std::fs::read_to_string(&fixture.config).expect("canoa.cfg");
    let at = cfg.find("[host.accounts.one]").expect("the account");
    let end = at + cfg[at..].find('\n').expect("a line") + 1;
    cfg.insert_str(
        end,
        &format!("settings = {{ base_url = \"{}\" }}\n", api.address),
    );
    let cfg = cfg.replace(SETTINGS, &format!("accounts = [\"one\"]\n{SETTINGS}"));
    std::fs::write(&fixture.config, cfg).expect("canoa.cfg");
    fixture
}

/// A canoa.cfg with the entry `Codex` on the stand-in, offering the OpenAI key account `one`, whose models are asked of `api`. The
/// names of the requests the stand-in Codex heard are in the record of the scratch.
fn codex_on_a_key(api: &Api) -> Fixture {
    let fixture = Fixture::bare();
    let added = fixture.canoa(
        &[
            "accounts",
            "add",
            "one",
            "--provider",
            "openai_accounts",
            "--method",
            "api-key",
        ],
        Some("sk-test-key-0000\n"),
    );
    assert!(added.status.success(), "{}", text(&added.stderr));
    let codex = fixture
        .scratch
        .0
        .join(format!("codex{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(example("harness_standin", false), &codex).expect("the stand-in is copied");
    let mut cfg = std::fs::read_to_string(&fixture.config).expect("canoa.cfg");
    let at = cfg.find("[host.accounts.one]").expect("the account");
    let end = at + cfg[at..].find('\n').expect("a line") + 1;
    cfg.insert_str(
        end,
        &format!("settings = {{ base_url = \"{}\" }}\n", api.address),
    );
    cfg.push_str(&format!(
        "\n[host.agents.Codex]\nharness = \"codex\"\nexecutable = {}\naccounts = [\"one\"]\naccount_settings = {{ executable = {} }}\n",
        quoted(&codex.to_string_lossy()),
        quoted(&codex.to_string_lossy())
    ));
    std::fs::write(&fixture.config, cfg).expect("canoa.cfg");
    fixture
}

#[test]
fn a_start_on_a_key_leaves_a_name_its_list_lacks_to_the_session() {
    // A key lists its API's ids only, so a name missing from the list may still be an alias the program takes.
    let api = Api::listing(false, &["standin-small"]);
    let fixture = codex_on_a_key(&api);
    let config = std::fs::read_to_string(&fixture.config).expect("canoa.cfg");
    let env = vec![
        ("CODEX_HOME", fixture.codex_home().into_os_string()),
        ("STANDIN_RECORD", fixture.record.clone().into_os_string()),
    ];
    let (host, _log) = Host::start_logged(fixture.scratch, &config, 3, &env);
    let client = support::key();
    host.pair(&client);
    with_link(host.url("Codex"), &client, host.peer, |rpc| {
        initialize_on(rpc, "one", Some("standin-alias")).expect("the start is served");
    })
    .expect("served");
}

#[test]
fn codex_on_an_openai_key_offers_the_models_the_key_lists_and_refuses_one_it_does_not() {
    let api = Api::listing(false, &["standin-small", "standin-extra"]);
    let fixture = codex_on_a_key(&api);
    let record = fixture.record.clone();
    let config = std::fs::read_to_string(&fixture.config).expect("canoa.cfg");
    let env = vec![
        ("CODEX_HOME", fixture.codex_home().into_os_string()),
        ("STANDIN_RECORD", record.clone().into_os_string()),
        (
            "STANDIN_MORE_MODELS",
            "standin-extra=x,standin-legacy=x".into(),
        ),
    ];
    let (host, _log) = Host::start_logged(fixture.scratch, &config, 3, &env);
    let client = support::key();
    host.pair(&client);
    open_session((&host, &client), ("Codex", Some("one")), |rpc, opened| {
        let offered = choices_of(model_option(opened));
        assert!(
            offered.contains(&"standin-small".to_owned())
                && offered.contains(&"standin-extra".to_owned())
                && !offered.contains(&"standin-legacy".to_owned()),
            "the program offers standin-legacy too, which the key does not list: {offered:?}"
        );
        let refused = set_model(rpc, opened, "standin-legacy").expect_err("not listed");
        assert_eq!(refused["code"], -32602, "{refused}");
        let why = refused["message"].as_str().expect("a reason");
        assert!(
            why.contains("account \"one\"") && why.contains("\"standin-legacy\""),
            "{why}"
        );
        let taken = set_model(rpc, opened, "standin-extra").expect("a listed model is taken");
        assert_eq!(model_option(&taken)["currentValue"], "standin-extra");
    });
    assert!(
        !api.asked.lock().expect("a lock").is_empty(),
        "the key's list was asked"
    );
    let heard: Vec<String> = records(&record)
        .iter()
        .filter(|line| line.get("method").is_some())
        .map(|line| line["params"].to_string())
        .collect();
    assert!(
        heard
            .iter()
            .all(|params| !params.contains("standin-legacy")),
        "the agent never heard of the model that was refused: {heard:?}"
    );
}

#[test]
fn a_keys_models_are_listed_by_name_with_no_allowance_said_to_be_unknown() {
    let api = Api::listing(false, &["standin-small", "standin-extra"]);
    let fixture = codex_on_a_key(&api);
    let mut config = std::fs::read_to_string(&fixture.config).expect("canoa.cfg");
    config.push_str("\n[host.roles.work]\nmembers = [{ agent = \"Codex\", account = \"one\" }]\n");
    std::fs::write(&fixture.config, config).expect("canoa.cfg");
    // An account's models are listed once its usage has been read.
    let read = fixture.canoa(&["roles"], None);
    assert!(read.status.success(), "{}", text(&read.stderr));
    let listed = fixture.canoa(&["accounts", "list"], None);
    assert!(listed.status.success(), "{}", text(&listed.stderr));
    let said = text(&listed.stdout);
    assert!(
        said.lines()
            .any(|line| line.trim() == "models standin-small, standin-extra"),
        "{said}"
    );
}

/// A proxy on loopback that answers every tunnel it is asked for, and the destinations asked.
fn tunnels() -> (
    std::net::SocketAddr,
    std::sync::Arc<std::sync::Mutex<Vec<String>>>,
) {
    use std::io::{BufRead as _, BufReader};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = listener.local_addr().expect("its address");
    let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let kept = std::sync::Arc::clone(&asked);
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut line = String::new();
            let mut reader = BufReader::new(stream.try_clone().expect("the same stream"));
            let _ = reader.read_line(&mut line);
            let mut rest = String::new();
            while reader.read_line(&mut rest).is_ok_and(|read| read > 2) {
                rest.clear();
            }
            kept.lock()
                .expect("not poisoned")
                .push(line.trim().to_owned());
            let _ = stream.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n");
        }
    });
    (address, asked)
}

/// What the proxy `url` names, login and address, answers to a tunnel to `target`.
fn tunnel(url: &str, target: &str) -> String {
    use std::io::Read as _;
    let (login, address) = url
        .strip_prefix("http://")
        .and_then(|rest| rest.split_once('@'))
        .expect("a login and an address");
    let mut stream = std::net::TcpStream::connect(address).expect("the session's proxy");
    let login = data_encoding::BASE64.encode(login.as_bytes());
    write!(
        stream,
        "CONNECT {target} HTTP/1.1\r\nHost: {target}\r\nProxy-Authorization: Basic {login}\r\n\r\n"
    )
    .expect("asked");
    let mut head = [0_u8; 12];
    stream.read_exact(&mut head).expect("answered");
    text(&head)
}

#[test]
fn a_session_on_a_login_folder_goes_by_its_accounts_route_and_a_route_nothing_defines_starts_nothing()
 {
    let fixture = Fixture::signed_in();
    let (proxy, asked) = tunnels();
    let cfg = std::fs::read_to_string(&fixture.config).expect("canoa.cfg");
    let with = |route: &str| {
        cfg.replace(
            "[host.accounts.work]\n",
            &format!("[host.accounts.work]\nroute = \"{route}\"\n"),
        ) + &format!(
            "\n[network.routes.corp]\nprovider = \"manual\"\nsettings = {{ all_proxy = \"http://{proxy}\" }}\n"
        )
    };
    assert_ne!(with("corp").find("route = \"corp\""), None, "{cfg}");
    std::fs::write(&fixture.config, with("corp")).expect("written");
    // The host's own environment names a proxy too, which a program would inherit.
    let (host, _log, record, file) = fixture.serve_as(
        false,
        &[
            (
                "STANDIN_ENV",
                "HTTPS_PROXY,CLAUDE_CONFIG_DIR,ANTHROPIC_BASE_URL",
            ),
            ("HTTPS_PROXY", "http://127.0.0.1:9"),
        ],
    );
    let client = support::key();
    host.pair(&client);
    let dir = cwd(&host.scratch);
    with_link(host.url("Claude"), &client, host.peer, |rpc| {
        initialize_as_work(rpc).expect("starts");
        rpc.request("session/new", json!({"cwd": dir, "mcpServers": []}))
            .expect("a session");
        let started: Vec<Value> = records(&record)
            .into_iter()
            .filter(|line| line["env"]["CLAUDE_CONFIG_DIR"].is_string())
            .collect();
        // What the host starts to read the account beside the session leaves by the route itself.
        let (sessions, others): (Vec<&Value>, Vec<&Value>) = started
            .iter()
            .partition(|line| line["args"].to_string().contains("--permission-mode="));
        for other in others {
            assert_eq!(
                other["env"]["HTTPS_PROXY"],
                json!(format!("http://{proxy}")),
                "{other}"
            );
        }
        let env = &sessions.last().expect("the agent started")["env"];
        assert_eq!(
            env["ANTHROPIC_BASE_URL"],
            Value::Null,
            "the program has its own address built in"
        );
        let url = env["HTTPS_PROXY"].as_str().expect("a proxy").to_owned();
        assert_eq!(tunnel(&url, "api.anthropic.com:443"), "HTTP/1.1 200");
        assert_eq!(
            asked
                .lock()
                .expect("not poisoned")
                .last()
                .map(String::as_str),
            Some("CONNECT api.anthropic.com:443 HTTP/1.1")
        );
    })
    .expect("served");
    std::fs::write(&file, with("nowhere")).expect("written");
    let started = records(&record).len();
    let refused = std::cell::RefCell::new(Value::Null);
    waits_for("the account is free for the next start", || {
        with_link(host.url("Claude"), &client, host.peer, |rpc| {
            *refused.borrow_mut() = initialize_as_work(rpc).expect_err("a route nothing defines");
        })
        .expect("served");
        refused.borrow()["message"]
            .as_str()
            .is_some_and(|why| why.contains("nowhere"))
    });
    assert_eq!(records(&record).len(), started, "no agent was started");
}
