//! The system's request that a process of this program end: SIGTERM and SIGINT, or on Windows the console's events (Ctrl+C,
//! Ctrl+Break, its window closing, logoff, shutdown). The first runs the orderly stop a command gave. A second, or a stop
//! that takes too long, kills what the process started and ends it at once. Either way the process ends as one the request
//! ended: by that signal, or on Windows with `STATUS_CONTROL_C_EXIT`.
//!
//! Signals are caught, never blocked: a blocked one stays blocked in every program the process starts, while a caught one
//! is given back its default in them.

use core::future::poll_fn;
use core::sync::atomic::{AtomicU32, Ordering};
use core::task::{Context, Poll};
use core::time::Duration;
use std::io;
use std::sync::{Mutex, PoisonError};

/// How long an orderly stop has before the process is ended without it: past the host's own limit on a stop, and below the
/// ten seconds a container engine waits before it kills.
const LIMIT: Duration = Duration::from_secs(8);

/// The request taken (the signal's number; 1 on Windows), 0 while there is none.
static ASKED: AtomicU32 = AtomicU32::new(0);

/// Held by the thread that ends the process and never given back, so it is ended once.
static ENDING: Mutex<()> = Mutex::new(());

/// One thing the system may ask with: its number and how it is waited for.
type Request = (
    u32,
    Box<dyn FnMut(&mut Context<'_>) -> Poll<Option<()>> + Send>,
);

/// Runs `stop` on the first request to end, on a thread of its own; [`end_if_asked`] then ends the process once the command
/// has returned. Only a program that has the process to itself calls this: an application that runs the host keeps its
/// signals.
///
/// # Errors
///
/// The requests could not be watched; they then end the process as before.
pub fn watch(stop: Box<dyn FnOnce() + Send>) -> io::Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    // Watched before this returns, so a request made from here on is not lost.
    let mut requests = {
        let _inside = runtime.enter();
        requests()?
    };
    std::thread::Builder::new()
        .name("canoa-signals".to_owned())
        .spawn(move || {
            runtime.block_on(async move {
                ASKED.store(next(&mut requests).await, Ordering::SeqCst);
                // Each on a thread of its own, so a second request is heard while they run.
                std::thread::spawn(stop);
                std::thread::spawn(|| {
                    std::thread::sleep(LIMIT);
                    end_now();
                });
                next(&mut requests).await;
                end_now();
            });
        })
        .map(drop)
}

/// Ends the process as the request [`watch`] took would have, if it took one; returns otherwise.
pub fn end_if_asked() {
    if ASKED.load(Ordering::SeqCst) != 0 {
        end_now();
    }
}

/// Ends the process as the request [`watch`] took would have, once `first` has run, leaving whatever else the process
/// started to the request itself.
pub(crate) fn end_after(first: impl FnOnce()) -> ! {
    // Held from before `first`, so a command that returns meanwhile does not kill the rest through `end_if_asked`.
    let _ending = ENDING.lock().unwrap_or_else(PoisonError::into_inner);
    first();
    die(ASKED.load(Ordering::SeqCst))
}

/// Kills what this process started and ends it, as a request to end does.
pub fn end_now() -> ! {
    let _ending = ENDING.lock().unwrap_or_else(PoisonError::into_inner);
    kill_started();
    die(ASKED.load(Ordering::SeqCst))
}

async fn next(requests: &mut [Request]) -> u32 {
    poll_fn(|context| {
        for (number, request) in requests.iter_mut() {
            if let Poll::Ready(Some(())) = request(context) {
                return Poll::Ready(*number);
            }
        }
        Poll::Pending
    })
    .await
}

#[cfg(unix)]
fn requests() -> io::Result<Vec<Request>> {
    use tokio::signal::unix::{SignalKind, signal};
    [SignalKind::terminate(), SignalKind::interrupt()]
        .into_iter()
        .map(|kind| {
            let mut stream = signal(kind)?;
            let request: Request = (
                kind.as_raw_value().unsigned_abs(),
                Box::new(move |context| stream.poll_recv(context)),
            );
            Ok(request)
        })
        .collect()
}

#[cfg(windows)]
fn requests() -> io::Result<Vec<Request>> {
    use tokio::signal::windows;
    macro_rules! watched {
        ($($kind:ident),+) => {
            Ok(vec![$({
                let mut stream = windows::$kind()?;
                (1, Box::new(move |context: &mut Context<'_>| stream.poll_recv(context)) as _)
            }),+])
        };
    }
    watched!(ctrl_c, ctrl_break, ctrl_close, ctrl_logoff, ctrl_shutdown)
}

/// Kills every process below this one that is in its session. What left the session (a run's runner, a host started for
/// `canoa link`) was started to outlive this process.
#[cfg(unix)]
fn kill_started() {
    use rustix::process::{Pid, Signal, getsid, kill_process};
    let Ok(session) = getsid(None) else { return };
    let mut stopped: Vec<Pid> = Vec::new();
    // Each is stopped as it is found, so it starts no more, and the table is read again until it shows no new one.
    for _ in 0..8 {
        let before = stopped.len();
        for pid in crate::usage_splice::below(std::process::id()) {
            let Some(pid) = i32::try_from(pid).ok().and_then(Pid::from_raw) else {
                continue;
            };
            if getsid(Some(pid)).is_ok_and(|of| of == session) && !stopped.contains(&pid) {
                let _ = kill_process(pid, Signal::STOP);
                stopped.push(pid);
            }
        }
        if stopped.len() == before {
            break;
        }
    }
    for pid in stopped {
        let _ = kill_process(pid, Signal::KILL);
    }
}

/// Each process the host starts is in a job object that ends with the host.
#[cfg(windows)]
fn kill_started() {}

#[cfg(unix)]
fn die(signal: u32) -> ! {
    use std::os::unix::process::CommandExt as _;
    // A caught signal cannot be given back its default by a safe call. A program that replaces this one starts with the
    // default and ends by the signal; process 1 is not ended by it, and gives the status a shell would.
    let status = 128_u32.saturating_add(signal);
    let failed = std::process::Command::new("/bin/sh")
        .env_clear()
        .arg("-c")
        .arg(format!("kill -{signal} $$; exit {status}"))
        .exec();
    tracing::debug!("no shell to end by the signal: {failed}");
    std::process::exit(status.cast_signed())
}

#[cfg(windows)]
fn die(_asked: u32) -> ! {
    // STATUS_CONTROL_C_EXIT, the status of a program Ctrl+C ended.
    std::process::exit(0xC000_013A_u32.cast_signed())
}
