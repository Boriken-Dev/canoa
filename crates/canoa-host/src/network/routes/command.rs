//! The `command` route: a program of the person's that listens as a proxy, started when the route opens and stopped when it ends,
//! and with the host or the command that runs none, since a lease the process's routes hold is never dropped by itself.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "sockets and threads are std's"
)]

use std::cell::RefCell;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

use canoa::network_route::{
    Checked, LeaseStatus, NetworkRoute, OpenRequest, Reach, RouteInfo, RouteLease, Sharing,
};
use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_api::guatiao::{FromValue, Provider, Schema, ToValue};
use guatiao_intake::Form;

use super::shared::Lease;

/// How long the program has to start listening when the settings say nothing.
const LISTEN_SECONDS: u64 = 10;

/// What the `command` route is set with.
#[derive(ToValue, FromValue, Schema, Form, Debug, Clone, Default)]
#[map(deny_unknown_fields)]
#[form(section(id = "program", label = "Program"))]
pub struct CommandSettings {
    /// The program and its arguments, one per line; `{listen}` stands for the `host:port` it must listen on, which is on loopback.
    #[map(default)]
    #[schema(section = "program", title = "Command")]
    #[form(placeholder = "my-proxy --listen {listen}")]
    pub command: Vec<String>,
    /// The hosts that go direct, in `NO_PROXY` form.
    #[schema(section = "program", title = "Hosts that go direct")]
    pub no_proxy: Option<Vec<String>>,
    /// Whether sessions whose settings are equal share one running program (default: each session has its own).
    #[schema(section = "program", title = "Share one program between sessions")]
    pub shared: Option<bool>,
    /// How many seconds the program has to start listening (default 10).
    #[schema(advanced, section = "program", title = "Start within")]
    pub start_seconds: Option<u64>,
}

/// A program that is the proxy.
#[derive(Provider)]
#[provider(NetworkRoute, id = "command", config = CommandSettings, form = CommandSettings)]
pub struct CommandRoute {
    settings: CommandSettings,
}

impl From<CommandSettings> for CommandRoute {
    fn from(settings: CommandSettings) -> Self {
        Self { settings }
    }
}

/// A started program, ended when the lease ends or the host stops, whichever is first.
struct Running(Mutex<Option<Started>>);

struct Started {
    child: crate::spawn::Child,
    /// Ends the program, and what it started, also when the host is killed.
    #[cfg(windows)]
    _job: Option<win32job::Job>,
}

impl Running {
    fn start(command: &mut crate::spawn::Command) -> std::io::Result<Self> {
        #[cfg_attr(not(windows), expect(unused_mut, reason = "Windows' job takes it"))]
        let mut child = command.spawn()?;
        #[cfg(windows)]
        let job = crate::spawn::job::contain(&mut child).unwrap_or_else(|error| {
            tracing::warn!("a route's program is not ended should the host be killed: {error}");
            None
        });
        Ok(Self(Mutex::new(Some(Started {
            child,
            #[cfg(windows)]
            _job: job,
        }))))
    }

    /// Ends the program and its group, if they were not already.
    fn end(&self) {
        let started = self.0.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(mut started) = started {
            started.child.end_group();
            let _ = started.child.kill();
            let _ = started.child.wait();
        }
    }

    fn ended(&self) -> bool {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_none()
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.end();
    }
}

/// The lease's hold on its program.
struct Holding(Arc<Running>);

impl Drop for Holding {
    fn drop(&mut self) {
        self.0.end();
    }
}

/// The programs the routes of one host, or of the commands that run none, have started.
#[derive(Debug, Default)]
pub(super) struct Programs(Mutex<Kept>);

#[derive(Default)]
struct Kept {
    /// The host stopped, or the commands returned: no more are started.
    ended: bool,
    running: Vec<Weak<Running>>,
}

impl core::fmt::Debug for Kept {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Kept")
            .field("ended", &self.ended)
            .field("running", &self.running.len())
            .finish()
    }
}

std::thread_local! {
    /// The programs of the host whose route this thread opens.
    static OPENING: RefCell<Option<Arc<Programs>>> = const { RefCell::new(None) };
}

impl Programs {
    /// Has what this thread opens from now on start its programs among these.
    pub(super) fn keep_what_this_thread_starts(self: &Arc<Self>) {
        OPENING.with(|opening| *opening.borrow_mut() = Some(Arc::clone(self)));
    }

    /// Whether [`Programs::end`] was called.
    pub(super) fn ended(&self) -> bool {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).ended
    }

    /// Ends every program of these, one still waited for among them, and starts no more.
    pub(super) fn end(&self) {
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        kept.ended = true;
        for running in kept.running.drain(..).filter_map(|each| each.upgrade()) {
            running.end();
        }
    }

    /// The program `command` starts, kept here; `None` once these were ended. The lock is held across the start, so
    /// [`Programs::end`] misses none.
    fn start(&self, command: &mut crate::spawn::Command) -> std::io::Result<Option<Arc<Running>>> {
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if kept.ended {
            return Ok(None);
        }
        let running = Arc::new(Running::start(command)?);
        kept.running.retain(|each| each.strong_count() > 0);
        kept.running.push(Arc::downgrade(&running));
        Ok(Some(running))
    }
}

impl CommandRoute {
    fn problems(&self) -> Vec<String> {
        match self.settings.command.first() {
            Some(program) if !program.trim().is_empty() => Vec::new(),
            _ => vec!["command names no program".to_owned()],
        }
    }
}

impl NetworkRoute for CommandRoute {
    fn describe(&self) -> Result<RouteInfo, ProviderError> {
        let mut info = RouteInfo::new("Program");
        info.description = Some(
            "A program of yours that listens as a proxy: it is started when the route is used and stopped after."
                .to_owned(),
        );
        info.sharing = if self.settings.shared == Some(true) {
            Sharing::Shared
        } else {
            Sharing::PerSession
        };
        Ok(info)
    }

    fn check(&self, _request: OpenRequest) -> Result<Checked, ProviderError> {
        Ok(Checked::of(self.problems()))
    }

    fn open(&self, _request: OpenRequest) -> Result<Object<dyn RouteLease>, ProviderError> {
        if let Some(problem) = self.problems().first() {
            return Err(canoa::status::bad_value(problem));
        }
        let port = TcpListener::bind("127.0.0.1:0")
            .and_then(|probe| probe.local_addr())
            .map_err(|error| canoa::status::internal(format!("no port to listen on: {error}")))?
            .port();
        let listen = format!("127.0.0.1:{port}");
        let words: Vec<String> = self
            .settings
            .command
            .iter()
            .map(|word| word.replace("{listen}", &listen))
            .collect();
        let Some((program, args)) = words.split_first() else {
            return Err(canoa::status::bad_value("command names no program"));
        };
        let mut command = crate::spawn::Command::new(program);
        command
            .args(args)
            .stdin(crate::spawn::Stdio::Null)
            .stdout(crate::spawn::Stdio::Null)
            .stderr(crate::spawn::Stdio::Null)
            .own_group();
        let stopped = || canoa::status::internal(format!("{program} was ended before it listened"));
        let started_as = match OPENING.with(|opening| opening.borrow().clone()) {
            Some(programs) => programs.start(&mut command),
            None => Running::start(&mut command).map(|running| Some(Arc::new(running))),
        };
        let running = Holding(
            started_as
                .map_err(|error| {
                    canoa::status::internal(format!("{program} could not start: {error}"))
                })?
                .ok_or_else(stopped)?,
        );
        let target: SocketAddr = listen
            .parse()
            .map_err(|_| canoa::status::internal("no address to listen on"))?;
        let wait = self.settings.start_seconds.unwrap_or(LISTEN_SECONDS);
        let started = Instant::now();
        while TcpStream::connect_timeout(&target, Duration::from_millis(200)).is_err() {
            if running.0.ended() {
                return Err(stopped());
            }
            if started.elapsed() > Duration::from_secs(wait) {
                return Err(canoa::status::internal(format!(
                    "{program} did not listen on {listen} within {wait} seconds"
                )));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let url = format!("http://{listen}");
        let no_proxy = self.settings.no_proxy.clone();
        let mut status = LeaseStatus::new(format!("through {program}, listening on {listen}"));
        status.address = Some(listen);
        Ok(Lease::new(
            move || {
                let mut reach = Reach::proxy(url.clone());
                reach.no_proxy.clone_from(&no_proxy);
                reach
            },
            status,
            running,
        )
        .into_object())
    }
}
