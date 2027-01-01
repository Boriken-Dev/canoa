//! The shells on this computer, and the one a host, an agent and a terminal use.
//!
//! [`detect`] lists the shells it finds, whether Canoa installed them or not: Git Bash (a copy the Store installed, then Git
//! for Windows' own and the one a `git` on the `PATH` belongs to), MSYS2's bash, WSL's `bash.exe`, any other bash and zsh,
//! PowerShell 7 and Windows PowerShell. Each has an id (`git-bash`, `msys2`, `wsl`, `bash`, `zsh`, `pwsh`, `powershell`,
//! `canoa-git-bash`, `canoa-pwsh`), which `[host] shell`, an agent entry's `shell` and `terminal/open` name; a setting that is
//! no id is a program, an absolute path or a name found on the `PATH`.
//!
//! One setting, translated for each agent by [`for_harness`]: only what a harness documents is passed (a variable it reads, say),
//! and what it cannot take is said in words, by the agent's own provider.
//! Nothing here writes a program's own settings file.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "paths and environments are std's"
)]

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use canoa::vendor::ShellRequest;
use serde_json::{Value, json};

/// What kind of shell a program is, by its name: what a harness's setting for a bash or a PowerShell takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Family {
    /// `bash`, and `sh`, which Git for Windows' own is named by too.
    Bash,
    /// `zsh`.
    Zsh,
    /// `pwsh` and `powershell`.
    PowerShell,
    /// Any other program.
    Other,
}

impl Family {
    /// The family a program's file name stands for.
    #[must_use]
    pub fn of(path: &Path) -> Self {
        match stem(path).as_str() {
            "bash" | "sh" => Self::Bash,
            "zsh" => Self::Zsh,
            "pwsh" | "powershell" => Self::PowerShell,
            _ => Self::Other,
        }
    }

    /// Its name on the control channel.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Bash => "bash",
            Self::Zsh => "zsh",
            Self::PowerShell => "powershell",
            Self::Other => "other",
        }
    }
}

/// Where a shell comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Origin {
    /// A copy the Store installed.
    Canoa,
    /// Git for Windows' own.
    GitForWindows,
    /// MSYS2's.
    Msys2,
    /// WSL's `bash.exe`, a launcher for a Linux distribution's own bash.
    Wsl,
    /// The system's: found on the `PATH` or in its usual place.
    System,
    /// A program the setting names.
    Custom,
}

impl Origin {
    /// Its name on the control channel.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Canoa => "canoa",
            Self::GitForWindows => "git-for-windows",
            Self::Msys2 => "msys2",
            Self::Wsl => "wsl",
            Self::System => "system",
            Self::Custom => "custom",
        }
    }

    /// Where a bash at `path` comes from, by the folders it is in.
    fn of_bash(path: &Path) -> Self {
        let text = path
            .to_string_lossy()
            .replace('\\', "/")
            .to_ascii_lowercase();
        // `WindowsApps/bash.exe` is the Store's alias of WSL's launcher.
        if text.contains("/windows/system32/")
            || text.contains("/windows/sysnative/")
            || text.contains("/windowsapps/")
        {
            Self::Wsl
        } else if text.contains("msys") {
            Self::Msys2
        } else if text.contains("/git/") {
            Self::GitForWindows
        } else {
            Self::System
        }
    }
}

/// One shell found on this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Shell {
    /// What a setting names it by: `git-bash`, `wsl`, `pwsh`, ...; a second of a kind has `-2` after it.
    pub id: String,
    /// What a person is shown.
    pub label: String,
    /// The program, as an absolute path.
    pub path: PathBuf,
    /// Its kind.
    pub family: Family,
    /// Where it comes from.
    pub origin: Origin,
}

impl Shell {
    /// This shell as the control channel lists it.
    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "label": self.label,
            "path": self.path.to_string_lossy(),
            "family": self.family.name(),
            "origin": self.origin.name(),
        })
    }
}

/// Where shells are looked for: the system's own facts, which a test replaces with a folder's.
#[derive(Clone, Debug, Default)]
pub struct Lookup {
    /// Whether the system is Windows, which decides the names and places looked in.
    pub windows: bool,
    /// The folders of the `PATH` that are absolute: a relative one is never searched.
    pub path: Vec<PathBuf>,
    /// `%ProgramFiles%` and `%ProgramFiles(x86)%`.
    pub program_files: Vec<PathBuf>,
    /// `%LocalAppData%`.
    pub local_app_data: Option<PathBuf>,
    /// `%SystemRoot%`.
    pub system_root: Option<PathBuf>,
    /// The folders MSYS2 is usually installed in.
    pub msys2: Vec<PathBuf>,
    /// The person's own login shell (`$SHELL`).
    pub login: Option<PathBuf>,
    /// The Store's copy of Git Bash and of PowerShell, when it installed one: the launch file of each.
    pub git_bash: Option<PathBuf>,
    /// See `git_bash`.
    pub powershell: Option<PathBuf>,
    /// The WSL distributions installed, the default one first: the one a WSL `bash.exe` starts. [`Lookup::here`] leaves it
    /// empty; [`Plan::report`] asks `wsl.exe` once.
    pub wsl: Vec<String>,
}

impl Lookup {
    /// This computer, with the copies the Store installed.
    #[must_use]
    pub fn here() -> Self {
        let var = |name: &str| {
            std::env::var_os(name)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
        };
        let windows = cfg!(windows);
        Self {
            windows,
            path: std::env::var_os("PATH")
                .map(|path| {
                    std::env::split_paths(&path)
                        .filter(|dir| dir.is_absolute())
                        .collect()
                })
                .unwrap_or_default(),
            program_files: ["ProgramFiles", "ProgramFiles(x86)"]
                .iter()
                .filter_map(|name| var(name))
                .collect(),
            local_app_data: var("LocalAppData"),
            system_root: var("SystemRoot"),
            msys2: if windows {
                vec![PathBuf::from("C:/msys64"), PathBuf::from("C:/msys32")]
            } else {
                Vec::new()
            },
            login: var("SHELL"),
            git_bash: crate::sources::managed_program("git-bash").map(|(path, _)| path),
            powershell: crate::sources::managed_program("powershell").map(|(path, _)| path),
            wsl: Vec::new(),
        }
    }

    fn exe(&self, name: &str) -> String {
        if self.windows {
            format!("{name}.exe")
        } else {
            name.to_owned()
        }
    }

    /// Every file `name` is on the `PATH`, in order.
    fn on_path(&self, name: &str) -> Vec<PathBuf> {
        let file = self.exe(name);
        self.path
            .iter()
            .map(|dir| dir.join(&file))
            .filter(|path| runs(path))
            .collect()
    }
}

/// The names of the WSL distributions, the default first, as `wsl.exe --list --quiet` prints them; none when WSL is not there or
/// does not answer within a few seconds (a frozen WSL VM hangs its commands).
fn wsl_distributions() -> Vec<String> {
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let out = crate::spawn::Command::new("wsl.exe")
            .args(["--list", "--quiet"])
            .stdin(crate::spawn::Stdio::Null)
            .stderr(crate::spawn::Stdio::Null)
            .output();
        let _ = send.send(out);
    });
    let Ok(Ok(out)) = receive.recv_timeout(core::time::Duration::from_secs(4)) else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    // `wsl.exe` writes UTF-16LE.
    let units: Vec<u16> = out
        .stdout
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .collect();
    String::from_utf16_lossy(&units)
        .lines()
        .map(|line| line.trim().trim_start_matches('\u{feff}').to_owned())
        .filter(|line| !line.is_empty())
        .collect()
}

/// The lower-case name of a program without its extension.
fn stem(path: &Path) -> String {
    path.file_stem()
        .map(|stem| stem.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

/// Whether `path` is a file a person can run.
fn runs(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        meta.is_file() && meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        meta.is_file()
    }
}

/// The shells found, in the order a person is offered them: Git Bash first on Windows, bash first elsewhere, PowerShell last.
#[must_use]
pub fn detect(lookup: &Lookup) -> Vec<Shell> {
    let mut found = Found::default();
    if lookup.windows {
        windows_bashes(lookup, &mut found);
    } else {
        for name in ["bash", "zsh"] {
            let family = if name == "bash" {
                Family::Bash
            } else {
                Family::Zsh
            };
            let places = [format!("/bin/{name}"), format!("/usr/bin/{name}")]
                .into_iter()
                .map(PathBuf::from)
                .chain(
                    ["/usr/local/bin", "/opt/homebrew/bin"]
                        .iter()
                        .map(|dir| Path::new(dir).join(name)),
                );
            for path in lookup.on_path(name).into_iter().chain(places) {
                if runs(&path) {
                    found.push(name, name, &path, family, Origin::System);
                }
            }
        }
    }
    if let Some(path) = lookup.powershell.as_deref().filter(|path| runs(path)) {
        found.push(
            "canoa-pwsh",
            "PowerShell 7 (installed by Canoa)",
            path,
            Family::PowerShell,
            Origin::Canoa,
        );
    }
    let mut pwsh = lookup.on_path("pwsh");
    if lookup.windows {
        pwsh.extend(
            lookup
                .program_files
                .iter()
                .map(|dir| dir.join("PowerShell/7/pwsh.exe")),
        );
    } else {
        pwsh.extend(["/opt/microsoft/powershell/7/pwsh", "/usr/bin/pwsh"].map(PathBuf::from));
    }
    for path in pwsh {
        if runs(&path) {
            found.push(
                "pwsh",
                "PowerShell 7",
                &path,
                Family::PowerShell,
                Origin::System,
            );
        }
    }
    if lookup.windows
        && let Some(root) = &lookup.system_root
    {
        let path = root.join("System32/WindowsPowerShell/v1.0/powershell.exe");
        if runs(&path) {
            found.push(
                "powershell",
                "Windows PowerShell",
                &path,
                Family::PowerShell,
                Origin::System,
            );
        }
    }
    if let Some(login) = lookup.login.as_deref().filter(|path| runs(path))
        && Family::of(login) == Family::Other
    {
        found.push(
            "login",
            "Your login shell",
            login,
            Family::Other,
            Origin::System,
        );
    }
    found.0
}

/// Git Bash, MSYS2's and WSL's bash and any other `bash.exe`.
fn windows_bashes(lookup: &Lookup, found: &mut Found) {
    if let Some(path) = lookup.git_bash.as_deref().filter(|path| runs(path)) {
        found.push(
            "canoa-git-bash",
            "Git Bash (installed by Canoa)",
            path,
            Family::Bash,
            Origin::Canoa,
        );
    }
    let mut git: Vec<PathBuf> = lookup
        .program_files
        .iter()
        .map(|dir| dir.join("Git/bin/bash.exe"))
        .chain(
            lookup
                .local_app_data
                .iter()
                .map(|dir| dir.join("Programs/Git/bin/bash.exe")),
        )
        .collect();
    // A `git` on the `PATH` belongs to an installation, whose `bin` holds the bash: `cmd/git.exe`, `bin/git.exe` and
    // `mingw64/bin/git.exe` are each a step or two below it.
    for each in lookup.on_path("git") {
        git.extend(
            each.ancestors()
                .skip(2)
                .take(3)
                .map(|root| root.join("bin/bash.exe")),
        );
    }
    for path in git {
        if runs(&path) {
            let origin = Origin::of_bash(&path);
            found.push_bash(lookup, &path, origin);
        }
    }
    for root in &lookup.msys2 {
        let path = root.join("usr/bin/bash.exe");
        if runs(&path) {
            found.push_bash(lookup, &path, Origin::Msys2);
        }
    }
    if let Some(root) = &lookup.system_root {
        for dir in ["System32", "Sysnative"] {
            let path = root.join(dir).join("bash.exe");
            if runs(&path) {
                found.push_bash(lookup, &path, Origin::Wsl);
            }
        }
    }
    for path in lookup.on_path("bash") {
        found.push_bash(lookup, &path, Origin::of_bash(&path));
    }
}

#[derive(Default)]
struct Found(Vec<Shell>);

/// A path as text for comparing: forward slashes, lower case.
fn plain(path: &Path) -> String {
    path.to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase()
}

/// The folder the Microsoft Store puts a program's alias in. The package's own folder under it holds the same program, and both
/// are on the `PATH`.
const STORE_ALIASES: &str = "/windowsapps/";

/// Git for Windows' own bash, which its `bin/bash.exe` starts after setting up the environment; Git's shells put this folder on
/// the `PATH`.
const GIT_USR_BASH: &str = "/usr/bin/bash.exe";

/// What `path` is a program of, so the same one found twice is listed once: the Store's alias `WindowsApps/pwsh.exe` and the
/// package's `WindowsApps/Microsoft.PowerShell_x/pwsh.exe` name one program, as do Git for Windows' `bin/bash.exe` and the
/// `usr/bin/bash.exe` it starts; any other path names itself.
fn program_key(path: &Path) -> String {
    // The same folder reached through a link, a `..` or another spelling holds one program. The file's own name stays: two
    // commands that link to one binary (`pwsh` and `bash` to a stand-in, `sh` to `bash`) are two shells a person names apart.
    let real = path
        .parent()
        .and_then(|dir| std::fs::canonicalize(dir).ok())
        .zip(path.file_name())
        .map(|(dir, file)| dir.join(file));
    let text = real.as_deref().map_or_else(
        || plain(path),
        |real| plain(real).trim_start_matches("//?/").to_owned(),
    );
    if let Some(at) = text.find(STORE_ALIASES) {
        let file = text.rsplit('/').next().unwrap_or_default();
        return format!("{}{STORE_ALIASES}{file}", &text[..at]);
    }
    if Origin::of_bash(path) == Origin::GitForWindows
        && let Some(root) = text.strip_suffix(GIT_USR_BASH)
    {
        return format!("{root}/bin/bash.exe");
    }
    text
}

/// Whether `path` is the Store's alias itself, which a person can run from anywhere, not a copy inside the package's folder.
fn is_store_alias(path: &Path) -> bool {
    path.parent()
        .and_then(Path::file_name)
        .is_some_and(|dir| dir.eq_ignore_ascii_case("WindowsApps"))
}

impl Found {
    fn push(&mut self, id: &str, label: &str, path: &Path, family: Family, origin: Origin) {
        let key = program_key(path);
        if let Some(listed) = self
            .0
            .iter_mut()
            .find(|shell| program_key(&shell.path) == key)
        {
            if is_store_alias(path) && !is_store_alias(&listed.path) {
                listed.path = path.to_path_buf();
            }
            return;
        }
        // Two of one kind (two Git for Windows installations, say) are told apart by where each is.
        let label = if self.0.iter().any(|shell| shell.label == label) {
            format!("{label} ({})", path.display())
        } else {
            label.to_owned()
        };
        let mut unique = id.to_owned();
        let mut count = 1;
        while self.0.iter().any(|shell| shell.id == unique) {
            count += 1;
            unique = format!("{id}-{count}");
        }
        self.0.push(Shell {
            id: unique,
            label,
            path: path.to_path_buf(),
            family,
            origin,
        });
    }

    fn push_bash(&mut self, lookup: &Lookup, path: &Path, origin: Origin) {
        let (id, label) = match origin {
            Origin::GitForWindows => ("git-bash", "Git Bash".to_owned()),
            Origin::Msys2 => ("msys2", "MSYS2 bash".to_owned()),
            Origin::Wsl => (
                "wsl",
                lookup.wsl.first().map_or_else(
                    || "bash in WSL".to_owned(),
                    |distribution| format!("bash in WSL ({distribution})"),
                ),
            ),
            _ => ("bash", "bash".to_owned()),
        };
        self.push(id, &label, path, Family::Bash, origin);
    }
}

/// The shell a setting names: one of `found` by its id, else a program, an absolute path or a name found on the `PATH` (never in
/// the folder the host happens to be in, where a cloned repository could have put one).
///
/// # Errors
///
/// Why the setting names no shell, in words for the person.
pub fn resolve(setting: &str, lookup: &Lookup, found: &[Shell]) -> Result<Shell, String> {
    if let Some(shell) = found.iter().find(|shell| shell.id == setting) {
        return Ok(shell.clone());
    }
    let named = Path::new(setting);
    let with_extension = |path: PathBuf| {
        if !lookup.windows || path.extension().is_some() {
            return path;
        }
        path.with_extension("exe")
    };
    let path = if named.is_absolute() {
        Some(with_extension(named.to_path_buf())).filter(|path| runs(path))
    } else if named.components().count() == 1 {
        let name = with_extension(named.to_path_buf());
        lookup
            .path
            .iter()
            .map(|dir| dir.join(&name))
            .find(|path| runs(path))
    } else {
        return Err(format!(
            "the shell {setting} is not an id of shell/list, an absolute path or a name found on PATH"
        ));
    };
    let path = path.ok_or_else(|| {
        if named.is_absolute() {
            format!("the shell {setting} was not found")
        } else {
            format!("the shell {setting} was not found on PATH, and is no id of shell/list")
        }
    })?;
    let family = Family::of(&path);
    let label = path.file_stem().map_or_else(
        || setting.to_owned(),
        |stem| stem.to_string_lossy().into_owned(),
    );
    Ok(Shell {
        id: "custom".to_owned(),
        label,
        path,
        family,
        origin: Origin::Custom,
    })
}

/// What one agent is told of the shell: the variables it is started with, and what it cannot take, in words.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Applied {
    /// Variables that make the harness use the shell.
    pub env: Vec<(String, String)>,
    /// Why the harness does not use it, when it cannot be told.
    pub notice: Option<String>,
}

/// How `harness` is told to use `shell`, as the agent's own description provider says (`AgentVendor::shell_advice`): each agent
/// documents what it takes (a variable, a setting in its own file) or that it takes none, and only what is documented is passed.
/// An agent with no provider of its own, or none that answers, is said to document no setting.
#[must_use]
pub fn for_harness(harness: &str, shell: &Shell, windows: bool) -> Applied {
    let mut request = ShellRequest::new(
        shell.path.to_string_lossy(),
        stem(&shell.path),
        match shell.family {
            Family::Bash => canoa::vendor::ShellFamily::Bash,
            Family::Zsh => canoa::vendor::ShellFamily::Zsh,
            Family::PowerShell => canoa::vendor::ShellFamily::Powershell,
            Family::Other => canoa::vendor::ShellFamily::Other,
        },
    );
    request.wsl = shell.origin == Origin::Wsl;
    request.windows = windows;
    match crate::vendors::behave(harness, |vendor| vendor.shell_advice(request)) {
        Some(Ok(advice)) => Applied {
            env: advice
                .env
                .into_iter()
                .map(|variable| (variable.name, variable.value))
                .collect(),
            notice: advice.notice,
        },
        _ => Applied {
            env: Vec::new(),
            notice: Some(canoa::vendor::NO_SHELL_SETTING.to_owned()),
        },
    }
}

/// The shell `setting` names and how `harness` is told to use it.
///
/// # Errors
///
/// Why the setting names no shell on this computer.
pub fn agent_applied(
    setting: &str,
    harness: &str,
    lookup: &Lookup,
) -> Result<(Shell, Applied), String> {
    let shell = resolve(setting, lookup, &detect(lookup))?;
    let applied = for_harness(harness, &shell, lookup.windows);
    Ok((shell, applied))
}

/// The program a terminal starts for `shell`, as the pseudo-terminal takes it.
#[must_use]
pub fn program(shell: &Shell) -> OsString {
    shell.path.clone().into_os_string()
}

/// What canoa.cfg says of shells: `[host] shell`, which a terminal and every agent that says nothing of its own use, and the
/// `shell` of each harness entry.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct Plan {
    /// `[host] shell`.
    pub default: Option<String>,
    /// The harness entries, in canoa.cfg's order.
    pub agents: Vec<AgentShell>,
    /// The WSL distributions, asked of `wsl.exe` the first time a report needs them.
    wsl: alloc::sync::Arc<std::sync::OnceLock<Vec<String>>>,
}

/// One harness entry's say in which shell it uses.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct AgentShell {
    /// The entry's name.
    pub entry: String,
    /// Its harness: `claude`, `codex`, `pi` or an outside provider's id.
    pub harness: String,
    /// The entry's own `shell`; `None` takes the host's.
    pub own: Option<String>,
}

impl Plan {
    /// A plan that says nothing.
    #[must_use]
    pub fn new(default: Option<String>, agents: Vec<AgentShell>) -> Self {
        Self {
            default,
            agents,
            wsl: alloc::sync::Arc::default(),
        }
    }

    /// `shell/list`: the shells found, the host's own choice, and for each agent entry which shell it uses and how its harness is
    /// told (the variables' names, never a value) or why it cannot be.
    #[must_use]
    pub fn report(&self, lookup: &Lookup, agents: &[(String, String)]) -> Value {
        let mut lookup = lookup.clone();
        if lookup.windows && lookup.wsl.is_empty() {
            lookup.wsl = self.wsl.get_or_init(wsl_distributions).clone();
        }
        let lookup = &lookup;
        let found = detect(lookup);
        let default = self
            .default
            .as_deref()
            .map(|setting| resolve(setting, lookup, &found));
        let line_for = |entry: Option<&AgentShell>, harness: &str| {
            let own = entry.and_then(|agent| agent.own.as_deref());
            let setting = own.or(self.default.as_deref());
            let title = agents
                .iter()
                .find(|(id, _)| id == harness)
                .map_or(harness, |(_, title)| title.as_str());
            let mut line = json!({
                "entry": entry.map(|agent| agent.entry.as_str()),
                "harness": harness,
                "title": title,
                "hosted": entry.is_some(),
                "shell": setting,
                "own": own.is_some(),
            });
            if let Some(setting) = setting {
                match resolve(setting, lookup, &found) {
                    Ok(shell) => {
                        let applied = for_harness(harness, &shell, lookup.windows);
                        line["id"] = json!(shell.id);
                        line["env"] =
                            json!(applied.env.iter().map(|(name, _)| name).collect::<Vec<_>>());
                        line["notice"] = json!(applied.notice);
                    }
                    Err(why) => line["problem"] = json!(why),
                }
            }
            line
        };
        // Every agent the host can run has a row: one for each of its entries, then one for each agent no entry runs.
        let entries = &self.agents;
        let mut rows: Vec<Value> = entries
            .iter()
            .map(|agent| line_for(Some(agent), &agent.harness))
            .collect();
        rows.extend(
            agents
                .iter()
                .filter(|(id, _)| entries.iter().all(|agent| &agent.harness != id))
                .map(|(id, _)| line_for(None, id)),
        );
        let mut report = json!({
            "shells": found.iter().map(Shell::to_json).collect::<Vec<_>>(),
            "setting": self.default,
            "agents": rows,
        });
        match default {
            Some(Ok(shell)) => report["default"] = shell.to_json(),
            Some(Err(why)) => report["problem"] = json!(why),
            None => {}
        }
        report
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = crate::test_isolation::temp_dir()
            .join(format!("canoa-shells-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a folder");
        dir
    }

    fn touch(path: &Path) {
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("folders");
        std::fs::write(path, b"x").expect("a file");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).expect("mode");
        }
    }

    fn windows(root: &Path) -> Lookup {
        Lookup {
            windows: true,
            program_files: vec![root.join("Program Files")],
            local_app_data: Some(root.join("Local")),
            system_root: Some(root.join("Windows")),
            msys2: vec![root.join("msys64")],
            ..Lookup::default()
        }
    }

    fn ids(found: &[Shell]) -> Vec<&str> {
        found.iter().map(|shell| shell.id.as_str()).collect()
    }

    #[test]
    fn windows_shells_are_found_wherever_they_are_installed_and_each_has_an_id() {
        let root = scratch("windows");
        let lookup = Lookup {
            powershell: Some(root.join("programs/powershell/pwsh.exe")),
            git_bash: Some(root.join("programs/git-bash/git/bin/bash.exe")),
            path: vec![root.join("Tools/Git/cmd"), root.join("Windows/System32")],
            ..windows(&root)
        };
        for file in [
            "programs/git-bash/git/bin/bash.exe",
            "programs/powershell/pwsh.exe",
            "Program Files/Git/bin/bash.exe",
            "Tools/Git/cmd/git.exe",
            "Tools/Git/bin/bash.exe",
            "msys64/usr/bin/bash.exe",
            "Windows/System32/bash.exe",
            "Windows/System32/WindowsPowerShell/v1.0/powershell.exe",
            "Program Files/PowerShell/7/pwsh.exe",
        ] {
            touch(&root.join(file));
        }
        let found = detect(&lookup);
        assert_eq!(
            ids(&found),
            [
                "canoa-git-bash",
                "git-bash",
                "git-bash-2",
                "msys2",
                "wsl",
                "canoa-pwsh",
                "pwsh",
                "powershell"
            ],
            "{found:#?}"
        );
        let wsl = found.iter().find(|shell| shell.id == "wsl").expect("wsl");
        assert_eq!(wsl.origin, Origin::Wsl);
        assert!(found.iter().all(|shell| shell.path.is_absolute()));
        assert_eq!(
            found[0].origin,
            Origin::Canoa,
            "the copy the Store installed is listed as such"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_computer_with_none_of_them_lists_none_and_a_relative_path_entry_is_never_searched() {
        let root = scratch("none");
        let lookup = Lookup {
            path: vec![PathBuf::from(".")],
            ..windows(&root)
        };
        touch(&root.join("bash.exe"));
        assert!(detect(&lookup).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn unix_shells_are_found_on_the_path_and_the_logins_own_is_listed_when_it_is_none_of_them() {
        let root = scratch("unix");
        let bin = root.join("bin");
        for name in ["bash", "zsh", "pwsh", "fish"] {
            touch(&bin.join(name));
        }
        let lookup = Lookup {
            path: vec![bin.clone()],
            login: Some(bin.join("fish")),
            ..Lookup::default()
        };
        let found = detect(&lookup);
        assert!(ids(&found).starts_with(&["bash"]), "{:?}", ids(&found));
        for id in ["zsh", "pwsh", "login"] {
            assert!(ids(&found).contains(&id), "{id} in {:?}", ids(&found));
        }
        let pwsh = found.iter().find(|shell| shell.id == "pwsh").expect("pwsh");
        assert_eq!(pwsh.family, Family::PowerShell);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_setting_is_an_id_or_a_program_and_a_name_is_found_only_on_the_path() {
        let root = scratch("resolve");
        let lookup = Lookup {
            path: vec![root.join("bin")],
            ..windows(&root)
        };
        touch(&root.join("bin/pwsh.exe"));
        touch(&root.join("Program Files/Git/bin/bash.exe"));
        let found = detect(&lookup);
        assert_eq!(
            resolve("git-bash", &lookup, &found).expect("an id").id,
            "git-bash"
        );
        let named = resolve("pwsh", &lookup, &found).expect("found by its id");
        assert_eq!(named.family, Family::PowerShell);
        let unlisted = Lookup {
            path: vec![root.join("bin")],
            ..windows(&root)
        };
        let bare = resolve("pwsh", &unlisted, &[]).expect("a name on the PATH");
        assert_eq!((bare.origin, bare.id.as_str()), (Origin::Custom, "custom"));
        let spaced = root.join("Program Files/Git/bin/bash");
        let absolute = resolve(&spaced.to_string_lossy(), &lookup, &[]).expect("a path");
        assert!(
            absolute.path.ends_with("bash.exe"),
            "the extension is added"
        );
        for bad in ["nothing", "sub/bash.exe", "C:/no/such/shell.exe"] {
            assert!(resolve(bad, &lookup, &found).is_err(), "{bad}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    fn shell(path: &str, origin: Origin) -> Shell {
        Shell {
            id: "x".to_owned(),
            label: "x".to_owned(),
            path: PathBuf::from(path),
            family: Family::of(Path::new(path)),
            origin,
        }
    }

    #[test]
    fn claude_code_is_told_the_bash_by_the_variable_its_documentation_names() {
        let git = shell("C:/Git/bin/bash.exe", Origin::GitForWindows);
        let told = for_harness("claude", &git, true);
        assert_eq!(
            told.env,
            [(
                "CLAUDE_CODE_GIT_BASH_PATH".to_owned(),
                "C:/Git/bin/bash.exe".to_owned()
            )]
        );
        let elsewhere = for_harness("claude", &shell("/bin/zsh", Origin::System), false);
        assert_eq!(
            elsewhere.env,
            [("CLAUDE_CODE_SHELL".to_owned(), "/bin/zsh".to_owned())]
        );
        for refused in [
            for_harness(
                "claude",
                &shell("C:/Windows/System32/bash.exe", Origin::Wsl),
                true,
            ),
            for_harness("claude", &shell("C:/PS/pwsh.exe", Origin::System), true),
            for_harness("claude", &shell("/usr/bin/fish", Origin::System), false),
        ] {
            assert!(
                refused.env.is_empty() && refused.notice.is_some(),
                "{refused:?}"
            );
        }
    }

    #[test]
    fn the_harnesses_with_no_documented_setting_are_told_nothing_and_say_why() {
        let git = shell("C:/Git/bin/bash.exe", Origin::GitForWindows);
        for harness in ["codex", "pi", "grok", "antigravity"] {
            let told = for_harness(harness, &git, true);
            assert!(told.env.is_empty(), "{harness}");
            assert!(
                told.notice.is_some_and(|words| !words.is_empty()),
                "{harness}"
            );
        }
    }

    #[test]
    fn git_bash_and_the_bash_it_starts_on_the_path_are_listed_once_by_the_launcher() {
        let root = scratch("git-usr");
        let git = root.join("Program Files/Git");
        // A host started from Git Bash has Git's own `usr/bin` (and `mingw64/bin`, with its git) on the PATH.
        let lookup = Lookup {
            path: vec![git.join("mingw64/bin"), git.join("usr/bin")],
            ..windows(&root)
        };
        for file in [
            "bin/bash.exe",
            "usr/bin/bash.exe",
            "mingw64/bin/git.exe",
            "usr/bin/git.exe",
        ] {
            touch(&git.join(file));
        }
        touch(&root.join("msys64/usr/bin/bash.exe"));
        let found = detect(&lookup);
        assert_eq!(ids(&found), ["git-bash", "msys2"], "{found:#?}");
        assert!(
            found[0].path.ends_with("Git/bin/bash.exe"),
            "{:?}",
            found[0].path
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_store_program_on_the_path_twice_is_listed_once_by_its_alias() {
        let mut found = Found::default();
        for path in [
            "C:/Users/me/AppData/Local/Microsoft/WindowsApps/Microsoft.PowerShell_8wekyb3d8bbwe/pwsh.exe",
            "C:/Users/me/AppData/Local/Microsoft/WindowsApps/pwsh.exe",
        ] {
            found.push(
                "pwsh",
                "PowerShell 7",
                Path::new(path),
                Family::PowerShell,
                Origin::System,
            );
        }
        found.push(
            "pwsh",
            "PowerShell 7",
            Path::new("C:/Program Files/PowerShell/7/pwsh.exe"),
            Family::PowerShell,
            Origin::System,
        );
        let ids: Vec<_> = found.0.iter().map(|shell| shell.id.as_str()).collect();
        assert_eq!(
            ids,
            ["pwsh", "pwsh-2"],
            "the Store's two paths are one entry, the installer's is another"
        );
        assert!(
            found.0[0].path.ends_with("WindowsApps/pwsh.exe")
                && !found.0[0]
                    .path
                    .to_string_lossy()
                    .contains("Microsoft.PowerShell"),
            "{:?}",
            found.0[0].path
        );
    }

    #[test]
    fn the_stores_wsl_alias_is_wsl_named_for_its_distribution_and_apart_from_git_bash() {
        let root = scratch("wsl-alias");
        let apps = root.join("Local/Microsoft/WindowsApps");
        let lookup = Lookup {
            path: vec![root.join("Program Files/Git/usr/bin"), apps.clone()],
            wsl: vec!["FedoraLinux-44".to_owned(), "Debian".to_owned()],
            ..windows(&root)
        };
        touch(&root.join("Program Files/Git/bin/bash.exe"));
        touch(&root.join("Program Files/Git/usr/bin/bash.exe"));
        touch(&apps.join("bash.exe"));
        let found = detect(&lookup);
        assert_eq!(ids(&found), ["git-bash", "wsl"], "{found:#?}");
        assert_eq!(found[0].label, "Git Bash");
        assert_eq!(found[1].origin, Origin::Wsl);
        assert_eq!(found[1].label, "bash in WSL (FedoraLinux-44)");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn one_executable_reached_by_two_spellings_is_listed_once() {
        let root = scratch("spellings");
        let bin = root.join("tools/bin");
        touch(&bin.join("bash.exe"));
        let lookup = Lookup {
            // The same folder, spelled through `..`.
            path: vec![bin.clone(), root.join("tools/other/../bin")],
            ..windows(&root)
        };
        let found = detect(&lookup);
        assert_eq!(ids(&found), ["bash"], "{found:#?}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn two_commands_linked_to_one_binary_are_two_shells() {
        let root = scratch("linked");
        let real = root.join("real/shell");
        touch(&real);
        for name in ["bash", "zsh"] {
            std::fs::create_dir_all(root.join("bin")).expect("folder");
            std::os::unix::fs::symlink(&real, root.join("bin").join(name)).expect("linked");
        }
        let lookup = Lookup {
            path: vec![root.join("bin")],
            ..Lookup::default()
        };
        let found = detect(&lookup);
        let named: Vec<_> = found
            .iter()
            .filter(|shell| shell.path.starts_with(root.join("bin")))
            .map(|shell| shell.id.as_str())
            .collect();
        assert_eq!(named, ["bash", "zsh"], "{found:#?}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn two_shells_of_one_kind_have_labels_that_differ() {
        let mut found = Found::default();
        for path in ["C:/A/Git/bin/bash.exe", "D:/B/Git/bin/bash.exe"] {
            found.push(
                "git-bash",
                "Git Bash",
                Path::new(path),
                Family::Bash,
                Origin::GitForWindows,
            );
        }
        assert_ne!(found.0[0].label, found.0[1].label, "{:?}", found.0);
        assert!(found.0[1].label.contains("B/Git"), "{:?}", found.0[1].label);
    }
}
