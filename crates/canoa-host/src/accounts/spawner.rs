//! The spawner a provider is handed for an account: this machine's, with its file methods confined to the account's
//! directory, and a record of the files the provider placed there so the host can take them away when the last
//! connection on the account ends.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a set shared between threads is std's"
)]

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use canoa::network::Network;
use coqui_acp_api::guatiao::Secret;
use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_api::{
    Environment, FileInfo, HarnessNotice, ProcessSpawner, SecretBytes, SpawnSpec, SpawnedProcess,
    SpawnerInfo,
};
use coqui_acp_harness::LocalSpawner;

use crate::spawn::PROXY_NAMES;

/// This machine's spawner with files served in `dir`.
pub(super) fn local(dir: &str) -> LocalSpawner {
    LocalSpawner::new().files(dir)
}

/// Removes the files in `placed` from the directory `state`, and the note of them beside it.
pub(super) fn remove_these(state: &Path, placed: &BTreeSet<String>) {
    let files = local(&state.to_string_lossy());
    for path in placed {
        let _ = files.remove_file(path);
    }
    if let Some(own) = state.parent() {
        let _ = fs::remove_file(own.join("placed"));
    }
}

/// Removes what the note `note` says was placed in the `state` directory of the account directory `own`: what a crash left.
pub(super) fn remove_placed(own: &Path, note: &Path) {
    let placed: BTreeSet<String> = fs::read_to_string(note)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect();
    remove_these(&own.join("state"), &placed);
    let _ = fs::remove_file(note);
}

/// [`LocalSpawner`], remembering every path `write_file` was given, in memory and in a note beside the account's
/// directory, so that a crash does not leave a credential file nobody knows to remove.
pub(super) struct Recording {
    inner: LocalSpawner,
    written: Arc<Mutex<BTreeSet<String>>>,
    note: Option<PathBuf>,
}

impl Recording {
    /// A spawner serving files in `dir`, when the account has one; without it the file methods are refused as this
    /// machine's spawner refuses them.
    pub(super) fn new(
        dir: Option<&str>,
        written: Arc<Mutex<BTreeSet<String>>>,
        notices: impl Fn(HarnessNotice) + Send + Sync + 'static,
    ) -> Self {
        Self {
            inner: dir.map_or_else(LocalSpawner::new, local).notices(notices),
            written,
            note: dir.and_then(|dir| Path::new(dir).parent().map(|own| own.join("placed"))),
        }
    }
}

impl ProcessSpawner for Recording {
    /// What the one this passes its calls to answers: no slot here works without it.
    fn has_slot(&self, slot: canoa::environment::spawner::ProcessSpawnerSlot) -> bool {
        self.inner.has_slot(slot)
    }

    fn describe(&self) -> Result<SpawnerInfo, ProviderError> {
        self.inner.describe()
    }

    fn spawn(&self, spec: SpawnSpec) -> Result<Object<dyn SpawnedProcess>, ProviderError> {
        self.inner.spawn(spec)
    }

    fn write_file(
        &self,
        path: &str,
        bytes: Secret<SecretBytes>,
        private: bool,
    ) -> Result<(), ProviderError> {
        // Noted before it is written, so that a crash between the two leaves a note and no file, not the other way.
        let mut written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
        if !path.contains('\n')
            && written.insert(path.to_owned())
            && let Some(note) = &self.note
        {
            let lines: Vec<&str> = written.iter().map(String::as_str).collect();
            let _ = super::private::write_file(note, lines.join("\n").as_bytes());
        }
        drop(written);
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

/// Whether `env` (set `Some`, removed `None`) sets a proxy.
fn names_a_proxy(env: &[(OsString, Option<OsString>)]) -> bool {
    env.iter().any(|(name, value)| {
        value.as_ref().is_some_and(|value| !value.is_empty())
            && PROXY_NAMES
                .iter()
                .any(|each| name.eq_ignore_ascii_case(each))
    })
}

/// The route the person chose for the account.
pub(super) struct ChosenRoute {
    /// What of it a program cannot be given, in words for the person.
    pub(super) unwritable: Option<String>,
}

/// [`LocalSpawner`] whose processes leave by `network`, taken when the sign-in started, not by the system's: the program a
/// provider starts from any thread gets that network's proxy as variables, by the rules the host's own starter follows (a
/// proxy the spec's environment names is kept, and so is `NO_PROXY=*`). The proxy this process's own environment names is
/// kept too, unless the account has a route of its own: that is the nearer choice, and what is inherited is taken away. A
/// program that would need of the network what variables cannot say is not started: it would leave by another path.
pub(super) struct Routed {
    inner: LocalSpawner,
    network: Arc<Network>,
    chosen: Option<ChosenRoute>,
}

impl Routed {
    /// `inner`, its processes given the proxy of `network`, which is that of `chosen` when the account has a route.
    pub(super) fn new(
        inner: LocalSpawner,
        network: Arc<Network>,
        chosen: Option<ChosenRoute>,
    ) -> Self {
        Self {
            inner,
            network,
            chosen,
        }
    }
}

impl ProcessSpawner for Routed {
    /// What the one this passes its calls to answers: no slot here works without it.
    fn has_slot(&self, slot: canoa::environment::spawner::ProcessSpawnerSlot) -> bool {
        self.inner.has_slot(slot)
    }

    fn describe(&self) -> Result<SpawnerInfo, ProviderError> {
        self.inner.describe()
    }

    fn spawn(&self, mut spec: SpawnSpec) -> Result<Object<dyn SpawnedProcess>, ProviderError> {
        crate::network::try_program_variables(&self.network).map_err(|error| {
            canoa::status::unavailable(format!(
                "the proxy this sign-in leaves by cannot be written as variables for the program it starts: {error}"
            ))
        })?;
        let mut env: Vec<(OsString, Option<OsString>)> = spec
            .remove_environment
            .iter()
            .map(|name| (OsString::from(name), None))
            .collect();
        env.extend(
            spec.environment
                .expose()
                .iter()
                .map(|(name, value)| (OsString::from(name), Some(OsString::from(value)))),
        );
        let chosen = self.chosen.as_ref().filter(|_| !names_a_proxy(&env));
        if let Some(why) = chosen.and_then(|chosen| chosen.unwritable.as_ref()) {
            return Err(canoa::status::unavailable(why.clone()));
        }
        let mut added = crate::spawn::Command::proxy_additions(
            &env,
            spec.clear_environment || chosen.is_some(),
            Arc::clone(&self.network),
        );
        if chosen.is_some() {
            // Taken away first, then the route's own are set.
            for name in PROXY_NAMES.into_iter().chain(["no_proxy"]) {
                spec.remove_environment.push(name.to_owned());
                spec.remove_environment.push(name.to_ascii_uppercase());
            }
            if !names_a_proxy(&added) {
                // The route is no proxy at all, which has to be said: nothing said is read as leave to look for one.
                added = crate::network::session::direct_variables()
                    .into_iter()
                    .map(|(name, value)| (name.into(), Some(value.into())))
                    .collect();
            }
        }
        if !added.is_empty() {
            let mut named = Environment::new();
            for (name, value) in spec.environment.expose().iter() {
                named.insert(name.clone(), value.clone());
            }
            for (name, value) in added {
                let name = name.to_string_lossy().into_owned();
                match value {
                    Some(value) => {
                        named.insert(name, value.to_string_lossy().into_owned());
                    }
                    None => spec.remove_environment.push(name),
                }
            }
            spec.environment = Secret::new(named);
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
