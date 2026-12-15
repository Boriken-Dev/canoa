//! The `host_daemon` kind: a process an extension has the host run for as long as the host runs.
//!
//! A provider of this kind answers a [`DaemonPlan`]: the program and its arguments, its environment, how the host knows it is ready,
//! when it is restarted, how long it has to end, and what it publishes once it is ready (a [`Contribution`] whose texts may hold
//! `{port}`, the port it announced, and whose variables may be a `{secret:ID}` template). The host runs and supervises the process,
//! as it does an agent's: it starts it after the libraries load and its needs are met, restarts it by backoff when it fails, and
//! ends its whole tree when the host ends. What it published is in force while the process is ready and gone when it is not.
//!
//! A provider that needs a credential names it in [`DaemonPlan::generate`]: the host makes it once, at random, in its secret store,
//! and the plan hands it to the process as a variable whose value is that secret. A program that wants to end with the host reads
//! its standard input, which the host never writes and closes when it stops (or dies).
//!
//! The kind is flat data, so a library written in Python or JavaScript can serve it. The models are plain data, the same in every
//! language.

use alloc::string::String;
use alloc::vec::Vec;

use coqui_acp_api::guatiao::library::ProviderError;
use coqui_acp_api::guatiao::{FromValue, Schema, ToValue, Value};

use crate::contribution::{Contribution, EnvOp};
use crate::reach::HostReach;

/// The name of the `host_daemon` kind.
pub const KIND: &str = "host_daemon";

/// The waits between a failure and the next start, in milliseconds, when a plan names none.
pub const DEFAULT_BACKOFF_MS: [u64; 6] = [1_000, 2_000, 5_000, 10_000, 30_000, 60_000];
/// How long a process has to end after it is asked to, in seconds, when a plan names none.
pub const DEFAULT_STOP_SECONDS: u64 = 5;
/// How long a process has to become ready, in seconds, when a plan names none.
pub const DEFAULT_READY_SECONDS: u64 = 10;

/// What a daemon is planned for.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct DaemonRequest {
    /// The daemon's name, as its declaration gives it.
    pub name: String,
    /// The operating system the host runs on (`windows`, `linux`, `macos`).
    pub os: String,
    /// The processor architecture (`x86_64`, `aarch64`).
    pub arch: String,
    /// The person's own `[ext.ID]` table of the extension that declared it, from the files alone, as a map.
    pub settings: Value,
}

impl DaemonRequest {
    /// A request for `name` on `os` and `arch` with the person's `settings`.
    #[must_use]
    pub fn new(
        name: impl Into<String>,
        os: impl Into<String>,
        arch: impl Into<String>,
        settings: Value,
    ) -> Self {
        Self {
            name: name.into(),
            os: os.into(),
            arch: arch.into(),
            settings,
        }
    }
}

/// How the host knows the process is ready.
#[derive(ToValue, FromValue, Schema, Debug, Clone, Copy, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, rename_all = "snake_case")]
#[non_exhaustive]
pub enum Probe {
    /// It is ready once started. It has no port.
    Immediately,
    /// Its port accepts a connection on loopback: [`Ready::port`].
    Tcp,
    /// It writes a line to its standard output that matches [`Ready::line`], whose `{port}` is the port it announces.
    Line,
    /// A request for [`Ready::path`] on loopback at [`Ready::port`] is answered with a success.
    Http,
}

/// When the process is ready.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct Ready {
    /// How the host finds out.
    pub probe: Probe,
    /// The port, for `tcp` and `http`.
    pub port: Option<u16>,
    /// The line, for `line`: text in which `{port}` stands for the digits of the port, as `listening on 127.0.0.1:{port}`.
    pub line: Option<String>,
    /// The path of the request, for `http`.
    pub path: Option<String>,
    /// How long it has to become ready, in seconds; 0 is [`DEFAULT_READY_SECONDS`].
    #[map(default)]
    pub timeout_seconds: u64,
}

impl Ready {
    fn of(probe: Probe) -> Self {
        Self {
            probe,
            port: None,
            line: None,
            path: None,
            timeout_seconds: 0,
        }
    }

    /// Ready once started.
    #[must_use]
    pub fn immediately() -> Self {
        Self::of(Probe::Immediately)
    }

    /// Ready when `port` accepts a connection.
    #[must_use]
    pub fn tcp(port: u16) -> Self {
        let mut ready = Self::of(Probe::Tcp);
        ready.port = Some(port);
        ready
    }

    /// Ready when the process writes a line like `line`, whose `{port}` is the port it announces.
    #[must_use]
    pub fn line(line: impl Into<String>) -> Self {
        let mut ready = Self::of(Probe::Line);
        ready.line = Some(line.into());
        ready
    }

    /// Ready when `path` answers a success on `port`.
    #[must_use]
    pub fn http(port: u16, path: impl Into<String>) -> Self {
        let mut ready = Self::of(Probe::Http);
        ready.port = Some(port);
        ready.path = Some(path.into());
        ready
    }

    /// Why this cannot be used, or `None` when it can.
    #[must_use]
    pub fn problem(&self) -> Option<String> {
        match self.probe {
            Probe::Immediately => None,
            Probe::Tcp => self
                .port
                .is_none()
                .then(|| String::from("a tcp probe names no port")),
            Probe::Line => match self.line.as_deref() {
                Some(line) if line.contains("{port}") => None,
                _ => Some(String::from("a line probe names no line with {port} in it")),
            },
            Probe::Http => (self.port.is_none() || self.path.is_none())
                .then(|| String::from("an http probe names no port or path")),
        }
    }
}

/// When the host starts the process again.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct Restart {
    /// Whether a process that ends is started again.
    pub on_failure: bool,
    /// The waits before each start after a failure, in milliseconds; the last repeats. None given is [`DEFAULT_BACKOFF_MS`].
    #[map(default)]
    pub backoff_ms: Vec<u64>,
    /// How many failures in a row it is started again after; none is without end. At the limit it stays down, with the reason kept.
    pub max: Option<u32>,
}

impl Restart {
    /// Started again after every failure, by [`DEFAULT_BACKOFF_MS`], without end.
    #[must_use]
    pub fn standard() -> Self {
        Self {
            on_failure: true,
            backoff_ms: Vec::new(),
            max: None,
        }
    }

    /// This, with the waits `backoff_ms` and the limit `max`.
    #[must_use]
    pub fn by(mut self, backoff_ms: &[u64], max: Option<u32>) -> Self {
        self.backoff_ms = backoff_ms.to_vec();
        self.max = max;
        self
    }

    /// The wait before the start after `failures` failures in a row (1 is the first failure).
    #[must_use]
    pub fn wait_ms(&self, failures: u32) -> u64 {
        let steps: &[u64] = if self.backoff_ms.is_empty() {
            &DEFAULT_BACKOFF_MS
        } else {
            &self.backoff_ms
        };
        let at = usize::try_from(failures.saturating_sub(1)).unwrap_or(usize::MAX);
        steps.get(at).or_else(|| steps.last()).copied().unwrap_or(0)
    }
}

/// A secret handed to the process as a file, for what is too large for a variable (a certificate and key: the system allows a
/// variable 128 KiB on Linux and 32 KiB on Windows).
///
/// Before it starts the process the host writes the secret's content to a file only the person can read, sets `variable` to its
/// path, and removes the file when the process has ended.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct SecretFile {
    /// The variable the process is given the file's path in.
    pub variable: String,
    /// The id of the secret of the host's store whose content the file holds.
    pub secret: String,
}

impl SecretFile {
    /// The content of the secret `secret` as a file whose path is `variable`.
    #[must_use]
    pub fn new(variable: impl Into<String>, secret: impl Into<String>) -> Self {
        Self {
            variable: variable.into(),
            secret: secret.into(),
        }
    }

    /// Why this cannot be used, or `None` when it can.
    #[must_use]
    pub fn problem(&self) -> Option<String> {
        let name = &self.variable;
        if name.is_empty()
            || name.len() > 128
            || name.contains('=')
            || name.chars().any(|c| c == '\u{0}' || c.is_whitespace())
        {
            return Some(alloc::format!("the variable name {name:?} is not a name"));
        }
        (!crate::setup::word(&self.secret, crate::contribution::MAX_SERVICE))
            .then(|| alloc::format!("{name} names the secret {:?}, which is no id", self.secret))
    }
}

/// What the host runs, and what it does with it.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct DaemonPlan {
    /// The program, as the operating system finds a command.
    pub program: String,
    /// Its arguments.
    #[map(default)]
    pub args: Vec<String>,
    /// What is set in its environment beside the host's own: a value may be a secret or a template.
    #[map(default)]
    pub env: Vec<EnvOp>,
    /// Secrets it is given as files, each in the variable that holds its path.
    #[map(default)]
    pub secret_files: Vec<SecretFile>,
    /// Its working folder; the host's when none.
    pub working_dir: Option<String>,
    /// When it is ready.
    pub ready: Ready,
    /// When it is started again.
    pub restart: Restart,
    /// How long it has to end after it is asked to (its standard input closed, and a termination signal where there is one) before
    /// the host kills its whole tree, in seconds. 0 is [`DEFAULT_STOP_SECONDS`].
    #[map(default)]
    pub stop_seconds: u64,
    /// The ids of the secrets the host makes, at random, in its secret store when they are not there yet, before it starts the
    /// process: a credential only the extension and the programs it publishes to ever hold.
    #[map(default)]
    pub generate: Vec<String>,
    /// What is in force while the process is ready: `{port}` in any text is the port it announced, `{secret:ID}` in a variable's
    /// `template` is read when a program starts. Its own `daemons` and `services` are ignored.
    pub publishes: Contribution,
}

impl DaemonPlan {
    /// A plan to run `program`, ready at once, started again after every failure, publishing nothing.
    #[must_use]
    pub fn new(program: impl Into<String>) -> Self {
        Self {
            program: program.into(),
            args: Vec::new(),
            env: Vec::new(),
            secret_files: Vec::new(),
            working_dir: None,
            ready: Ready::immediately(),
            restart: Restart::standard(),
            stop_seconds: 0,
            generate: Vec::new(),
            publishes: Contribution::new(),
        }
    }

    /// Why this plan cannot be used, or `None` when it can.
    #[must_use]
    pub fn problem(&self) -> Option<String> {
        if self.program.trim().is_empty() {
            return Some(String::from("the plan names no program"));
        }
        if let Some(problem) = self.ready.problem() {
            return Some(problem);
        }
        if let Some(id) = self
            .generate
            .iter()
            .find(|id| !crate::setup::word(id, crate::contribution::MAX_SERVICE))
        {
            return Some(alloc::format!("the secret {id:?} to make is no id"));
        }
        if let Some(problem) = self.secret_files.iter().find_map(SecretFile::problem) {
            return Some(problem);
        }
        self.env
            .iter()
            .chain(&self.publishes.env)
            .find_map(EnvOp::problem)
    }

    /// How long it has to end, in seconds.
    #[must_use]
    pub fn stop_after(&self) -> u64 {
        if self.stop_seconds == 0 {
            DEFAULT_STOP_SECONDS
        } else {
            self.stop_seconds
        }
    }

    /// How long it has to become ready, in seconds.
    #[must_use]
    pub fn ready_within(&self) -> u64 {
        if self.ready.timeout_seconds == 0 {
            DEFAULT_READY_SECONDS
        } else {
            self.ready.timeout_seconds
        }
    }
}

/// The digits of the port a `line` of output announces, where `pattern` has `{port}` once: the text before it and after it must
/// stand around the digits.
#[must_use]
pub fn port_in(pattern: &str, line: &str) -> Option<u16> {
    let (before, after) = pattern.split_once("{port}")?;
    let rest = line.trim_end().strip_prefix(before)?;
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    (digits > 0 && rest[digits..] == *after.trim_end())
        .then(|| rest[..digits].parse().ok())
        .flatten()
}

/// A process the host keeps for an extension.
///
/// `plan` is a data call: it may read through `reach`, starts nothing and reaches no network.
#[coqui_acp_api::guatiao::kind(name = "host_daemon", crate = ::coqui_acp_api::guatiao)]
pub trait HostDaemon: Send + Sync {
    /// What to run and what it publishes, for the person's settings now. Asked at every start.
    fn plan(
        &self,
        request: DaemonRequest,
        reach: &dyn HostReach,
    ) -> Result<DaemonPlan, ProviderError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_names_the_port_it_announces() {
        let pattern = "listening on 127.0.0.1:{port}";
        assert_eq!(port_in(pattern, "listening on 127.0.0.1:5123"), Some(5123));
        assert_eq!(
            port_in(pattern, "listening on 127.0.0.1:5123\r\n"),
            Some(5123)
        );
        assert_eq!(port_in(pattern, "listening on 127.0.0.1:"), None);
        assert_eq!(port_in(pattern, "listening on 127.0.0.1:99999"), None);
        assert_eq!(port_in(pattern, "starting"), None);
        assert_eq!(port_in("port={port};", "port=80;"), Some(80));
        assert_eq!(port_in("port={port};", "port=80"), None);
    }

    #[test]
    fn a_probe_names_what_it_needs() {
        assert_eq!(Ready::immediately().problem(), None);
        assert_eq!(Ready::tcp(80).problem(), None);
        assert_eq!(Ready::line("up {port}").problem(), None);
        assert!(Ready::line("up").problem().is_some());
        assert_eq!(Ready::http(80, "/").problem(), None);
        let mut broken = Ready::http(80, "/");
        broken.path = None;
        assert!(broken.problem().is_some());
    }

    #[test]
    fn the_wait_follows_the_list_and_the_last_step_repeats() {
        let standard = Restart::standard();
        assert_eq!(standard.wait_ms(1), 1_000);
        assert_eq!(standard.wait_ms(3), 5_000);
        assert_eq!(standard.wait_ms(99), 60_000);
        assert_eq!(Restart::standard().by(&[5, 7], Some(2)).wait_ms(2), 7);
    }

    #[test]
    fn a_plan_needs_a_program_a_probe_and_values_that_are_one_thing() {
        assert_eq!(DaemonPlan::new("proxy").problem(), None);
        assert!(DaemonPlan::new(" ").problem().is_some());
        let mut plan = DaemonPlan::new("proxy");
        plan.env
            .push(EnvOp::new("A", crate::contribution::EnvAction::Set, None));
        assert!(plan.problem().is_some());
        plan.env.clear();
        plan.generate.push("Bad Id".into());
        assert!(plan.problem().is_some());
    }

    #[test]
    fn a_secret_file_names_a_variable_and_a_secret_id() {
        assert_eq!(SecretFile::new("IDENTITY", "my_identity").problem(), None);
        let mut plan = DaemonPlan::new("proxy");
        plan.secret_files
            .push(SecretFile::new("IDENTITY", "my_identity"));
        assert_eq!(plan.problem(), None);
        for (variable, secret) in [("", "x"), ("A B", "x"), ("A=B", "x"), ("A", "No Id")] {
            plan.secret_files = vec![SecretFile::new(variable, secret)];
            assert!(plan.problem().is_some(), "{variable:?} {secret:?}");
        }
    }
}
