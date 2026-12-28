//! Running programs for a store: the spawner it is handed, which refuses what a store must never start, and [`Run`], which a
//! store runs a program with and gets its output, its cancel and its deadline kept for it.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "paths and clocks are std's"
)]

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::time::Duration;
use std::path::Path;
use std::sync::Mutex;
use std::time::Instant;

use super::protect::{Protected, RECOMMENDED_VARIABLES};
use crate::store::InstallPrompter;
use crate::store::recipe::{Output, StepRunner};
use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_api::guatiao::{Secret, Status};
use coqui_acp_api::{
    Environment, ErrorOutput, FileInfo, ProcessExit, ProcessSpawner, SecretBytes, SpawnSpec,
    SpawnedProcess, SpawnerInfo,
};

/// What a started program was asked to be, as the spawner saw it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Spawned {
    /// The program.
    pub program: String,
    /// Its arguments.
    pub args: Vec<String>,
    /// Its working directory.
    pub cwd: Option<String>,
    /// The names of the variables it was given.
    pub variables: Vec<String>,
}

/// Whether `name` is on the recommended list of variables a store must never be given
/// ([`RECOMMENDED_VARIABLES`]); a host with a list of the person's own asks it instead.
#[must_use]
pub fn is_credential_name(name: &str) -> bool {
    static RECOMMENDED: std::sync::OnceLock<Protected> = std::sync::OnceLock::new();
    RECOMMENDED
        .get_or_init(|| Protected::new(RECOMMENDED_VARIABLES.iter().copied()))
        .protects_name(name)
}

/// Whether `name` is a variable that changes what a program loads or where its package manager reads from, so that the host
/// never passes the person's own on to an install: npm's configuration, Node's options and path, the ssh agent.
fn steers_the_install(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    upper.starts_with("NPM_CONFIG_") || upper.starts_with("NODE_") || upper == "SSH_AUTH_SOCK"
}

/// `path` with `.` and `..` resolved by name, as the file system would find it; `None` when it climbs above its root.
#[must_use]
pub fn normalize(path: &Path) -> Option<std::path::PathBuf> {
    use std::path::Component;
    let mut out = std::path::PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    return None;
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    Some(out)
}

/// What a guarded spawner kept.
#[derive(Debug, Default)]
pub struct SpawnLog {
    spawned: Mutex<Vec<Spawned>>,
    violations: Mutex<Vec<String>>,
}

impl SpawnLog {
    /// Every program started, in order.
    #[must_use]
    pub fn spawned(&self) -> Vec<Spawned> {
        self.spawned.lock().map(|g| g.clone()).unwrap_or_default()
    }

    /// Every spawn that was refused, and why.
    #[must_use]
    pub fn violations(&self) -> Vec<String> {
        self.violations
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }
}

/// A [`ProcessSpawner`] that starts only what a store may. It protects against a store's own mistakes (a path built wrongly, a
/// shell script started by habit), not against a store that means harm: a store is code running as the user.
///
/// It starts only an absolute program that is not a `.cmd`, `.bat` or `.ps1`,
/// in a working directory inside the folder the store was given, with no credential variable, on a search path that never
/// reads the current directory. It refuses the rest and records why.
#[derive(Debug)]
#[must_use]
pub struct GuardedSpawner<S> {
    inner: S,
    staging: String,
    log: Arc<SpawnLog>,
    lenient_cwd: bool,
    credentials: Option<Arc<Protected>>,
}

impl<S: ProcessSpawner> GuardedSpawner<S> {
    /// Guards `inner` for a store given `staging`.
    pub fn new(inner: S, staging: impl Into<String>) -> Self {
        Self {
            inner,
            staging: staging.into(),
            log: Arc::new(SpawnLog::default()),
            lenient_cwd: false,
            credentials: None,
        }
    }

    /// Refuses the variables `list` protects, in place of the recommended ones.
    pub fn credentials(mut self, list: Arc<Protected>) -> Self {
        self.credentials = Some(list);
        self
    }

    /// Lets a program start in any working directory: for a probe of a copy that is not in the staging folder.
    pub const fn lenient_cwd(mut self) -> Self {
        self.lenient_cwd = true;
        self
    }

    /// What it keeps.
    #[must_use]
    pub fn log(&self) -> Arc<SpawnLog> {
        Arc::clone(&self.log)
    }

    fn refuse(&self, why: String) -> ProviderError {
        if let Ok(mut violations) = self.log.violations.lock() {
            violations.push(why.clone());
        }
        ProviderError::new(Status::GUATIAO_ERR_BAD_VALUE, &why)
    }

    fn check(&self, spec: &SpawnSpec) -> Result<(), String> {
        let path = Path::new(&spec.program);
        if !path.is_absolute() {
            return Err(format!(
                "a program that is not an absolute path: {}",
                spec.program
            ));
        }
        // Windows ignores trailing spaces and dots in a name, so `run.cmd ` is `run.cmd`.
        let lower = spec.program.to_ascii_lowercase();
        let lower = lower.trim_end_matches([' ', '.']);
        if [".cmd", ".bat", ".ps1"]
            .iter()
            .any(|ext| lower.ends_with(ext))
        {
            return Err(format!("a script started directly: {}", spec.program));
        }
        match &spec.cwd {
            _ if self.lenient_cwd => {}
            Some(cwd)
                if normalize(Path::new(cwd))
                    .zip(normalize(Path::new(&self.staging)))
                    .is_some_and(|(cwd, staging)| cwd.starts_with(staging)) => {}
            Some(cwd) => {
                return Err(format!(
                    "a working directory outside the staging folder: {cwd}"
                ));
            }
            None => return Err("no working directory".to_owned()),
        }
        for name in spec.environment.expose().names() {
            let credential = self
                .credentials
                .as_ref()
                .map_or_else(|| is_credential_name(name), |list| list.protects_name(name));
            if credential {
                return Err(format!("a credential variable passed on: {name}"));
            }
        }
        Ok(())
    }
}

impl<S: ProcessSpawner> crate::environment::spawner::ProcessSpawnerWrapper for GuardedSpawner<S> {
    const KNOWS: u32 = 0;

    fn inner(&self) -> &dyn ProcessSpawner {
        &self.inner
    }

    fn describe(&self) -> Result<SpawnerInfo, ProviderError> {
        self.inner.describe()
    }

    fn spawn(&self, mut spec: SpawnSpec) -> Result<Object<dyn SpawnedProcess>, ProviderError> {
        if let Err(why) = self.check(&spec) {
            return Err(self.refuse(why));
        }
        let mut environment = spec.environment.expose().clone();
        environment.insert("NoDefaultCurrentDirectoryInExePath", "1");
        if let Ok(mut spawned) = self.log.spawned.lock() {
            spawned.push(Spawned {
                program: spec.program.clone(),
                args: spec.args.clone(),
                cwd: spec.cwd.clone(),
                variables: environment.names().cloned().collect(),
            });
        }
        spec.environment = Secret::new(environment);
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

    fn notice(&self, notice: coqui_acp_api::HarnessNotice) -> Result<(), ProviderError> {
        self.inner.notice(notice)
    }
}

/// Runs programs for a store, keeping the person's cancel and the apply's deadline.
#[must_use]
pub struct Run<'a> {
    spawner: &'a Object<dyn ProcessSpawner>,
    prompter: Option<&'a Object<dyn InstallPrompter>>,
    cwd: String,
    environment: Environment,
    deadline: Instant,
}

impl core::fmt::Debug for Run<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Run")
            .field("cwd", &self.cwd)
            .finish_non_exhaustive()
    }
}

impl<'a> Run<'a> {
    /// Runs through `spawner` in `cwd` with `environment`, ending at `deadline`.
    pub fn new(
        spawner: &'a Object<dyn ProcessSpawner>,
        cwd: impl Into<String>,
        environment: Environment,
        deadline: Instant,
    ) -> Self {
        let environment: Environment = environment
            .iter()
            .filter(|(name, _)| !is_credential_name(name) && !steers_the_install(name))
            .collect();
        Self {
            spawner,
            prompter: None,
            cwd: cwd.into(),
            environment,
            deadline,
        }
    }

    /// Strips any environment variable matching one of the recipe's own protected `patterns` too.
    pub fn without_variables(mut self, patterns: &[&str]) -> Self {
        if !patterns.is_empty() {
            let extra = Protected::new(patterns.iter().copied());
            self.environment = self
                .environment
                .iter()
                .filter(|(name, _)| !extra.protects_name(name))
                .collect();
        }
        self
    }

    /// Relays each line a program prints to `prompter`, and stops when it cancels.
    pub const fn prompter(mut self, prompter: &'a Object<dyn InstallPrompter>) -> Self {
        self.prompter = Some(prompter);
        self
    }

    /// Runs `program` with `args` and `extra` variables to the end.
    ///
    /// # Errors
    ///
    /// `GUATIAO_ERR_GONE` with `install cancelled` or `install timed out` once the person cancels or the deadline passes
    /// (the program's whole tree is killed first); what the spawner refuses, as it does.
    pub fn exec(
        &self,
        program: &str,
        args: &[&str],
        extra: &[(&str, &str)],
    ) -> Result<Output, ProviderError> {
        let mut environment = self.environment.clone();
        for (name, value) in extra {
            environment.insert(*name, *value);
        }
        let mut spec = SpawnSpec::new(program)
            .cwd(self.cwd.clone())
            .environment(environment)
            .error_output(ErrorOutput::Merged);
        for arg in args {
            spec = spec.arg(*arg);
        }
        let process = self.spawner.spawn(spec)?;
        let mut text = String::new();
        let mut pending: Vec<u8> = Vec::new();
        let mut buffer = vec![0u8; 8192];
        loop {
            if let Some(why) = self.interrupted() {
                let _ = process.kill();
                return Err(ProviderError::new(Status::GUATIAO_ERR_GONE, why));
            }
            let mut count = process.read(&mut buffer, 200)?;
            if count == coqui_acp_api::READ_TIMED_OUT || count == coqui_acp_api::READ_LINK_DOWN {
                // A service the program started can hold the pipe open after the program has exited: read what is
                // buffered, and stop when nothing more comes.
                if process.wait(0)?.running {
                    continue;
                }
                count = process.read(&mut buffer, 50)?;
            }
            if count <= 0 {
                break;
            }
            pending.extend_from_slice(&buffer[..usize::try_from(count).unwrap_or(0)]);
            while let Some(end) = pending.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = pending.drain(..=end).collect();
                let line = clean(&String::from_utf8_lossy(&line));
                self.say(&line);
                text.push_str(&line);
                text.push('\n');
            }
        }
        if !pending.is_empty() {
            let line = clean(&String::from_utf8_lossy(&pending));
            self.say(&line);
            text.push_str(&line);
        }
        let exit = loop {
            if let Some(why) = self.interrupted() {
                let _ = process.kill();
                return Err(ProviderError::new(Status::GUATIAO_ERR_GONE, why));
            }
            let exit: ProcessExit = process.wait(200)?;
            if !exit.running {
                break exit;
            }
        };
        Ok(Output::new(exit.code, text))
    }

    fn say(&self, line: &str) {
        if let Some(prompter) = self.prompter
            && !line.is_empty()
        {
            let _ = prompter.say(line);
        }
    }

    fn interrupted(&self) -> Option<&'static str> {
        if Instant::now() >= self.deadline {
            return Some("install timed out");
        }
        if let Some(prompter) = self.prompter
            && prompter.cancelled().unwrap_or(false)
        {
            return Some("install cancelled");
        }
        None
    }
}

impl StepRunner for Run<'_> {
    fn exec(
        &self,
        program: &str,
        args: &[&str],
        extra: &[(&str, &str)],
    ) -> Result<Output, ProviderError> {
        Run::exec(self, program, args, extra)
    }
}

/// A line the person may read: control and bidirectional characters out, at most 4 KiB.
#[must_use]
pub fn clean(line: &str) -> String {
    let mut out: String = line
        .trim_end_matches(['\r', '\n'])
        .chars()
        .filter(|c| (!c.is_control() || *c == '\t') && !super::text::hides_text(*c))
        .collect();
    if out.len() > 4096 {
        let mut end = 4096;
        while !out.is_char_boundary(end) {
            end -= 1;
        }
        out.truncate(end);
    }
    out
}

/// The time `timeout_ms` from now.
#[must_use]
pub fn deadline_after(timeout_ms: u64) -> Instant {
    Instant::now() + Duration::from_millis(timeout_ms)
}

#[cfg(test)]
mod tests {
    use super::*;
    use coqui_acp_api::{
        FileInfo, HarnessNotice, ProcessSpawner, SecretBytes, SpawnSpec, SpawnedProcess,
        SpawnerInfo,
    };

    #[derive(Debug)]
    struct DummySpawner;

    impl coqui_acp_api::ProcessSpawnerOffers for DummySpawner {}

    impl ProcessSpawner for DummySpawner {
        fn describe(&self) -> Result<SpawnerInfo, ProviderError> {
            Ok(SpawnerInfo::new("windows", "x86_64", true))
        }
        fn spawn(&self, _: SpawnSpec) -> Result<Object<dyn SpawnedProcess>, ProviderError> {
            Err(ProviderError::new(Status::GUATIAO_ERR_INTERNAL, "unused"))
        }
        fn write_file(
            &self,
            _: &str,
            _: Secret<SecretBytes>,
            _: bool,
        ) -> Result<(), ProviderError> {
            Ok(())
        }
        fn read_file(&self, _: &str, _: u64) -> Result<Secret<SecretBytes>, ProviderError> {
            Err(ProviderError::new(Status::GUATIAO_ERR_NOT_FOUND, "unused"))
        }
        fn file_info(&self, _: &str) -> Result<Option<FileInfo>, ProviderError> {
            Ok(None)
        }
        fn remove_file(&self, _: &str) -> Result<(), ProviderError> {
            Ok(())
        }
        fn notice(&self, _: HarnessNotice) -> Result<(), ProviderError> {
            Ok(())
        }
    }

    /// A spawner of a kind that grew after it was built: it offers every slot but the one that removes files.
    struct WithoutRemove;

    impl crate::environment::spawner::ProcessSpawnerOffers for WithoutRemove {
        fn has_slot(&self, slot: crate::environment::spawner::ProcessSpawnerSlot) -> bool {
            slot.name() != "remove_file"
        }
    }

    impl ProcessSpawner for WithoutRemove {
        fn describe(&self) -> Result<SpawnerInfo, ProviderError> {
            DummySpawner.describe()
        }
        fn spawn(&self, spec: SpawnSpec) -> Result<Object<dyn SpawnedProcess>, ProviderError> {
            DummySpawner.spawn(spec)
        }
        fn write_file(
            &self,
            path: &str,
            bytes: Secret<SecretBytes>,
            private: bool,
        ) -> Result<(), ProviderError> {
            DummySpawner.write_file(path, bytes, private)
        }
        fn read_file(&self, path: &str, max: u64) -> Result<Secret<SecretBytes>, ProviderError> {
            DummySpawner.read_file(path, max)
        }
        fn file_info(&self, path: &str) -> Result<Option<FileInfo>, ProviderError> {
            DummySpawner.file_info(path)
        }
        fn remove_file(&self, path: &str) -> Result<(), ProviderError> {
            DummySpawner.remove_file(path)
        }
        fn notice(&self, notice: HarnessNotice) -> Result<(), ProviderError> {
            DummySpawner.notice(notice)
        }
    }

    #[test]
    fn a_guarded_spawner_offers_the_slots_its_inner_one_offers() {
        use crate::environment::spawner::{ProcessSpawnerOffers as _, ProcessSpawnerSlot as Slot};
        let whole = GuardedSpawner::new(DummySpawner, ".");
        let short = GuardedSpawner::new(WithoutRemove, ".");
        assert!(whole.has_slot(Slot::RemoveFile));
        assert!(short.has_slot(Slot::Spawn));
        assert!(!short.has_slot(Slot::RemoveFile));
    }

    #[test]
    fn without_variables_strips_recipe_declared_patterns() {
        let spawner = DummySpawner.into_object();
        let mut env = Environment::new();
        env.insert("PATH", "/usr/bin");
        env.insert("DOTAGENTS_ID", "abc");
        env.insert("CUSTOM_FOO", "bar");
        let run =
            Run::new(&spawner, ".", env, deadline_after(1000)).without_variables(&["DOTAGENTS_*"]);
        let names: Vec<_> = run.environment.names().map(String::as_str).collect();
        assert!(!names.contains(&"DOTAGENTS_ID"));
        assert!(names.contains(&"PATH"));
        assert!(names.contains(&"CUSTOM_FOO"));
    }
}
