//! The environment of a test process: nothing in it names the person's own folders, logins or keys.
//!
//! A provider or the host that finds nothing configured falls back to the person's state: Codex's `~/.codex/auth.json`, Claude's
//! `~/.claude`, Antigravity's `~/.gemini` and keyring entry, the host's `~/.canoa`, the operating system's credential store. A
//! test that reaches one of them reads a login that is not its own and may spend its quota. [`ensure`] runs once per process,
//! before the first of those reads, and points every variable that names such a place at a fresh folder, so a missing
//! account is "not signed in".
//!
//! This file is also compiled into the integration tests' support module, so it names nothing of the crate.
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

struct Isolated {
    root: PathBuf,
    real_home: Option<PathBuf>,
}

/// The folder this process's tests were given, made once before any of them reads the environment.
static STATE: OnceLock<Isolated> = OnceLock::new();

fn state() -> &'static Isolated {
    STATE.get_or_init(|| {
        let real_home = std::env::home_dir();
        let root = std::env::temp_dir().join(format!("ct-isolated-{}", std::process::id()));
        let temp = std::env::temp_dir();
        forget_old_folders(&temp);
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
        for name in REMOVED {
            // SAFETY: as above.
            unsafe { std::env::remove_var(name) };
        }
        // SAFETY: as above.
        unsafe { std::env::set_var("CANOA_CREDENTIAL_STORE", "memory") };
        Isolated { root, real_home }
    })
}

/// Makes the process's environment the test's own, once.
pub fn ensure() {
    state();
}

/// The folder every variable of [`FOLDERS`] is a folder of, made by [`ensure`].
pub fn root() -> &'static Path {
    &state().root
}

/// The person's home folder as it was before [`ensure`] ran, for a test that proves nothing is read from it.
pub fn real_home() -> Option<&'static Path> {
    state().real_home.as_deref()
}

/// Removes the folders earlier runs made here that nothing has touched for a day, since a run cannot remove its own at its end.
fn forget_old_folders(temp: &Path) {
    let day = std::time::Duration::from_secs(24 * 60 * 60);
    let Ok(entries) = std::fs::read_dir(temp) else {
        return;
    };
    for entry in entries.flatten() {
        let old = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|time| time.elapsed().ok())
            .is_some_and(|age| age > day);
        if old
            && entry
                .file_name()
                .to_string_lossy()
                .starts_with("ct-isolated-")
        {
            drop(std::fs::remove_dir_all(entry.path()));
        }
    }
}
