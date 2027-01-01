//! The environment of a test process: nothing in it names the person's own folders, logins or keys, or says who the session
//! that runs the tests is.
//!
//! A provider or the host that finds nothing configured falls back to the person's state: Codex's `~/.codex/auth.json`, Claude's
//! `~/.claude`, Antigravity's `~/.gemini` and keyring entry, the host's `~/.canoa`, the operating system's credential store. A
//! test that reaches one of them reads a login that is not its own and may spend its quota. [`ensure`] runs once per process,
//! before the first of those reads, and points every variable that names such a place at a fresh folder, so a missing
//! account is "not signed in".
//!
//! A shell an agent runs in says who its session is, and a host in the test's own process keeps what its environment already
//! holds. So the call removes the variables [`says_a_session`] names and those of [`OF_A_RUN`]; every other variable (the
//! `PATH`, the system's, the temporary folder, the test suite's `CANOA_TEST_*`) is left as it was.
//!
//! The same call points every HTTP client that reads the proxy variables (`ALL_PROXY`, `HTTPS_PROXY`, `HTTP_PROXY`: ureq, and so
//! coqui-acp's account readers, and the host's own clients, which take the system's proxy) at a proxy on loopback, with
//! `NO_PROXY` naming loopback. A request to a loopback address goes straight to it, as before; one to any other address reaches
//! the proxy, which names the address (and the test, when it can be known) on standard error and aborts the process, so a test
//! that dials out fails, loudly, instead of spending a real account's quota or passing on the network. The proxy is
//! `canoa::network::guard`'s, which also holds for every `batey_net::network::Network` whichever of the network and this call came
//! first: a network does not read these variables. A client that ignores them and does not use a `Network` (a raw socket, a client
//! built with its own proxy setting) is not covered; see that module.
//!
//! The process's temporary folder is one of its own inside that fresh folder, so what its tests and their programs leave there
//! goes with it: a later run removes the folders of processes that are gone, since a run cannot remove its own at its end.
//!
//! This file is also compiled into the integration tests' support module, so it names nothing of the crate.
//!
//! On Windows the same call puts the test process in a job object that ends whatever is in it when the process goes, however it
//! goes: a host a test started, and the programs that host started in turn, no longer outlive a test run that was killed or timed
//! out (a process that asks to leave the job, as a detached run does, still can).
//!
//! `set_var` is `unsafe`: it races with another thread reading the environment through C. The process has no thread that does
//! that before the first call, and the call comes before a test reads anything of the person's.
#![allow(
    unsafe_code,
    dead_code,
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a test process's one write to its own environment, shared by the unit and the integration tests"
)]

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The variables that name a folder the person's tools keep a login, a configuration or the host's own state in.
pub const FOLDERS: [&str; 12] = [
    "CLAUDE_CONFIG_DIR",
    "CODEX_HOME",
    "PI_CODING_AGENT_DIR",
    "GROK_HOME",
    "HOME",
    "USERPROFILE",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_CACHE_HOME",
    "XDG_STATE_HOME",
    "APPDATA",
    "LOCALAPPDATA",
];

/// The variables that sign an agent in or name the host's home, removed.
pub const REMOVED: [&str; 8] = [
    "AGENTIC_PEER_HOME",
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_AUTH_TOKEN",
    "CLAUDE_CODE_OAUTH_TOKEN",
    "CODEX_API_KEY",
    "OPENAI_API_KEY",
    "GEMINI_API_KEY",
    "GOOGLE_API_KEY",
];

/// The variables a run or a host sets on what it starts for an agent, removed, and the person's own choice of `canoa.cfg`.
pub const OF_A_RUN: [&str; 7] = [
    canoa::brand::CONFIG,
    canoa::brand::AGENT_STARTED,
    canoa::brand::RUN_DEPTH,
    canoa::brand::TASK_URL,
    canoa::brand::TASK_TOKEN,
    canoa::brand::DELEGATE_URL,
    canoa::brand::DELEGATE_TOKEN,
];

/// Whether the variable `name` says who a session is or which overlays it has.
pub fn says_a_session(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    upper == "AGENT"
        || upper.starts_with("AGENTS_")
        || upper.starts_with("AOS_")
        || upper.ends_with("_OVERLAY_ROOT")
        || upper.ends_with("_OVERLAY_STATE")
}

struct Isolated {
    root: PathBuf,
    real_home: Option<PathBuf>,
    /// The lock that says `root` is in use, let go by the system when this process ends.
    _held: Option<File>,
}

/// What the name of a test process's folder starts with, and the file in it that the process holds locked.
pub const PREFIX: &str = "ct-isolated-";
pub const HELD: &str = "held";

/// The folder this process's tests were given, made once before any of them reads the environment.
static STATE: OnceLock<Isolated> = OnceLock::new();

fn state() -> &'static Isolated {
    STATE.get_or_init(|| {
        let real_home = std::env::home_dir();
        // macOS's temporary folder (`/var/folders/xx/.../T`) is so long that a socket a test makes inside it is over the 104 bytes
        // a socket address holds.
        #[cfg(target_os = "macos")]
        if !std::env::temp_dir().starts_with("/tmp") {
            // SAFETY: see the module's header.
            unsafe { std::env::set_var("TMPDIR", "/tmp") };
        }
        let temp = std::env::temp_dir();
        forget_left_folders(&temp);
        let root = temp.join(format!("{PREFIX}{}", std::process::id()));
        let held = hold(&root);
        for name in FOLDERS {
            // A variable a test already pointed into its own temporary folder stays where the test put it.
            if std::env::var_os(name).is_some_and(|value| Path::new(&value).starts_with(&temp)) {
                continue;
            }
            let folder = root.join(name);
            std::fs::create_dir_all(&folder).expect("a folder for the isolated environment");
            // SAFETY: see the module's header.
            unsafe { std::env::set_var(name, folder) };
        }
        let session = std::env::vars_os()
            .filter_map(|(name, _)| name.into_string().ok())
            .filter(|name| says_a_session(name));
        for name in session.chain(
            REMOVED
                .iter()
                .chain(&OF_A_RUN)
                .map(|name| (*name).to_owned()),
        ) {
            // SAFETY: as above.
            unsafe { std::env::remove_var(name) };
        }
        // A short name: a socket a test makes under its temporary folder has about 100 bytes for its whole path.
        let own = root.join("t");
        std::fs::create_dir_all(&own).expect("a temporary folder for the isolated environment");
        for name in ["TMPDIR", "TMP", "TEMP"] {
            // SAFETY: as above.
            unsafe { std::env::set_var(name, &own) };
        }
        // SAFETY: as above.
        unsafe { std::env::set_var("GUACARA_NO_REAL_STORE", "1") };
        // Windows names no local application data folder for a `USERPROFILE` that holds none, and PowerShell then writes its
        // module cache into the folder it was started in, which for a test is the source tree.
        // SAFETY: as above.
        unsafe {
            std::env::set_var(
                "PSModuleAnalysisCachePath",
                root.join("ModuleAnalysisCache"),
            )
        };
        for (name, value) in canoa::network::guard::variables() {
            // SAFETY: as above.
            unsafe { std::env::set_var(name, value) };
        }
        // Python's install manager answers its `python` alias, in a process whose `LOCALAPPDATA` is empty, by fetching a runtime from
        // python.org; with this set it says none is installed instead, and a test reaches no network.
        // SAFETY: as above.
        unsafe { std::env::set_var("PYTHON_MANAGER_AUTOMATIC_INSTALL", "0") };
        #[cfg(windows)]
        end_with_this_process();
        Isolated {
            root,
            real_home,
            _held: held,
        }
    })
}

/// Puts this process in a job object that kills everything in it when the process's last handle on the job closes, which the
/// system does when the process ends. Each process the test starts afterwards is in the job, its own children too. The job allows
/// a process that asks to break away from it (a detached run does) so that one is still its own. A process that cannot be put in
/// a job (it is in one that does not allow a second) is left as it was: the tests still run, and what they started is the
/// test's to end.
#[cfg(windows)]
fn end_with_this_process() {
    let mut limits = win32job::ExtendedLimitInfo::new();
    limits.limit_kill_on_job_close().limit_breakaway_ok();
    let Ok(job) = win32job::Job::create_with_limit_info(&limits) else {
        return;
    };
    if job.assign_current_process().is_ok() {
        // Closing the handle ends the job, so it is kept for as long as the process lives.
        core::mem::forget(job);
    }
}

/// Makes the process's environment the test's own, once.
pub fn ensure() {
    state();
}

/// The process's own temporary folder ([`ensure`]), which a test names in place of `std::env::temp_dir`: that one is the machine's
/// until something has called `ensure`, and a folder left there stays.
pub fn temp_dir() -> PathBuf {
    ensure();
    std::env::temp_dir()
}

/// The folder every variable of [`FOLDERS`] is a folder of, made by [`ensure`].
pub fn root() -> &'static Path {
    &state().root
}

/// The person's home folder as it was before [`ensure`] ran, for a test that proves nothing is read from it.
pub fn real_home() -> Option<&'static Path> {
    state().real_home.as_deref()
}

/// Marks `root` as this process's for as long as it lives. The file is locked before it has its name, so no other run finds it
/// there unlocked while its process lives.
fn hold(root: &Path) -> Option<File> {
    std::fs::create_dir_all(root).ok()?;
    let new = root.join("held.new");
    let file = File::create(&new).ok()?;
    file.lock().ok()?;
    std::fs::rename(&new, root.join(HELD)).ok()?;
    Some(file)
}

/// Removes from `temp` the folders of test processes that are gone: one whose lock nobody holds, and one with no lock that
/// nothing has touched for a day.
pub fn forget_left_folders(temp: &Path) {
    let day = std::time::Duration::from_secs(24 * 60 * 60);
    let Ok(entries) = std::fs::read_dir(temp) else {
        return;
    };
    for entry in entries.flatten() {
        if !entry.file_name().to_string_lossy().starts_with(PREFIX) {
            continue;
        }
        let gone = match File::open(entry.path().join(HELD)) {
            Ok(file) => file.try_lock().is_ok(),
            Err(_) => entry
                .metadata()
                .and_then(|meta| meta.modified())
                .ok()
                .and_then(|time| time.elapsed().ok())
                .is_some_and(|age| age > day),
        };
        if gone {
            drop(std::fs::remove_dir_all(entry.path()));
        }
    }
}
