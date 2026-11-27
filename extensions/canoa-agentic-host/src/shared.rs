//! Canoa's `environment` kind answered from any agentic-host environment.

use std::sync::Arc;

use agentic_host::Environment as HostEnvironment;
use agentic_host::environment::EnvironmentInfo as HostInfo;
use agentic_host::files::{self, WriteOptions};
use agentic_host::path::{Rules, Syntax};
use canoa::environment::{
    Call, CallAnswer, Capability, DirEntry, EnvironmentInfo, FileContent, ListDir, Listing,
    ReadFile, State, WriteFile, bad_value, capability,
};
use coqui_acp_api::ProcessSpawner;
use coqui_acp_api::guatiao::Status;
use coqui_acp_api::guatiao::library::{Object, ProviderError};

use crate::convert::convert;
use crate::spawner::SpawnerBridge;

/// How many entries one listing request asks the environment for.
const LIST_PAGE: u64 = 256;

/// An agentic-host environment as Canoa's.
#[derive(Clone)]
pub struct Shared(Arc<dyn HostEnvironment>);

impl core::fmt::Debug for Shared {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("Shared")
    }
}

impl Shared {
    /// Canoa's kind over `environment`.
    #[must_use]
    pub fn new<E: HostEnvironment + 'static>(environment: E) -> Self {
        Self(Arc::new(environment))
    }

    /// Canoa's kind over an environment a host already holds.
    #[must_use]
    pub fn over(environment: Arc<dyn HostEnvironment>) -> Self {
        Self(environment)
    }

    /// What the environment is and offers, as Canoa's description.
    ///
    /// # Errors
    ///
    /// What the environment answers.
    pub fn describe(&self) -> Result<EnvironmentInfo, ProviderError> {
        Ok(describe_as_canoa(&self.0.describe()?))
    }

    /// The environment's spawner, as the kind the host starts a harness through.
    ///
    /// # Errors
    ///
    /// What the environment answers: `UNSUPPORTED` when it hands out none.
    pub fn spawner(&self) -> Result<Object<dyn ProcessSpawner>, ProviderError> {
        Ok(ProcessSpawner::into_object(SpawnerBridge(
            self.0.spawner()?,
        )))
    }

    /// A file's bytes.
    ///
    /// # Errors
    ///
    /// `BAD_VALUE` for a path that is not absolute or a file longer than `max_bytes`; otherwise what the environment's files
    /// answer.
    pub fn read_file(&self, request: ReadFile) -> Result<FileContent, ProviderError> {
        let rules = rules_of(&request.path);
        let (parent, name) = rules
            .split(&request.path)
            .ok_or_else(|| bad_value("a file's path is absolute and names a file"))?;
        let directory = self.0.open_dir(&parent)?;
        files::read_to_end(&*directory, &name, request.max_bytes).map(FileContent::new)
    }

    /// Writes a file, replacing one there and making the folders on the way.
    ///
    /// # Errors
    ///
    /// `BAD_VALUE` for a path that is not absolute; otherwise what the environment's files answer, `NOT_FOUND` when no folder above
    /// the file can be opened.
    pub fn write_file(&self, request: WriteFile) -> Result<(), ProviderError> {
        let rules = rules_of(&request.path);
        let (mut folder, _) = rules
            .split(&request.path)
            .ok_or_else(|| bad_value("a file's path is absolute and names a file"))?;
        // The folder to open is the deepest one that exists, so that a grant of a part of the files is never asked for above it and
        // the folders below it are made with the file.
        let directory = loop {
            match self.0.open_dir(&folder) {
                Ok(directory) => break directory,
                Err(error) if error.status == Status::GUATIAO_ERR_NOT_FOUND => {
                    folder = rules.split(&folder).ok_or(error).map(|(above, _)| above)?;
                }
                Err(error) => return Err(error),
            }
        };
        let located = rules
            .locate(&[folder.as_str()], &request.path)
            .map_err(|error| bad_value(error.to_string()))?;
        // A source that cannot rename over a file (SFTP) is written in place.
        let atomic = self.0.describe()?.files.is_some_and(|files| {
            files
                .offers
                .iter()
                .any(|word| word == agentic_host::vocab::files::ATOMIC_REPLACE)
        });
        files::write_replacing(
            &*directory,
            &located.relative(),
            &request.bytes.0,
            WriteOptions::default().atomic(atomic),
        )
    }

    /// A folder's entries, sorted by name.
    ///
    /// # Errors
    ///
    /// What the environment's files answer.
    pub fn list_dir(&self, request: ListDir) -> Result<Listing, ProviderError> {
        let directory = self.0.open_dir(&request.path)?;
        let mut entries = Vec::new();
        for entry in files::list(&*directory, ".", LIST_PAGE)? {
            if entry.unnamed {
                continue;
            }
            let stat = match entry.stat {
                Some(stat) => stat,
                None => directory.stat(&entry.name, false)?,
            };
            entries.push(if stat.kind == agentic_host::vocab::file_kind::DIR {
                DirEntry::folder(entry.name)
            } else {
                DirEntry::file(entry.name, stat.size)
            });
        }
        Ok(Listing::new(entries))
    }

    /// A capability of the environment's own.
    ///
    /// # Errors
    ///
    /// What the environment answers.
    pub fn call(&self, request: Call) -> Result<CallAnswer, ProviderError> {
        let answer = self.0.call(convert(&request)?)?;
        Ok(CallAnswer::new(answer.text))
    }
}

/// The path rules a path is written in: a drive or a backslash is a Windows path, anything else POSIX.
fn rules_of(path: &str) -> Rules {
    let drive = path.as_bytes().get(1) == Some(&b':');
    if drive || path.starts_with("\\\\") {
        Rules::new(Syntax::Windows, true)
    } else {
        Rules::posix()
    }
}

fn describe_as_canoa(info: &HostInfo) -> EnvironmentInfo {
    let mut out = EnvironmentInfo::new(info.title.clone(), info.os.clone(), info.arch.clone());
    out.local = info.local;
    out.state = match info.state {
        agentic_host::environment::State::Ready => State::Ready,
        agentic_host::environment::State::Waiting => State::Waiting,
        _ => State::Down,
    };
    out.detail.clone_from(&info.detail);
    let runs = info.spawner.is_some() && info.exec.as_ref().is_none_or(|exec| exec.available);
    if runs {
        let mut exec = Capability::new(capability::EXEC).fact("paths", info.paths.clone());
        if !info.shells.is_empty() {
            exec = exec.fact("shells", info.shells.join(","));
        }
        if let Some(home) = &info.home {
            exec = exec.fact("home", home.clone());
        }
        if let Some(cwd) = &info.cwd {
            exec = exec.fact("cwd", cwd.clone());
        }
        out = out.offering(exec);
        if info
            .spawner
            .as_ref()
            .is_some_and(|spawner| spawner.terminal)
        {
            out = out.offering(Capability::new(capability::TERMINAL));
        }
    }
    if let Some(files) = info.files.as_ref().filter(|files| files.available) {
        let offers = |word: &str| files.offers.iter().any(|each| each == word);
        let mut read = false;
        if offers(agentic_host::vocab::files::READ) {
            read = true;
            out = out
                .offering(Capability::new(capability::FS_READ).fact("paths", info.paths.clone()));
        }
        if read {
            out = out.offering(Capability::new(capability::FS_LIST));
        }
        if offers(agentic_host::vocab::files::WRITE) {
            out = out.offering(Capability::new(capability::FS_WRITE));
        }
    }
    for extra in &info.capabilities {
        let mut each = Capability::new(extra.name.clone());
        for (name, value) in &extra.facts {
            each = each.fact(name.clone(), value.clone());
        }
        if let Some(help) = &extra.help {
            each = each.help(help.clone());
        }
        out = out.offering(each);
    }
    out
}
