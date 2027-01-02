//! Starts the installed chat clients from the command line.

use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};

use canoa::brand::{DESKTOP_COMMAND, EXECUTABLE, INSTALLED_DIR, TERMINAL_EXECUTABLE};

use super::args::DesktopArgs;
use super::{Failed, Front, TerminalArgs, commands};

impl TerminalArgs {
    /// Start the terminal client with inherited streams, or return `None` outside a terminal unless plain mode was requested.
    /// On Unix a successful start replaces this process. On Windows the child's exit status is returned.
    ///
    /// # Errors
    ///
    /// The client could not be found, started or waited for.
    pub fn launch(&self, interactive: bool) -> io::Result<Option<ExitStatus>> {
        if !interactive && !self.plain {
            return Ok(None);
        }
        let own = std::env::current_exe()?;
        let name = executable_name(TERMINAL_EXECUTABLE);
        let path = own
            .parent()
            .and_then(|dir| in_directory(dir, &[&name]))
            .or_else(|| on_path(&[&name]))
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("{name} was not found beside this executable or on PATH"),
                )
            })?;
        let mut command = Command::new(&path);
        command.arg("--host").arg(own);
        if let Some(agent) = &self.agent {
            command.arg("--agent").arg(agent);
        }
        if let Some(resume) = &self.resume {
            command.arg("--resume").args(resume);
        }
        if self.plain {
            command.arg("--plain");
        }
        run_terminal(&mut command)
            .map(Some)
            .map_err(|error| io::Error::new(error.kind(), format!("{}: {error}", path.display())))
    }
}

#[cfg(unix)]
fn run_terminal(command: &mut Command) -> io::Result<ExitStatus> {
    use std::os::unix::process::CommandExt as _;
    Err(command.exec())
}

#[cfg(windows)]
fn run_terminal(command: &mut Command) -> io::Result<ExitStatus> {
    // The live listener consumes Ctrl+C in this process. A handler is local to the parent, so the child receives Ctrl+C.
    let _interrupts = tokio::signal::windows::ctrl_c()?;
    command.status()
}

pub(super) fn desktop(args: &DesktopArgs, front: &dyn Front) -> Result<(), Failed> {
    if cfg!(target_os = "linux")
        && ["DISPLAY", "WAYLAND_DISPLAY"]
            .into_iter()
            .all(|key| std::env::var_os(key).is_none_or(|value| value.is_empty()))
    {
        return Err(Failed::run(
            "the desktop app needs a graphical session (DISPLAY or WAYLAND_DISPLAY)",
        ));
    }
    let names = [
        executable_name(EXECUTABLE),
        executable_name(DESKTOP_COMMAND),
    ];
    let names = names.each_ref().map(String::as_str);
    let own = front.program().map_err(Failed::run)?;
    let program = own
        .path
        .parent()
        .and_then(|dir| in_directory(dir, &names))
        .or_else(|| {
            let installed = std::env::var_os(INSTALLED_DIR).filter(|value| !value.is_empty())?;
            in_directory(Path::new(&installed), &names)
        })
        .or_else(|| recorded_desktop(&names))
        .or_else(|| on_path(&names))
        .ok_or_else(|| {
            Failed::run(format!(
                "desktop app not found (looked for {} and {})",
                names[0], names[1]
            ))
        })?;
    if args.locate {
        return commands::print(front, &program.display().to_string());
    }
    let mut command = Command::new(&program);
    if let Some(key) = &args.conversation {
        command
            .args(["--conversation", key, "--link-host"])
            .arg(own.path);
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    spawn_desktop(&mut command)
        .map_err(|error| Failed::run(format!("could not open {}: {error}", program.display())))
}

fn recorded_desktop(names: &[&str]) -> Option<PathBuf> {
    let layers = commands::layers_in_environment().ok()?;
    let launch = crate::native::Launch::read(&layers).ok()?;
    let name = launch.program.file_name()?;
    // The native launch record can name a standalone host or a wrapper as well as the desktop app.
    names
        .iter()
        .any(|candidate| {
            if cfg!(windows) {
                name.eq_ignore_ascii_case(candidate)
            } else {
                name == OsStr::new(candidate)
            }
        })
        .then_some(launch.program)
        .and_then(executable)
}

#[cfg(windows)]
fn spawn_desktop(command: &mut Command) -> io::Result<()> {
    use crate::run::detach;
    detach::detach(command, true);
    detach::keep_streams();
    match command.spawn() {
        Err(error) if detach::refused_by_job(&error) => {
            detach::detach(command, false);
            command.spawn().map(drop)
        }
        started => started.map(drop),
    }
}

#[cfg(unix)]
fn spawn_desktop(command: &mut Command) -> io::Result<()> {
    use std::os::unix::process::CommandExt as _;
    command.process_group(0).spawn().map(drop)
}

fn executable_name(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

fn in_directory(dir: &Path, names: &[&str]) -> Option<PathBuf> {
    names.iter().find_map(|name| executable(dir.join(name)))
}

fn on_path(names: &[&str]) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?).find_map(|dir| in_directory(&dir, names))
}

fn executable(path: PathBuf) -> Option<PathBuf> {
    let path = std::path::absolute(path).ok()?;
    let metadata = path.metadata().ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        if metadata.permissions().mode() & 0o111 == 0 {
            return None;
        }
    }
    metadata.is_file().then_some(path)
}
