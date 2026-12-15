//! A program the daemon tests run in place of a real daemon.
//!
//! It listens on loopback and says `listening on 127.0.0.1:PORT`, ends when its standard input ends (which is how a daemon ends with
//! its host), and does what its arguments say:
//!
//! - `--state DIR`: writes its process id to `DIR/pid` and appends it to `DIR/starts`.
//! - `--record NAME`: writes the value of its variable `NAME` to `DIR/env-NAME` (a test's own secret, in a test's own folder).
//! - `--record-file NAME`: its variable `NAME` is the path of a file: writes that path to `DIR/path-NAME` and the file's content to
//!   `DIR/file-NAME`.
//! - `--fail-after-ms N`: ends with status 3 after N milliseconds.
//! - `--no-announce`: never says it listens.
//! - `--grandchild`: starts a copy of itself that only sleeps, writes its process id to `DIR/grandchild`, and leaves it running.
//! - `--print-env NAME`: prints its variable `NAME` and ends, which a test reads to see what a program started by the host has.
//! - `--sleep`: only sleeps.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a program of the tests uses std"
)]

use std::io::{Read as _, Write as _};
use std::net::TcpListener;
use std::path::PathBuf;
use std::time::Duration;

fn main() {
    let mut args = std::env::args().skip(1);
    let mut state: Option<PathBuf> = None;
    let mut record: Vec<String> = Vec::new();
    let mut record_file: Vec<String> = Vec::new();
    let mut fail_after: Option<u64> = None;
    let mut announce = true;
    let mut grandchild = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--state" => state = args.next().map(PathBuf::from),
            "--record" => record.extend(args.next()),
            "--record-file" => record_file.extend(args.next()),
            "--fail-after-ms" => fail_after = args.next().and_then(|text| text.parse().ok()),
            "--no-announce" => announce = false,
            "--grandchild" => grandchild = true,
            "--print-env" => {
                let name = args.next().unwrap_or_default();
                println!("{}", std::env::var(&name).unwrap_or_default());
                return;
            }
            "--sleep" => {
                std::thread::sleep(Duration::from_secs(300));
                return;
            }
            _ => {}
        }
    }
    let listener = TcpListener::bind("127.0.0.1:0").expect("binds on loopback");
    let port = listener.local_addr().expect("has an address").port();
    if let Some(dir) = &state {
        let _ = std::fs::create_dir_all(dir);
        let pid = std::process::id().to_string();
        let _ = std::fs::write(dir.join("pid"), &pid);
        if let Ok(mut starts) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join("starts"))
        {
            let _ = writeln!(starts, "{pid}");
        }
        for name in &record {
            let _ = std::fs::write(
                dir.join(format!("env-{name}")),
                std::env::var(name).unwrap_or_default(),
            );
        }
        for name in &record_file {
            let path = std::env::var(name).unwrap_or_default();
            let _ = std::fs::write(dir.join(format!("path-{name}")), &path);
            let _ = std::fs::write(
                dir.join(format!("file-{name}")),
                std::fs::read(&path).unwrap_or_default(),
            );
        }
        if grandchild {
            // After the host has put this process in the job object that ends the tree.
            std::thread::sleep(Duration::from_millis(400));
            if let Ok(child) = std::process::Command::new(std::env::current_exe().expect("a path"))
                .arg("--sleep")
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .spawn()
            {
                let _ = std::fs::write(dir.join("grandchild"), child.id().to_string());
            }
        }
    }
    std::thread::spawn(move || {
        for connection in listener.incoming() {
            drop(connection);
        }
    });
    std::thread::spawn(|| {
        let mut sink = [0_u8; 64];
        let mut input = std::io::stdin();
        while matches!(input.read(&mut sink), Ok(read) if read > 0) {}
        std::process::exit(0);
    });
    if announce {
        println!("listening on 127.0.0.1:{port}");
        let _ = std::io::stdout().flush();
    }
    match fail_after {
        Some(ms) => {
            std::thread::sleep(Duration::from_millis(ms));
            std::process::exit(3);
        }
        None => loop {
            std::thread::sleep(Duration::from_secs(60));
        },
    }
}
