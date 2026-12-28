//! Two stand-in environments as a Guatiao library: the environments the host's tests give an agent. `standin_a` offers everything
//! (programs and a terminal started through this computer, files in a folder, and a capability of its own, `snapshot`); `standin_b`
//! only runs programs. Each is built from `{"root": folder, "log": file}`: paths are resolved under the folder, and every request is
//! appended to the log file, so a test can tell what reached it. The names of the variables each start and terminal sets and
//! removes, never a value, go to a second file beside it with the extension `variables`. They are `agentic-host-bohio`'s `local`
//! environment behind a folder and a log. This file is a `cdylib` and nothing else, as a crate calling `providers!` has to be.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "an example names what it uses from std"
)]

use std::io::Write as _;
use std::path::{Path, PathBuf};

use agentic_host::environment::{
    Approval, Call, CallAnswer, Capability, Environment, EnvironmentInfo, State,
};
use agentic_host::exec::Process;
use agentic_host::guatiao::library::{Object, ProviderError};
use agentic_host::guatiao::{self, FromValue, Provider, Schema, Secret};
use agentic_host::model::{EnvVar, ExecStart, TerminalOpen};
use agentic_host::spawner::{
    FileInfo, HarnessNotice, ProcessSpawner, SecretBytes, SpawnSpec, SpawnedProcess, SpawnerInfo,
};
use agentic_host::{Directory, Terminal};
use agentic_host_bohio::{Local, LocalSettings};

/// What both stand-ins are built from.
#[derive(FromValue, Schema)]
#[map(crate = ::agentic_host::guatiao, deny_unknown_fields)]
struct Settings {
    /// The folder their files are in.
    root: String,
    /// The file each request is appended to.
    log: String,
    /// The operating system it says it runs on, as another computer than this one: its files are the folder's, its paths follow
    /// that system's and a program it is asked to start is the file of that name under the folder. This computer's own when
    /// absent.
    os: Option<String>,
    /// The home folder it says its account has, in its system's syntax; only with `os`.
    home: Option<String>,
    /// An id that makes it wait for its operator to approve this host by that id, with the command that does.
    waiting_for: Option<String>,
}

/// What the two share.
struct Core {
    name: &'static str,
    root: PathBuf,
    log: PathBuf,
    /// The system it says it is, when it is not this computer: `(os, home)`.
    remote: Option<(String, Option<String>)>,
    /// The id it waits to have approved, when it does.
    waiting_for: Option<String>,
    /// This computer, which does the work.
    inner: Local,
}

impl Core {
    fn new(name: &'static str, settings: Settings) -> Self {
        Self {
            name,
            root: PathBuf::from(settings.root),
            log: PathBuf::from(settings.log),
            remote: settings.os.map(|os| (os, settings.home)),
            waiting_for: settings.waiting_for,
            inner: Local::new(LocalSettings::default()).expect("the default settings are valid"),
        }
    }

    fn note(&self, what: &str) {
        note(&self.log, &format!("{} {what}", self.name));
    }

    /// Records the variables a request changes, apart from the log tests compare line by line.
    fn note_changes(&self, what: &str, changes: &[EnvVar]) {
        let (set, removed): (Vec<_>, Vec<_>) = changes.iter().partition(|v| v.value.is_some());
        note_variables(
            &self.log,
            &format!("{} {what}", self.name),
            set.iter().map(|v| v.name.as_str()),
            removed.iter().map(|v| v.name.as_str()),
        );
    }

    /// `path` under the folder; a path that leaves it is refused.
    fn resolve(&self, path: &str) -> Result<String, ProviderError> {
        let relative = path.trim_start_matches(['/', '\\']);
        let relative = Path::new(relative);
        if relative.components().any(|part| {
            matches!(
                part,
                std::path::Component::ParentDir | std::path::Component::Prefix(_)
            )
        }) {
            return Err(agentic_host::unavailable("the path leaves the folder"));
        }
        Ok(self.root.join(relative).to_string_lossy().into_owned())
    }

    fn spawner(&self) -> Result<Object<dyn ProcessSpawner>, ProviderError> {
        Ok(Noting {
            name: self.name,
            log: self.log.clone(),
            root: self.remote.as_ref().map(|_| self.root.clone()),
            inner: self.inner.spawner()?,
        }
        .into_object())
    }

    /// What this computer says of itself, as a stand-in with files and a terminal or without.
    fn info(&self, title: &str, whole: bool) -> Result<EnvironmentInfo, ProviderError> {
        let mut info = self.inner.describe()?;
        info.title = title.to_owned();
        info.cwd = Some("/".to_owned());
        if let Some((os, home)) = &self.remote {
            info.os.clone_from(os);
            info.paths = if os == "windows" {
                agentic_host::environment::paths::WINDOWS
            } else {
                agentic_host::environment::paths::POSIX
            }
            .to_owned();
            info.local = false;
            info.home.clone_from(home);
        }
        if let Some(client) = &self.waiting_for {
            let command = format!("standin approve {client} --allow exec");
            info.state = State::Waiting;
            info.detail = Some(format!("Run `{command}` there, then check again."));
            info.approval = Some(Approval::new(client.as_str(), ["exec"], command));
        }
        if whole {
            info.shells = vec![if cfg!(windows) { "cmd.exe" } else { "/bin/sh" }.to_owned()];
        } else {
            info.shells.clear();
            info.files = None;
            info.terminal = None;
            if let Some(spawner) = &mut info.spawner {
                spawner.terminal = false;
            }
        }
        Ok(info)
    }
}

fn note(log: &Path, what: &str) {
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
    {
        let _ = writeln!(file, "{what}");
    }
}

/// One line of `what` with the names of the variables it sets and removes.
fn note_variables<'a>(
    log: &Path,
    what: &str,
    set: impl Iterator<Item = &'a str>,
    removed: impl Iterator<Item = &'a str>,
) {
    note(
        &log.with_extension("variables"),
        &format!(
            "{what} sets=[{}] removes=[{}]",
            set.collect::<Vec<_>>().join(","),
            removed.collect::<Vec<_>>().join(",")
        ),
    );
}

/// This computer's spawner that notes every program started through it.
struct Noting {
    name: &'static str,
    log: PathBuf,
    /// The folder a program of another computer's name is a file under, when this stands for one.
    root: Option<PathBuf>,
    inner: Object<dyn ProcessSpawner>,
}

impl canoa::environment::spawner::ProcessSpawnerWrapper for Noting {
    const KNOWS: u32 = 0;

    fn inner(&self) -> &dyn ProcessSpawner {
        &*self.inner
    }

    fn describe(&self) -> Result<SpawnerInfo, ProviderError> {
        self.inner.describe()
    }

    fn spawn(&self, mut spec: SpawnSpec) -> Result<Object<dyn SpawnedProcess>, ProviderError> {
        let terminal = if spec.terminal.take().is_some() {
            " (terminal)"
        } else {
            ""
        };
        let what = format!("{} spawn {}{terminal}", self.name, spec.program);
        note(&self.log, &what);
        note_variables(
            &self.log,
            &what,
            spec.environment.expose().names().map(String::as_str),
            spec.remove_environment.iter().map(String::as_str),
        );
        // A program of the computer this stands for is the file of that path under the folder, which this one can run.
        if let Some(root) = &self.root
            && spec.program.starts_with('/')
        {
            let file = root.join(spec.program.trim_start_matches('/'));
            let file = if cfg!(windows) {
                file.with_extension("exe")
            } else {
                file
            };
            spec.program = file.to_string_lossy().into_owned();
        }
        self.inner.spawn(spec)
    }

    fn write_file(
        &self,
        path: &str,
        bytes: Secret<SecretBytes>,
        private: bool,
    ) -> Result<(), ProviderError> {
        self.inner.write_file(path, bytes, private)
    }

    fn read_file(&self, path: &str, max_bytes: u64) -> Result<Secret<SecretBytes>, ProviderError> {
        self.inner.read_file(path, max_bytes)
    }

    fn file_info(&self, path: &str) -> Result<Option<FileInfo>, ProviderError> {
        self.inner.file_info(path)
    }

    fn remove_file(&self, path: &str) -> Result<(), ProviderError> {
        self.inner.remove_file(path)
    }

    fn notice(&self, notice: HarnessNotice) -> Result<(), ProviderError> {
        self.inner.notice(notice)
    }
}

/// The stand-in that offers everything.
#[derive(Provider)]
#[provider(Environment, id = "standin_a", config = Settings, crate = ::agentic_host::guatiao)]
struct StandInA(Core);

impl From<Settings> for StandInA {
    fn from(settings: Settings) -> Self {
        Self(Core::new("standin_a", settings))
    }
}

impl Environment for StandInA {
    fn describe(&self) -> Result<EnvironmentInfo, ProviderError> {
        Ok(self
            .0
            .info("Stand-in A", true)?
            .offering(Capability::new("snapshot").help("Takes a snapshot of the machine.")))
    }

    fn spawner(&self) -> Result<Object<dyn ProcessSpawner>, ProviderError> {
        self.0.spawner()
    }

    fn start(&self, request: ExecStart) -> Result<Object<dyn Process>, ProviderError> {
        let what = format!("start {}", request.argv.first().map_or("", String::as_str));
        self.0.note(&what);
        self.0.note_changes(&what, &request.env);
        self.0.inner.start(request)
    }

    fn open_dir(&self, path: &str) -> Result<Object<dyn Directory>, ProviderError> {
        self.0.note(&format!("open_dir {path}"));
        self.0.inner.open_dir(&self.0.resolve(path)?)
    }

    fn open_terminal(&self, request: TerminalOpen) -> Result<Object<dyn Terminal>, ProviderError> {
        self.0.note("open_terminal");
        self.0.note_changes("open_terminal", &request.env);
        self.0.inner.open_terminal(request)
    }

    fn call(&self, request: Call) -> Result<CallAnswer, ProviderError> {
        self.0.note(&format!(
            "call {} {}",
            request.capability, request.arguments
        ));
        if request.capability == "snapshot" {
            Ok(CallAnswer::new("snapshot taken"))
        } else {
            Err(ProviderError::unsupported("no such capability"))
        }
    }
}

/// The stand-in that only runs programs.
#[derive(Provider)]
#[provider(Environment, id = "standin_b", config = Settings, crate = ::agentic_host::guatiao)]
struct StandInB(Core);

impl From<Settings> for StandInB {
    fn from(settings: Settings) -> Self {
        Self(Core::new("standin_b", settings))
    }
}

impl Environment for StandInB {
    fn describe(&self) -> Result<EnvironmentInfo, ProviderError> {
        self.0.info("Stand-in B", false)
    }

    fn spawner(&self) -> Result<Object<dyn ProcessSpawner>, ProviderError> {
        self.0.spawner()
    }

    fn start(&self, request: ExecStart) -> Result<Object<dyn Process>, ProviderError> {
        let what = format!("start {}", request.argv.first().map_or("", String::as_str));
        self.0.note(&what);
        self.0.note_changes(&what, &request.env);
        self.0.inner.start(request)
    }

    fn open_dir(&self, path: &str) -> Result<Object<dyn Directory>, ProviderError> {
        self.0.note(&format!("open_dir {path}"));
        Err(ProviderError::unsupported("standin_b has no files"))
    }

    fn call(&self, request: Call) -> Result<CallAnswer, ProviderError> {
        self.0.note(&format!("call {}", request.capability));
        Err(ProviderError::unsupported(
            "standin_b has no extra capabilities",
        ))
    }
}

guatiao::providers!(StandInA, StandInB);
