//! Starting a runner so it outlives the command that started it: on Windows in a process group of its own, with no console and
//! outside the caller's job object (`CREATE_BREAKAWAY_FROM_JOB`), so a terminal or tool that ends its whole job does not end the
//! run; a job that forbids leaving it refuses the start, and a detached run is refused in words rather than started inside it,
//! while a run its caller waits for starts inside the job, which ends it only with its caller. On Unix the runner makes a session
//! of its own as the first thing it does ([`own_session`]), so it and its agents have no controlling terminal: closing the
//! terminal does not end them, and a program of theirs that opens `/dev/tty` finds none rather than prompting on the person's
//! terminal or being stopped there.
//!
//! A Windows process passes every handle it holds marked inheritable to the processes it starts, and this command's own standard
//! streams are marked so when the program that started it gave it pipes: a runner holding them would keep that program waiting
//! for the end of a stream until the run ended. [`keep_streams`] takes the mark off this process's three before a runner starts;
//! the runner's own streams are the log it is given. On Unix every descriptor std opens closes on exec, so none passes.

use std::process::Command;

/// Windows' `ERROR_ACCESS_DENIED`, what creating a process with `CREATE_BREAKAWAY_FROM_JOB` fails with when the job forbids it.
#[cfg(windows)]
const ACCESS_DENIED: i32 = 5;

/// Makes `command` start detached, out of the caller's job when `leave_job`.
#[cfg(windows)]
pub(crate) fn detach(command: &mut Command, leave_job: bool) {
    use std::os::windows::process::CommandExt as _;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
    let leave = if leave_job {
        CREATE_BREAKAWAY_FROM_JOB
    } else {
        0
    };
    command.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | leave);
}

/// Makes `command` start detached: nothing to do before it starts, since the runner leaves the caller's session itself (a process
/// that leads a group of its own could not), and there are no jobs to leave.
#[cfg(unix)]
pub(crate) const fn detach(_command: &mut Command, _leave_job: bool) {}

/// Makes this process the leader of a new session with no controlling terminal, out of its caller's session and process group.
///
/// # Errors
///
/// It leads a process group already.
#[cfg(unix)]
pub(crate) fn own_session() -> std::io::Result<()> {
    rustix::process::setsid()
        .map(|_| ())
        .map_err(std::io::Error::from)
}

/// Makes this process the leader of a new session: a Windows runner is given its own process group and no console when it starts.
#[cfg(windows)]
#[allow(
    clippy::unnecessary_wraps,
    reason = "the same signature as on Unix, where it can fail"
)]
pub(crate) const fn own_session() -> std::io::Result<()> {
    Ok(())
}

/// Whether a start failed because the caller's job does not let a process leave it.
#[cfg(windows)]
pub(crate) fn refused_by_job(error: &std::io::Error) -> bool {
    error.raw_os_error() == Some(ACCESS_DENIED)
}

/// Whether a start failed because the caller's job does not let a process leave it: never, where there are no jobs.
#[cfg(unix)]
pub(crate) const fn refused_by_job(_error: &std::io::Error) -> bool {
    false
}

/// Keeps this process's standard streams from passing to the processes it starts from now on.
#[cfg(windows)]
pub(crate) fn keep_streams() {
    win32::keep_streams();
}

/// Keeps this process's standard streams from passing to the processes it starts: they never do here.
#[cfg(unix)]
pub(crate) const fn keep_streams() {}

#[cfg(windows)]
#[allow(
    unsafe_code,
    reason = "GetStdHandle and SetHandleInformation have no safe form: they take and change a handle by its raw value"
)]
mod win32 {
    use windows_sys::Win32::Foundation::{
        HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, SetHandleInformation,
    };
    use windows_sys::Win32::System::Console::{
        GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
    };

    pub(super) fn keep_streams() {
        for which in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            // SAFETY: GetStdHandle reads this process's own table and takes no pointer.
            let handle = unsafe { GetStdHandle(which) };
            if handle.is_null() || handle == INVALID_HANDLE_VALUE {
                continue;
            }
            // SAFETY: `handle` is this process's own open standard handle, which it keeps; only its inheritance flag changes,
            // and a handle that takes no flags (a console's) refuses the change, which leaves it as it was.
            let _ = unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0) };
        }
    }
}
