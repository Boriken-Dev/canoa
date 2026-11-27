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
                std::process::exit(i32::from(status));
            })
            .map(drop)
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
    canoa_host::bundle_js!();
    // Measurement hook: strips the TypeScript file named by CANOA_TS_PROBE, CANOA_TS_PROBE_RUNS times, and prints the median time.
    #[cfg(feature = "ts-oxc")]
    if let Some(file) = std::env::var_os("CANOA_TS_PROBE") {
        let source = std::fs::read_to_string(&file).expect("a readable file");
        let runs: usize = std::env::var("CANOA_TS_PROBE_RUNS")
            .ok()
            .and_then(|n| n.parse().ok())
            .unwrap_or(1);
        let mut times = Vec::new();
        let mut last = None;
        for _ in 0..runs {
            let start = std::time::Instant::now();
            last = Some(canoa_host::ts_oxc::strip_ts(
                &source,
                &file.to_string_lossy(),
            ));
            times.push(start.elapsed());
        }
        times.sort();
        match last.expect("one run") {
            Ok((code, _)) => println!(
                "ok {} bytes, median {:?}",
                code.len(),
                times[times.len() / 2]
            ),
            Err(error) => println!("refused: {error}"),
        }
        return ExitCode::SUCCESS;
    }
    // A browser starts a native messaging host with the extension's origin as its first argument and no way to name a command.
    let mut arguments: Vec<std::ffi::OsString> = std::env::args_os().collect();
    if arguments
        .get(1)
        .is_some_and(|first| first.to_string_lossy().starts_with("chrome-extension://"))
    {
        arguments.insert(1, "native-host".into());
    }
    let parsed = Cli::parse_from(arguments);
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
    match cli::run(parsed, &Standard) {
        Ok(()) => ExitCode::SUCCESS,
        Err(failed) => {
            if !failed.why.is_empty() {
                eprintln!("{PROGRAM}: {}", failed.why);
            }
            ExitCode::from(failed.status)
        }
    }
}
