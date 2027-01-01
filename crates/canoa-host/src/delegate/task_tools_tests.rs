use super::{Given, NO_ANSWER, Takes, guide, read_inside};
use serde_json::json;

fn folder(name: &str) -> std::path::PathBuf {
    let dir = crate::test_isolation::temp_dir()
        .join(format!("canoa-task-tools-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("work")).expect("made");
    dir
}

#[test]
fn a_file_inside_the_folder_is_read_whole_and_named_by_its_file() {
    let dir = folder("inside");
    let work = dir.join("work");
    std::fs::create_dir_all(work.join("sub")).expect("made");
    std::fs::write(work.join("sub").join("notes.txt"), "found it").expect("written");
    let (bytes, name, within) = read_inside(&work, "sub/notes.txt", 1024).expect("read");
    assert_eq!(within, "sub/notes.txt");
    assert_eq!(bytes, b"found it");
    assert_eq!(name, "notes.txt");
    let absolute = work.join("sub").join("notes.txt");
    let (again, ..) = read_inside(&work, &absolute.to_string_lossy(), 1024).expect("read");
    assert_eq!(again, b"found it");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_path_that_climbs_out_a_folder_and_a_file_past_the_limit_are_refused() {
    let dir = folder("refused");
    let work = dir.join("work");
    std::fs::write(dir.join("secret.txt"), "not yours").expect("written");
    std::fs::write(work.join("big.bin"), vec![7_u8; 2048]).expect("written");
    let out = read_inside(&work, "../secret.txt", 1024).expect_err("outside");
    assert!(out.contains("outside the task's folder"), "{out}");
    let absolute = dir.join("secret.txt");
    let out = read_inside(&work, &absolute.to_string_lossy(), 1024).expect_err("outside");
    assert!(out.contains("outside the task's folder"), "{out}");
    let folder_refused = read_inside(&dir, "work", 1024).expect_err("a folder");
    assert!(folder_refused.contains("folder"), "{folder_refused}");
    let big = read_inside(&work, "big.bin", 1024).expect_err("too big");
    assert!(
        big.contains("2048 bytes, more than 1024 (attach_bytes)"),
        "{big}"
    );
    assert_eq!(
        read_inside(&work, "big.bin", 2048).expect("fits").0.len(),
        2048
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
fn a_link_inside_the_folder_that_leads_out_of_it_and_a_device_are_refused() {
    let dir = folder("links");
    let work = dir.join("work");
    std::fs::write(dir.join("secret.txt"), "not yours").expect("written");
    std::fs::write(work.join("mine.txt"), "mine").expect("written");
    std::os::unix::fs::symlink(dir.join("secret.txt"), work.join("leak.txt")).expect("linked");
    std::os::unix::fs::symlink(&dir, work.join("up")).expect("linked");
    std::os::unix::fs::symlink(work.join("mine.txt"), work.join("alias.txt")).expect("linked");
    std::os::unix::fs::symlink("/dev/null", work.join("null")).expect("linked");
    for leaking in ["leak.txt", "up/secret.txt"] {
        let out = read_inside(&work, leaking, 1024).expect_err(leaking);
        assert!(
            out.contains("outside the task's folder"),
            "{leaking}: {out}"
        );
    }
    // A device outside the folder is refused as outside, before what it is is looked at; one inside it, as a device.
    let null = read_inside(&work, "null", 1024).expect_err("outside");
    assert!(null.contains("outside the task's folder"), "{null}");
    let device = read_inside(std::path::Path::new("/dev"), "null", 1024).expect_err("a device");
    assert!(device.contains("device"), "{device}");
    // A link that stays inside is followed, and named by where it leads.
    let (bytes, name, _) = read_inside(&work, "alias.txt", 1024).expect("inside");
    assert_eq!(
        (bytes.as_slice(), name.as_str()),
        (b"mine".as_slice(), "mine.txt")
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
fn a_named_pipe_inside_the_folder_is_refused_at_once_and_never_waited_on() {
    let dir = folder("fifo");
    let work = dir.join("work");
    let pipe = work.join("pipe");
    let made = std::process::Command::new("mkfifo")
        .arg(&pipe)
        .status()
        .expect("mkfifo runs");
    assert!(made.success(), "mkfifo: {made}");
    let (sender, answered) = std::sync::mpsc::channel();
    let looked_in = work.clone();
    std::thread::spawn(move || {
        let _ = sender.send(read_inside(&looked_in, "pipe", 1024));
    });
    let answer = answered.recv_timeout(std::time::Duration::from_secs(10));
    if answer.is_err() {
        // The read waits for a writer: opening the other end lets it go, so the test leaves nothing waiting behind it.
        let _ = std::fs::OpenOptions::new().write(true).open(&pipe);
    }
    let refused = answer
        .expect("answered without waiting for a writer")
        .expect_err("a pipe is no file");
    assert!(refused.contains("not a file"), "{refused}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn what_an_agent_says_of_mcp_decides_how_a_run_gives_it_the_task_tools() {
    let v1 = |agent: serde_json::Value| {
        Takes::of(&json!({"protocolVersion": 1, "agentCapabilities": agent}))
    };
    let http = v1(json!({"mcpCapabilities": {"http": true}}));
    assert!(http.http && http.stdio && http.mcp(false));
    // Version 1 takes stdio in its baseline, which only the bridge serves.
    let plain = v1(json!({}));
    assert!(!plain.http && plain.stdio);
    assert!(plain.mcp(true) && !plain.mcp(false));
    // An agent that says it takes neither is given the tools through its shell.
    let none = v1(json!({"mcpCapabilities": {"http": false, "stdio": false}}));
    assert!(!none.mcp(true));
    let v2 = Takes::of(
        &json!({"protocolVersion": 2, "capabilities": {"session": {"mcp": {"stdio": {}}}}}),
    );
    assert!(!v2.http && v2.stdio && v2.version == 2);
    let v2_none = Takes::of(&json!({"protocolVersion": 2, "capabilities": {}}));
    assert!(!v2_none.mcp(true));
    let reopens = v1(json!({"loadSession": true, "sessionCapabilities": {"resume": {}}}));
    assert!(reopens.load && reopens.resume);
    assert!(!plain.load && !plain.resume);
    let key = coqui_acp::steer::CAPABILITY;
    assert!(v1(json!({"_meta": {key: 1}})).steer && !plain.steer);
    assert!(Takes::of(&json!({"protocolVersion": 2, "capabilities": {"_meta": {key: 1}}})).steer);
    assert!(
        !v1(json!({"_meta": {key: 2}})).steer,
        "a version this host does not speak"
    );
    // A version that is not a number is version 1, as before.
    assert_eq!(Takes::of(&json!({"protocolVersion": "x"})).version, 1);
}

#[test]
fn the_guide_names_the_way_a_run_agent_has_and_never_a_bearer() {
    assert_eq!(guide(Given::Nothing, true), None);
    let server = guide(Given::Server, false).expect("a guide");
    assert!(server.starts_with(super::GUIDE_START) && server.contains(super::SERVER_NAME));
    let shell = guide(Given::Shell, false).expect("a guide");
    let waited = guide(Given::Server, true).expect("a guide");
    let goes_on = "The run goes on until the background work you started has ended";
    assert!(waited.contains(goes_on) && !server.contains(goes_on));
    for given in [&server, &shell] {
        assert!(
            given.contains("Only what you write after your last tool call is the run's reply"),
            "{given}"
        );
    }
    assert!(
        shell.contains(&format!("{} task ask", canoa::brand::PROGRAM)),
        "{shell}"
    );
    assert!(!shell.contains(canoa::brand::TASK_TOKEN) && !server.contains("Bearer"));
    assert!(NO_ANSWER.contains("best judgement"));
}
