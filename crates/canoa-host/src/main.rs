//! `canoa`: serves the agents and providers canoa.cfg names to paired keys, on loopback.
#![forbid(unsafe_code)]
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a binary names what it uses from std"
)]

use canoa::brand::PROGRAM;
use std::io::{IsTerminal as _, Write as _};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use canoa_host::cli::{self, Cli, Front, Program};
use zeroize::Zeroize as _;

/// This process's own standard streams.
struct Standard;

impl Front for Standard {
    fn print(&self, line: &str) -> std::io::Result<()> {
        let mut out = std::io::stdout().lock();
        writeln!(out, "{line}").and_then(|()| out.flush())
    }

    fn say(&self, line: &str) {
        eprintln!("{line}");
    }

    fn write_err(&self, line: &str) -> std::io::Result<()> {
        let mut err = std::io::stderr().lock();
        writeln!(err, "{line}").and_then(|()| err.flush())
    }

    /// Ends this process when standard input closes, logging nothing first: a parent that died can leave standard error a
    /// pipe nobody reads, and on Windows a write to it then never returns.
    fn when_input_closes(&self, status: u8, then: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
        std::thread::Builder::new()
            .name("canoa-stdin".to_owned())
            .spawn(move || {
                // Whatever arrives is not read as anything: only its end matters.
                let _ = std::io::copy(&mut std::io::stdin().lock(), &mut std::io::sink());
                // Should what runs first wait like that, the process ends anyway.
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs(5));
                    std::process::exit(i32::from(status));
                });
                then();
                // The command may not have returned, so nothing else ends these.
                cli::end_route_programs();
                std::process::exit(i32::from(status));
            })
            .map(drop)
    }

    fn when_asked_to_end(&self, stop: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
        canoa_host::signals::watch(stop)
    }

    fn program(&self) -> std::io::Result<Program> {
        Ok(Program::new(std::env::current_exe()?, Vec::new()))
    }

    fn home(&self) -> Option<PathBuf> {
        None
    }

    fn holder(&self) -> &str {
        canoa::brand::PROGRAM
    }

    /// A secret is typed without echo at a terminal; with input piped, a line of it is read, as a script gives one.
    fn ask(&self, prompt: &str, secret: bool) -> std::io::Result<Option<String>> {
        let mut err = std::io::stderr().lock();
        write!(err, "{prompt}")?;
        err.flush()?;
        drop(err);
        let stdin = std::io::stdin();
        if secret && stdin.is_terminal() {
            return rpassword::read_password().map(Some);
        }
        let mut line = String::new();
        let read = stdin.read_line(&mut line);
        let answer = line.trim_end_matches(['\r', '\n']).to_owned();
        line.zeroize();
        read.map(|_| Some(answer))
    }
}

fn main() -> ExitCode {
    // A browser starts a native messaging host with the extension's origin as its first argument and no way to name a command.
    let mut arguments: Vec<std::ffi::OsString> = std::env::args_os().collect();
    if arguments
        .get(1)
        .is_some_and(|first| first.to_string_lossy().starts_with("chrome-extension://"))
    {
        arguments.insert(1, "native-host".into());
    }
    let parsed = Cli::parse_from(arguments);
    if let Some(chat) = parsed.terminal_chat() {
        let interactive = std::io::stdin().is_terminal() && std::io::stdout().is_terminal();
        match chat.launch(interactive) {
            Ok(Some(status)) => std::process::exit(status.code().unwrap_or(1)),
            Ok(None) => {}
            Err(error) => eprintln!("{PROGRAM}: {error}"),
        }
        Cli::exit_with_command_help();
    }
    // A person runs this program: no test guard unless the environment says it is a test's.
    canoa::network::Network::run_as_program();
    canoa_host::bundle_js!();
    let ansi = std::io::stderr().is_terminal()
        && std::env::var_os("NO_COLOR").is_none_or(|value| value.is_empty());
    let filter = tracing_subscriber::EnvFilter::try_from_env(canoa::brand::LOG)
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(canoa_host::host_log::Tee)
        .with_ansi(ansi)
        .with_target(false)
        .init();
    let status = match cli::run(parsed, &Standard) {
        Ok(()) => ExitCode::SUCCESS,
        Err(failed) => {
            if !failed.why.is_empty() {
                eprintln!("{PROGRAM}: {}", failed.why);
            }
            ExitCode::from(failed.status)
        }
    };
    // A command the system asked to end ends that way, whatever it returned.
    canoa_host::signals::end_if_asked();
    status
}
