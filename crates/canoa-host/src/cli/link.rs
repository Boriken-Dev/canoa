//! `canoa link`: the links of a program on this computer, carried over this process's standard streams. Each way is a run of
//! frames, a little-endian `u32` length and then one frame of cabuya's multiplexer. They go to the host that runs on this home;
//! when none does, this command starts one as a process of its own, which other programs reach as they reach any host and which
//! ends once it has gone unused. Standard output carries nothing else.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a command names what it uses from std"
)]

use std::fs;
use std::io::{Read as _, Write as _};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use canoa::brand::PROGRAM;
use coqui_transport::{Channel, Failure};
use coqui_transport_web::frame;

use super::args::{ConfigArgs, Format, LinkArgs};
use super::run::absolute_config;
use super::{Failed, Front, STATUS_HELD, commands, home_of};
use crate::home::{Home, LockError};
use crate::run::detach;
use crate::serve::linked::{self, DialError, MAX_FRAME};
use crate::{Config, agent_mark};

const POLL: Duration = Duration::from_millis(100);
/// How long a host that holds the home has to take the link, beside the time it may wait for its daemons before it serves.
const REACH_WAIT: Duration = Duration::from_secs(30);
/// What a host this command started says, in the home.
const LOG: &str = "link-host.log";
/// How often a link whose host ended before anything was sent is made to another.
const LINKS_AGAIN: u32 = 3;
/// The size past which that file is started again.
const LOG_LIMIT: u64 = 4 * 1024 * 1024;

pub(super) fn link(args: &LinkArgs, front: &dyn Front) -> Result<(), Failed> {
    // Before a host is dialled or started: an agent's program gets neither.
    if agent_mark::carried() {
        return Err(Failed::run(format!(
            "`{PROGRAM} link` does not link a program an agent started: what an agent starts does not answer for the person. \
             {} is set here: in a shell of your own this means an agent started it, or what it runs in, so open a terminal of \
             your own",
            agent_mark::NAME
        )));
    }
    let config = load(args, front)?;
    let home = home_of(front)?;
    let mut asked = Instant::now();
    let mut started: Option<Child> = None;
    let input = read_input();
    // A frame a host that had ended did not take, for the next one.
    let mut unsent: Option<Vec<u8>> = None;
    let mut again = 0;
    loop {
        let dialed = linked::dial(&home, |channel| {
            front.say(&format!("{PROGRAM}: linked to the host that is running"));
            carry(channel, &input, &mut unsent, || channel.close())
        });
        // Why the host that listens could not be linked to: one that is stopping, until another can start.
        let unproven = match dialed {
            Ok(Ended::Input) => return Ok(()),
            // A host may end just as it is linked to, one that ends for being unused among them. With nothing said either way
            // the program has lost nothing, so another is reached.
            Ok(Ended::Link { quiet: true }) if again < LINKS_AGAIN => {
                again += 1;
                front.say(&format!(
                    "{PROGRAM}: that host ended before anything was sent to it: linking again"
                ));
                started = None;
                asked = Instant::now();
                thread::sleep(POLL);
                continue;
            }
            Ok(Ended::Link { .. }) => {
                return Err(Failed::run(
                    "the host this was linked to has ended, and its links with it",
                ));
            }
            Ok(Ended::Frames(why)) => return Err(Failed::run(why)),
            Err(DialError::Refused(why)) => return Err(Failed::run(why)),
            Err(DialError::Failed(why)) => Some(why),
            Err(DialError::NotListening) => None,
        };
        let held = home.probe();
        if let Some(child) = &mut started {
            match child.try_wait().map_err(Failed::run)? {
                // Another host took the home first: that one is linked to.
                Some(status) if status.code() == Some(i32::from(STATUS_HELD)) => started = None,
                Some(status) => return Err(ended(&home, status.code())),
                None => {}
            }
        } else {
            match &held {
                Ok(()) => started = Some(start_host(args, &config, &home, front)?),
                Err(LockError::Held { .. }) => {}
                Err(error) => return Err(Failed::run(error)),
            }
        }
        // A host that listens or was just started may first wait for its daemons.
        let daemons = if unproven.is_some() || started.is_some() {
            Duration::from_secs(config.daemon_wait_seconds)
        } else {
            Duration::ZERO
        };
        if asked.elapsed() >= REACH_WAIT.saturating_add(daemons) {
            return Err(match (unproven, held) {
                (Some(why), _) => Failed::run(why),
                (None, Err(held)) if started.is_none() => Failed {
                    status: STATUS_HELD,
                    why: format!("{held}, and it takes no link"),
                },
                _ => Failed::run(format!(
                    "the host this started takes no link yet; it says why in {}",
                    home.dir().join(LOG).display()
                )),
            });
        }
        thread::sleep(POLL);
    }
}

/// canoa.cfg as `serve` reads it, so that a file that cannot be read is said here. With no file named, one that was never
/// written names nothing.
fn load(args: &LinkArgs, front: &dyn Front) -> Result<Config, Failed> {
    let named = named_config(args).is_some();
    let args = ConfigArgs {
        config: args.config.clone(),
        format: Format::Text,
    };
    if named {
        let layers = commands::layers_of(&args, front, true)?;
        Config::load_layers(&layers).map_err(Failed::usage)
    } else {
        commands::load_or_default(&args, front)
    }
}

/// The `--config` or `CANOA_CONFIG` value, when one names a file.
fn named_config(args: &LinkArgs) -> Option<&str> {
    args.config.as_deref().filter(|value| !value.is_empty())
}

/// Starts `canoa serve` on `home` as a process of its own, which outlives this command and its terminal and shows nothing.
fn start_host(
    args: &LinkArgs,
    config: &Config,
    home: &Home,
    front: &dyn Front,
) -> Result<Child, Failed> {
    let program = front
        .program()
        .map_err(|error| Failed::run(format!("this program cannot find itself: {error}")))?;
    crate::control::private_dir(home.dir()).map_err(Failed::run)?;
    let dir: PathBuf = std::path::absolute(home.dir()).map_err(Failed::run)?;
    let path = dir.join(LOG);
    crate::control::owned_file(&path).map_err(Failed::run)?;
    if fs::metadata(&path).is_ok_and(|log| log.len() > LOG_LIMIT) {
        fs::File::create(&path).map_err(Failed::run)?;
    }
    let log = fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .map_err(Failed::run)?;
    let mut command = Command::new(&program.path);
    command
        .args(&program.args)
        .args(["serve", "--for-link", "--allow-empty", "--local-sources"]);
    if let Some(value) = named_config(args) {
        command.arg("--config").arg(absolute_config(value));
    }
    command
        .env_remove(canoa::brand::CONFIG)
        // A host started from a run's agent's shell hands its task's bearer to nothing it starts.
        .env_remove(canoa::brand::TASK_URL)
        .env_remove(canoa::brand::TASK_TOKEN)
        // The host is nobody's agent and no run's.
        .env_remove(agent_mark::NAME)
        .env_remove(canoa::brand::RUN_DEPTH)
        .env(agentic_peer::home::HOME_ENV, &dir)
        // It keeps no folder of the caller's in use.
        .current_dir(&dir)
        .stdin(Stdio::null())
        .stdout(log.try_clone().map_err(Failed::run)?)
        .stderr(log);
    detach::detach(&mut command, true);
    detach::keep_streams();
    let (spawned, inside) = match command.spawn() {
        Err(error) if detach::refused_by_job(&error) => {
            detach::detach(&mut command, false);
            (command.spawn(), true)
        }
        spawned => (spawned, false),
    };
    let child =
        spawned.map_err(|error| Failed::run(format!("no host could be started: {error}")))?;
    let lasting = match config.link_idle_seconds {
        0 => "until it is stopped".to_owned(),
        seconds => format!("until nothing has used it for {seconds} s"),
    };
    front.say(&format!(
        "{PROGRAM}: no host runs on this home: started one (process {}), which runs {lasting} and writes to {}",
        child.id(),
        path.display()
    ));
    if inside {
        front.say(&format!(
            "{PROGRAM}: the job this command runs in keeps that host inside it, so it ends when the job does"
        ));
    }
    Ok(child)
}

/// The host this command started ended before it was linked to: its status, with the last thing it wrote.
fn ended(home: &Home, status: Option<i32>) -> Failed {
    let path = home.dir().join(LOG);
    let log = fs::read(&path).unwrap_or_default();
    let tail = String::from_utf8_lossy(&log[log.len().saturating_sub(4096)..]).into_owned();
    let last = tail
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("it said nothing");
    Failed {
        status: status.and_then(|code| u8::try_from(code).ok()).unwrap_or(1),
        why: format!(
            "the host this started ended: {last} (all it said is in {})",
            path.display()
        ),
    }
}

/// What standard input gave: a frame, its end, or bytes that are no frame.
enum Input {
    Frame(Vec<u8>),
    End,
    Bad(String),
}

/// Reads standard input on a thread of its own, which nothing can wake: the process ends with it still reading.
fn read_input() -> Receiver<Input> {
    let (send, receive) = mpsc::sync_channel(16);
    thread::spawn(move || {
        let mut input = std::io::stdin().lock();
        let mut frames = frame::Decoder::new(MAX_FRAME);
        let mut buffer = vec![0; MAX_FRAME];
        let last = 'read: loop {
            let read = match input.read(&mut buffer) {
                Ok(0) | Err(_) => break Input::End,
                Ok(read) => read,
            };
            frames.push(&buffer[..read]);
            loop {
                match frames.next_frame() {
                    Ok(Some(body)) => {
                        if send.send(Input::Frame(body)).is_err() {
                            return;
                        }
                    }
                    Ok(None) => break,
                    Err(error) => {
                        break 'read Input::Bad(format!(
                            "standard input holds no frame of a link: {error}"
                        ));
                    }
                }
            }
        };
        let _ = send.send(last);
    });
    receive
}

/// Why the frames stopped being carried.
enum Ended {
    /// Standard input closed.
    Input,
    /// The other end of the channel went; `quiet` when nothing had been carried either way.
    Link { quiet: bool },
    /// Standard input held something else.
    Frames(String),
}

impl Ended {
    /// This end, where the host `said` something: a link it spoke on is not a quiet one.
    fn after(self, said: bool) -> Self {
        match self {
            Self::Link { quiet } => Self::Link {
                quiet: quiet && !said,
            },
            other => other,
        }
    }
}

/// Carries frames from standard input to `channel` and from it to standard output until either ends, `unsent` first. A frame
/// the channel did not take, with none taken before it, is left in `unsent`. `ending` is run once standard input has closed,
/// and has to end the channel: what it still says is written until then.
fn carry<C: Channel + Sync>(
    channel: &C,
    input: &Receiver<Input>,
    unsent: &mut Option<Vec<u8>>,
    ending: impl FnOnce(),
) -> Ended {
    let gone = AtomicBool::new(false);
    let said = AtomicBool::new(false);
    thread::scope(|scope| {
        scope.spawn(|| {
            let mut output = std::io::stdout().lock();
            // A program that stopped reading is written to no more, and the channel is still read, so the host is not held up.
            let mut deaf = false;
            loop {
                match channel.receive(Some(POLL)) {
                    Ok(Some(message)) if !deaf => {
                        said.store(true, Ordering::SeqCst);
                        deaf = frame::encode(&message, MAX_FRAME).map_or(true, |bytes| {
                            output
                                .write_all(&bytes)
                                .and_then(|()| output.flush())
                                .is_err()
                        });
                    }
                    Ok(Some(_)) | Err(Failure::Timeout) => {}
                    Ok(None) | Err(_) => break,
                }
            }
            gone.store(true, Ordering::SeqCst);
        });
        let mut sent = false;
        let ended = loop {
            let next = match unsent.take() {
                Some(body) => Ok(Input::Frame(body)),
                None => input.recv_timeout(POLL),
            };
            match next {
                Ok(Input::Frame(body)) => {
                    if !send(channel, &body) {
                        if !sent {
                            *unsent = Some(body);
                        }
                        break Ended::Link { quiet: !sent };
                    }
                    sent = true;
                }
                Ok(Input::End) | Err(RecvTimeoutError::Disconnected) => break Ended::Input,
                Ok(Input::Bad(why)) => break Ended::Frames(why),
                Err(RecvTimeoutError::Timeout) if gone.load(Ordering::SeqCst) => {
                    break Ended::Link { quiet: !sent };
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
        };
        if matches!(ended, Ended::Link { .. }) {
            channel.close();
        } else {
            ending();
        }
        ended
    })
    // What the host said is known once the thread that writes it has ended.
    .after(said.load(Ordering::SeqCst))
}

/// Sends one frame, waiting while the channel is full; `false` once it takes no more.
fn send<C: Channel>(channel: &C, frame: &[u8]) -> bool {
    loop {
        match channel.send(frame) {
            Ok(()) => return true,
            Err(Failure::NoProgress) => thread::sleep(Duration::from_millis(5)),
            Err(_) => return false,
        }
    }
}
