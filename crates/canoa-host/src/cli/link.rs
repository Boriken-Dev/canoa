//! `canoa link`: the links of a program on this computer, carried over this process's standard streams. Each way is a run of
//! frames, a little-endian `u32` length and then one frame of cabuya's multiplexer. They go to the host that runs on this home,
//! else to one this process serves for as long as its input stays open. Standard output carries nothing else.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a command names what it uses from std"
)]

use std::io::{Read as _, Write as _};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use canoa::brand::PROGRAM;
use coqui_transport::{Channel, Failure};
use coqui_transport_web::frame;

use super::args::{ConfigArgs, Format, LinkArgs, MethodArg};
use super::{Failed, Front, STATUS_HELD, STATUS_RESTART, commands, home_of, store};
use crate::config::Layers;
use crate::home::{Home, LockError};
use crate::serve::linked::{self, DialError, MAX_FRAME};
use crate::{Config, ServeOptions, Serving};

const POLL: Duration = Duration::from_millis(100);
/// How long a host that holds the home has to take the link: one that is starting binds its pipe late.
const REACH_WAIT: Duration = Duration::from_secs(30);
/// How long a host served here lets the turns that run go on once its input has closed.
const TURN_WAIT: Duration = Duration::from_secs(5 * 60);
/// How long no turn may run before a host served here ends: a prompt just sent has not started its turn yet.
const QUIET: Duration = Duration::from_secs(1);
/// How long a stop may take before the process ends anyway.
const STOP_LIMIT: Duration = Duration::from_secs(30);

pub(super) fn link(args: &LinkArgs, front: &dyn Front) -> Result<(), Failed> {
    let (config, layers) = load(args, front)?;
    let home = home_of(front)?;
    let until = Instant::now() + REACH_WAIT;
    let mut input = None;
    loop {
        let held = match home.lock(front.holder()) {
            Ok(_lock) => {
                front.say(&format!(
                    "{PROGRAM}: no host runs on this home: serving one until standard input closes"
                ));
                return serve_here(
                    &config,
                    layers,
                    &home,
                    front,
                    input.unwrap_or_else(read_input),
                );
            }
            Err(error @ LockError::Held { .. }) => error,
            Err(error) => return Err(Failed::run(error)),
        };
        let dialed = linked::dial(&home, |channel| {
            front.say(&format!("{PROGRAM}: linked to the host that is running"));
            let input = input.take().unwrap_or_else(read_input);
            carry(channel, &input, || channel.close())
        });
        match dialed {
            Ok(Ended::Input) => return Ok(()),
            Ok(Ended::Link) => {
                return Err(Failed::run(
                    "the host this was linked to has ended, and its links with it",
                ));
            }
            Ok(Ended::Frames(why)) => return Err(Failed::run(why)),
            Err(DialError::Failed(why)) => return Err(Failed::run(why)),
            Err(DialError::NotListening) if Instant::now() < until => thread::sleep(POLL),
            Err(DialError::NotListening) => {
                return Err(Failed {
                    status: STATUS_HELD,
                    why: format!("{held}, and it takes no link"),
                });
            }
        }
    }
}

/// canoa.cfg as `serve` reads it. With no file named, one that was never written names nothing.
fn load(args: &LinkArgs, front: &dyn Front) -> Result<(Config, Layers), Failed> {
    let named = args
        .config
        .as_deref()
        .is_some_and(|value| !value.is_empty());
    let args = ConfigArgs {
        config: args.config.clone(),
        format: Format::Text,
    };
    let layers = commands::layers_of(&args, front, named)?;
    let config = if named {
        Config::load_layers(&layers).map_err(Failed::usage)?
    } else {
        commands::load_or_default(&args, front)?
    };
    Ok((config, layers))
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
    /// The other end of the channel went.
    Link,
    /// Standard input held something else.
    Frames(String),
}

/// Carries frames from standard input to `channel` and from it to standard output until either ends. `ending` is run once
/// standard input has closed, and has to end the channel: what it still says is written until then.
fn carry<C: Channel + Sync>(channel: &C, input: &Receiver<Input>, ending: impl FnOnce()) -> Ended {
    let gone = AtomicBool::new(false);
    thread::scope(|scope| {
        scope.spawn(|| {
            let mut output = std::io::stdout().lock();
            // A program that stopped reading is written to no more, and the channel is still read, so the host is not held up.
            let mut deaf = false;
            loop {
                match channel.receive(Some(POLL)) {
                    Ok(Some(message)) if !deaf => {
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
        let ended = loop {
            match input.recv_timeout(POLL) {
                Ok(Input::Frame(body)) => {
                    if !send(channel, &body) {
                        break Ended::Link;
                    }
                }
                Ok(Input::End) | Err(RecvTimeoutError::Disconnected) => break Ended::Input,
                Ok(Input::Bad(why)) => break Ended::Frames(why),
                Err(RecvTimeoutError::Timeout) if gone.load(Ordering::SeqCst) => break Ended::Link,
                Err(RecvTimeoutError::Timeout) => {}
            }
        };
        if matches!(ended, Ended::Link) {
            channel.close();
        } else {
            ending();
        }
        ended
    })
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

/// A host of this process's own, with everything the configuration names, bound to no address: it is reached over these
/// standard streams, and by another `canoa link` over the home's pipe.
fn serve_here(
    config: &Config,
    layers: Layers,
    home: &Home,
    front: &dyn Front,
    input: Receiver<Input>,
) -> Result<(), Failed> {
    let identity = MethodArg { method: None }.identity(home)?;
    let program = front
        .program()
        .map_err(|error| Failed::run(format!("this program cannot find itself: {error}")))?;
    let mut options = ServeOptions::new(program.path)
        .with_program_args(program.args)
        .with_nothing_to_serve(true)
        .with_local_sources(true)
        .with_config_file(layers.own.clone())
        .with_account_layers(layers.clone())
        .with_layers(layers)
        .with_state_dir(home.dir())
        .without_listeners();
    if let Some((programs, providers)) = front.programs() {
        options = options.with_programs(programs, providers);
    }
    let serving = Serving::bind(config, identity, store(home)?, &options).map_err(Failed::run)?;
    serving.start_schedules();
    let local = serving.local();
    let stopper = serving.stopper();
    let restart = serving.restart_flag();
    // These two ends stay open when the host stops, so that each link is told why before they close.
    let (near, far) = crate::local::pair(MAX_FRAME, Arc::new(AtomicBool::new(false)));
    let stdio = thread::Builder::new()
        .name("canoa-link-stdio".to_owned())
        .spawn(move || {
            thread::scope(|scope| {
                scope.spawn(|| {
                    linked::serve(&far, &local);
                    Channel::close(&far);
                });
                let stop = || {
                    stopper.stop();
                    thread::spawn(|| {
                        thread::sleep(STOP_LIMIT);
                        std::process::exit(0);
                    });
                };
                let ended = carry(&near, &input, || {
                    wait_for_turns();
                    stop();
                });
                if matches!(ended, Ended::Link) {
                    stop();
                }
                ended
            })
        })
        .map_err(Failed::run)?;
    serving.run();
    let ended = stdio
        .join()
        .map_err(|_| Failed::run("the links ended without saying why"))?;
    if restart.load(Ordering::SeqCst) {
        return Err(Failed {
            status: STATUS_RESTART,
            why: "a paired key asked this host to restart".to_owned(),
        });
    }
    match ended {
        Ended::Input => Ok(()),
        Ended::Link => Err(Failed::run("the links were lost")),
        Ended::Frames(why) => Err(Failed::run(why)),
    }
}

/// Waits for the turns that run to end, for [`TURN_WAIT`] at most.
fn wait_for_turns() {
    let turns = || crate::activity::ledger().turns();
    let until = Instant::now() + TURN_WAIT;
    let mut quiet_since = Instant::now();
    let mut said = false;
    while quiet_since.elapsed() < QUIET && Instant::now() < until {
        let running = turns();
        if running > 0 {
            quiet_since = Instant::now();
            if !said {
                said = true;
                // On a thread of its own: a parent that is gone can leave standard error a pipe that takes nothing.
                thread::spawn(move || {
                    eprintln!(
                        "{PROGRAM}: standard input closed with a turn running: the host ends when it does"
                    );
                });
            }
        }
        thread::sleep(POLL);
    }
}
