//! Starting processes. Every process this host starts for itself (an agent, a provider, a tool, `git`) is started through
//! [`Command`], which does what std's does, with one addition for Unix: an application that runs the host inside its own process
//! can [`install`] a process of the host's own that starts them instead.
//!
//! Why: a program such as a Flutter application collects every child of its process that ends, so that the host's own wait on
//! one fails with "no child processes" and its status is lost, and a signal sent to a process id already collected may reach a
//! stranger. The starter is a process whose children are nobody else's. It keeps each child uncollected until the host collects
//! it, and ends a process group only while its leader is uncollected, so the group's id is still the child's.
//!
//! On Windows nothing is installed and every process is started as std starts it, as before.

use alloc::vec::Vec;
use std::ffi::{OsStr, OsString};
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::process::{ChildStderr, ChildStdin, ChildStdout, ExitStatus, Output};
use std::thread;

#[cfg(unix)]
use coqui_acp_bridge::agent::Process;
use coqui_acp_bridge::agent::{Local, Spawned, Spawner};

use crate::cli::Program;

#[cfg(unix)]
mod apart;
#[cfg(unix)]
mod harness;
#[cfg(windows)]
pub(crate) mod job;
#[cfg(unix)]
pub(crate) mod pty;

#[cfg(all(unix, test))]
pub(crate) use apart::SUBCOMMAND as SPAWNER_COMMAND;
#[cfg(unix)]
pub use apart::serve;

/// How a copy of this program that outlives its starter is created on Windows: in a process group of its own, on a console of its
/// own that has no window (`CREATE_NO_WINDOW`), so what ends the starter's console does not reach it. Never `DETACHED_PROCESS`: a
/// process with no console has Windows open a window for each console program it starts, while these share the one that has none.
#[cfg(windows)]
pub(crate) const BACKGROUND: u32 = 0x0800_0000 | 0x0000_0200;

/// Where one of a process's standard streams goes.
#[derive(Debug, Default)]
pub enum Stdio {
    /// This process's own.
    #[default]
    Inherit,
    /// Nowhere: input that is at its end, output that is dropped.
    Null,
    /// A pipe to this process: [`Child::stdin`], [`Child::stdout`] or [`Child::stderr`] holds its end.
    Piped,
    /// The write end of a pipe the caller holds the other end of, for output: what a standard output and a standard error that
    /// are to be one stream are both given.
    Pipe(std::io::PipeWriter),
}

/// A process to start: std's `Command` with what this host uses of it. Nothing is inherited that a method has not asked for
/// beyond this process's environment and directory.
pub struct Command {
    program: OsString,
    args: Vec<OsString>,
    /// In the order given: a value set, or `None` for a variable removed.
    env: Vec<(OsString, Option<OsString>)>,
    /// Whether it starts with no environment but what `env` sets.
    clear_env: bool,
    dir: Option<PathBuf>,
    stdin: Stdio,
    stdout: Stdio,
    stderr: Stdio,
    own_group: bool,
    /// Whether the host runs it for itself, so that it is no use of the host.
    own: bool,
    /// Whether it is started for the person, so that what it starts is theirs.
    persons: bool,
    /// The URLs the program will use, when the caller knows them: a PAC script is asked about these for its proxy variables.
    reaches: Option<Vec<String>>,
    /// The network whose proxy it is given; the process's when `None`.
    network: Option<alloc::sync::Arc<batey_net::network::Network>>,
    #[cfg(windows)]
    flags: u32,
}

/// The variables that name a proxy, in lower case; programs read them in either.
pub(crate) const PROXY_NAMES: [&str; 3] = ["http_proxy", "https_proxy", "all_proxy"];

impl Command {
    /// `program`, found as the operating system finds a command.
    pub fn new(program: impl AsRef<OsStr>) -> Self {
        Self {
            program: program.as_ref().to_owned(),
            args: Vec::new(),
            env: Vec::new(),
            clear_env: false,
            dir: None,
            stdin: Stdio::Inherit,
            stdout: Stdio::Inherit,
            stderr: Stdio::Inherit,
            own_group: false,
            own: false,
            persons: false,
            reaches: None,
            network: None,
            #[cfg(windows)]
            flags: 0,
        }
    }

    /// Adds an argument.
    pub fn arg(&mut self, arg: impl AsRef<OsStr>) -> &mut Self {
        self.args.push(arg.as_ref().to_owned());
        self
    }

    /// Adds arguments.
    pub fn args<I, S>(&mut self, args: I) -> &mut Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        self.args
            .extend(args.into_iter().map(|arg| arg.as_ref().to_owned()));
        self
    }

    /// Sets a variable of its environment.
    pub fn env(&mut self, key: impl AsRef<OsStr>, value: impl AsRef<OsStr>) -> &mut Self {
        self.env
            .push((key.as_ref().to_owned(), Some(value.as_ref().to_owned())));
        self
    }

    /// Sets variables of its environment.
    pub fn envs<I, K, V>(&mut self, vars: I) -> &mut Self
    where
        I: IntoIterator<Item = (K, V)>,
        K: AsRef<OsStr>,
        V: AsRef<OsStr>,
    {
        for (key, value) in vars {
            self.env(key, value);
        }
        self
    }

    /// Starts it with no environment but what [`Command::env`] and [`Command::envs`] set.
    pub fn env_clear(&mut self) -> &mut Self {
        self.clear_env = true;
        self.env.clear();
        self
    }

    /// Removes a variable from its environment.
    pub fn env_remove(&mut self, key: impl AsRef<OsStr>) -> &mut Self {
        self.env.push((key.as_ref().to_owned(), None));
        self
    }

    /// Sets its working directory; this process's when not set.
    pub fn current_dir(&mut self, dir: impl AsRef<Path>) -> &mut Self {
        self.dir = Some(dir.as_ref().to_owned());
        self
    }

    /// Where its standard input comes from; this process's by default.
    pub fn stdin(&mut self, how: Stdio) -> &mut Self {
        self.stdin = how;
        self
    }

    /// Where its standard output goes; this process's by default.
    pub fn stdout(&mut self, how: Stdio) -> &mut Self {
        self.stdout = how;
        self
    }

    /// Where its standard error goes; this process's by default.
    pub fn stderr(&mut self, how: Stdio) -> &mut Self {
        self.stderr = how;
        self
    }

    /// On Unix, starts it as the leader of a process group of its own, so that [`Child::end_group`] reaches what it starts.
    /// Nothing on Windows, where a job object does that.
    pub fn own_group(&mut self) -> &mut Self {
        self.own_group = true;
        self
    }

    /// Says the host runs this program for itself, as it does a daemon: it keeps the host busy and is no use of it.
    pub(crate) const fn of_the_host(&mut self) -> &mut Self {
        self.own = true;
        self
    }

    /// Says the program is started for the person (an editor, the file manager): what it starts is theirs, so it does not carry
    /// the mark of an agent's.
    pub(crate) const fn for_the_person(&mut self) -> &mut Self {
        self.persons = true;
        self
    }

    /// Names the URLs the program will use. A program started with no proxy variable of its own is given the system's proxy for these
    /// (a PAC script is asked about each) instead of for the host's own list of what programs reach.
    pub fn reaches(&mut self, urls: impl IntoIterator<Item = impl Into<String>>) -> &mut Self {
        self.reaches = Some(urls.into_iter().map(Into::into).collect());
        self
    }

    /// Gives it the proxy of `network` instead of the process's, when it has none of its own.
    pub fn network(&mut self, network: alloc::sync::Arc<batey_net::network::Network>) -> &mut Self {
        self.network = Some(network);
        self
    }

    /// The process creation flags of a Windows process.
    #[cfg(windows)]
    pub fn creation_flags(&mut self, flags: u32) -> &mut Self {
        self.flags = flags;
        self
    }

    /// Starts the process.
    ///
    /// # Errors
    ///
    /// The operating system could not start it, or the host's own process starter could not.
    pub fn spawn(&mut self) -> io::Result<Child> {
        self.put_contributions();
        self.put_runtimes_on_path(&crate::sources::program_dirs());
        self.put_proxy_variables();
        self.put_mark();
        #[cfg(unix)]
        if let Some(link) = apart::link()? {
            return link.spawn(self).map(|child| self.held(child));
        }
        self.spawn_own().map(|child| self.held(child))
    }

    /// The last word on the mark of an agent's: on everything the host starts but what it starts for the person.
    fn put_mark(&mut self) {
        if self.persons {
            self.env_remove(crate::agent_mark::NAME);
        } else {
            self.env(crate::agent_mark::NAME, crate::agent_mark::VALUE);
        }
    }

    /// `child`, just started by this command, holding the host up as this command says.
    fn held(&self, child: Child) -> Child {
        let mut child = child.holding(self.own);
        if self.persons {
            child.for_the_person();
        }
        child
    }

    /// Runs the process to its end and collects its output. Standard output and error are piped unless set otherwise, and
    /// standard input is [`Stdio::Null`] unless set otherwise, as std's.
    ///
    /// # Errors
    ///
    /// As [`Command::spawn`], or a stream could not be read.
    pub fn output(&mut self) -> io::Result<Output> {
        if matches!(self.stdin, Stdio::Inherit) {
            self.stdin = Stdio::Null;
        }
        if matches!(self.stdout, Stdio::Inherit) {
            self.stdout = Stdio::Piped;
        }
        if matches!(self.stderr, Stdio::Inherit) {
            self.stderr = Stdio::Piped;
        }
        let mut child = self.spawn()?;
        drop(child.stdin.take());
        let err = child.stderr.take().map(|mut err| {
            thread::spawn(move || {
                let mut bytes = Vec::new();
                let _ = err.read_to_end(&mut bytes);
                bytes
            })
        });
        let mut stdout = Vec::new();
        if let Some(mut out) = child.stdout.take() {
            out.read_to_end(&mut stdout)?;
        }
        let stderr = err.map_or_else(Vec::new, |reader| reader.join().unwrap_or_default());
        Ok(Output {
            status: child.wait()?,
            stdout,
            stderr,
        })
    }

    /// Gives the process the variables the loaded extensions contribute, then the person's `[host.env]`, below everything the caller
    /// set: a variable the caller named is the caller's, whatever an extension says. A process started with no environment of the
    /// host's (`env_clear`) gets none of it.
    fn put_contributions(&mut self) {
        self.put_contributions_from(
            &crate::contributions::current(),
            &crate::contributions::host_env(),
        );
    }

    fn put_contributions_from(
        &mut self,
        collected: &crate::contributions::Collected,
        host_env: &indexmap::IndexMap<String, crate::config::HostEnv>,
    ) {
        if self.clear_env {
            return;
        }
        let mut groups = collected.env_groups();
        let own = crate::contributions::host_env_ops(host_env);
        if !own.is_empty() {
            groups.push(("host.env".to_owned(), own));
        }
        if groups.is_empty() {
            return;
        }
        let applied = canoa::contribution::apply_env(
            &groups,
            canoa::contribution::Surface::Program,
            cfg!(windows),
            &|name| std::env::var(name).ok(),
        );
        // What each extension left is the whole variable as the ones before it left it, so the last word on a name is the value.
        let mut last: Vec<(String, Option<String>)> = Vec::new();
        for each in applied {
            match last
                .iter_mut()
                .find(|(name, _)| same_name(name, &each.name))
            {
                Some(held) => *held = (each.name, each.value),
                None => last.push((each.name, each.value)),
            }
        }
        let first: Vec<(OsString, Option<OsString>)> = last
            .into_iter()
            .filter(|(name, _)| {
                !self
                    .env
                    .iter()
                    .any(|(key, _)| same_name(&key.to_string_lossy(), name))
            })
            .filter_map(|(name, value)| match value {
                None => Some((OsString::from(name), None)),
                // A secret in a value is read now, from the host's store.
                Some(text) => crate::contributions::start_value("the host", &name, &text)
                    .map(|text| (OsString::from(name), Some(OsString::from(text)))),
            })
            .collect();
        self.env.splice(0..0, first);
    }

    /// Adds the folders of the runtimes the Store installed (`dirs`) to the end of the `PATH` the process starts with, so a
    /// program of the person's own (their Node, their Python) is found first and a runtime is found only where they have none.
    /// A process started with no `PATH` is left without one.
    fn put_runtimes_on_path(&mut self, dirs: &[PathBuf]) {
        if dirs.is_empty() {
            return;
        }
        let named = |key: &OsStr| key.eq_ignore_ascii_case("PATH");
        let set = self
            .env
            .iter()
            .rev()
            .find(|(key, _)| named(key))
            .map(|(key, value)| (key.clone(), value.clone()));
        let (key, current) = match set {
            Some((key, Some(value))) => (key, value),
            Some((_, None)) => return,
            None if self.clear_env => return,
            None => match std::env::var_os("PATH") {
                Some(value) => (OsString::from("PATH"), value),
                None => return,
            },
        };
        let have: Vec<PathBuf> = std::env::split_paths(&current).collect();
        let joined = std::env::join_paths(
            have.iter()
                .cloned()
                .chain(dirs.iter().filter(|dir| !have.contains(dir)).cloned()),
        );
        if let Ok(joined) = joined {
            self.env.push((key, Some(joined)));
        }
    }

    /// The other spellings of the variable `name` (lower case and upper case) that the process would start with set to nothing:
    /// where names are case-sensitive, a program that reads the lower-case one first takes it for "no proxy", and so would go
    /// direct whatever the host puts in the other. `inherited` reads this process's own environment. None on Windows, where the
    /// two spellings are one variable.
    fn empty_spellings(
        &self,
        name: &str,
        inherited: &dyn Fn(&str) -> Option<OsString>,
    ) -> Vec<OsString> {
        if cfg!(windows) {
            return Vec::new();
        }
        [name.to_ascii_lowercase(), name.to_ascii_uppercase()]
            .into_iter()
            .filter(|other| other != name)
            .filter(|other| {
                match self
                    .env
                    .iter()
                    .rev()
                    .find(|(key, _)| key.to_str() == Some(other.as_str()))
                {
                    Some((_, value)) => value.as_ref().is_some_and(|value| value.is_empty()),
                    None => {
                        !self.clear_env && inherited(other).is_some_and(|value| value.is_empty())
                    }
                }
            })
            .map(OsString::from)
            .collect()
    }

    /// Gives the process the system's proxy as `HTTP_PROXY`, `HTTPS_PROXY` and `NO_PROXY` when the environment it starts with names no
    /// proxy and does not say `NO_PROXY=*`: the person's own variables, or a caller's, are never replaced, and a name already set is
    /// left as it is. A variable
    /// the person left empty is no proxy: it does not stop the host's, and where names are case-sensitive it is removed from the
    /// process rather than left to be read ahead of the host's.
    fn put_proxy_variables(&mut self) {
        if self.proxy_is_said() {
            return;
        }
        let network = self.network.clone().unwrap_or_else(canoa::network::current);
        let variables = match &self.reaches {
            Some(urls) => crate::network::variables_for(&network, urls),
            None => crate::network::program_variables(&network),
        };
        self.put_missing(variables);
    }

    /// The last entry of its environment for the variable `name`, in any spelling.
    fn given(&self, name: &str) -> Option<&Option<OsString>> {
        self.env
            .iter()
            .rev()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value)
    }

    /// Whether it starts with the variable `name`, not empty.
    fn starts_with(&self, name: &str) -> bool {
        match self.given(name) {
            Some(value) => value.as_ref().is_some_and(|value| !value.is_empty()),
            None => {
                !self.clear_env
                    && [name.to_ascii_lowercase(), name.to_ascii_uppercase()]
                        .iter()
                        .any(|spelling| {
                            std::env::var_os(spelling).is_some_and(|value| !value.is_empty())
                        })
            }
        }
    }

    /// Whether the environment it starts with already says its proxy: it names one, or it was given `NO_PROXY=*`, no proxy for
    /// anything, which adding the system's would contradict.
    fn proxy_is_said(&self) -> bool {
        PROXY_NAMES.iter().any(|name| self.starts_with(name))
            || matches!(self.given("no_proxy"), Some(Some(value)) if value == "*")
    }

    /// Sets each of `variables` it does not start with.
    fn put_missing(&mut self, variables: Vec<(String, String)>) {
        for (name, value) in variables {
            if !self.starts_with(&name) {
                for other in self.empty_spellings(&name, &|each| std::env::var_os(each)) {
                    self.env.push((other, None));
                }
                self.env
                    .push((OsString::from(name), Some(OsString::from(value))));
            }
        }
    }

    /// What [`Command::spawn`] would add to `env` (set `Some`, removed `None`) to give a process the proxy `variables` says: the
    /// rules of `put_proxy_variables`, for a spawner that starts the process itself. `variables` is asked only when `env` and this
    /// process's environment name no proxy.
    ///
    /// # Errors
    ///
    /// What `variables` refuses with.
    pub(crate) fn proxy_additions<E>(
        env: &[(OsString, Option<OsString>)],
        clear_env: bool,
        variables: impl FnOnce() -> Result<Vec<(String, String)>, E>,
    ) -> Result<Vec<(OsString, Option<OsString>)>, E> {
        let mut command = Self::new("");
        command.env = env.to_vec();
        command.clear_env = clear_env;
        if !command.proxy_is_said() {
            command.put_missing(variables()?);
        }
        Ok(command.env.split_off(env.len()))
    }

    /// The process as a child of this one, started by std.
    fn spawn_own(&self) -> io::Result<Child> {
        let mut command = std::process::Command::new(&self.program);
        command.args(&self.args);
        if self.clear_env {
            command.env_clear();
        }
        for (key, value) in &self.env {
            match value {
                Some(value) => command.env(key, value),
                None => command.env_remove(key),
            };
        }
        if let Some(dir) = &self.dir {
            command.current_dir(dir);
        }
        command
            .stdin(own(&self.stdin)?)
            .stdout(own(&self.stdout)?)
            .stderr(own(&self.stderr)?);
        #[cfg(unix)]
        if self.own_group {
            std::os::unix::process::CommandExt::process_group(&mut command, 0);
        }
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut command, self.flags);
        let mut child = retry_busy(|| command.spawn())?;
        Ok(Child {
            stdin: child.stdin.take(),
            stdout: child.stdout.take(),
            stderr: child.stderr.take(),
            inner: Inner::Own {
                child,
                collected: false,
            },
            hold: None,
        })
    }

    /// This process's environment with this command's changes made, the way a child of it would see it.
    #[cfg(unix)]
    fn environment(&self) -> Vec<(OsString, OsString)> {
        let mut vars: Vec<(OsString, OsString)> = if self.clear_env {
            Vec::new()
        } else {
            std::env::vars_os().collect()
        };
        for (key, value) in &self.env {
            vars.retain(|(name, _)| name != key);
            if let Some(value) = value {
                vars.push((key.clone(), value.clone()));
            }
        }
        vars
    }
}

/// What the command is, without its environment: a variable may hold a secret.
impl core::fmt::Debug for Command {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Command")
            .field("program", &self.program)
            .field("args", &self.args)
            .field("dir", &self.dir)
            .field("stdin", &self.stdin)
            .field("stdout", &self.stdout)
            .field("stderr", &self.stderr)
            .field("own_group", &self.own_group)
            .finish_non_exhaustive()
    }
}

/// Runs `start`, again after a short wait while it fails with "text file busy" (Unix `ETXTBSY`): a program just written is
/// refused by `exec` while another thread's `fork` still holds a copy of its write descriptor, which it drops at its own `exec`.
pub(crate) fn retry_busy<T>(
    #[cfg_attr(not(unix), allow(unused_mut))] mut start: impl FnMut() -> io::Result<T>,
) -> io::Result<T> {
    #[cfg(unix)]
    for wait in [50, 100, 200, 300, 350] {
        match start() {
            Err(error) if error.raw_os_error() == Some(26) => {
                thread::sleep(core::time::Duration::from_millis(wait));
            }
            other => return other,
        }
    }
    start()
}

/// Whether two names are one variable: where the system's names ignore case, as Windows' do, they are.
fn same_name(a: &str, b: &str) -> bool {
    if cfg!(windows) {
        a.eq_ignore_ascii_case(b)
    } else {
        a == b
    }
}

fn own(how: &Stdio) -> io::Result<std::process::Stdio> {
    Ok(match how {
        Stdio::Inherit => std::process::Stdio::inherit(),
        Stdio::Null => std::process::Stdio::null(),
        Stdio::Piped => std::process::Stdio::piped(),
        Stdio::Pipe(writer) => writer.try_clone()?.into(),
    })
}

/// A process started by [`Command::spawn`], and the ends of the pipes asked for.
#[derive(Debug)]
pub struct Child {
    /// Its standard input, when it was [`Stdio::Piped`] and has not been taken.
    pub stdin: Option<ChildStdin>,
    /// Its standard output, when it was [`Stdio::Piped`] and has not been taken.
    pub stdout: Option<ChildStdout>,
    /// Its standard error, when it was [`Stdio::Piped`] and has not been taken.
    pub stderr: Option<ChildStderr>,
    inner: Inner,
    /// Keeps the host from reporting itself idle while the process is not given up.
    hold: Option<crate::activity::Hold>,
}

#[derive(Debug)]
enum Inner {
    /// A child of this process.
    Own {
        child: std::process::Child,
        #[cfg_attr(
            windows,
            allow(dead_code, reason = "only a Unix process group is ended")
        )]
        collected: bool,
    },
    /// A child of the host's own process starter.
    #[cfg(unix)]
    Apart(apart::Handle),
}

impl Child {
    /// This child, holding the host up in the process's ledger until it is dropped.
    fn holding(mut self, own: bool) -> Self {
        let ledger = crate::activity::ledger();
        self.hold = Some(if own {
            ledger.hold_own(crate::activity::kind::PROGRAM)
        } else {
            ledger.hold(crate::activity::kind::PROGRAM)
        });
        self
    }

    /// Says this process was started for the person, so what it starts is theirs.
    fn for_the_person(&mut self) {
        let id = self.id();
        if let Some(hold) = &mut self.hold {
            hold.for_person(id);
        }
    }

    /// Its process id.
    #[must_use]
    pub fn id(&self) -> u32 {
        match &self.inner {
            Inner::Own { child, .. } => child.id(),
            #[cfg(unix)]
            Inner::Apart(handle) => handle.id(),
        }
    }

    /// Whether it has ended and how, collecting it if so.
    ///
    /// # Errors
    ///
    /// The operating system, or the host's own process starter, could not say.
    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        match &mut self.inner {
            Inner::Own { child, collected } => {
                let status = child.try_wait();
                // A status that cannot be read is taken as collected by someone else: its id may be anyone's.
                *collected |= !matches!(status, Ok(None));
                status
            }
            #[cfg(unix)]
            Inner::Apart(handle) => handle.try_wait(),
        }
    }

    /// Whether it has ended and how, leaving a child of the host's own process starter uncollected (a child of this process
    /// is collected, as by [`Child::try_wait`]), so that its id and its group's stay its own.
    ///
    /// # Errors
    ///
    /// As [`Child::try_wait`].
    pub fn peek(&mut self) -> io::Result<Option<ExitStatus>> {
        match &mut self.inner {
            #[cfg(unix)]
            Inner::Apart(handle) => handle.peek(),
            Inner::Own { child, collected } => peek_own(child, collected),
        }
    }

    /// Ends the process group of a process that has just ended, whether or not it has been collected: a group's id is not
    /// reused while a process is in it. Only for the moment after [`Child::peek`] or [`Child::try_wait`] has said it ended.
    /// Nothing on Windows.
    pub fn end_group_after_exit(&mut self) {
        match &mut self.inner {
            #[cfg(unix)]
            Inner::Own { child, .. } => {
                if let Some(group) = i32::try_from(child.id())
                    .ok()
                    .filter(|pid| *pid > 1)
                    .and_then(rustix::process::Pid::from_raw)
                {
                    let _ =
                        rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
                }
            }
            #[cfg(unix)]
            Inner::Apart(handle) => handle.end_group(),
            #[cfg(windows)]
            Inner::Own { .. } => {}
        }
    }

    /// Waits for it to end and collects it.
    ///
    /// # Errors
    ///
    /// As [`Child::try_wait`].
    pub fn wait(&mut self) -> io::Result<ExitStatus> {
        match &mut self.inner {
            Inner::Own { child, collected } => {
                let status = child.wait()?;
                *collected = true;
                Ok(status)
            }
            #[cfg(unix)]
            Inner::Apart(handle) => handle.wait(),
        }
    }

    /// Ends the process itself, with no signal it can catch. A process already ended is no error.
    ///
    /// # Errors
    ///
    /// The operating system, or the host's own process starter, could not.
    pub fn kill(&mut self) -> io::Result<()> {
        match &mut self.inner {
            Inner::Own { child, .. } => child.kill(),
            #[cfg(unix)]
            Inner::Apart(handle) => handle.kill(),
        }
    }

    /// Ends the process group a process started by [`Command::own_group`] leads, with no signal it can catch, unless the
    /// process has been collected: its group's id may be anyone's then. Nothing on Windows.
    pub fn end_group(&mut self) {
        match &mut self.inner {
            #[cfg(unix)]
            Inner::Own { child, collected } if !*collected => {
                if let Some(group) = i32::try_from(child.id())
                    .ok()
                    .filter(|pid| *pid > 1)
                    .and_then(rustix::process::Pid::from_raw)
                {
                    let _ =
                        rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
                }
            }
            #[cfg(unix)]
            Inner::Apart(handle) => handle.end_group(),
            Inner::Own { .. } => {}
        }
    }
}

#[cfg(windows)]
impl std::os::windows::io::AsRawHandle for Child {
    fn as_raw_handle(&self) -> std::os::windows::io::RawHandle {
        let Inner::Own { child, .. } = &self.inner;
        child.as_raw_handle()
    }
}

/// Whether a child of this process has ended, leaving it uncollected where the system can say so (Linux): until it is collected
/// its id, and its group's, cannot be anyone else's. Elsewhere it is collected, as by `try_wait`.
fn peek_own(
    child: &mut std::process::Child,
    collected: &mut bool,
) -> io::Result<Option<ExitStatus>> {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    if !*collected {
        use rustix::process::{Pid, WaitId, WaitIdOptions, waitid};
        use std::os::unix::process::ExitStatusExt as _;
        let pid = i32::try_from(child.id())
            .ok()
            .and_then(Pid::from_raw)
            .ok_or_else(|| io::Error::other("not a process id"))?;
        return match waitid(
            WaitId::Pid(pid),
            WaitIdOptions::EXITED | WaitIdOptions::NOWAIT | WaitIdOptions::NOHANG,
        ) {
            Ok(info) => Ok(info.map(|info| ExitStatus::from_raw(raw_status(&info)))),
            Err(error) => {
                *collected = true;
                Err(error.into())
            }
        };
    }
    let status = child.try_wait();
    *collected |= !matches!(status, Ok(None));
    status
}

/// A wait status for what `waitid` reported: the exit code in the second byte, or the signal in the low seven bits.
#[cfg(unix)]
fn raw_status(info: &rustix::process::WaitIdStatus) -> i32 {
    match info.exit_status() {
        Some(code) => (code & 0xff) << 8,
        None => info.terminating_signal().unwrap_or(0) & 0x7f,
    }
}

/// Starts the agents a [`coqui_acp_bridge::agent::Agent`] runs: as children of the host's own process starter when one is
/// installed, and as this process's own otherwise, which puts no mark of an agent's on them.
#[derive(Clone, Copy, Debug, Default)]
pub struct Agents;

impl Spawner for Agents {
    fn spawn(&self, program: &OsStr, args: &[OsString]) -> io::Result<Spawned> {
        #[cfg(unix)]
        if let Some(link) = apart::link()? {
            let mut command = Command::new(program);
            command
                .args(args)
                .stdin(Stdio::Piped)
                .stdout(Stdio::Piped)
                .stderr(Stdio::Inherit)
                .own_group();
            command.put_mark();
            let mut child = link.spawn(&command)?;
            let input = child
                .stdin
                .take()
                .ok_or_else(|| io::Error::other("no standard input"))?;
            let output = child
                .stdout
                .take()
                .ok_or_else(|| io::Error::other("no standard output"))?;
            return Ok(Spawned {
                process: Box::new(Held(child)),
                input: Box::new(input),
                output: Box::new(output),
            });
        }
        Local.spawn(program, args)
    }
}

/// An agent's process, started by the host's own process starter.
#[cfg(unix)]
#[derive(Debug)]
struct Held(Child);

#[cfg(unix)]
impl Process for Held {
    fn id(&self) -> u32 {
        self.0.id()
    }

    fn peek(&mut self) -> io::Result<Option<ExitStatus>> {
        self.0.peek()
    }

    fn end_group(&mut self) {
        self.0.end_group();
    }

    fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.0.try_wait()
    }

    fn kill(&mut self) -> io::Result<()> {
        self.0.kill()
    }

    fn wait(&mut self) -> io::Result<ExitStatus> {
        self.0.wait()
    }
}

/// Has every process this host starts from now on started by a process of the host's own, which `program` runs with `spawner`
/// after its arguments, so that none is a child of the application's own process. A later call names the program a starter
/// not yet started is run by, and the process is started at the first child's start, and again if it has ended. Does nothing on Windows.
pub fn install(program: Program) {
    #[cfg(unix)]
    {
        apart::install(program, true);
        harness::use_starter();
    }
    #[cfg(windows)]
    let _ = program;
}

/// Starts a command of a connection layer's tools through the host's own starter, in a group of its own.
///
/// # Errors
///
/// The process could not be started.
#[cfg(unix)]
pub(crate) fn start_for_layer(
    launch: &canoa::connection_layer::Launch,
) -> io::Result<canoa::connection_layer::Started> {
    harness::start_for_layer(launch)
}

/// Has `prepare` change the command that starts the process starter, before it runs. For an application that has to do to it what
/// std cannot, such as putting a signal's disposition back to the default (an ignored one outlives `exec`). Nothing on Windows.
pub fn prepare_starter(prepare: fn(&mut std::process::Command)) {
    #[cfg(unix)]
    apart::prepare_with(prepare);
    #[cfg(windows)]
    let _ = prepare;
}

/// As [`install`], for a program the host chose for itself rather than one it was told to use: it is the starter's program
/// unless one has been named, and a later [`install`] replaces it.
pub fn install_default(program: Program) {
    #[cfg(unix)]
    {
        apart::install(program, false);
        harness::use_starter();
    }
    #[cfg(windows)]
    let _ = program;
}

/// What a process `coqui-acp-harness` starts itself is given beside its launch: the proxy of the network in force on the thread
/// that starts it, by the rules of [`Command::spawn`].
pub(crate) fn launch_additions(
    launch: &coqui_acp_harness::Launch,
) -> coqui_acp_harness::LaunchVariables {
    let removed = launch.remove_env.iter().map(|name| (name.clone(), None));
    let set = launch
        .env
        .iter()
        .map(|(name, value)| (name.clone(), Some(value.clone())));
    let env: Vec<_> = removed.chain(set).collect();
    let Ok(additions) = Command::proxy_additions(&env, launch.clear_env, || {
        Ok::<_, core::convert::Infallible>(crate::network::program_variables(
            &canoa::network::current(),
        ))
    });
    additions
}

/// What a failure of the starter says of the child it lost.
#[cfg(unix)]
fn lost() -> io::Error {
    io::Error::other("the host's process starter has ended")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_started_while_the_route_is_refused_is_given_a_proxy_that_leads_nowhere() {
        #[cfg(windows)]
        let mut command = {
            let mut command = Command::new("cmd");
            command.args(["/d", "/c", "set HTTPS_PROXY"]);
            command
        };
        #[cfg(not(windows))]
        let mut command = {
            let mut command = Command::new("sh");
            command.args(["-c", "printf '%s' \"$HTTPS_PROXY\""]);
            command
        };
        // The person's own proxy variables would win.
        for name in ["http_proxy", "https_proxy", "all_proxy", "no_proxy"] {
            command.env_remove(name);
            command.env_remove(name.to_ascii_uppercase());
        }
        command.network(alloc::sync::Arc::new(batey_net::network::Network::refused(
            "the route did not open",
        )));
        let said = command.output().expect("the program runs");
        let said = String::from_utf8_lossy(&said.stdout);
        assert!(said.contains("127.0.0.1:9"), "{said}");
    }

    #[test]
    fn a_program_the_harness_library_starts_is_given_the_proxy_of_the_threads_network() {
        use coqui_acp_harness::{Launch, PlainSpawn, Spawn as _};

        if !crate::own_process_tests::in_a_process_of_its_own(
            module_path!(),
            "a_program_the_harness_library_starts_is_given_the_proxy_of_the_threads_network",
        ) {
            return;
        }
        crate::network::tell_helper_programs();
        #[cfg(windows)]
        let launch = Launch::new("cmd").args(["/d", "/c", "set HTTPS_PROXY"]);
        #[cfg(not(windows))]
        let launch = Launch::new("sh").args(["-c", "printf '%s' \"$HTTPS_PROXY\""]);
        let said = |mut launch: Launch| {
            // The person's own proxy variables would win.
            for name in ["http_proxy", "https_proxy", "all_proxy", "no_proxy"] {
                for name in [name.to_owned(), name.to_ascii_uppercase()] {
                    if !launch.env.keys().any(|set| set.eq_ignore_ascii_case(&name)) {
                        launch.remove_env.push(name.into());
                    }
                }
            }
            let refused = batey_net::network::Network::refused("the route did not open");
            canoa::network::within(alloc::sync::Arc::new(refused), || {
                let mut started = PlainSpawn.spawn(&launch).expect("the program runs");
                let mut said = String::new();
                started
                    .stdout
                    .read_to_string(&mut said)
                    .expect("what it says");
                said
            })
        };
        let given = said(launch.clone());
        assert!(given.contains("127.0.0.1:9"), "{given}");
        let own = said(launch.env("HTTPS_PROXY", "http://proxy.test:3128"));
        assert!(own.contains("proxy.test:3128"), "{own}");
    }

    #[test]
    fn what_is_started_for_the_person_loses_the_mark_of_an_agents_and_everything_else_gets_it() {
        let last = |command: &Command| command.env.last().cloned().expect("a variable");
        let name = OsString::from(crate::agent_mark::NAME);
        let mut agents = Command::new("x");
        agents.env(crate::agent_mark::NAME, "");
        agents.put_mark();
        assert_eq!(
            last(&agents),
            (name.clone(), Some(crate::agent_mark::VALUE.into()))
        );
        let mut persons = Command::new("x");
        persons.for_the_person().put_mark();
        assert_eq!(last(&persons), (name, None));
    }

    #[test]
    #[cfg(unix)]
    fn a_start_refused_as_busy_is_tried_again_and_any_other_error_is_not() {
        let mut calls = 0;
        let started = retry_busy(|| {
            calls += 1;
            if calls < 3 {
                Err(io::Error::from_raw_os_error(26))
            } else {
                Ok(calls)
            }
        });
        assert_eq!(started.expect("started on the third try"), 3);
        let mut calls = 0;
        let refused = retry_busy(|| -> io::Result<()> {
            calls += 1;
            Err(io::Error::from_raw_os_error(2))
        });
        assert_eq!((calls, refused.is_err()), (1, true));
        let mut calls = 0;
        let busy = retry_busy(|| -> io::Result<()> {
            calls += 1;
            Err(io::Error::from_raw_os_error(26))
        });
        assert_eq!((calls, busy.is_err()), (6, true));
    }

    #[test]
    #[cfg(unix)]
    fn a_proxy_variable_left_empty_under_another_spelling_is_found_whether_explicit_or_inherited() {
        let empty = |name: &str| (name == "https_proxy").then(OsString::new);
        let set = |name: &str| (name == "https_proxy").then(|| OsString::from("http://x"));
        let none = |_: &str| None;
        let spelled = [OsString::from("https_proxy")];
        let plain = Command::new("tool");
        assert_eq!(plain.empty_spellings("HTTPS_PROXY", &empty), spelled);
        assert!(plain.empty_spellings("HTTPS_PROXY", &none).is_empty());
        assert!(plain.empty_spellings("HTTP_PROXY", &empty).is_empty());
        // A value is a proxy, however it is spelled.
        assert!(plain.empty_spellings("HTTPS_PROXY", &set).is_empty());
        // The caller's own entry decides over this process's.
        let mut own = Command::new("tool");
        own.env("https_proxy", "http://x");
        assert!(own.empty_spellings("HTTPS_PROXY", &empty).is_empty());
        let mut removed = Command::new("tool");
        removed.env_remove("https_proxy");
        assert!(removed.empty_spellings("HTTPS_PROXY", &empty).is_empty());
        // An environment that starts clear inherits nothing, and an empty entry of the caller's is found.
        let mut cleared = Command::new("tool");
        cleared.env_clear();
        assert!(cleared.empty_spellings("HTTPS_PROXY", &empty).is_empty());
        cleared.env("https_proxy", "");
        assert_eq!(cleared.empty_spellings("HTTPS_PROXY", &none), spelled);
    }

    /// What `command` would start with for `name`: the last word its list says (`Some(None)` is a removal).
    fn word(command: &Command, name: &str) -> Option<Option<String>> {
        command
            .env
            .iter()
            .rev()
            .find(|(key, _)| key.to_string_lossy() == name)
            .map(|(_, value)| {
                value
                    .as_ref()
                    .map(|value| value.to_string_lossy().into_owned())
            })
    }

    #[test]
    fn a_variable_an_extension_gives_reaches_a_command_but_not_one_started_clear_and_the_callers_own_wins()
     {
        let collected = crate::contributions::tests::collected(
            &indexmap::IndexMap::new(),
            &indexmap::IndexMap::new(),
        );
        let none = indexmap::IndexMap::new();
        let mut plain = Command::new("tool");
        plain.put_contributions_from(&collected, &none);
        assert_eq!(
            word(&plain, "ALPHA_VAR"),
            Some(Some("from-alpha".to_owned()))
        );
        let sep = if cfg!(windows) { ';' } else { ':' };
        let list = word(&plain, "ALPHA_LIST").flatten().expect("the list");
        assert!(
            list.starts_with(&format!("/beta{sep}/alpha")),
            "the later extension's entry goes in front of the earlier one's: {list}"
        );
        assert_eq!(
            word(&plain, "ALPHA_AGENT"),
            None,
            "a variable for agent sessions is not for a program"
        );
        assert_eq!(word(&plain, "BETA_CLAUDE"), None);

        let mut cleared = Command::new("tool");
        cleared.env_clear();
        cleared.put_contributions_from(&collected, &none);
        assert_eq!(
            word(&cleared, "ALPHA_VAR"),
            None,
            "a command started clear gets none of it"
        );
        assert!(cleared.env.is_empty());

        let mut own = Command::new("tool");
        own.env("ALPHA_VAR", "mine").env_remove("ALPHA_LIST");
        own.put_contributions_from(&collected, &none);
        assert_eq!(
            word(&own, "ALPHA_VAR"),
            Some(Some("mine".to_owned())),
            "the caller's word is the last"
        );
        assert_eq!(word(&own, "ALPHA_LIST"), Some(None));
    }

    #[test]
    fn the_persons_host_env_stands_above_what_an_extension_gives() {
        use crate::config::HostEnv;
        let collected = crate::contributions::tests::collected(
            &indexmap::IndexMap::new(),
            &indexmap::IndexMap::new(),
        );
        let mut table = indexmap::IndexMap::new();
        table.insert(
            "ALPHA_VAR".to_owned(),
            HostEnv {
                value: Some("person".to_owned()),
                ..HostEnv::default()
            },
        );
        table.insert(
            "ALPHA_LIST".to_owned(),
            HostEnv {
                prepend: Some("/mine".to_owned()),
                ..HostEnv::default()
            },
        );
        let mut command = Command::new("tool");
        command.put_contributions_from(&collected, &table);
        assert_eq!(word(&command, "ALPHA_VAR"), Some(Some("person".to_owned())));
        let sep = if cfg!(windows) { ';' } else { ':' };
        assert!(
            word(&command, "ALPHA_LIST")
                .flatten()
                .expect("list")
                .starts_with(&format!("/mine{sep}/beta")),
            "the person's paths go first"
        );
    }

    #[test]
    fn a_command_shows_what_it_runs_and_never_its_environment() {
        let mut command = Command::new("tool");
        command.arg("--flag").env("API_TOKEN", "hunter2-secret");
        let shown = format!("{command:?}");
        assert!(
            shown.contains("tool") && shown.contains("--flag"),
            "{shown}"
        );
        assert!(
            !shown.contains("hunter2") && !shown.contains("API_TOKEN"),
            "{shown}"
        );
    }

    /// Every process the host starts for itself goes through [`Command`], so that none is a child of an application that
    /// collects its own children. A use of std's is one that was left behind, unless it is one of these, which are the host's
    /// own commands (they run as a process of their own, whose children are its own) or Windows-only.
    /// The coqui-acp crates this host runs in its own process start processes too, and each has a seam for a host's own starter. A
    /// use of std's `Command` in one of them is allowed where it is the fallback behind that seam, or Windows' own: a new one is
    /// a process left to start as a child of the application.
    #[test]
    #[cfg(unix)]
    fn the_crates_run_in_process_start_no_process_by_std_but_behind_their_seam() {
        // (file, what shows it is behind the seam, Windows-only, or an ignored test that fetches with curl)
        const BEHIND: [(&str, &str); 12] = [
            ("coqui-acp-secrets/run.rs", "STARTER"),
            ("coqui-acp-harness/process.rs", "STARTER"),
            ("coqui-acp-bridge/agent.rs", "Spawner"),
            ("coqui-acp-bridge/standing.rs", "icacls"),
            ("coqui-acp-pi/gate.rs", "icacls"),
            ("coqui-acp-harness/antigravity/ports.rs", "netstat"),
            ("canoa-antigravity/source_tests.rs", "#[ignore = \"reaches"),
            ("canoa-claude/source_tests.rs", "#[ignore = \"reaches"),
            ("canoa-codex/source_tests.rs", "#[ignore = \"reaches"),
            ("canoa-grok/source_tests.rs", "#[ignore = \"reaches"),
            ("canoa-opencode/source_tests.rs", "#[ignore = \"reaches"),
            ("canoa-pi/source_tests.rs", "#[ignore = \"reaches"),
        ];
        const CRATES: [&str; 16] = [
            "coqui-acp",
            "coqui-acp-secrets",
            "coqui-acp-harness",
            "coqui-acp-bridge",
            "coqui-acp-claude",
            "coqui-acp-codex",
            "coqui-acp-pi",
            "coqui-acp-provider",
            "coqui-acp-history",
            "canoa",
            "canoa-antigravity",
            "canoa-claude",
            "canoa-codex",
            "canoa-grok",
            "canoa-opencode",
            "canoa-pi",
        ];
        fn scan(
            dir: &Path,
            root: &Path,
            name: &str,
            found: &mut Vec<String>,
            seen: &mut Vec<(String, String)>,
        ) {
            for entry in std::fs::read_dir(dir).expect("a directory") {
                let path = entry.expect("an entry").path();
                if path.is_dir() {
                    scan(&path, root, name, found, seen);
                    continue;
                }
                if path.extension().is_none_or(|ext| ext != "rs") {
                    continue;
                }
                let relative = path
                    .strip_prefix(root)
                    .expect("below the root")
                    .to_string_lossy()
                    .replace('\\', "/");
                let text = std::fs::read_to_string(&path).expect("a source file");
                let uses_std = text.lines().any(|line| {
                    !line.trim_start().starts_with("//")
                        && (line.contains("std::process::Command")
                            || (line.contains("use std::process::") && line.contains("Command")))
                });
                if uses_std {
                    seen.push((format!("{name}/{relative}"), text));
                    found.push(format!("{name}/{relative}"));
                }
            }
        }
        // Only what this system builds is on disk, so only it is asked for.
        let rustc = std::process::Command::new("rustc")
            .arg("-vV")
            .output()
            .expect("rustc runs");
        let host = String::from_utf8_lossy(&rustc.stdout)
            .lines()
            .find_map(|line| line.strip_prefix("host: ").map(str::to_owned))
            .expect("rustc names its host");
        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        let listed = std::process::Command::new(cargo)
            .args([
                "metadata",
                "--format-version",
                "1",
                "--offline",
                "--filter-platform",
            ])
            .arg(host)
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .output()
            .expect("cargo runs");
        assert!(
            listed.status.success(),
            "{}",
            String::from_utf8_lossy(&listed.stderr)
        );
        let metadata: serde_json::Value = serde_json::from_slice(&listed.stdout).expect("JSON");
        let mut found = Vec::new();
        let mut seen = Vec::new();
        for name in CRATES {
            let manifest = metadata["packages"]
                .as_array()
                .expect("packages")
                .iter()
                .find(|package| package["name"] == name)
                .and_then(|package| package["manifest_path"].as_str())
                .unwrap_or_else(|| panic!("{name} is in the dependency graph"));
            let src = Path::new(manifest)
                .parent()
                .expect("a crate directory")
                .join("src");
            scan(&src, &src, name, &mut found, &mut seen);
        }
        for (file, text) in &seen {
            let Some((_, shows)) = BEHIND.iter().find(|(allowed, _)| allowed == file) else {
                continue;
            };
            assert!(
                text.contains(shows),
                "{file} uses std's Command, and nothing in it is the seam ({shows})"
            );
        }
        let stray: Vec<&String> = found
            .iter()
            .filter(|file| !BEHIND.iter().any(|(allowed, _)| allowed == file))
            .collect();
        assert!(
            stray.is_empty(),
            "std starts a process in a crate this host runs in process: {stray:#?}"
        );
    }

    #[test]
    fn no_process_is_started_by_std_outside_this_module() {
        // native.rs starts Canoa for the browser from the relay, a process of its own that is not inside an application.
        // launcher.rs starts the Office launcher detached, to outlive the command that started it.
        // container_entry.rs does not start a process: the container's first process becomes the host, as the person, in place.
        // signals.rs does not start a process either: the host, already stopped, is replaced by a shell that ends by the signal.
        // terminal/pty_unix.rs lists a terminal's processes with `ps` on macOS, which has no `/proc`, to end them with it.
        // cli/run.rs starts a run's runner, this program again, detached so it outlives the command; run/detach.rs only sets
        // how that start leaves the caller's job.
        // cli/link.rs starts the host `canoa link` links to the same way, this program again, detached.
        // cli/start.rs launches the terminal and desktop clients directly from the command line.
        const OWN: [&str; 11] = [
            "profile/launch.rs",
            "accounts/private.rs",
            "native.rs",
            "launcher.rs",
            "container_entry.rs",
            "signals.rs",
            "terminal/pty_unix.rs",
            "cli/run.rs",
            "run/detach.rs",
            "cli/link.rs",
            "cli/start.rs",
        ];
        fn scan(dir: &Path, root: &Path, found: &mut Vec<String>) {
            for entry in std::fs::read_dir(dir).expect("a directory") {
                let path = entry.expect("an entry").path();
                let relative = path
                    .strip_prefix(root)
                    .expect("below the root")
                    .to_string_lossy()
                    .replace('\\', "/");
                if path.is_dir() {
                    if relative != "spawn" {
                        scan(&path, root, found);
                    }
                    continue;
                }
                let own = relative == "spawn.rs"
                    || relative.ends_with("tests.rs")
                    || relative.contains("/tests/")
                    || OWN.contains(&relative.as_str());
                if own || !relative.ends_with(".rs") {
                    continue;
                }
                let text = std::fs::read_to_string(&path).expect("a source file");
                for (number, line) in text.lines().enumerate() {
                    let uses_std = line.contains("std::process::Command")
                        || (line.contains("use std::process::") && line.contains("Command"));
                    if uses_std && !line.trim_start().starts_with("//") {
                        found.push(format!("{relative}:{}: {}", number + 1, line.trim()));
                    }
                }
            }
        }
        // The host's own source, the recipe contract and the crates that hold each agent's recipe: a recipe fetches and runs
        // only through the host's tools.
        let base = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut roots = vec![base.join("src"), base.join("../canoa/src/store")];
        for vendor in ["antigravity", "claude", "codex", "grok", "opencode", "pi"] {
            roots.push(base.join(format!("../../extensions/canoa-{vendor}/src")));
        }
        let mut found = Vec::new();
        for root in &roots {
            assert!(root.is_dir(), "{} is a source directory", root.display());
            scan(root, root, &mut found);
        }
        assert!(found.is_empty(), "std starts a process here: {found:#?}");
    }

    #[cfg(unix)]
    #[test]
    fn a_program_the_host_started_holds_it_up_until_it_is_given_up() {
        let program = |ledger: &crate::activity::ActivityLedger| {
            ledger
                .activity()
                .reasons
                .iter()
                .find(|reason| reason.kind == crate::activity::kind::PROGRAM)
                .map_or(0, |reason| reason.count)
        };
        let ledger = crate::activity::ledger();
        let mut child = Command::new("sleep")
            .arg("30")
            .stdin(Stdio::Null)
            .stdout(Stdio::Null)
            .stderr(Stdio::Null)
            .spawn()
            .expect("started");
        assert!(program(ledger) >= 1, "a running program holds the host");
        child.kill().expect("ended");
        let _ = child.wait();
        drop(child);
    }
}
