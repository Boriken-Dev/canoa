//! Stands in for a host whose orderly stop never ends, to test what a second request to end, or time running out, does: it
//! starts a child in a group of its own, as a host starts an agent, the child starts one of its own, and both ids are
//! printed on one line. `stopping` is printed when the first request is taken.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "an example names what it uses from std"
)]

#[cfg(unix)]
fn main() {
    use std::io::BufRead as _;
    use std::os::unix::process::CommandExt as _;
    use std::process::{Command, Stdio};
    use std::time::Duration;

    let args: Vec<String> = std::env::args().skip(1).collect();
    let own = std::env::current_exe().expect("this program");
    match args.first().map(String::as_str) {
        Some("--linger") => std::thread::sleep(Duration::from_secs(60)),
        Some("--agent") => {
            let mut child = Command::new(own)
                .arg("--linger")
                .stdout(Stdio::null())
                .spawn()
                .expect("its child");
            println!("{}", child.id());
            let _ = child.wait();
        }
        _ => {
            canoa_host::signals::watch(Box::new(|| {
                println!("stopping");
                std::thread::sleep(Duration::from_secs(60));
            }))
            .expect("requests are watched");
            let mut agent = Command::new(own)
                .arg("--agent")
                .process_group(0)
                .stdout(Stdio::piped())
                .spawn()
                .expect("the agent");
            let mut grandchild = String::new();
            std::io::BufReader::new(agent.stdout.take().expect("its output"))
                .read_line(&mut grandchild)
                .expect("the agent says its child");
            println!("{} {}", agent.id(), grandchild.trim());
            let _ = agent.wait();
        }
    }
}

#[cfg(not(unix))]
fn main() {}
