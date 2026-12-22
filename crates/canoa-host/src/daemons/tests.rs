//! The daemons of the loaded libraries, run against `examples/daemon_standin`, a program that listens on loopback and ends with its
//! standard input: started with the host, ready, published, restarted, ended with no process left, and kept stopped by a need.
//! `cargo build -p canoa-host --bin canoa --examples --all-features` makes the program.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    clippy::too_many_lines,
    reason = "a test names what it uses from std, and a scenario reads top to bottom"
)]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use super::*;
use crate::contributions::naming;
use crate::stored_secrets::{Memory, naming as naming_secrets};
use canoa::config_store::LayerRole;
use canoa::contribution::{
    ContributeRequest, Contribution, ContributionInfo, DaemonDecl, EnvAction, EnvOp,
    ExtensionContribution,
};
use canoa::host_daemon::{DaemonPlan, DaemonRequest, HostDaemon, Ready, Restart};
use canoa::reach::HostReach;
use canoa::setup::Need;
use coqui_acp_api::guatiao::Provider;
use coqui_acp_api::guatiao::library::{ProviderError, Registry};
use indexmap::IndexMap;
use serde_json::json;

/// The id of the credential the stand-in generates, and what a test puts there to look for.
const CREDENTIAL: &str = "proxy_credential";
const CANARY: &str = "canary-9d41c7e2-not-a-real-credential";

fn standin() -> PathBuf {
    let tests = std::env::current_exe().expect("the test knows where it is");
    let profile = tests
        .ancestors()
        .skip(1)
        .find(|dir| dir.join("examples").is_dir())
        .expect("a test binary is under target/<profile>");
    let path = profile
        .join("examples")
        .join(format!("daemon_standin{}", std::env::consts::EXE_SUFFIX));
    assert!(
        path.exists(),
        "{} is built by `cargo build -p canoa-host --bin canoa --examples --all-features`",
        path.display()
    );
    path
}

fn text_of(settings: &serde_json::Value, key: &str) -> Option<String> {
    settings
        .get(key)
        .and_then(|found| found.as_str())
        .map(str::to_owned)
}

/// The stand-in extension: a daemon whose plan the person's `[ext.standin]` shapes.
#[derive(Default, Debug, Provider)]
#[provider(ExtensionContribution, id = "standin", crate = ::coqui_acp_api::guatiao)]
struct Extension;

impl ExtensionContribution for Extension {
    fn describe(&self) -> Result<ContributionInfo, ProviderError> {
        Ok(ContributionInfo::new("standin", "Stand-in"))
    }

    fn contribute(
        &self,
        request: ContributeRequest,
        _reach: &dyn HostReach,
    ) -> Result<Contribution, ProviderError> {
        let own = canoa::config_store::json_of(&request.settings).unwrap_or_default();
        let mut daemon = DaemonDecl::new("proxy", "standin_daemon");
        daemon.title = Some("The proxy".into());
        daemon.required = own.get("required") == Some(&json!(true));
        if let Some(secret) = text_of(&own, "need_secret") {
            daemon = daemon.needing(Need::secret("upstream", "the upstream password", secret));
        }
        let mut contribution = Contribution::new();
        contribution.daemons.push(daemon);
        Ok(contribution)
    }
}

/// The stand-in daemon provider: the program is the example, the credential is generated, what it publishes names the port.
#[derive(Default, Debug, Provider)]
#[provider(HostDaemon, id = "standin_daemon", crate = ::coqui_acp_api::guatiao)]
struct Daemon;

impl HostDaemon for Daemon {
    fn plan(
        &self,
        request: DaemonRequest,
        _reach: &dyn HostReach,
    ) -> Result<DaemonPlan, ProviderError> {
        let own = canoa::config_store::json_of(&request.settings).unwrap_or_default();
        let state = text_of(&own, "state").expect("a test names its folder");
        let mut plan = DaemonPlan::new(standin().to_string_lossy());
        plan.args = vec![
            "--state".into(),
            state,
            "--record".into(),
            "CANOA_DAEMON_CREDENTIAL".into(),
        ];
        if let Some(extra) = own.get("args").and_then(|args| args.as_array()) {
            plan.args.extend(
                extra
                    .iter()
                    .filter_map(|arg| arg.as_str().map(str::to_owned)),
            );
        }
        if let Some(secret) = text_of(&own, "file_secret") {
            plan.args.push("--record-file".into());
            plan.args.push("CANOA_DAEMON_FILE".into());
            plan.secret_files.push(canoa::host_daemon::SecretFile::new(
                "CANOA_DAEMON_FILE",
                secret,
            ));
        }
        plan.env.push(EnvOp::from_secret(
            "CANOA_DAEMON_CREDENTIAL",
            EnvAction::Set,
            CREDENTIAL,
        ));
        plan.generate.push(CREDENTIAL.to_owned());
        plan.ready = Ready::line("listening on 127.0.0.1:{port}");
        plan.ready.timeout_seconds = own
            .get("ready_seconds")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0);
        let backoff: Vec<u64> = own
            .get("backoff_ms")
            .and_then(|list| list.as_array())
            .map(|list| list.iter().filter_map(serde_json::Value::as_u64).collect())
            .unwrap_or_default();
        let max = own
            .get("max")
            .and_then(serde_json::Value::as_u64)
            .and_then(|max| u32::try_from(max).ok());
        plan.restart = Restart::standard().by(&backoff, max);
        plan.stop_seconds = 3;
        plan.publishes.env.push(
            EnvOp::from_template(
                "HTTPS_PROXY",
                EnvAction::Set,
                "http://canoa:{secret:proxy_credential}@127.0.0.1:{port}",
            )
            .scoped(&["all"]),
        );
        plan.publishes.env.push(EnvOp::new(
            "NO_PROXY",
            EnvAction::Append,
            Some("127.0.0.1,localhost".into()),
        ));
        plan.publishes.defaults = canoa::config_store::value_of(&json!({
            "network": {"routes": {"localproxy": {
                "provider": "manual",
                "settings": {"https_proxy": "127.0.0.1:{port}", "user": "canoa", "password_secret": CREDENTIAL},
            }}}
        }));
        plan.publishes.shared = canoa::config_store::value_of(&json!({
            "endpoint": "127.0.0.1:{port}",
            "credential": {"secret": CREDENTIAL},
        }));
        Ok(plan)
    }
}

mod library {
    use super::{Daemon, Extension};
    coqui_acp_api::guatiao::local_providers!(
        id = "ext-standin",
        version = "1.0.0",
        providers = [Extension, Daemon]
    );
}

fn registries() -> Vec<(String, Arc<Registry>)> {
    let mut registry = Registry::new(canoa::brand::PROGRAM, env!("CARGO_PKG_VERSION"));
    assert!(
        registry
            .register_local("ext-standin", library::library)
            .expect("registers")
            .loaded()
            .is_some()
    );
    vec![("standin".to_owned(), Arc::new(registry))]
}

/// The log a test's host wrote, where its daemons' threads wrote too.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Log {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().expect("lock").extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Log {
    type Writer = Self;

    fn make_writer(&'a self) -> Self {
        self.clone()
    }
}

impl Log {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().expect("lock")).into_owned()
    }
}

/// A folder of the test's own.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("canoa-daemons-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("a folder");
        Self(path)
    }

    fn read(&self, name: &str) -> Option<String> {
        std::fs::read_to_string(self.0.join(name)).ok()
    }

    fn starts(&self) -> Vec<String> {
        self.read("starts")
            .map(|text| text.lines().map(str::to_owned).collect())
            .unwrap_or_default()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        for name in ["pid", "grandchild"] {
            if let Some(pid) = self.read(name) {
                kill(pid.trim());
            }
        }
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn kill(pid: &str) {
    #[cfg(windows)]
    let _ = std::process::Command::new("taskkill")
        .args(["/F", "/T", "/PID", pid])
        .output();
    #[cfg(unix)]
    let _ = std::process::Command::new("kill")
        .args(["-9", pid])
        .output();
}

fn alive(pid: &str) -> bool {
    #[cfg(windows)]
    {
        let out = std::process::Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH"])
            .output()
            .expect("tasklist runs");
        String::from_utf8_lossy(&out.stdout)
            .split_whitespace()
            .any(|word| word == pid)
    }
    #[cfg(unix)]
    {
        std::process::Command::new("kill")
            .args(["-0", pid])
            .output()
            .is_ok_and(|out| out.status.success())
    }
}

/// Polls `check` until it holds, for at most `seconds`.
fn until(seconds: u64, what: &str, mut check: impl FnMut() -> bool) {
    let limit = Instant::now() + Duration::from_secs(seconds);
    while !check() {
        assert!(Instant::now() < limit, "gave up waiting for {what}");
        thread::sleep(Duration::from_millis(25));
    }
}

/// The stand-in host: the libraries' contributions, the secrets, the supervisor over them, and the log.
struct Rig {
    collected: Arc<Collected>,
    book: Arc<Memory>,
    supervisor: Arc<Supervisor>,
    folder: Folder,
    log: Log,
    _naming: crate::contributions::NamedGuard,
    _secrets: crate::stored_secrets::NamedGuard,
    _logging: tracing::subscriber::DefaultGuard,
}

impl Rig {
    fn new(name: &str, settings: serde_json::Value, secrets: &[(&str, &str)]) -> Self {
        let log = Log::default();
        let logging = tracing::subscriber::set_default(
            tracing_subscriber::fmt()
                .with_writer(log.clone())
                .with_ansi(false)
                .with_max_level(tracing::Level::DEBUG)
                .finish(),
        );
        let folder = Folder::new(name);
        let mut own = settings;
        own["state"] = json!(folder.0.to_string_lossy());
        let mut ext = IndexMap::new();
        ext.insert("standin".to_owned(), own);
        let collected = Arc::new(Collected::collect(
            &registries(),
            &crate::disabled::Disabled::default(),
            &ext,
            &IndexMap::new(),
        ));
        let book = Memory::of(secrets);
        let named = naming(Arc::clone(&collected));
        let held = naming_secrets(book.clone());
        let source = Arc::clone(&collected);
        let supervisor = Supervisor::start(
            Box::new(move || Arc::clone(&source)),
            book.clone(),
            Box::new(|_| false),
        );
        Self {
            collected,
            book,
            supervisor,
            folder,
            log,
            _naming: named,
            _secrets: held,
            _logging: logging,
        }
    }

    fn state(&self) -> State {
        self.supervisor
            .reports()
            .into_iter()
            .find(|report| report.name == "proxy")
            .expect("the daemon is declared")
            .state
    }

    fn ready_port(&self) -> u16 {
        until(20, "the daemon to be ready", || {
            matches!(self.state(), State::Ready(Some(_)))
        });
        let State::Ready(Some(port)) = self.state() else {
            panic!("ready")
        };
        port
    }

    fn credential(&self) -> String {
        use crate::stored_secrets::Book as _;
        self.book
            .read(CREDENTIAL)
            .expect("reads")
            .expect("the credential is made")
            .to_string()
    }

    /// What a program the host starts has as `name`.
    fn program_sees(&self, name: &str) -> String {
        let out = crate::spawn::Command::new(standin())
            .args(["--print-env", name])
            .output()
            .expect("runs");
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }

    fn published(&self) -> Vec<canoa::contribution::Applied> {
        canoa::contribution::apply_env(
            &self.collected.env_groups(),
            canoa::contribution::Surface::Program,
            cfg!(windows),
            &|_| None,
        )
    }
}

#[test]
fn a_daemon_starts_with_the_host_and_what_it_publishes_is_in_force_while_it_is_ready() {
    let rig = Rig::new("ready", json!({}), &[]);
    let port = rig.ready_port();
    let credential = rig.credential();
    assert_eq!(
        credential.len(),
        64,
        "the host made the credential at random"
    );
    assert_eq!(
        rig.folder.read("env-CANOA_DAEMON_CREDENTIAL").as_deref(),
        Some(credential.as_str()),
        "the process was handed the secret, resolved when it started"
    );
    assert_eq!(
        rig.program_sees("HTTPS_PROXY"),
        format!("http://canoa:{credential}@127.0.0.1:{port}"),
        "a program started afterward has the port and the secret read from the store"
    );
    assert!(rig.program_sees("NO_PROXY").contains("127.0.0.1"));
    let below = rig.collected.layers(LayerRole::Defaults);
    let layer = below
        .iter()
        .find(|layer| layer.id == "ext-defaults:standin.proxy")
        .expect("the daemon's layer");
    assert_eq!(layer.label, "defaults of Stand-in (proxy)");
    assert_eq!(layer.extension, "standin");
    assert_eq!(
        layer.document["ext"]["standin"]["endpoint"],
        format!("127.0.0.1:{port}")
    );
    let route = &layer.document["network"]["routes"]["localproxy"]["settings"];
    assert_eq!(route["https_proxy"], format!("127.0.0.1:{port}"));
    assert_eq!(route["password_secret"], CREDENTIAL);
    assert_eq!(
        layer.document["ext"]["standin"]["credential"],
        json!({"secret": CREDENTIAL}),
        "a reference, never the credential"
    );
    let report = rig.supervisor.reports();
    assert_eq!(report[0].extension, "standin");
    assert_eq!(report[0].state.describe(), format!("ready on port {port}"));
}

#[test]
fn a_canary_secret_is_found_nowhere_but_in_the_store_and_the_program() {
    let rig = Rig::new("canary", json!({}), &[(CREDENTIAL, CANARY)]);
    let port = rig.ready_port();
    assert_eq!(
        rig.program_sees("HTTPS_PROXY"),
        format!("http://canoa:{CANARY}@127.0.0.1:{port}"),
        "the control: the program has it, so a search that finds nothing elsewhere means something"
    );
    let layers: String = [LayerRole::Defaults, LayerRole::Enforced]
        .into_iter()
        .flat_map(|role| rig.collected.layers(role))
        .map(|layer| format!("{} {} {}", layer.id, layer.label, layer.document))
        .collect();
    let through_the_store =
        crate::config_store::LayeredStore::without_files(Arc::clone(&rig.collected));
    let held = canoa::config_store::ConfigStore::get(
        &through_the_store,
        canoa::config_store::Key::new(["ext", "standin", "credential"]),
        &crate::reach::host(),
    )
    .expect("reads");
    let profile = crate::profile::merge(&rig.collected.profile_layers(None));
    let report = profile.view().to_string();
    assert!(
        report.contains("HTTPS_PROXY"),
        "the report names the variable: {report}"
    );
    let resolved = profile
        .environment(|_| None)
        .expect("the session's environment");
    assert!(
        resolved
            .iter()
            .any(|(name, value)| name == "HTTPS_PROXY" && value.expose().contains(CANARY)),
        "the control: a session starts with the credential resolved"
    );
    let everything = format!(
        "{layers}\n{held:?}\n{report}\n{:?}\n{:?}\n{:?}\n{:?}\n{}",
        rig.collected,
        rig.supervisor.reports(),
        rig.collected.env_groups(),
        rig.collected.profile_layers(None),
        rig.log.text(),
    );
    assert!(
        !everything.contains(CANARY),
        "the credential reached a layer, a report, a Debug or the log"
    );
    assert!(
        everything.contains("proxy_credential"),
        "the reference is there"
    );
}

#[test]
fn killing_the_daemon_restarts_it_by_backoff_and_takes_the_variable_out_meanwhile() {
    let rig = Rig::new("kill", json!({"backoff_ms": [1500]}), &[]);
    let first = rig.ready_port();
    assert!(
        rig.program_sees("HTTPS_PROXY")
            .ends_with(&format!(":{first}"))
    );
    let pid = rig.folder.read("pid").expect("it wrote its id");
    kill(pid.trim());
    until(10, "the host to see it end", || {
        matches!(rig.state(), State::Restarting { .. })
    });
    let State::Restarting { attempt, reason } = rig.state() else {
        panic!("restarting")
    };
    assert_eq!(attempt, 1);
    assert!(reason.contains("ended"), "{reason}");
    assert!(
        !rig.published()
            .iter()
            .any(|each| each.name == "HTTPS_PROXY"),
        "nothing is published while it is down"
    );
    // What the test process itself holds (the offline guard's proxy, once another test set it) is inherited, not published.
    assert_eq!(
        rig.program_sees("HTTPS_PROXY"),
        std::env::var("HTTPS_PROXY").unwrap_or_default(),
        "a program started now is not told to use it"
    );
    assert!(
        !rig.collected
            .layers(LayerRole::Defaults)
            .iter()
            .any(|layer| layer.id == "ext-defaults:standin.proxy")
    );
    let second = rig.ready_port();
    assert_eq!(rig.folder.starts().len(), 2, "started again");
    assert!(
        rig.program_sees("HTTPS_PROXY")
            .ends_with(&format!(":{second}"))
    );
    let log = rig.log.text();
    assert!(
        log.contains("WARN") && log.contains("starting it again in 1500 ms"),
        "each restart is warned of: {log}"
    );
}

#[test]
fn at_its_limit_a_daemon_stays_down_with_the_reason() {
    let rig = Rig::new(
        "limit",
        json!({"backoff_ms": [50], "max": 2, "args": ["--fail-after-ms", "150"]}),
        &[],
    );
    until(30, "the daemon to give up", || {
        matches!(rig.state(), State::Failed(_))
    });
    let State::Failed(reason) = rig.state() else {
        panic!("failed")
    };
    assert!(reason.contains("3 times in a row"), "{reason}");
    assert!(
        reason.contains("exit code: 3") || reason.contains("status: 3"),
        "{reason}"
    );
    assert_eq!(rig.folder.starts().len(), 3, "the first start and two more");
    thread::sleep(Duration::from_millis(400));
    assert_eq!(rig.folder.starts().len(), 3, "and no more");
    assert!(
        !rig.collected
            .layers(LayerRole::Defaults)
            .iter()
            .any(|layer| layer.id.starts_with("ext-defaults:standin.")),
        "nothing is published"
    );
}

#[test]
fn stopping_ends_the_daemon_and_what_it_started_and_leaves_no_process() {
    let rig = Rig::new("stop", json!({"args": ["--grandchild"]}), &[]);
    rig.ready_port();
    until(10, "the grandchild to start", || {
        rig.folder.read("grandchild").is_some()
    });
    let pid = rig.folder.read("pid").expect("pid");
    let grandchild = rig.folder.read("grandchild").expect("grandchild");
    assert!(alive(pid.trim()) && alive(grandchild.trim()));
    rig.supervisor.stop();
    until(10, "the daemon to be gone", || !alive(pid.trim()));
    until(10, "its child to be gone", || !alive(grandchild.trim()));
    assert_eq!(rig.state(), State::Stopped);
    assert!(
        !rig.collected
            .layers(LayerRole::Defaults)
            .iter()
            .any(|layer| layer.id.starts_with("ext-defaults:standin.")),
        "what it published is out of force"
    );
}

#[test]
fn a_missing_secret_need_keeps_it_stopped_with_the_reason_until_it_is_stored() {
    use crate::stored_secrets::Book as _;
    let rig = Rig::new("need", json!({"need_secret": "upstream_password"}), &[]);
    until(10, "the daemon to be held", || {
        matches!(rig.state(), State::Blocked(_))
    });
    let State::Blocked(reason) = rig.state() else {
        panic!("blocked")
    };
    assert!(
        reason.contains("the upstream password") && reason.contains("upstream_password"),
        "{reason}"
    );
    thread::sleep(Duration::from_millis(1_500));
    assert!(rig.folder.starts().is_empty(), "no process was started");
    assert!(matches!(rig.state(), State::Blocked(_)));
    rig.book
        .write("upstream_password", "hunter2")
        .expect("stores");
    rig.ready_port();
    assert_eq!(rig.folder.starts().len(), 1);
}

#[test]
fn a_secret_too_large_for_a_variable_reaches_the_process_as_a_private_file_removed_when_it_ends() {
    let big = "A".repeat(600 * 1024);
    let rig = Rig::new(
        "file",
        json!({"file_secret": "identity"}),
        &[("identity", &big)],
    );
    rig.ready_port();
    let path = rig
        .folder
        .read("path-CANOA_DAEMON_FILE")
        .expect("it recorded the path");
    assert_eq!(
        rig.folder
            .read("file-CANOA_DAEMON_FILE")
            .expect("it read the file")
            .len(),
        big.len(),
        "the process read all of it"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&path)
            .expect("a file")
            .permissions()
            .mode();
        assert_eq!(mode & 0o077, 0, "no one else may read it: {mode:o}");
    }
    assert!(
        std::path::Path::new(path.trim()).exists(),
        "kept while it runs"
    );
    rig.supervisor.stop();
    until(10, "the file to be removed", || {
        !std::path::Path::new(path.trim()).exists()
    });
}

#[test]
fn the_host_waits_for_a_required_daemon_and_not_for_one_that_cannot_start() {
    let rig = Rig::new("required", json!({"required": true}), &[]);
    assert_eq!(
        rig.supervisor.wait_required(Duration::from_secs(20)),
        Vec::<String>::new()
    );
    assert!(matches!(rig.state(), State::Ready(Some(_))));

    let held = Rig::new(
        "required-blocked",
        json!({"required": true, "need_secret": "never_stored"}),
        &[],
    );
    let began = Instant::now();
    assert_eq!(
        held.supervisor.wait_required(Duration::from_secs(20)),
        Vec::<String>::new(),
        "an unmet need is no reason to hold the host"
    );
    assert!(began.elapsed() < Duration::from_secs(5));

    let slow = Rig::new(
        "required-slow",
        json!({"required": true, "args": ["--no-announce"], "ready_seconds": 30}),
        &[],
    );
    let late = slow.supervisor.wait_required(Duration::from_millis(600));
    assert_eq!(
        late,
        ["standin/proxy"],
        "the wait ends at its limit and names what is late"
    );
}

#[test]
fn a_daemon_that_never_says_it_is_ready_is_ended_and_tried_again() {
    let rig = Rig::new(
        "never",
        json!({"args": ["--no-announce"], "ready_seconds": 1, "backoff_ms": [10_000]}),
        &[],
    );
    until(20, "the daemon to be given up on once", || {
        matches!(rig.state(), State::Restarting { .. })
    });
    let State::Restarting { reason, .. } = rig.state() else {
        panic!("restarting")
    };
    assert!(reason.contains("not ready after 1 seconds"), "{reason}");
    let pid = rig.folder.read("pid").expect("it started");
    until(10, "its process to end", || !alive(pid.trim()));
}

#[test]
fn the_proxy_extension_runs_the_program_the_person_names_and_publishes_for_programs_and_the_route()
{
    let mut registry = Registry::new(canoa::brand::PROGRAM, env!("CARGO_PKG_VERSION"));
    assert!(
        registry
            .register_local(canoa_proxy::LIBRARY, canoa_proxy::library)
            .expect("registers")
            .loaded()
            .is_some()
    );
    let mut ext = IndexMap::new();
    ext.insert(
        "proxy".to_owned(),
        json!({"enabled": true, "program": standin().to_string_lossy()}),
    );
    let collected = Arc::new(Collected::collect(
        &[("proxy".to_owned(), Arc::new(registry))],
        &crate::disabled::Disabled::default(),
        &ext,
        &IndexMap::new(),
    ));
    assert_eq!(collected.daemons().len(), 1);
    let book = Memory::of(&[]);
    let _named = naming(Arc::clone(&collected));
    let _held = naming_secrets(book.clone());
    let source = Arc::clone(&collected);
    let supervisor = Supervisor::start(
        Box::new(move || Arc::clone(&source)),
        book.clone(),
        Box::new(|_| false),
    );
    assert!(supervisor.wait_required(Duration::from_secs(1)).is_empty());
    until(20, "the proxy to be ready", || {
        matches!(supervisor.reports()[0].state, State::Ready(Some(_)))
    });
    let State::Ready(Some(port)) = supervisor.reports()[0].state.clone() else {
        panic!("ready")
    };
    let credential = {
        use crate::stored_secrets::Book as _;
        book.read("proxy_credential")
            .expect("reads")
            .expect("made by the host")
            .to_string()
    };
    let seen = crate::spawn::Command::new(standin())
        .args(["--print-env", "HTTPS_PROXY"])
        .output()
        .expect("runs");
    assert_eq!(
        String::from_utf8_lossy(&seen.stdout).trim(),
        format!("http://canoa:{credential}@127.0.0.1:{port}")
    );
    let layer = collected
        .layers(LayerRole::Defaults)
        .into_iter()
        .find(|layer| layer.id == "ext-defaults:proxy.proxy")
        .expect("the daemon's layer");
    assert_eq!(
        layer.document["network"]["routes"]["localproxy"]["settings"],
        json!({
            "https_proxy": format!("127.0.0.1:{port}"),
            "user": "canoa",
            "password_secret": "proxy_credential",
        })
    );
    assert_eq!(
        layer.document["ext"]["proxy"]["endpoint"],
        format!("127.0.0.1:{port}")
    );
    assert!(!layer.document.to_string().contains(&credential));
    supervisor.stop();
}

#[test]
fn the_proxy_extension_stays_stopped_while_the_upstream_password_it_is_given_is_not_in_the_store() {
    use crate::stored_secrets::Book as _;
    let mut registry = Registry::new(canoa::brand::PROGRAM, env!("CARGO_PKG_VERSION"));
    registry
        .register_local(canoa_proxy::LIBRARY, canoa_proxy::library)
        .expect("registers");
    let mut ext = IndexMap::new();
    ext.insert(
        "proxy".to_owned(),
        json!({
            "program": standin().to_string_lossy(),
            "enabled": true,
            "upstream": "corp:8080",
            "upstream_password_secret": "corp_pw",
        }),
    );
    let collected = Arc::new(Collected::collect(
        &[("proxy".to_owned(), Arc::new(registry))],
        &crate::disabled::Disabled::default(),
        &ext,
        &IndexMap::new(),
    ));
    let book = Memory::of(&[]);
    let source = Arc::clone(&collected);
    let supervisor = Supervisor::start(
        Box::new(move || Arc::clone(&source)),
        book.clone(),
        Box::new(|_| false),
    );
    until(10, "the proxy to be held", || {
        matches!(supervisor.reports()[0].state, State::Blocked(_))
    });
    let State::Blocked(reason) = supervisor.reports()[0].state.clone() else {
        panic!("blocked")
    };
    assert!(
        reason.contains("The upstream proxy's password") && reason.contains("corp_pw"),
        "{reason}"
    );
    book.write("corp_pw", "hunter2").expect("stores");
    until(20, "the proxy to start", || {
        matches!(supervisor.reports()[0].state, State::Ready(Some(_)))
    });
    supervisor.stop();
}

/// The supervisor a standalone run binds, over the same declared daemon `Rig` starts: it starts no process, makes no credential
/// and reports nothing, however long it is left.
#[test]
fn an_idle_supervisor_starts_no_daemon_and_makes_no_secret() {
    use crate::stored_secrets::Book as _;
    let folder = Folder::new("idle");
    let mut ext = IndexMap::new();
    ext.insert(
        "standin".to_owned(),
        json!({"state": folder.0.to_string_lossy()}),
    );
    let collected = Arc::new(Collected::collect(
        &registries(),
        &crate::disabled::Disabled::default(),
        &ext,
        &IndexMap::new(),
    ));
    let _named = naming(Arc::clone(&collected));
    let book = Memory::of(&[]);
    let _held = naming_secrets(book.clone());
    let supervisor = Supervisor::idle(
        book.clone(),
        Arc::new(BookGround {
            collected,
            book: book.clone(),
            marks: std::sync::Mutex::default(),
        }),
    );
    thread::sleep(Duration::from_secs(2));
    assert!(
        supervisor.reports().is_empty(),
        "{:?}",
        supervisor.reports()
    );
    assert!(folder.starts().is_empty(), "{:?}", folder.starts());
    assert!(
        book.read(CREDENTIAL).expect("reads").is_none(),
        "no credential is made for a daemon that does not run"
    );
    supervisor.stop();
}

/// What a first start sees of the proxy: the contributions of the libraries and the secrets of a book, nothing else held.
struct BookGround {
    collected: Arc<Collected>,
    book: Arc<Memory>,
    marks: std::sync::Mutex<crate::setup::Marks>,
}

impl crate::setup::Ground for BookGround {
    fn declared(&self) -> Vec<crate::contributions::Declared> {
        self.collected.needs()
    }
    fn secret_held(&self, id: &str) -> bool {
        use crate::stored_secrets::Book as _;
        matches!(self.book.read(id), Ok(Some(_)))
    }
    fn setting_held(&self, _: &str) -> bool {
        false
    }
    fn locked(&self) -> Vec<crate::setup::Locked> {
        Vec::new()
    }
    fn unlocked(&self, _: &str) -> bool {
        false
    }
    fn signed_in(&self, _: &str) -> bool {
        false
    }
    fn route_ready(&self, _: &str) -> bool {
        false
    }
    fn daemons(&self) -> Vec<(String, String)> {
        Vec::new()
    }
    fn has_config(&self) -> bool {
        false
    }
    fn marks(&self) -> crate::setup::Marks {
        self.marks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
    fn write_marks(&self, marks: &crate::setup::Marks) -> Result<(), String> {
        *self
            .marks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = marks.clone();
        Ok(())
    }
    fn put_secret(&self, id: &str, value: &str) -> Result<(), String> {
        use crate::stored_secrets::Book as _;
        self.book.write(id, value)
    }
    fn put_setting(&self, _: &str, _: &serde_json::Value) -> Result<(), String> {
        Err("not here".to_owned())
    }
    fn unlock(&self, _: &str, _: Option<&str>) -> Result<(), String> {
        Err("not here".to_owned())
    }
}

#[test]
fn a_daemon_that_changes_state_tells_the_setup_to_read_again() {
    let before = crate::setup::generation();
    let rig = Rig::new("tells", json!({}), &[]);
    rig.ready_port();
    assert!(
        crate::setup::generation() > before,
        "starting and becoming ready moved the state"
    );
    let ready = crate::setup::generation();
    rig.supervisor.stop();
    assert!(
        crate::setup::generation() > ready,
        "stopping moved it again"
    );
}

#[test]
fn the_first_start_asks_for_the_upstream_password_and_answering_it_starts_the_proxy() {
    let mut registry = Registry::new(canoa::brand::PROGRAM, env!("CARGO_PKG_VERSION"));
    registry
        .register_local(canoa_proxy::LIBRARY, canoa_proxy::library)
        .expect("registers");
    let mut ext = IndexMap::new();
    ext.insert(
        "proxy".to_owned(),
        json!({
            "program": standin().to_string_lossy(),
            "enabled": true,
            "upstream": "corp:8080",
            "upstream_password_secret": "corp_pw",
        }),
    );
    let collected = Arc::new(Collected::collect(
        &[("proxy".to_owned(), Arc::new(registry))],
        &crate::disabled::Disabled::default(),
        &ext,
        &IndexMap::new(),
    ));
    let book = Memory::of(&[]);
    let _named = naming(Arc::clone(&collected));
    let _held = naming_secrets(book.clone());
    let source = Arc::clone(&collected);
    let supervisor = Supervisor::start(
        Box::new(move || Arc::clone(&source)),
        book.clone(),
        Box::new(|_| false),
    );
    let setup = crate::setup::Setup::new(Arc::new(BookGround {
        collected,
        book,
        marks: std::sync::Mutex::default(),
    }));
    let state = setup.state();
    assert_eq!(state.phase, crate::setup::Phase::FirstStart);
    assert_eq!(state.needs[0].id, "proxy.upstream_password");
    assert_eq!(state.needs[0].kind, "secret");
    assert_eq!(state.needs[0].blocks, ["daemon:proxy/proxy"]);
    until(10, "the proxy to be held", || {
        matches!(supervisor.reports()[0].state, State::Blocked(_))
    });
    let answer = setup
        .submit("proxy.upstream_password", &json!({"value": "hunter2"}))
        .expect("answered");
    assert_eq!(answer.result, "stored");
    assert_eq!(answer.state.phase, crate::setup::Phase::Ready);
    until(20, "the proxy to start", || {
        matches!(supervisor.reports()[0].state, State::Ready(Some(_)))
    });
    supervisor.stop();
}

#[test]
fn a_daemon_of_an_extension_the_person_turned_off_is_not_run() {
    let disabled = crate::disabled::Disabled::new([(
        "extension_contribution".to_owned(),
        vec!["standin".to_owned()],
    )]);
    let collected =
        Collected::collect(&registries(), &disabled, &IndexMap::new(), &IndexMap::new());
    assert!(collected.daemons().is_empty());
}

#[test]
fn a_daemon_the_library_cannot_plan_is_left_out() {
    let mut registry = Registry::new(canoa::brand::PROGRAM, env!("CARGO_PKG_VERSION"));
    registry
        .register_local("ext-standin", library::library)
        .expect("registers");
    let ok = crate::contributions::daemon_ok(
        "standin",
        &DaemonDecl::new("proxy", "no_such_daemon"),
        &registry,
        &[],
    );
    assert!(!ok);
}
