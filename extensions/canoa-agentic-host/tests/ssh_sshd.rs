//! A machine reached over the secure shell, made through the host's registry, against a private `sshd` on loopback: a
//! throwaway host key and client key, a port of its own, never a person's keys or server. It needs `sshd`, its SFTP server and
//! `ssh-keygen`, so it is ignored where they are not.
#![cfg(all(unix, feature = "ssh"))]
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

mod common;

use std::net::{TcpListener, TcpStream};
use std::process::Command;
use std::time::{Duration, Instant};

use agentic_host::Environment;
use agentic_host::environment::State;
use guatiao::library::Instance;

const SSHD_PATHS: &str = "/usr/sbin/sshd /usr/local/sbin/sshd";
const SFTP_PATHS: &str = "/usr/libexec/openssh/sftp-server /usr/lib/openssh/sftp-server";

fn output_of(script: &str) -> Result<String, String> {
    let output = Command::new("bash")
        .args(["-c", script])
        .output()
        .map_err(|error| error.to_string())?;
    let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if output.status.success() {
        Ok(text)
    } else {
        Err(format!(
            "{text} {}",
            String::from_utf8_lossy(&output.stderr)
        ))
    }
}

struct Sshd {
    dir: String,
    port: u16,
    user: String,
    pin: String,
}

impl Sshd {
    fn start() -> Self {
        let found = output_of(&format!(
            "for f in {SSHD_PATHS}; do [ -x $f ] && echo $f && break; done; \
             for f in {SFTP_PATHS}; do [ -x $f ] && echo $f && break; done; command -v ssh-keygen"
        ))
        .expect("an sshd, its SFTP server and ssh-keygen are needed");
        let lines: Vec<&str> = found.lines().collect();
        assert_eq!(lines.len(), 3, "found only {found:?}");
        let (sshd, sftp) = (lines[0], lines[1]);
        let user = output_of("id -un").expect("a user");
        let dir = format!("/tmp/canoa-agentic-host-sshd-{}", std::process::id());
        output_of(&format!(
            "set -e; rm -r -f {dir}; mkdir -p {dir}/scratch; chmod 700 {dir}; \
             ssh-keygen -q -t ed25519 -N '' -f {dir}/client_key; \
             cp {dir}/client_key.pub {dir}/authorized_keys; chmod 600 {dir}/authorized_keys; \
             ssh-keygen -q -t ed25519 -N '' -f {dir}/host_key"
        ))
        .expect("keys");
        for attempt in 0..8_u16 {
            let port = 20_000
                + (u16::try_from(std::process::id() % 20_000).expect("small") + attempt * 211)
                    % 30_000;
            if TcpListener::bind(("127.0.0.1", port)).is_err() {
                continue;
            }
            let script = format!(
                r"set -e
rm -f {dir}/pid
cat > {dir}/sshd_config <<CONFIG
Port {port}
ListenAddress 127.0.0.1
HostKey {dir}/host_key
AuthorizedKeysFile {dir}/authorized_keys
PidFile {dir}/pid
UsePAM no
PasswordAuthentication no
KbdInteractiveAuthentication no
PubkeyAuthentication yes
StrictModes no
Subsystem sftp {sftp}
LogLevel ERROR
CONFIG
setsid nohup {sshd} -D -f {dir}/sshd_config -E {dir}/log > /dev/null 2>&1 < /dev/null &
for i in $(seq 1 50); do test -s {dir}/pid && break; sleep 0.2; done
test -s {dir}/pid"
            );
            if output_of(&script).is_err() {
                continue;
            }
            let until = Instant::now() + Duration::from_secs(15);
            while Instant::now() < until {
                if TcpStream::connect(("127.0.0.1", port))
                    .is_ok_and(|stream| stream.local_addr().ok() != stream.peer_addr().ok())
                {
                    let pin = output_of(&format!(
                        "awk '{{print $2}}' {dir}/host_key.pub | base64 -d | sha256sum | cut -d' ' -f1"
                    ))
                    .expect("a pin");
                    return Self {
                        dir,
                        port,
                        user,
                        pin: format!("sha256:{pin}"),
                    };
                }
                std::thread::sleep(Duration::from_millis(200));
            }
        }
        panic!("the private sshd did not come up");
    }

    fn settings(&self) -> serde_json::Value {
        serde_json::json!({
            "host": "127.0.0.1",
            "port": self.port,
            "user": self.user,
            "identity": format!("{}/client_key", self.dir),
            "agent": false,
            "host_key": self.pin,
            "reconnect_after": "0s",
        })
    }

    fn scratch(&self) -> String {
        format!("{}/scratch", self.dir)
    }
}

impl Drop for Sshd {
    fn drop(&mut self) {
        let _ = output_of(&format!(
            "kill $(cat {dir}/pid) 2>/dev/null; sleep 0.2; rm -r -f {dir}",
            dir = self.dir
        ));
    }
}

fn environment(server: &Sshd) -> Instance<dyn Environment> {
    common::made(
        canoa_agentic_host::ssh::LIBRARY,
        canoa_agentic_host::ssh::library,
        "ssh",
        &server.settings(),
    )
}

#[test]
#[ignore = "needs an sshd with its SFTP server, and ssh-keygen"]
fn a_machine_over_the_secure_shell_is_described_and_its_files_and_programs_work() {
    let server = Sshd::start();
    let env = environment(&server);
    let info = env.describe().expect("a description");
    assert_eq!(info.state, State::Ready, "{:?}", info.detail);
    assert!(!info.local);
    assert_eq!(
        info.os,
        std::env::consts::OS,
        "asked of the machine, which is this one"
    );
    assert_eq!(info.arch, std::env::consts::ARCH);
    assert!(info.exec.is_some(), "it runs programs");
    assert!(info.files.is_some(), "it serves files");
    assert!(info.terminal.is_some(), "it opens terminals");
    assert!(info.spawner.is_some(), "it hands out a spawner");
    common::files_work(&*env, &server.scratch());
    let text = common::run_text(&*env, &["sh", "-c", "echo over-the-shell"]);
    assert!(text.contains("over-the-shell"), "{text:?}");
}

#[test]
#[ignore = "needs an sshd with its SFTP server, and ssh-keygen"]
fn a_host_key_that_is_not_the_servers_leaves_the_environment_unusable() {
    let server = Sshd::start();
    let mut settings = server.settings();
    settings["host_key"] = serde_json::json!(format!("sha256:{}", "0".repeat(64)));
    let env = common::made(
        canoa_agentic_host::ssh::LIBRARY,
        canoa_agentic_host::ssh::library,
        "ssh",
        &settings,
    );
    let info = env.describe().expect("a description");
    assert_ne!(info.state, State::Ready, "{:?}", info.detail);
    assert!(info.detail.is_some());
}
