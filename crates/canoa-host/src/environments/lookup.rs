//! Where an agent's program is in an environment: looked up by the environment's own operating system, in the install folders
//! that system's list names, with its file suffixes and its path separator, never by this computer's.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "the lookup is over strings"
)]

use agentic_host::environment::EnvironmentInfo;
use canoa::search::InstallDirs;
use coqui_acp_env::Env;

/// Where a connection's agent program is looked up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Program {
    /// On this computer, which [`crate::sources::resolve_agent_program`] has already looked in.
    Here,
    /// In an environment that is another computer: the file found in its install folders, or none (the program is then started by
    /// its name, which the environment's own `PATH` resolves).
    There(Option<String>),
}

/// Where the program of harness `harness` is in `env`: [`Program::Here`] for the computer the host runs on and for a harness
/// with no install folders of its own to look in.
pub(crate) fn of_harness(env: &Env, harness: &str) -> Program {
    let Some(preset) = crate::sources::preset_of_harness(harness) else {
        return Program::Here;
    };
    of_program(env, preset.program, Some(preset.search))
}

/// Where `program`, a name with no folder, is in `env`, looked up in `dirs` (none when the program is no agent's of the host's).
pub(crate) fn of_program(env: &Env, program: &str, dirs: Option<InstallDirs>) -> Program {
    let info = env.info();
    if info.local {
        return Program::Here;
    }
    let found = dirs.and_then(|dirs| {
        find_with(
            &info,
            &|path| {
                env.stat(path)
                    .is_ok_and(|stat| stat.kind == "file" || stat.kind == "symlink")
            },
            program,
            dirs,
        )
    });
    Program::There(found)
}

/// The first of `dirs`' folders for the environment's system that holds a file called `program` there, as a path in the
/// environment's own syntax; `is_file` says whether a path of the environment is a file. On Windows the name takes each suffix
/// the system starts programs by, on any other system none.
pub(crate) fn find_with(
    info: &EnvironmentInfo,
    is_file: &dyn Fn(&str) -> bool,
    program: &str,
    dirs: InstallDirs,
) -> Option<String> {
    let windows = info.os == "windows";
    let separator = if info.paths == "windows" { '\\' } else { '/' };
    let stem = program.strip_suffix(".exe").unwrap_or(program);
    let names: Vec<String> = if windows {
        ["exe", "cmd", "bat", "com"]
            .iter()
            .map(|extension| format!("{stem}.{extension}"))
            .collect()
    } else {
        vec![stem.to_owned()]
    };
    for dir in dirs.for_os(&info.os) {
        let Some(folder) = expand(dir, info, windows) else {
            continue;
        };
        let folder: String = folder
            .chars()
            .map(|c| if c == '/' || c == '\\' { separator } else { c })
            .collect();
        let folder = folder.trim_end_matches(separator);
        for name in &names {
            let candidate = format!("{folder}{separator}{name}");
            if is_file(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

/// `dir` with `~` and `%NAME%` filled in from what the environment says of its account's home; `None` when it cannot be known.
fn expand(dir: &str, info: &EnvironmentInfo, windows: bool) -> Option<String> {
    let home = info
        .home
        .as_deref()
        .map(|home| home.trim_end_matches(['/', '\\']));
    let mut out = dir.to_owned();
    if out == "~" || out.starts_with("~/") {
        out = format!("{}{}", home?, &out[1..]);
    }
    while let Some(start) = out.find('%') {
        let end = out[start + 1..].find('%')? + start + 1;
        // Windows' per-user folders are under the home the environment names.
        let value = match (windows, out[start + 1..end].to_ascii_uppercase().as_str()) {
            (true, "USERPROFILE") => home?.to_owned(),
            (true, "LOCALAPPDATA") => format!("{}/AppData/Local", home?),
            (true, "APPDATA") => format!("{}/AppData/Roaming", home?),
            _ => return None,
        };
        out.replace_range(start..=end, &value);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIRS: InstallDirs = InstallDirs {
        windows: &["%LOCALAPPDATA%/Tool/bin", "~/.tool"],
        linux: &["~/.local/bin", "/opt/tool"],
        macos: &["~/Applications/Tool"],
    };

    fn info(os: &str, home: Option<&str>) -> EnvironmentInfo {
        let mut info = EnvironmentInfo::new("far", os, "x86_64");
        info.home = home.map(str::to_owned);
        info
    }

    #[test]
    fn a_linux_environment_is_looked_in_the_linux_folders_by_the_bare_name() {
        let seen = std::cell::RefCell::new(Vec::new());
        let found = find_with(
            &info("linux", Some("/home/ana")),
            &|path| {
                seen.borrow_mut().push(path.to_owned());
                path == "/home/ana/.local/bin/tool"
            },
            "tool.exe",
            DIRS,
        );
        assert_eq!(found.as_deref(), Some("/home/ana/.local/bin/tool"));
        assert_eq!(*seen.borrow(), ["/home/ana/.local/bin/tool"]);
        let other = find_with(
            &info("linux", Some("/home/ana")),
            &|path| path == "/opt/tool/tool",
            "tool",
            DIRS,
        );
        assert_eq!(other.as_deref(), Some("/opt/tool/tool"));
    }

    #[test]
    fn a_windows_environment_gets_its_suffixes_and_separator_whatever_runs_the_host() {
        let found = find_with(
            &info("windows", Some("C:\\Users\\ana")),
            &|path| path == "C:\\Users\\ana\\AppData\\Local\\Tool\\bin\\tool.cmd",
            "tool",
            DIRS,
        );
        assert_eq!(
            found.as_deref(),
            Some("C:\\Users\\ana\\AppData\\Local\\Tool\\bin\\tool.cmd")
        );
    }

    #[test]
    fn a_folder_that_needs_a_home_the_environment_does_not_give_is_skipped() {
        let found = find_with(&info("linux", None), &|_| true, "tool", DIRS);
        assert_eq!(found.as_deref(), Some("/opt/tool/tool"));
        assert_eq!(
            find_with(&info("macos", None), &|_| true, "tool", DIRS),
            None
        );
    }

    #[test]
    fn nothing_found_is_none() {
        assert_eq!(
            find_with(&info("linux", Some("/h")), &|_| false, "tool", DIRS),
            None
        );
    }
}
