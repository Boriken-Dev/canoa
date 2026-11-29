//! What the integration tests share: an environment made the way the host makes one, and the checks of its files and programs.
#![allow(
    dead_code,
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "each test file uses part of this, and tests name what they use from std"
)]

use std::time::{Duration, Instant};

use agentic_host::Environment;
use agentic_host::exec::{READ_ENDED, STDOUT};
use agentic_host::files::{self, WriteOptions};
use agentic_host::guatiao::library::Host;
use agentic_host::guatiao::library::kind::LibraryParts;
use agentic_host::guatiao::{Alloc, Value};
use agentic_host::model::ExecStart;
use guatiao::library::{Instance, Registry};

/// A library's `library` function, as `Registry::register_local` takes it.
pub type Library = fn(Host) -> Option<LibraryParts>;

/// A registry holding the library `name`.
pub fn registry_of(name: &str, library: Library) -> Registry {
    let mut registry = Registry::new("canoa-test", "0");
    registry
        .register_local(name, library)
        .expect("the library registers");
    registry
}

/// The provider ids the registry offers as environments.
pub fn offered(registry: &Registry) -> Vec<String> {
    registry
        .offers::<dyn Environment>()
        .map(|offer| offer.id().to_owned())
        .collect()
}

/// The provider `id` of the library `name`, made from `settings`, or why it was refused.
pub fn try_made(
    name: &str,
    library: Library,
    id: &str,
    settings: &serde_json::Value,
) -> Result<Instance<dyn Environment>, String> {
    let registry = registry_of(name, library);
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
    offer.instantiate(&value).map_err(|why| why.to_string())
}

/// The provider `id` of the library `name`, made from `settings`.
pub fn made(
    name: &str,
    library: Library,
    id: &str,
    settings: &serde_json::Value,
) -> Instance<dyn Environment> {
    try_made(name, library, id, settings).unwrap_or_else(|why| panic!("it is made: {why}"))
}

/// Writes, reads, replaces and lists a file below `folder`, a folder that exists in the environment, in its own path syntax.
pub fn files_work(env: &dyn Environment, folder: &str) {
    let directory = env.open_dir(folder).expect("the folder opens");
    let options = || WriteOptions::default().parents(true);
    files::write_replacing(&*directory, "a/b/note.txt", b"hello", options())
        .expect("written, with the folders on the way made");
    assert_eq!(
        files::read_to_end(&*directory, "a/b/note.txt", 1024).expect("read"),
        b"hello"
    );
    files::write_replacing(&*directory, "a/b/note.txt", b"again", options()).expect("replaced");
    assert_eq!(
        files::read_to_end(&*directory, "a/b/note.txt", 1024).expect("read"),
        b"again"
    );
    let listing = files::list(&*directory, "a/b", 256).expect("listed");
    assert_eq!(listing.len(), 1);
    assert_eq!(listing[0].name, "note.txt");
}

/// What a program printed on its standard output, read until it ends.
pub fn run_text(env: &dyn Environment, argv: &[&str]) -> String {
    let process = env
        .start(ExecStart::argv(argv.iter().copied()))
        .expect("started");
    let mut out = Vec::new();
    let mut buffer = [0_u8; 256];
    let until = Instant::now() + Duration::from_secs(60);
    loop {
        assert!(Instant::now() < until, "the program never ended");
        match process.read(STDOUT, &mut buffer, 200).expect("a read") {
            READ_ENDED => break,
            0 => {}
            count => out.extend_from_slice(&buffer[..usize::try_from(count).expect("a count")]),
        }
    }
    let exit = process.wait(10_000).expect("a wait").expect("it has ended");
    assert_eq!(exit.code, Some(0), "{out:?}");
    String::from_utf8_lossy(&out).into_owned()
}
