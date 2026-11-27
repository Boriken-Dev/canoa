//! An agentic-host environment made of its three sources: the programs, the files and the terminals of one provider.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use agentic_host::environment::{Environment, EnvironmentInfo, State};
use agentic_host::exec::{READ_ENDED, STDOUT};
use agentic_host::exec_spawner::ExecSpawner;
use agentic_host::model::{ExecStart, TerminalOpen};
use agentic_host::{
    Directory, ExecSource, FilesSource, Process, ProcessSpawner, Terminal, TerminalSource,
};
use coqui_acp_api::guatiao::library::{Object, ProviderError};

/// How long the question of the machine's system waits for its answer.
const PROBE: Duration = Duration::from_secs(20);

/// The system a machine runs and its processor, as `std::env::consts` spells them.
#[derive(Clone)]
struct System {
    os: String,
    arch: String,
}

/// The programs, files and terminals of one provider as an environment.
pub(crate) struct Sources {
    title: String,
    exec: Arc<dyn ExecSource>,
    files: Arc<dyn FilesSource>,
    terminal: Arc<dyn TerminalSource>,
    /// `Some` for this machine; otherwise the system is asked of the machine once it answers.
    local: bool,
    system: Mutex<Option<System>>,
}

impl Sources {
    /// A provider on this machine.
    #[cfg(feature = "native")]
    pub(crate) fn local<P>(provider: &P) -> Self
    where
        P: ExecSource + FilesSource + TerminalSource + Clone + 'static,
    {
        let system = System {
            os: std::env::consts::OS.to_owned(),
            arch: std::env::consts::ARCH.to_owned(),
        };
        let mut sources = Self::of(provider, "This machine", true);
        sources.system = Mutex::new(Some(system));
        sources
    }

    /// A provider on another machine, whose system is asked of it.
    #[cfg(feature = "ssh")]
    pub(crate) fn remote<P>(provider: &P) -> Self
    where
        P: ExecSource + FilesSource + TerminalSource + Clone + 'static,
    {
        Self::of(provider, "Remote machine", false)
    }

    fn of<P>(provider: &P, title: &str, local: bool) -> Self
    where
        P: ExecSource + FilesSource + TerminalSource + Clone + 'static,
    {
        Self {
            title: title.to_owned(),
            exec: Arc::new(provider.clone()),
            files: Arc::new(provider.clone()),
            terminal: Arc::new(provider.clone()),
            local,
            system: Mutex::new(None),
        }
    }

    /// The system the programs run on: known for this machine, otherwise asked once.
    fn system(&self) -> Result<System, ProviderError> {
        let mut known = self.system.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(system) = &*known {
            return Ok(system.clone());
        }
        let system = probe(&*self.exec)?;
        *known = Some(system.clone());
        Ok(system)
    }
}

impl Environment for Sources {
    fn describe(&self) -> Result<EnvironmentInfo, ProviderError> {
        let exec = self.exec.describe()?;
        let files = self.files.describe()?;
        let terminal = self.terminal.describe()?;
        let system = match self.system() {
            Ok(system) => system,
            Err(error) => {
                let mut down = EnvironmentInfo::new(self.title.clone(), "linux", "x86_64");
                down.state = State::Down;
                down.detail = Some(error.to_string());
                return Ok(down);
            }
        };
        let mut info = EnvironmentInfo::new(self.title.clone(), system.os, system.arch);
        info.local = self.local;
        if !exec.available {
            info.state = State::Down;
            info.detail.clone_from(&exec.reason);
        }
        if exec.available {
            let mut spawner =
                ExecSpawner::new(Arc::clone(&self.exec), &info.os, &info.arch, self.local);
            if terminal.available {
                spawner = spawner.terminal(Arc::clone(&self.terminal));
            }
            info.spawner = spawner.into_object().describe().ok();
            info.exec = Some(exec);
        }
        if files.available {
            info.files = Some(files);
        }
        if terminal.available {
            info.terminal = Some(terminal);
        }
        Ok(info)
    }

    fn spawner(&self) -> Result<Object<dyn ProcessSpawner>, ProviderError> {
        let system = self.system()?;
        let mut spawner =
            ExecSpawner::new(Arc::clone(&self.exec), &system.os, &system.arch, self.local);
        if self.terminal.describe().is_ok_and(|info| info.available) {
            spawner = spawner.terminal(Arc::clone(&self.terminal));
        }
        Ok(spawner.into_object())
    }

    fn start(&self, request: ExecStart) -> Result<Object<dyn Process>, ProviderError> {
        self.exec.start(request)
    }

    fn open_dir(&self, path: &str) -> Result<Object<dyn Directory>, ProviderError> {
        self.files.open_dir(path)
    }

    fn open_terminal(&self, request: TerminalOpen) -> Result<Object<dyn Terminal>, ProviderError> {
        self.terminal.open(request)
    }
}

/// Runs `argv` and answers what it printed, when it ended well.
fn run(source: &dyn ExecSource, argv: &[&str]) -> Option<String> {
    let process = source.start(ExecStart::argv(argv.iter().copied())).ok()?;
    let until = Instant::now() + PROBE;
    let mut out = Vec::new();
    let mut buffer = [0_u8; 512];
    while Instant::now() < until {
        match process.read(STDOUT, &mut buffer, 200).ok()? {
            READ_ENDED => break,
            count if count > 0 => {
                out.extend_from_slice(&buffer[..usize::try_from(count).ok()?]);
            }
            _ => {}
        }
    }
    let exit = process.wait(2_000).ok()??;
    (exit.code == Some(0)).then(|| String::from_utf8_lossy(&out).into_owned())
}

/// The system of the machine `source` runs programs on, from `uname` or, on Windows, from `cmd`.
fn probe(source: &dyn ExecSource) -> Result<System, ProviderError> {
    if let Some(text) = run(source, &["uname", "-sm"]) {
        let mut words = text.split_whitespace();
        let os = match words.next() {
            Some("Linux") => Some("linux"),
            Some("Darwin") => Some("macos"),
            Some("FreeBSD") => Some("freebsd"),
            Some("OpenBSD") => Some("openbsd"),
            Some("NetBSD") => Some("netbsd"),
            _ => None,
        };
        let arch = match words.next() {
            Some("x86_64" | "amd64") => Some("x86_64"),
            Some("aarch64" | "arm64") => Some("aarch64"),
            Some("armv7l" | "armv6l") => Some("arm"),
            Some("i386" | "i686") => Some("x86"),
            Some("riscv64") => Some("riscv64"),
            _ => None,
        };
        if let (Some(os), Some(arch)) = (os, arch) {
            return Ok(System {
                os: os.to_owned(),
                arch: arch.to_owned(),
            });
        }
    }
    if let Some(text) = run(
        source,
        &["cmd", "/d", "/c", "echo %PROCESSOR_ARCHITECTURE%"],
    ) {
        let arch = match text.trim().to_ascii_uppercase().as_str() {
            "AMD64" => Some("x86_64"),
            "ARM64" => Some("aarch64"),
            "X86" => Some("x86"),
            _ => None,
        };
        if let Some(arch) = arch {
            return Ok(System {
                os: "windows".to_owned(),
                arch: arch.to_owned(),
            });
        }
    }
    Err(agentic_host::unavailable(
        "the machine did not say which system it runs",
    ))
}
