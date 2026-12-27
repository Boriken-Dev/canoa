//! An entry's `login_dir`: the folder its agent keeps its login in, named to every program the entry starts by the vendor's home
//! variable, with the variables that would sign the program in by themselves taken out, so the login in that folder is the one it
//! runs on. A standalone run gives an entry with no `login_dir` the same care for the program's usual place: the home variable and
//! the credential variables the run's own environment would pass on are taken out, so the login is the one canoa.cfg names, not
//! whichever the command that started the run had.

use alloc::string::String;
use alloc::vec::Vec;
use std::path::{Path, PathBuf};

use coqui_acp_api::guatiao::Secret;
use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_api::{
    Environment, FileInfo, HarnessNotice, ProcessSpawner, SecretBytes, SpawnSpec, SpawnedProcess,
    SpawnerInfo,
};

/// The longest account id a provider takes, in bytes.
const MAX_ID: usize = 128;

/// The folder, the variable that names it, and the variables taken out.
#[derive(Clone, Debug)]
pub(crate) struct LoginDir {
    /// The vendor's home variable; `None` for a program that names its folder by none.
    variable: Option<String>,
    /// The folder; `None` for the program's usual place, where the variable is taken out rather than set.
    folder: Option<PathBuf>,
    removed: Vec<String>,
}

impl LoginDir {
    /// Whether `name` is the variable that names the folder, whatever this process has in it is then not passed on.
    pub(crate) fn names(&self, name: &str) -> bool {
        self.variable
            .as_deref()
            .is_some_and(|variable| alike(variable, name))
    }

    /// The folder; `None` for the program's usual place.
    pub(crate) fn folder(&self) -> Option<&std::path::Path> {
        self.folder.as_deref()
    }

    /// `folder` named by `variable`; `removed` are the variables a credential is read from, which every start leaves out.
    pub(crate) fn new(variable: &str, folder: PathBuf, removed: Vec<String>) -> Self {
        Self {
            variable: Some(variable.to_owned()),
            folder: Some(folder),
            removed: removed
                .into_iter()
                .filter(|name| !alike(name, variable))
                .collect(),
        }
    }

    /// The program's usual place: `variable` (when the program has one) and the credential variables `removed` are left out of
    /// what this process passes on, unless what starts the program sets them itself (canoa.cfg's own).
    pub(crate) fn usual(variable: Option<&str>, removed: Vec<String>) -> Self {
        Self {
            variable: variable.map(str::to_owned),
            folder: None,
            removed: removed
                .into_iter()
                .filter(|name| variable.is_none_or(|variable| !alike(name, variable)))
                .collect(),
        }
    }

    /// The id usage is kept under for the login in the folder that `harness` runs: `local:<harness>:<folder>`, the folder as
    /// the file system names it when it exists; a folder too long for an id is named by a digest of it. None for the usual place.
    pub(crate) fn usage_id(&self, harness: &str) -> Option<String> {
        self.folder
            .as_deref()
            .map(|folder| usage_id(folder, harness))
    }

    /// `environment` with the folder named and each credential variable set empty, which a login check reads as unset: what
    /// the login is asked about with. For the usual place, each such variable `environment` does not set itself is set empty.
    pub(crate) fn over(&self, mut environment: Environment) -> Environment {
        let Some(folder) = &self.folder else {
            for name in self.variable.iter().chain(&self.removed) {
                if !environment.iter().any(|(set, _)| alike(set, name)) {
                    environment.insert(name.clone(), String::new());
                }
            }
            return environment;
        };
        for name in &self.removed {
            environment.insert(name.clone(), String::new());
        }
        if let Some(variable) = &self.variable {
            environment.insert(variable.clone(), folder.to_string_lossy().into_owned());
        }
        environment
    }

    /// `spec` with the folder named and the credential variables taken out, both those it sets and this process's. For the usual
    /// place, only this process's: what `spec` sets itself stays.
    fn apply(&self, mut spec: SpawnSpec) -> SpawnSpec {
        let Some(folder) = &self.folder else {
            for name in self.variable.iter().chain(&self.removed) {
                let set = spec
                    .environment
                    .expose()
                    .iter()
                    .any(|(set, _)| alike(set, name));
                if !set && !spec.remove_environment.iter().any(|own| alike(own, name)) {
                    spec.remove_environment.push(name.clone());
                }
            }
            return spec;
        };
        let variable = self.variable.as_deref().unwrap_or_default();
        let kept: Environment = spec
            .environment
            .expose()
            .iter()
            .filter(|(name, _)| {
                !alike(name, variable) && !self.removed.iter().any(|own| alike(own, name))
            })
            .map(|(name, value)| (name.clone(), value.clone()))
            .chain(
                self.variable
                    .iter()
                    .map(|variable| (variable.clone(), folder.to_string_lossy().into_owned())),
            )
            .collect();
        spec.environment = Secret::new(kept);
        for name in &self.removed {
            if !spec.remove_environment.iter().any(|own| alike(own, name)) {
                spec.remove_environment.push(name.clone());
            }
        }
        spec
    }

    /// `inner` starting every program with the folder named and no credential variable.
    pub(crate) fn spawner(&self, inner: Object<dyn ProcessSpawner>) -> Object<dyn ProcessSpawner> {
        InLoginDir {
            dir: self.clone(),
            inner,
        }
        .into_object()
    }
}

/// The id usage is kept under for the login in `folder` that `harness` runs: see [`LoginDir::usage_id`].
pub(crate) fn usage_id(folder: &Path, harness: &str) -> String {
    let folder = std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
    let folder = folder.to_string_lossy();
    let id = format!("{}:{harness}:{folder}", coqui_acp_api::LOCAL_ACCOUNT);
    if id.len() <= MAX_ID {
        return id;
    }
    use sha2::Digest as _;
    let digest = sha2::Sha256::digest(folder.as_bytes());
    let hex = data_encoding::HEXLOWER.encode(&digest[..12]);
    format!("{}:{harness}:{hex}", coqui_acp_api::LOCAL_ACCOUNT)
}

/// Whether two variable names are the same: Windows does not tell case apart.
fn alike(a: &str, b: &str) -> bool {
    if cfg!(windows) {
        a.eq_ignore_ascii_case(b)
    } else {
        a == b
    }
}

/// A spawner that starts each program as [`LoginDir`] says and does all else as the one it wraps.
struct InLoginDir {
    dir: LoginDir,
    inner: Object<dyn ProcessSpawner>,
}

impl ProcessSpawner for InLoginDir {
    /// What the one this passes its calls to answers: no slot here works without it.
    fn has_slot(&self, slot: canoa::environment::spawner::ProcessSpawnerSlot) -> bool {
        self.inner.has_slot(slot)
    }

    fn notice(&self, notice: HarnessNotice) -> Result<(), ProviderError> {
        self.inner.notice(notice)
    }

    fn describe(&self) -> Result<SpawnerInfo, ProviderError> {
        self.inner.describe()
    }

    fn spawn(&self, spec: SpawnSpec) -> Result<Object<dyn SpawnedProcess>, ProviderError> {
        self.inner.spawn(self.dir.apply(spec))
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_names_the_folder_and_carries_no_credential_variable() {
        let dir = LoginDir::new(
            "CLAUDE_CONFIG_DIR",
            PathBuf::from("/logins/ana"),
            vec![
                "ANTHROPIC_API_KEY".to_owned(),
                "CLAUDE_CONFIG_DIR".to_owned(),
            ],
        );
        let spec = SpawnSpec::new("agent").environment(
            [
                ("ANTHROPIC_API_KEY".to_owned(), "set".to_owned()),
                ("CLAUDE_CONFIG_DIR".to_owned(), "/elsewhere".to_owned()),
                ("PATH".to_owned(), "/bin".to_owned()),
            ]
            .into_iter()
            .collect(),
        );
        let spec = dir.apply(spec);
        let environment = spec.environment.expose();
        assert_eq!(environment.get("ANTHROPIC_API_KEY"), None);
        assert_eq!(environment.get("CLAUDE_CONFIG_DIR"), Some("/logins/ana"));
        assert_eq!(environment.get("PATH"), Some("/bin"));
        assert_eq!(spec.remove_environment, ["ANTHROPIC_API_KEY"]);
        let asked = dir.over(Environment::new());
        assert_eq!(asked.get("ANTHROPIC_API_KEY"), Some(""));
        assert_eq!(asked.get("CLAUDE_CONFIG_DIR"), Some("/logins/ana"));
    }

    #[test]
    fn login_dir_goes_with_an_agent_whose_folder_a_variable_names_and_never_with_a_program() {
        let directory = &std::env::temp_dir().join("canoa-login-dir-cfg");
        let parse = |text: &str| crate::config::Config::from_str_in(text, directory);
        let program = parse("[host.agents.ana]\nprogram = \"agent\"\nlogin_dir = \"logins/ana\"\n");
        let refused = program
            .err()
            .map(|error| error.to_string())
            .unwrap_or_default();
        assert!(refused.contains("login_dir"), "{refused}");
        let empty = parse("[host.agents.ana]\nharness = \"claude\"\nlogin_dir = \"\"\n");
        let refused = empty
            .err()
            .map(|error| error.to_string())
            .unwrap_or_default();
        assert!(refused.contains("login_dir is empty"), "{refused}");
        let config = parse(
            "[host.agents.ana]\nharness = \"claude\"\nlogin_dir = \"logins/ana\"\n\n\
             [host.agents.person]\nharness = \"pi\"\nlogin_dir = \"logins/person\"\n",
        )
        .expect("parses");
        let makers = crate::makers::Makers::of(&config);
        let ana = crate::options::harness_of(
            config.entry("ana").expect("ana"),
            alloc::sync::Arc::clone(&makers),
        )
        .expect("built");
        assert_eq!(
            ana.login_usage_id(),
            Some(usage_id(&directory.join("logins/ana"), "claude"))
        );
        let ana = ana.login_environment();
        assert_eq!(
            ana.get("CLAUDE_CONFIG_DIR").map(PathBuf::from),
            Some(directory.join("logins/ana"))
        );
        // Pi names its folder by no variable, so no folder of its own can be given it.
        let person = crate::options::harness_of(config.entry("person").expect("person"), makers)
            .err()
            .unwrap_or_default();
        assert!(person.contains("login_dir needs"), "{person}");
    }

    #[test]
    fn the_usage_id_names_the_harness_and_the_folder() {
        let dir = LoginDir::new("CODEX_HOME", PathBuf::from("/logins/person"), Vec::new());
        // A folder that is not there is named as given.
        assert_eq!(
            dir.usage_id("codex").as_deref(),
            Some("local:codex:/logins/person")
        );
        let long = LoginDir::new(
            "CODEX_HOME",
            PathBuf::from(format!("/{}", "a".repeat(200))),
            Vec::new(),
        );
        let id = long.usage_id("codex").expect("a folder");
        assert!(id.starts_with("local:codex:") && id.len() <= MAX_ID, "{id}");
        assert_eq!(
            LoginDir::usual(Some("CODEX_HOME"), Vec::new()).usage_id("codex"),
            None
        );
    }

    #[test]
    fn the_usual_place_takes_out_what_this_process_would_pass_and_keeps_what_the_start_sets() {
        let dir = LoginDir::usual(
            Some("CLAUDE_CONFIG_DIR"),
            vec![
                "ANTHROPIC_API_KEY".to_owned(),
                "CLAUDE_CODE_OAUTH_TOKEN".to_owned(),
                "CLAUDE_CONFIG_DIR".to_owned(),
            ],
        );
        // canoa.cfg sets the token for the entry; the key and the folder of the caller are this process's, and go.
        let spec = SpawnSpec::new("agent").environment(
            [
                ("CLAUDE_CODE_OAUTH_TOKEN".to_owned(), "from-cfg".to_owned()),
                ("PATH".to_owned(), "/bin".to_owned()),
            ]
            .into_iter()
            .collect(),
        );
        let spec = dir.apply(spec);
        let environment = spec.environment.expose();
        assert_eq!(environment.get("CLAUDE_CODE_OAUTH_TOKEN"), Some("from-cfg"));
        assert_eq!(environment.get("CLAUDE_CONFIG_DIR"), None);
        assert_eq!(
            spec.remove_environment,
            ["CLAUDE_CONFIG_DIR", "ANTHROPIC_API_KEY"]
        );
        let asked = dir.over(
            [("ANTHROPIC_API_KEY".to_owned(), "from-cfg".to_owned())]
                .into_iter()
                .collect(),
        );
        assert_eq!(asked.get("ANTHROPIC_API_KEY"), Some("from-cfg"));
        assert_eq!(asked.get("CLAUDE_CONFIG_DIR"), Some(""));
        assert_eq!(asked.get("CLAUDE_CODE_OAUTH_TOKEN"), Some(""));
    }
}
