//! What the integration tests share: an environment made the way the host makes one, and the checks of its files and programs.
#![allow(
    dead_code,
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "each test file uses part of this, and tests name what they use from std"
)]

use std::time::{Duration, Instant};

use canoa::environment::{Environment, ListDir, ReadFile, WriteFile};
use coqui_acp_api::guatiao::library::kind::LibraryParts;
use coqui_acp_api::guatiao::library::{Host, Registry};
use coqui_acp_api::guatiao::{Alloc, Value};
use coqui_acp_api::{READ_TIMED_OUT, SpawnSpec};

/// A library's `library` function, as `Registry::register_local` takes it.
pub type Library = fn(Host) -> Option<LibraryParts>;

/// The provider `id` of the library `name`, made from `settings`.
pub fn made(
    name: &str,
    library: Library,
    id: &str,
    settings: &serde_json::Value,
) -> impl Environment + use<> {
    let mut registry = Registry::new("canoa-test", "0");
    registry
        .register_local(name, library)
        .expect("the library registers");
    let key = registry
        .offers::<dyn Environment>()
        .find(|offer| offer.id() == id)
        .and_then(|offer| offer.key().map(str::to_owned))
        .unwrap_or_else(|| panic!("the library offers {id}"));
    let offer = registry
        .offer::<dyn Environment>(&key)
        .expect("the offer is there")
        .expect("it is an environment");
    let value: Value = guatiao_serde::adapt::to_value_in(settings, Alloc::rust()).expect("a value");
    offer.instantiate(&value).expect("it is made")
}

/// Writes, reads, replaces and lists a file below `folder`, a folder that exists in the environment, in its own path syntax.
pub fn files_work(env: &impl Environment, folder: &str) {
    let nested = format!("{folder}/a/b/note.txt");
    env.write_file(WriteFile::new(nested.clone(), b"hello".to_vec()))
        .expect("written, with the folders on the way made");
    assert_eq!(
        env.read_file(ReadFile::new(nested.clone(), 1024))
            .expect("read")
            .bytes
            .0,
        b"hello"
    );
    env.write_file(WriteFile::new(nested.clone(), b"again".to_vec()))
        .expect("replaced");
    assert_eq!(
        env.read_file(ReadFile::new(nested, 1024))
            .expect("read")
            .bytes
            .0,
        b"again"
    );
    let listing = env
        .list_dir(ListDir::new(format!("{folder}/a/b")))
        .expect("listed");
    assert_eq!(listing.entries.len(), 1);
    assert_eq!(listing.entries[0].name, "note.txt");
    assert_eq!(listing.entries[0].len, Some(5));
}

/// What a program printed on its standard output, read until it ends.
pub fn run_text(env: &impl Environment, program: &str, args: &[&str]) -> String {
    let spawner = env.spawner().expect("a spawner");
    let mut spec = SpawnSpec::new(program);
    for arg in args {
        spec = spec.arg(*arg);
    }
    let process = spawner.spawn(spec).expect("started");
    let mut out = Vec::new();
    let mut buffer = [0_u8; 256];
    let until = Instant::now() + Duration::from_secs(60);
    loop {
        assert!(Instant::now() < until, "the program never ended");
        match process.read(&mut buffer, 200).expect("a read") {
            0 => break,
            READ_TIMED_OUT => {}
            count => out.extend_from_slice(&buffer[..usize::try_from(count).expect("a count")]),
        }
    }
    let exit = process.wait(10_000).expect("a wait");
    assert_eq!(exit.code, Some(0), "{out:?}");
    String::from_utf8_lossy(&out).into_owned()
}
